//! Ayudas de prueba compartidas: fixtures reales y capturas ya hechas.

use std::path::{Path, PathBuf};

use time::macros::datetime;

use crate::adb::guard::is_read_only_shell;
use crate::adb::Adb;
use crate::profiles::{load_profiles, Namespace, Profile};
use crate::runner::{CommandOutput, FakeRunner};
use crate::snapshot::{capture_snapshot, Snapshot};

pub(crate) const SERIAL: &str = "R5CT123";

pub(crate) fn fx(name: &str) -> String {
    fx_in("x500", name)
}

pub(crate) fn fx_in(dir: &str, name: &str) -> String {
    let p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(dir)
        .join(name);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

pub(crate) fn profiles() -> Vec<Profile> {
    load_profiles(Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../profiles"
    )))
    .unwrap()
}

pub(crate) fn bundled_profile(id: &str) -> Profile {
    profiles().into_iter().find(|p| p.id == id).unwrap()
}

pub(crate) fn vivo_profile() -> Profile {
    bundled_profile("vivo-originos7")
}

pub(crate) fn key(args: &str) -> String {
    format!("adb -s {SERIAL} shell {args}")
}

/// Registra las salidas de `tests/fixtures/<dir>` con el perfil `profile_id`.
pub(crate) fn fixture_runner(
    dir: &str,
    profile_id: &str,
    getprop: &str,
    with_profile: bool,
    overrides: &[(&str, CommandOutput)],
) -> FakeRunner {
    let fx = |name: &str| fx_in(dir, name);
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
    on_ok(&key("pm list packages -f"), &fx("pm_list_f.txt"));
    on_ok(&key("ime list -s"), &fx("ime_list.txt"));
    for ns in ["global", "secure", "system"] {
        on_ok(
            &key(&format!("settings list {ns}")),
            &fx(&format!("settings_list_{ns}.txt")),
        );
    }
    let p = &bundled_profile(profile_id);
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
                .join("tests/fixtures")
                .join(dir)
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
                    .join("tests/fixtures")
                    .join(dir)
                    .join(format!("pm_path_{pkg}.txt")),
            )
            .unwrap_or_else(|_| format!("package:/system/app/{pkg}/base.apk\n"));
            on_ok(&key(&format!("pm path {pkg}")), &out);
            if is_read_only_shell(&["dumpsys", "package", pkg]) {
                let out = std::fs::read_to_string(
                    Path::new(env!("CARGO_MANIFEST_DIR"))
                        .join("tests/fixtures")
                        .join(dir)
                        .join(format!("dumpsys_package_{pkg}.txt")),
                )
                .unwrap_or_else(|_| format!("Packages:\n  Package [{pkg}] (0):\n"));
                on_ok(&key(&format!("dumpsys package {pkg}")), &out);
            }
        }
    }
    on_ok(&key("dumpsys deviceidle whitelist"), &fx("deviceidle.txt"));
    on_ok(&key("logcat -d -b crash"), &fx("logcat_crash.txt"));
    r
}

/// Copia de seguridad del A57 real, capturada con el perfil Samsung incluido.
pub(crate) fn a57_snapshot() -> Snapshot {
    let r = fixture_runner(
        "a57",
        "samsung-oneui",
        &fx_in("a57", "getprop.txt"),
        true,
        &[],
    );
    let adb = Adb::new(&r, PathBuf::from("adb")).with_serial(SERIAL.to_string());
    capture_snapshot(
        &adb,
        SERIAL,
        &profiles(),
        datetime!(2026-12-13 10:00:00 UTC),
    )
    .unwrap()
}
