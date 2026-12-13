//! Copia de seguridad de solo lectura del estado del móvil.
//!
//! `capture_snapshot` lo construye todo en memoria; solo si termina bien se llama a
//! `save_snapshot`. Así un fallo a mitad (móvil desconectado, `unauthorized`) no deja nada guardado.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use thiserror::Error;
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

use crate::adb::guard::is_read_only_shell;
use crate::adb::{parse_getprop, parse_package_list, Adb, AdbError};
use crate::profiles::{match_profile, MatchResult, Namespace, Profile};
use crate::session::{SessionDir, SessionStore};

/// Fabricante del SoC. Con serde en `snake_case`: `"media_tek"`, `"qualcomm"`, `"unknown"` y
/// `{"other": "Samsung"}` (variante con dato, etiquetado externo por defecto de serde).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Soc {
    MediaTek,
    Qualcomm,
    Other(String),
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceFacts {
    pub brand: String,
    pub model: String,
    pub device: String,
    pub market_name: Option<String>,
    pub android_release: String,
    pub sdk: u32,
    pub build_display: String,
    pub rom_version: Option<String>,
    pub soc: Soc,
    pub abi: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackageLists {
    pub all: BTreeSet<String>,
    pub system: BTreeSet<String>,
    pub disabled: BTreeSet<String>,
    pub third_party: BTreeSet<String>,
    /// Desinstalados para el usuario 0 pero aún en la imagen (`-u` menos `all`).
    pub uninstalled_user0: BTreeSet<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum SettingValue {
    Value(String),
    Absent,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettingSnapshot {
    pub namespace: Namespace,
    pub key: String,
    pub value: SettingValue,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackagePresence {
    pub package: String,
    pub installed: bool,
    pub disabled: bool,
    pub path: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snapshot {
    pub schema: u32,
    pub captured_at: String,
    pub serial: String,
    pub props: BTreeMap<String, String>,
    pub device: DeviceFacts,
    pub packages: PackageLists,
    pub ime_enabled: Vec<String>,
    pub settings: Vec<SettingSnapshot>,
    pub listed: Vec<PackagePresence>,
    pub deviceidle_whitelist: Vec<String>,
    pub crash_log: String,
    pub profile_match: MatchResult,
    /// Intocables del perfil presentes en el móvil. Se calcula al capturar porque el resumen
    /// no tiene acceso al perfil.
    #[serde(default)]
    pub untouchable_present: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SnapshotSummary {
    pub model: String,
    pub market_name: Option<String>,
    pub rom_version: Option<String>,
    pub android_release: String,
    pub soc: Soc,
    pub package_count: usize,
    pub disabled_count: usize,
    pub third_party_count: usize,
    pub untouchable_present: usize,
    pub profile_match: MatchResult,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum SnapshotError {
    #[error("se perdió el móvil durante la copia: {0}")]
    DeviceLost(String),
    #[error(transparent)]
    Adb(AdbError),
    #[error("la copia salió vacía: {0}")]
    Empty(&'static str),
}

impl From<AdbError> for SnapshotError {
    fn from(e: AdbError) -> Self {
        match e {
            AdbError::DeviceLost(s) => SnapshotError::DeviceLost(s),
            other => SnapshotError::Adb(other),
        }
    }
}

impl Snapshot {
    pub fn summary(&self) -> SnapshotSummary {
        SnapshotSummary {
            model: self.device.model.clone(),
            market_name: self.device.market_name.clone(),
            rom_version: self.device.rom_version.clone(),
            android_release: self.device.android_release.clone(),
            soc: self.device.soc.clone(),
            package_count: self.packages.all.len(),
            disabled_count: self.packages.disabled.len(),
            third_party_count: self.packages.third_party.len(),
            untouchable_present: self.untouchable_present,
            profile_match: self.profile_match.clone(),
        }
    }
}

fn prop<'a>(props: &'a BTreeMap<String, String>, k: &str) -> &'a str {
    props.get(k).map(|v| v.trim()).unwrap_or("")
}

fn non_empty(s: &str) -> Option<String> {
    (!s.is_empty()).then(|| s.to_string())
}

fn detect_soc(props: &BTreeMap<String, String>) -> Soc {
    let maker = prop(props, "ro.soc.manufacturer");
    match maker.to_ascii_lowercase().as_str() {
        "mediatek" => return Soc::MediaTek,
        "qti" | "qualcomm" => return Soc::Qualcomm,
        "" => {}
        _ => return Soc::Other(maker.to_string()),
    }
    let hw = prop(props, "ro.hardware").to_ascii_lowercase();
    if hw.starts_with("mt") {
        Soc::MediaTek
    } else if hw.starts_with("qcom") {
        Soc::Qualcomm
    } else {
        Soc::Unknown
    }
}

fn device_facts(props: &BTreeMap<String, String>, profile: Option<&Profile>) -> DeviceFacts {
    let rom_version = profile.and_then(|p| {
        p.match_rules
            .rom_props
            .iter()
            .map(|k| prop(props, k))
            .find(|v| !v.is_empty())
            .map(str::to_string)
    });
    DeviceFacts {
        brand: prop(props, "ro.product.brand").to_string(),
        model: prop(props, "ro.product.model").to_string(),
        device: prop(props, "ro.product.device").to_string(),
        market_name: non_empty(prop(props, "ro.product.marketname")),
        android_release: prop(props, "ro.build.version.release").to_string(),
        sdk: prop(props, "ro.build.version.sdk").parse().unwrap_or(0),
        build_display: prop(props, "ro.build.display.id").to_string(),
        rom_version,
        soc: detect_soc(props),
        abi: prop(props, "ro.product.cpu.abi").to_string(),
    }
}

fn ns_str(ns: Namespace) -> &'static str {
    match ns {
        Namespace::Global => "global",
        Namespace::Secure => "secure",
        Namespace::System => "system",
    }
}

/// Paquete de cada línea `system,<pkg>,<uid>` o `user,<pkg>,<uid>`.
fn parse_deviceidle(out: &str) -> Vec<String> {
    out.lines()
        .filter_map(|l| {
            let mut it = l.trim().split(',');
            match (it.next(), it.next()) {
                (Some("system" | "user"), Some(pkg)) if !pkg.is_empty() => Some(pkg.to_string()),
                _ => None,
            }
        })
        .collect()
}

/// Primera ruta de `package:/ruta/base.apk`.
fn parse_pm_path(out: &str) -> Option<String> {
    out.lines()
        .find_map(|l| l.trim().strip_prefix("package:"))
        .filter(|p| !p.is_empty())
        .map(str::to_string)
}

/// Lee el estado del móvil sin escribir nada. Todo queda en memoria hasta `save_snapshot`.
pub fn capture_snapshot(
    adb: &Adb,
    serial: &str,
    profiles: &[Profile],
    now: OffsetDateTime,
) -> Result<Snapshot, SnapshotError> {
    let props = parse_getprop(&adb.shell_read(&["getprop"])?);
    if props.is_empty() {
        return Err(SnapshotError::Empty("getprop"));
    }
    let profile_match = match_profile(profiles, &props);
    let profile = match &profile_match {
        MatchResult::Supported { profile_id, .. }
        | MatchResult::UnsupportedVersion { profile_id, .. } => {
            profiles.iter().find(|p| &p.id == profile_id)
        }
        MatchResult::NoProfile => None,
    };

    let list = |flags: &[&str]| -> Result<BTreeSet<String>, SnapshotError> {
        let mut argv = vec!["pm", "list", "packages"];
        argv.extend_from_slice(flags);
        Ok(parse_package_list(&adb.shell_read(&argv)?))
    };
    let all = list(&[])?;
    let system = list(&["-s"])?;
    let disabled = list(&["-d"])?;
    let third_party = list(&["-3"])?;
    let with_uninstalled = list(&["-u"])?;
    if all.is_empty() {
        return Err(SnapshotError::Empty("pm list packages"));
    }
    let uninstalled_user0 = with_uninstalled.difference(&all).cloned().collect();

    let ime_enabled = adb
        .shell_read(&["ime", "list", "-s"])?
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .collect();

    let keys = match profile {
        Some(p) => p.setting_keys(),
        None => vec![(Namespace::Secure, "default_input_method".to_string())],
    };
    let mut settings = Vec::new();
    for (ns, key) in keys {
        let out = adb.shell_read(&["settings", "get", ns_str(ns), &key])?;
        let v = out.trim();
        let value = if v == "null" || v.is_empty() {
            SettingValue::Absent
        } else {
            SettingValue::Value(v.to_string())
        };
        settings.push(SettingSnapshot {
            namespace: ns,
            key,
            value,
        });
    }

    let mut listed = Vec::new();
    let mut untouchable_present = 0;
    if let Some(p) = profile {
        for pkg in p.listed_packages() {
            let installed = all.contains(&pkg);
            // La lista de solo lectura exige un nombre con punto; el paquete `android`
            // (sin punto) no pasa y se deja sin ruta en vez de abortar la copia.
            let argv = ["pm", "path", pkg.as_str()];
            let path = if installed && is_read_only_shell(&argv) {
                parse_pm_path(&adb.shell_read(&argv)?)
            } else {
                None
            };
            listed.push(PackagePresence {
                disabled: disabled.contains(&pkg),
                package: pkg,
                installed,
                path,
            });
        }
        untouchable_present = p.all_untouchable().intersection(&all).count();
    }

    let deviceidle_whitelist =
        parse_deviceidle(&adb.shell_read(&["dumpsys", "deviceidle", "whitelist"])?);
    let crash_log = adb.shell_read(&["logcat", "-d", "-b", "crash"])?;

    Ok(Snapshot {
        schema: 1,
        captured_at: now
            .format(&Rfc3339)
            .map_err(|_| SnapshotError::Empty("fecha"))?,
        serial: serial.to_string(),
        device: device_facts(&props, profile),
        props,
        packages: PackageLists {
            all,
            system,
            disabled,
            third_party,
            uninstalled_user0,
        },
        ime_enabled,
        settings,
        listed,
        deviceidle_whitelist,
        crash_log,
        profile_match,
        untouchable_present,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedSnapshot {
    pub session_file: PathBuf,
    pub original_written: bool,
}

/// Guarda `snapshot.json` y `getprop.txt` en la sesión y, solo si no existe, `original_snapshot.json`.
pub fn save_snapshot(
    store: &SessionStore,
    session: &SessionDir,
    snap: &Snapshot,
) -> io::Result<SavedSnapshot> {
    session.write_json("snapshot.json", snap)?;
    let getprop: String = snap
        .props
        .iter()
        .map(|(k, v)| format!("[{k}]: [{v}]\n"))
        .collect();
    fs::write(session.path.join("getprop.txt"), getprop)?;

    let original = store.original_snapshot_path(&snap.serial);
    if let Some(dir) = original.parent() {
        fs::create_dir_all(dir)?;
    }
    let data = serde_json::to_vec_pretty(snap).map_err(io::Error::other)?;
    let original_written = match OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&original)
    {
        Ok(mut f) => {
            f.write_all(&data)?;
            true
        }
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => false,
        Err(e) => return Err(e),
    };
    Ok(SavedSnapshot {
        session_file: session.path.join("snapshot.json"),
        original_written,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adb::guard::is_read_only_shell;
    use crate::adb::Adb;
    use crate::profiles::{load_profiles, MatchResult, Namespace, Profile};
    use crate::runner::{CommandOutput, FakeRunner};
    use crate::session::SessionStore;
    use std::path::{Path, PathBuf};
    use time::macros::datetime;

    const SERIAL: &str = "R5CT123";

    fn fx(name: &str) -> String {
        let p = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/x500")
            .join(name);
        std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
    }

    fn profiles() -> Vec<Profile> {
        load_profiles(Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../profiles"
        )))
        .unwrap()
    }

    fn key(args: &str) -> String {
        format!("adb -s {SERIAL} shell {args}")
    }

    /// Registra las salidas de x500; con perfil, también ajustes y `pm path`.
    fn x500_runner(getprop: &str, with_profile: bool) -> FakeRunner {
        x500_runner_with(getprop, with_profile, &[])
    }

    /// Como `x500_runner`, pero `overrides` sustituye la respuesta de esas órdenes.
    fn x500_runner_with(
        getprop: &str,
        with_profile: bool,
        overrides: &[(&str, CommandOutput)],
    ) -> FakeRunner {
        let r = FakeRunner::new();
        for (args, out) in overrides {
            r.on(&key(args), out.clone());
        }
        let skip: Vec<String> = overrides.iter().map(|(a, _)| key(a)).collect();
        let on_ok = |k: &str, out: &str| {
            if !skip.iter().any(|s| s == k) {
                r.on_ok(k, out);
            }
        };
        on_ok(&key("getprop"), getprop);
        on_ok(&key("pm list packages"), &fx("pm_list_all.txt"));
        on_ok(&key("pm list packages -s"), &fx("pm_list_s.txt"));
        on_ok(&key("pm list packages -d"), &fx("pm_list_d.txt"));
        on_ok(&key("pm list packages -3"), &fx("pm_list_3.txt"));
        on_ok(&key("pm list packages -u"), &fx("pm_list_u.txt"));
        on_ok(&key("ime list -s"), &fx("ime_list.txt"));
        let p = &profiles()[0];
        let keys = if with_profile {
            p.setting_keys()
        } else {
            vec![(Namespace::Secure, "default_input_method".to_string())]
        };
        for (ns, k) in keys {
            let ns = match ns {
                Namespace::Global => "global",
                Namespace::Secure => "secure",
                Namespace::System => "system",
            };
            let out = std::fs::read_to_string(
                Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("tests/fixtures/x500")
                    .join(format!("settings_{ns}_{k}.txt")),
            )
            .unwrap_or_else(|_| "null\n".into());
            on_ok(&key(&format!("settings get {ns} {k}")), &out);
        }
        if with_profile {
            let all = crate::adb::parse_package_list(&fx("pm_list_all.txt"));
            for pkg in p.listed_packages().intersection(&all) {
                let out = std::fs::read_to_string(
                    Path::new(env!("CARGO_MANIFEST_DIR"))
                        .join("tests/fixtures/x500")
                        .join(format!("pm_path_{pkg}.txt")),
                )
                .unwrap_or_else(|_| format!("package:/system/app/{pkg}/base.apk\n"));
                on_ok(&key(&format!("pm path {pkg}")), &out);
            }
        }
        on_ok(&key("dumpsys deviceidle whitelist"), &fx("deviceidle.txt"));
        on_ok(&key("logcat -d -b crash"), &fx("logcat_crash.txt"));
        r
    }

    fn capture(r: &FakeRunner) -> Result<Snapshot, SnapshotError> {
        let adb = Adb::new(r, PathBuf::from("adb")).with_serial(SERIAL.to_string());
        capture_snapshot(
            &adb,
            SERIAL,
            &profiles(),
            datetime!(2026-12-13 10:00:00 UTC),
        )
    }

    #[test]
    fn captures_x500_fixture() {
        let r = x500_runner(&fx("getprop.txt"), true);
        let s = capture(&r).unwrap();
        assert_eq!(s.schema, 1);
        assert_eq!(s.captured_at, "2026-12-13T10:00:00Z");
        assert_eq!(s.serial, SERIAL);
        assert_eq!(s.device.soc, Soc::MediaTek);
        assert_eq!(s.device.brand, "vivo");
        assert_eq!(s.device.android_release, "17");
        assert_eq!(s.device.sdk, 37);
        assert_eq!(s.device.rom_version.as_deref(), Some("7.0"));
        assert_eq!(s.device.market_name.as_deref(), Some("X500 Pro Max"));
        assert_eq!(s.device.abi, "arm64-v8a");
        assert!(matches!(s.profile_match, MatchResult::Supported { .. }));
        let af = s
            .listed
            .iter()
            .find(|p| p.package == "com.vivo.appfilter")
            .unwrap();
        assert!(af.installed);
        assert_eq!(
            af.path.as_deref(),
            Some("/system/app/VivoAppFilter/VivoAppFilter.apk")
        );
        let consent = s
            .settings
            .iter()
            .find(|x| x.key == "package_verifier_user_consent")
            .unwrap();
        assert_eq!(consent.namespace, Namespace::Secure);
        assert_eq!(consent.value, SettingValue::Absent);
        assert!(s.packages.disabled.contains("com.vivo.weather"));
        assert_eq!(
            s.packages.uninstalled_user0.iter().collect::<Vec<_>>(),
            vec!["com.vivo.removed.demo"]
        );
        assert_eq!(s.ime_enabled.len(), 2);
        assert!(s
            .deviceidle_whitelist
            .contains(&"org.mozilla.firefox".to_string()));
        assert!(s.deviceidle_whitelist.contains(&"com.vivo.abe".to_string()));
        assert!(s.crash_log.contains("FATAL EXCEPTION"));
        let sum = s.summary();
        assert_eq!(sum.package_count, 12);
        assert_eq!(sum.disabled_count, 1);
        assert_eq!(sum.third_party_count, 2);
        assert!(sum.untouchable_present > 0);
    }

    #[test]
    fn null_setting_is_absent() {
        let r = x500_runner(&fx("getprop.txt"), true);
        let s = capture(&r).unwrap();
        let enable = s
            .settings
            .iter()
            .find(|x| x.key == "package_verifier_enable")
            .unwrap();
        assert_eq!(enable.value, SettingValue::Value("1".into()));
        let ime = s
            .settings
            .iter()
            .find(|x| x.key == "default_input_method")
            .unwrap();
        assert!(matches!(&ime.value, SettingValue::Value(v) if v.starts_with("com.vivo.ime")));
        let json = serde_json::to_value(consent_of(&s)).unwrap();
        assert_eq!(json["kind"], "absent");
    }

    fn consent_of(s: &Snapshot) -> SettingValue {
        s.settings
            .iter()
            .find(|x| x.key == "package_verifier_user_consent")
            .unwrap()
            .value
            .clone()
    }

    #[test]
    fn device_lost_midway_saves_nothing() {
        let r = x500_runner_with(
            &fx("getprop.txt"),
            true,
            &[(
                "pm list packages -d",
                CommandOutput::fail(1, "error: device unauthorized.\n"),
            )],
        );
        let err = capture(&r).unwrap_err();
        assert!(matches!(err, SnapshotError::DeviceLost(_)), "{err:?}");
        let tmp = tempfile::tempdir().unwrap();
        let store = SessionStore::new(tmp.path().to_path_buf());
        let session = store
            .open_session(SERIAL, datetime!(2026-12-13 10:00:00 UTC))
            .unwrap();
        // Con un fallo no se llama a save_snapshot: la sesión queda sin copia.
        assert!(!session.path.join("snapshot.json").exists());
        assert!(!store.original_snapshot_path(SERIAL).exists());
    }

    #[test]
    fn empty_package_list_is_error() {
        let r = x500_runner_with(
            &fx("getprop.txt"),
            true,
            &[("pm list packages", CommandOutput::ok(""))],
        );
        let err = capture(&r).unwrap_err();
        assert!(matches!(err, SnapshotError::Empty(_)), "{err:?}");
    }

    #[test]
    fn original_is_written_once() {
        let r = x500_runner(&fx("getprop.txt"), true);
        let first = capture(&r).unwrap();
        let adb = Adb::new(&r, PathBuf::from("adb")).with_serial(SERIAL.to_string());
        let second = capture_snapshot(
            &adb,
            SERIAL,
            &profiles(),
            datetime!(2026-12-14 08:30:00 UTC),
        )
        .unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let store = SessionStore::new(tmp.path().to_path_buf());
        let s1 = store
            .open_session(SERIAL, datetime!(2026-12-13 10:00:00 UTC))
            .unwrap();
        let s2 = store
            .open_session(SERIAL, datetime!(2026-12-14 08:30:00 UTC))
            .unwrap();
        let a = save_snapshot(&store, &s1, &first).unwrap();
        assert!(a.original_written);
        assert!(s1.path.join("snapshot.json").exists());
        assert!(s1.path.join("getprop.txt").exists());
        let b = save_snapshot(&store, &s2, &second).unwrap();
        assert!(!b.original_written);
        assert!(s2.path.join("snapshot.json").exists());
        let orig: Snapshot =
            serde_json::from_slice(&std::fs::read(store.original_snapshot_path(SERIAL)).unwrap())
                .unwrap();
        assert_eq!(orig.captured_at, "2026-12-13T10:00:00Z");
    }

    #[test]
    fn unknown_phone_still_captures() {
        let props = fx("getprop.txt").replace("[vivo]", "[xiaomi]");
        let r = x500_runner(&props, false);
        let s = capture(&r).unwrap();
        assert_eq!(s.profile_match, MatchResult::NoProfile);
        assert_eq!(s.settings.len(), 1);
        assert_eq!(s.settings[0].key, "default_input_method");
        assert!(s.listed.is_empty());
        assert!(!s.packages.all.is_empty());
        assert!(!s.packages.system.is_empty());
        assert!(!s.packages.disabled.is_empty());
        assert!(!s.packages.third_party.is_empty());
        assert!(r.calls().iter().all(|c| !c.contains("pm path")));
    }

    #[test]
    fn capture_uses_only_read_commands() {
        let r = x500_runner(&fx("getprop.txt"), true);
        capture(&r).unwrap();
        let calls = r.calls();
        assert!(calls.len() > 10);
        let prefix = format!("adb -s {SERIAL} shell ");
        for c in calls {
            let rest = c
                .strip_prefix(&prefix)
                .unwrap_or_else(|| panic!("no es shell: {c}"));
            let argv: Vec<&str> = rest.split(' ').collect();
            assert!(is_read_only_shell(&argv), "{c}");
        }
    }

    #[test]
    fn soc_is_inferred_from_hardware_when_manufacturer_missing() {
        let props = fx("getprop.txt").replace("[ro.soc.manufacturer]: [Mediatek]\n", "");
        let r = x500_runner(&props, true);
        assert_eq!(capture(&r).unwrap().device.soc, Soc::MediaTek);
    }
}
