//! Acceso a adb. El único camino a `adb shell` es `shell_read`, protegido por `guard`.

pub mod guard;
pub mod parse;

use std::path::PathBuf;
use std::time::Duration;

use thiserror::Error;

use crate::runner::{CommandOutput, CommandRunner};
pub use parse::{
    parse_adb_version, parse_devices, parse_getprop, parse_package_list, parse_package_paths,
    parse_settings_list, AdbVersion, DeviceEntry, DeviceState, Transport,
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runner::FakeRunner;

    const EXE: &str = "adb";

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
