//! Acceso a adb. El único camino a `adb shell` es `shell_read`, protegido por `guard`.
//! Las escrituras (`shell_write`, `install`) no salen nunca en la versión para testers.

pub mod guard;
pub mod parse;
mod write;

use std::path::PathBuf;
use std::time::Duration;

use thiserror::Error;

use crate::edition::Edition;
use crate::runner::{CommandOutput, CommandRunner};
pub use parse::{
    parse_adb_version, parse_devices, parse_getprop, parse_package_list, parse_package_paths,
    parse_settings_list, AdbVersion, DeviceEntry, DeviceState, Transport,
};
pub use write::{
    AppOp, AppOpMode, DataList, PackageState, WriteCommand, APP_UIDS, POST_NOTIFICATIONS,
};

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum AdbError {
    #[error("error de entrada/salida: {0}")]
    Io(String),
    #[error("orden bloqueada por no ser de solo lectura: {0}")]
    WriteBlocked(String),
    #[error("adb terminó con error (código {exit_code:?}): {stderr}")]
    Failed {
        exit_code: Option<i32>,
        stderr: String,
    },
    #[error("se perdió el dispositivo: {0}")]
    DeviceLost(String),
    /// Versión para testers: solo lee el móvil y no deja salir ninguna orden que lo cambie.
    #[error("la versión para testers solo lee el móvil; no se ha enviado: {0}")]
    ReadOnlyEdition(String),
    #[error("adb tardó demasiado")]
    Timeout,
}

const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);
const LONG_TIMEOUT: Duration = Duration::from_secs(120);
const INSTALL_TIMEOUT: Duration = Duration::from_secs(300);
const DEVICE_LOST_PATTERNS: &[&str] = &[
    "device offline",
    "device unauthorized",
    "no devices/emulators found",
    "device not found",
    "error: closed",
];

/// `stderr` dice que el móvil ya no está. Un «not found» suelto (orden o paquete que no
/// existe en el móvil) no cuenta: solo `device not found` y `device '<serial>' not found`.
fn is_device_lost(stderr: &str) -> bool {
    DEVICE_LOST_PATTERNS.iter().any(|p| stderr.contains(p))
        || stderr
            .find("device '")
            .is_some_and(|i| stderr[i..].contains("' not found"))
}

pub struct Adb<'a> {
    runner: &'a dyn CommandRunner,
    exe: PathBuf,
    serial: Option<String>,
    /// Solo lectura: `shell_write` e `install` no envían nada. Siempre en la versión para
    /// testers (`Edition::CURRENT`); no hay forma de volver a abrir la escritura.
    read_only: bool,
}

impl<'a> Adb<'a> {
    pub fn new(runner: &'a dyn CommandRunner, exe: PathBuf) -> Self {
        Self {
            runner,
            exe,
            serial: None,
            read_only: !Edition::CURRENT.allows_writes(),
        }
    }

    /// Deja este `Adb` en solo lectura. Es de un solo sentido: nada lo vuelve a abrir.
    pub fn read_only(mut self) -> Self {
        self.read_only = true;
        self
    }

    pub fn with_serial(mut self, serial: String) -> Self {
        self.serial = Some(serial);
        self
    }

    /// Serial al que van las órdenes (`-s`), si se fijó.
    pub(crate) fn serial(&self) -> Option<&str> {
        self.serial.as_deref()
    }

    /// El mismo adb apuntando a otro serial, sin consumir este.
    pub fn scoped(&self, serial: &str) -> Adb<'a> {
        Adb {
            runner: self.runner,
            exe: self.exe.clone(),
            serial: Some(serial.to_string()),
            read_only: self.read_only,
        }
    }

    fn run(&self, cmd: &[&str], timeout: Duration) -> Result<CommandOutput, AdbError> {
        let mut args: Vec<String> = Vec::new();
        if let Some(s) = &self.serial {
            args.push("-s".into());
            args.push(s.clone());
        }
        args.extend(cmd.iter().map(|s| s.to_string()));
        let out = self
            .runner
            .run(&self.exe, &args, timeout)
            .map_err(|e| AdbError::Io(e.to_string()))?;
        if out.timed_out {
            return Err(AdbError::Timeout);
        }
        Ok(out)
    }

    fn host(&self, cmd: &[&str]) -> Result<String, AdbError> {
        let out = self.run(cmd, DEFAULT_TIMEOUT)?;
        if out.exit_code == Some(0) {
            Ok(out.stdout)
        } else {
            Err(AdbError::Failed {
                exit_code: out.exit_code,
                stderr: out.stderr,
            })
        }
    }

    pub fn version(&self) -> Result<AdbVersion, AdbError> {
        let out = self.host(&["version"])?;
        parse_adb_version(&out).ok_or(AdbError::Failed {
            exit_code: Some(0),
            stderr: "la salida de `adb version` no incluye una línea Version".into(),
        })
    }

    pub fn devices(&self) -> Result<Vec<DeviceEntry>, AdbError> {
        Ok(parse_devices(&self.host(&["devices", "-l"])?))
    }

    pub fn start_server(&self) -> Result<(), AdbError> {
        self.host(&["start-server"]).map(|_| ())
    }

    pub fn kill_server(&self) -> Result<(), AdbError> {
        self.host(&["kill-server"]).map(|_| ())
    }

    /// Orden de anfitrión sin `-s`: emparejar, conectar por Wi-Fi y mDNS no van a un serial.
    fn host_unscoped(&self, cmd: &[&str]) -> Result<CommandOutput, AdbError> {
        let args: Vec<String> = cmd.iter().map(|s| s.to_string()).collect();
        let out = self
            .runner
            .run(&self.exe, &args, DEFAULT_TIMEOUT)
            .map_err(|e| AdbError::Io(e.to_string()))?;
        if out.timed_out {
            return Err(AdbError::Timeout);
        }
        Ok(out)
    }

    fn host_unscoped_text(&self, cmd: &[&str]) -> Result<String, AdbError> {
        let out = self.host_unscoped(cmd)?;
        let text = format!("{}{}", out.stdout, out.stderr);
        if out.exit_code == Some(0) {
            Ok(text)
        } else {
            Err(AdbError::Failed {
                exit_code: out.exit_code,
                stderr: if out.stderr.trim().is_empty() {
                    out.stdout
                } else {
                    out.stderr
                },
            })
        }
    }

    /// `adb pair host:puerto código`. No cambia apps ni ajustes: solo autoriza este PC.
    pub fn pair(&self, endpoint: &str, code: &str) -> Result<String, AdbError> {
        self.host_unscoped_text(&["pair", endpoint, code])
    }

    /// `adb connect host:puerto`.
    pub fn connect_tcp(&self, endpoint: &str) -> Result<String, AdbError> {
        self.host_unscoped_text(&["connect", endpoint])
    }

    /// `adb disconnect` de un extremo, o de todos si no se indica.
    pub fn disconnect_tcp(&self, endpoint: Option<&str>) -> Result<String, AdbError> {
        match endpoint {
            Some(ep) => self.host_unscoped_text(&["disconnect", ep]),
            None => self.host_unscoped_text(&["disconnect"]),
        }
    }

    pub fn mdns_check(&self) -> Result<String, AdbError> {
        self.host_unscoped_text(&["mdns", "check"])
    }

    pub fn mdns_services(&self) -> Result<String, AdbError> {
        self.host_unscoped_text(&["mdns", "services"])
    }

    /// Única vía a `adb shell`: solo órdenes de la lista de solo lectura.
    pub fn shell_read(&self, argv: &[&str]) -> Result<String, AdbError> {
        if !guard::is_read_only_shell(argv) {
            return Err(AdbError::WriteBlocked(argv.join(" ")));
        }
        let timeout = if matches!(argv[0], "dumpsys" | "logcat") {
            LONG_TIMEOUT
        } else {
            DEFAULT_TIMEOUT
        };
        let mut cmd = vec!["shell"];
        cmd.extend_from_slice(argv);
        let out = self.run(&cmd, timeout)?;
        if out.exit_code == Some(0) {
            return Ok(out.stdout);
        }
        if is_device_lost(&out.stderr) {
            return Err(AdbError::DeviceLost(out.stderr.trim().to_string()));
        }
        Err(AdbError::Failed {
            exit_code: out.exit_code,
            stderr: out.stderr,
        })
    }

    /// ¿Abrió `am start` la pantalla? Android sale con código 0 aunque no encuentre la
    /// actividad, y lo dice con «Error» en la salida normal o en la de errores.
    pub(crate) fn am_start_ok(out: &CommandOutput) -> bool {
        out.exit_code == Some(0) && !out.stdout.contains("Error") && !out.stderr.contains("Error")
    }

    /// Única vía de escritura a `adb shell`: una orden tipada de `WriteCommand`, ya validada.
    /// Devuelve la salida aunque el código no sea 0: quien llama decide leyendo el estado real.
    pub(crate) fn shell_write(&self, cmd: &WriteCommand) -> Result<CommandOutput, AdbError> {
        if self.read_only {
            return Err(AdbError::ReadOnlyEdition(cmd.display()));
        }
        if cmd.validate().is_err() {
            return Err(AdbError::WriteBlocked(cmd.display()));
        }
        let argv = cmd.argv();
        let mut full = vec!["shell"];
        full.extend(argv.iter().map(String::as_str));
        let out = self.run(&full, DEFAULT_TIMEOUT)?;
        if out.exit_code != Some(0) && is_device_lost(&out.stderr) {
            return Err(AdbError::DeviceLost(out.stderr.trim().to_string()));
        }
        Ok(out)
    }

    /// `adb install -r` (o `install-multiple -r` si son varios archivos) desde el PC.
    /// Solo acepta archivos `.apk` que existan; `allow_test` añade `-t`.
    /// Devuelve la salida aunque el código no sea 0: quien llama la interpreta.
    pub(crate) fn install(
        &self,
        files: &[PathBuf],
        allow_test: bool,
    ) -> Result<CommandOutput, AdbError> {
        if self.read_only {
            let list: Vec<_> = files.iter().map(|f| f.display().to_string()).collect();
            return Err(AdbError::ReadOnlyEdition(format!(
                "adb install {}",
                list.join(" ")
            )));
        }
        let is_apk = |f: &PathBuf| {
            f.extension().is_some_and(|e| e.eq_ignore_ascii_case("apk")) && f.is_file()
        };
        if files.is_empty() || !files.iter().all(is_apk) {
            let list: Vec<_> = files.iter().map(|f| f.display().to_string()).collect();
            return Err(AdbError::WriteBlocked(format!(
                "adb install {}",
                list.join(" ")
            )));
        }
        let paths: Vec<String> = files
            .iter()
            .map(|f| f.to_string_lossy().into_owned())
            .collect();
        let mut cmd = vec![if files.len() > 1 {
            "install-multiple"
        } else {
            "install"
        }];
        cmd.push("-r");
        if allow_test {
            cmd.push("-t");
        }
        cmd.extend(paths.iter().map(String::as_str));
        let out = self.run(&cmd, INSTALL_TIMEOUT)?;
        if out.exit_code != Some(0) && is_device_lost(&out.stderr) {
            return Err(AdbError::DeviceLost(out.stderr.trim().to_string()));
        }
        Ok(out)
    }

    /// Estado real del paquete: `pm list packages` filtra por subcadena, así que se busca
    /// la coincidencia exacta.
    pub fn package_state(&self, pkg: &str) -> Result<PackageState, AdbError> {
        let exact = |out: String| parse_package_list(&out).contains(pkg);
        let installed = exact(self.shell_read(&["pm", "list", "packages", pkg])?);
        let disabled = installed && exact(self.shell_read(&["pm", "list", "packages", "-d", pkg])?);
        Ok(PackageState {
            installed,
            disabled,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runner::FakeRunner;

    /// Una orden válida de cada tipo de `WriteCommand`: ninguna sale en solo lectura.
    fn every_write() -> Vec<WriteCommand> {
        let p = || "com.a.b".to_string();
        vec![
            WriteCommand::Uninstall { package: p() },
            WriteCommand::Disable { package: p() },
            WriteCommand::Enable { package: p() },
            WriteCommand::InstallExisting { package: p() },
            WriteCommand::UninstallApp { package: p() },
            WriteCommand::SettingsPut {
                namespace: crate::profiles::Namespace::Global,
                key: "package_verifier_enable".into(),
                value: "0".into(),
            },
            WriteCommand::SettingsDelete {
                namespace: crate::profiles::Namespace::Global,
                key: "package_verifier_enable".into(),
            },
            WriteCommand::DozeWhitelistAdd { package: p() },
            WriteCommand::DozeWhitelistRemove { package: p() },
            WriteCommand::AppOpsSet {
                package: p(),
                op: AppOp::RunInBackground,
                mode: AppOpMode::Allow,
            },
            WriteCommand::NotificationPermission {
                package: p(),
                granted: true,
            },
            WriteCommand::BackgroundData {
                uid: 10123,
                list: DataList::Allowed,
                add: true,
            },
            WriteCommand::ImeEnable {
                id: "com.a.b/.Ime".into(),
            },
            WriteCommand::ImeDisable {
                id: "com.a.b/.Ime".into(),
            },
            WriteCommand::ImeSet {
                id: "com.a.b/.Ime".into(),
            },
            WriteCommand::ForceStop { package: p() },
            WriteCommand::UninstallPrompt { package: p() },
            WriteCommand::FirewallChain3 { enabled: true },
            WriteCommand::PackageNetworking {
                package: p(),
                enabled: false,
            },
            WriteCommand::OpenMarket { package: p() },
            WriteCommand::OpenSettings {
                action: "android.settings.APPLICATION_DETAILS_SETTINGS".into(),
                package: Some(p()),
            },
        ]
    }

    /// Número de cada tipo de `WriteCommand`. Si se añade un tipo nuevo, este `match` deja de
    /// compilar: hay que sumarlo aquí y a `every_write`, para probar que la versión para
    /// testers también lo bloquea.
    fn kind(c: &WriteCommand) -> usize {
        use WriteCommand::*;
        match c {
            Uninstall { .. } => 0,
            Disable { .. } => 1,
            Enable { .. } => 2,
            InstallExisting { .. } => 3,
            UninstallApp { .. } => 4,
            SettingsPut { .. } => 5,
            SettingsDelete { .. } => 6,
            DozeWhitelistAdd { .. } => 7,
            DozeWhitelistRemove { .. } => 8,
            AppOpsSet { .. } => 9,
            NotificationPermission { .. } => 10,
            BackgroundData { .. } => 11,
            ImeEnable { .. } => 12,
            ImeDisable { .. } => 13,
            ImeSet { .. } => 14,
            ForceStop { .. } => 15,
            UninstallPrompt { .. } => 16,
            FirewallChain3 { .. } => 17,
            PackageNetworking { .. } => 18,
            OpenMarket { .. } => 19,
            OpenSettings { .. } => 20,
        }
    }
    const WRITE_KINDS: usize = 21;

    #[test]
    fn read_only_blocks_every_write_command() {
        let r = FakeRunner::new();
        let kinds: std::collections::BTreeSet<_> = every_write().iter().map(kind).collect();
        assert_eq!(kinds.len(), WRITE_KINDS, "falta algún tipo en every_write");
        for cmd in every_write() {
            // La orden es válida: en la edición principal saldría.
            assert!(cmd.validate().is_ok(), "{}", cmd.display());
            let got = adb(&r)
                .with_serial("R5".into())
                .read_only()
                .shell_write(&cmd);
            assert!(
                matches!(got, Err(AdbError::ReadOnlyEdition(_))),
                "{} → {got:?}",
                cmd.display()
            );
            // `with_serial` después de `read_only` tampoco abre la escritura.
            let got = adb(&r)
                .read_only()
                .with_serial("R5".into())
                .shell_write(&cmd);
            assert!(matches!(got, Err(AdbError::ReadOnlyEdition(_))));
        }
        // Ni una sola orden llegó a adb.
        assert!(r.calls().is_empty(), "{:?}", r.calls());
    }

    #[test]
    fn read_only_blocks_install() {
        let dir = tempfile::tempdir().unwrap();
        let apk = dir.path().join("app.apk");
        std::fs::write(&apk, b"PK\x03\x04").unwrap();
        let r = FakeRunner::new();
        let a = adb(&r).read_only();
        assert!(matches!(
            a.install(std::slice::from_ref(&apk), false),
            Err(AdbError::ReadOnlyEdition(_))
        ));
        assert!(matches!(
            a.install(&[apk.clone(), apk], true),
            Err(AdbError::ReadOnlyEdition(_))
        ));
        assert!(r.calls().is_empty());
    }

    #[test]
    fn read_only_still_reads_and_talks_to_the_pc() {
        let r = FakeRunner::new();
        r.on_ok("adb -s R5 shell getprop ro.product.model", "V2507A\n");
        r.on_ok("adb -s R5 devices -l", "List of devices attached\n");
        let a = adb(&r).with_serial("R5".into()).read_only();
        assert_eq!(
            a.shell_read(&["getprop", "ro.product.model"]).unwrap(),
            "V2507A\n"
        );
        assert!(a.devices().unwrap().is_empty());
        // La lista de solo lectura sigue igual de estricta.
        assert!(matches!(
            a.shell_read(&["pm", "uninstall", "com.a.b"]),
            Err(AdbError::WriteBlocked(_))
        ));
    }

    #[test]
    fn principal_edition_is_not_read_only_by_default() {
        // En la edición principal `Adb::new` deja escribir; en la de testers, nunca.
        let r = FakeRunner::new();
        r.on_ok(
            "adb shell pm disable-user --user 0 com.a.b",
            "Package com.a.b new state: disabled-user\n",
        );
        let got = adb(&r).shell_write(&WriteCommand::Disable {
            package: "com.a.b".into(),
        });
        if crate::edition::Edition::CURRENT.allows_writes() {
            assert!(got.is_ok());
        } else {
            assert!(matches!(got, Err(AdbError::ReadOnlyEdition(_))));
            assert!(r.calls().is_empty());
        }
    }

    #[test]
    fn shell_write_rejects_bad_package() {
        let r = FakeRunner::new();
        let cmd = WriteCommand::Uninstall {
            package: "x;reboot".into(),
        };
        assert!(matches!(
            adb(&r).shell_write(&cmd),
            Err(AdbError::WriteBlocked(_))
        ));
        assert!(r.calls().is_empty());
    }

    #[test]
    fn shell_write_runs_exact_argv_with_serial() {
        let r = FakeRunner::new();
        r.on_ok(
            "adb -s R5 shell pm disable-user --user 0 com.a.b",
            "Package com.a.b new state: disabled-user\n",
        );
        let cmd = WriteCommand::Disable {
            package: "com.a.b".into(),
        };
        let out = adb(&r).with_serial("R5".into()).shell_write(&cmd).unwrap();
        assert!(out.stdout.contains("disabled-user"));
    }

    #[test]
    fn shell_write_returns_output_on_failure() {
        let r = FakeRunner::new();
        r.on_ok(
            "adb shell pm uninstall -k --user 0 com.a.b",
            "Failure [DELETE_FAILED_INTERNAL_ERROR]\n",
        );
        let cmd = WriteCommand::Uninstall {
            package: "com.a.b".into(),
        };
        let out = adb(&r).shell_write(&cmd).unwrap();
        assert_eq!(out.stdout.trim(), "Failure [DELETE_FAILED_INTERNAL_ERROR]");
        // Código distinto de 0 que no es de dispositivo perdido: también devuelve la salida.
        r.on(
            "adb shell pm enable --user 0 com.a.b",
            CommandOutput::fail(1, "Error: package com.a.b not found\n"),
        );
        let out = adb(&r)
            .shell_write(&WriteCommand::Enable {
                package: "com.a.b".into(),
            })
            .unwrap();
        assert_eq!(out.exit_code, Some(1));
    }

    #[test]
    fn shell_write_maps_device_lost_and_timeout() {
        let r = FakeRunner::new();
        r.on(
            "adb shell pm enable --user 0 com.a.b",
            CommandOutput::fail(1, "error: device offline\n"),
        );
        let cmd = WriteCommand::Enable {
            package: "com.a.b".into(),
        };
        assert!(matches!(
            adb(&r).shell_write(&cmd),
            Err(AdbError::DeviceLost(_))
        ));
        let r = FakeRunner::new();
        let mut t = CommandOutput::ok("");
        t.timed_out = true;
        t.exit_code = None;
        r.on("adb shell pm enable --user 0 com.a.b", t);
        assert_eq!(adb(&r).shell_write(&cmd), Err(AdbError::Timeout));
    }

    #[test]
    fn package_state_matches_exact_name() {
        let state = |all: &str, disabled: &str| {
            let r = FakeRunner::new();
            r.on_ok("adb shell pm list packages com.a.b", all);
            r.on_ok("adb shell pm list packages -d com.a.b", disabled);
            adb(&r).package_state("com.a.b").unwrap()
        };
        // `com.a.bx` coincide por subcadena pero no es el paquete.
        assert_eq!(
            state("package:com.a.b\npackage:com.a.bx\n", "package:com.a.bx\n"),
            PackageState {
                installed: true,
                disabled: false
            }
        );
        assert_eq!(
            state("package:com.a.b\npackage:com.a.bx\n", "package:com.a.b\n"),
            PackageState {
                installed: true,
                disabled: true
            }
        );
        assert_eq!(
            state("package:com.a.bx\n", ""),
            PackageState {
                installed: false,
                disabled: false
            }
        );
    }

    const EXE: &str = "adb";

    /// Ejecutor que guarda el tiempo límite recibido.
    struct TimeoutRecorder(std::sync::Mutex<Vec<(Vec<String>, Duration)>>);

    impl CommandRunner for TimeoutRecorder {
        fn run(
            &self,
            _program: &std::path::Path,
            args: &[String],
            timeout: Duration,
        ) -> std::io::Result<CommandOutput> {
            self.0.lock().unwrap().push((args.to_vec(), timeout));
            Ok(CommandOutput::ok("Success\n"))
        }
    }

    #[test]
    fn install_builds_argv() {
        let dir = std::env::temp_dir().join(format!("globbie-install-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (a, b) = (dir.join("a.apk"), dir.join("b.apk"));
        std::fs::write(&a, b"x").unwrap();
        std::fs::write(&b, b"x").unwrap();
        let txt = dir.join("c.txt");
        std::fs::write(&txt, b"x").unwrap();
        let s = |p: &PathBuf| p.to_string_lossy().into_owned();

        let rec = TimeoutRecorder(Default::default());
        let adb = Adb::new(&rec, PathBuf::from(EXE)).with_serial("S".into());
        adb.install(std::slice::from_ref(&a), false).unwrap();
        adb.install(&[a.clone(), b.clone()], true).unwrap();
        let calls = rec.0.lock().unwrap().clone();
        assert_eq!(
            calls[0].0,
            vec![
                "-s".to_string(),
                "S".into(),
                "install".into(),
                "-r".into(),
                s(&a)
            ]
        );
        assert_eq!(
            calls[1].0,
            vec![
                "-s".to_string(),
                "S".into(),
                "install-multiple".into(),
                "-r".into(),
                "-t".into(),
                s(&a),
                s(&b)
            ]
        );
        assert!(calls.iter().all(|c| c.1 == Duration::from_secs(300)));

        let r = FakeRunner::new();
        for files in [
            vec![txt],
            vec![dir.join("missing.apk")],
            vec![a.clone(), dir.join("missing.apk")],
            vec![],
        ] {
            assert!(matches!(
                super::Adb::new(&r, PathBuf::from(EXE)).install(&files, false),
                Err(AdbError::WriteBlocked(_))
            ));
        }
        assert!(r.calls().is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }

    fn adb(r: &FakeRunner) -> Adb<'_> {
        Adb::new(r, PathBuf::from(EXE))
    }

    #[test]
    fn shell_read_blocked_never_calls_runner() {
        let r = FakeRunner::new();
        let err = adb(&r).shell_read(&["reboot"]).unwrap_err();
        assert!(matches!(err, AdbError::WriteBlocked(_)));
        assert!(r.calls().is_empty());
    }

    #[test]
    fn shell_read_passes_serial_and_each_arg_separately() {
        let r = FakeRunner::new();
        r.on_ok("adb -s R5 shell getprop ro.product.brand", "vivo\n");
        let out = adb(&r)
            .with_serial("R5".into())
            .shell_read(&["getprop", "ro.product.brand"])
            .unwrap();
        assert_eq!(out, "vivo\n");
    }

    #[test]
    fn unauthorized_stderr_is_device_lost() {
        let r = FakeRunner::new();
        r.on(
            "adb shell getprop",
            CommandOutput::fail(1, "error: device unauthorized.\n"),
        );
        assert!(matches!(
            adb(&r).shell_read(&["getprop"]),
            Err(AdbError::DeviceLost(_))
        ));
    }

    #[test]
    fn closed_and_device_not_found_are_device_lost() {
        let lost = [
            "error: closed\n",
            "error: device 'R5CT123' not found\n",
            "adb: device 'R5CT123' not found\n",
            "error: device not found\n",
            "error: device offline\n",
            "error: no devices/emulators found\n",
        ];
        for stderr in lost {
            let r = FakeRunner::new();
            r.on("adb shell getprop", CommandOutput::fail(1, stderr));
            assert!(
                matches!(
                    adb(&r).shell_read(&["getprop"]),
                    Err(AdbError::DeviceLost(_))
                ),
                "{stderr}"
            );
        }
    }

    #[test]
    fn other_not_found_is_failed_not_device_lost() {
        let not_lost = [
            "/system/bin/sh: dumpsys: not found\n",
            "Error: package com.x.y not found\n",
            "cmd: Can't find service: deviceidle\n",
        ];
        for stderr in not_lost {
            let r = FakeRunner::new();
            r.on("adb shell getprop", CommandOutput::fail(1, stderr));
            assert!(
                matches!(
                    adb(&r).shell_read(&["getprop"]),
                    Err(AdbError::Failed { .. })
                ),
                "{stderr}"
            );
        }
    }

    #[test]
    fn other_nonzero_exit_is_failed_and_timeout_and_io() {
        let r = FakeRunner::new();
        r.on("adb shell getprop", CommandOutput::fail(2, "boom"));
        assert_eq!(
            adb(&r).shell_read(&["getprop"]),
            Err(AdbError::Failed {
                exit_code: Some(2),
                stderr: "boom".into()
            })
        );
        let mut t = CommandOutput::ok("");
        t.timed_out = true;
        t.exit_code = None;
        r.on("adb shell ime list -s", t);
        assert_eq!(
            adb(&r).shell_read(&["ime", "list", "-s"]),
            Err(AdbError::Timeout)
        );
        // Sin respuesta registrada: el FakeRunner devuelve un error de E/S.
        assert!(matches!(
            adb(&r).shell_read(&["pidof", "x"]),
            Err(AdbError::Io(_))
        ));
    }

    #[test]
    fn host_commands_version_and_devices() {
        let r = FakeRunner::new();
        r.on_ok(
            "adb version",
            include_str!("../../tests/fixtures/adb/version_37.txt"),
        );
        r.on_ok(
            "adb devices -l",
            include_str!("../../tests/fixtures/adb/devices_usb.txt"),
        );
        r.on_ok("adb start-server", "");
        r.on("adb kill-server", CommandOutput::fail(1, "nope"));
        let a = adb(&r);
        assert_eq!(a.version().unwrap().to_string(), "37.0.3");
        assert_eq!(a.devices().unwrap().len(), 1);
        assert!(a.start_server().is_ok());
        assert!(matches!(a.kill_server(), Err(AdbError::Failed { .. })));
    }
}
