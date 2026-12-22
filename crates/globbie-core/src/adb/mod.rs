//! Acceso a adb. El único camino a `adb shell` es `shell_read`, protegido por `guard`.

pub mod guard;
pub mod parse;
mod write;

use std::path::PathBuf;
use std::time::Duration;

use thiserror::Error;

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
}

impl<'a> Adb<'a> {
    pub fn new(runner: &'a dyn CommandRunner, exe: PathBuf) -> Self {
        Self {
            runner,
            exe,
            serial: None,
        }
    }

    pub fn with_serial(mut self, serial: String) -> Self {
        self.serial = Some(serial);
        self
    }

    /// Serial al que van las órdenes (`-s`), si se fijó.
    pub(crate) fn serial(&self) -> Option<&str> {
        self.serial.as_deref()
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
