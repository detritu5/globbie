//! Progreso por móvil: pasos hechos, guías confirmadas y comprobaciones de las guías.
//! Vive en `sessions/<serial>/progress.json` y sirve para reanudar donde se dejó.

use std::collections::{BTreeMap, BTreeSet};
use std::io;

use serde::{Deserialize, Serialize};

use crate::adb::{Adb, AdbError, WriteCommand};
use crate::profiles::{OpenOnPhone, SlideCheck};
use crate::safety::is_gboard_ime;
use crate::session::{now_rfc3339, SessionStore, StepId};
use crate::snapshot::SettingValue;
use crate::tweaks::read_setting;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepMark {
    Done,
    Skipped,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DeviceProgress {
    pub steps: BTreeMap<StepId, StepMark>,
    /// Guías del paso 8 que el usuario ya confirmó.
    pub guides_done: BTreeSet<String>,
    /// El usuario eligió Gboard en el paso 4 (la puerta de ese paso lo exige predeterminado).
    pub keyboard_chosen: bool,
    /// Apps del paso 4 (id del catálogo) que el usuario marcó a mano como bien instaladas: la
    /// puerta de ese paso las da por instaladas aunque Globbie no las vea.
    pub manual_installed: BTreeSet<String>,
    /// Pasos que el usuario dio por hechos con la puerta cerrada («Continuar igualmente»).
    pub forced_steps: BTreeSet<StepId>,
    /// RFC 3339 de la última vez que se guardó.
    pub updated: String,
}

/// Progreso guardado de ese móvil; vacío si no existe o está dañado.
pub fn load_progress(store: &SessionStore, serial: &str) -> DeviceProgress {
    std::fs::read_to_string(store.progress_path(serial))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

/// Escritura atómica: archivo temporal al lado y `rename`, así un corte no deja medio archivo.
/// Guarda siempre `updated` con la hora actual.
pub fn save_progress(store: &SessionStore, serial: &str, p: &DeviceProgress) -> io::Result<()> {
    let path = store.progress_path(serial);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut p = p.clone();
    p.updated = now_rfc3339();
    let tmp = path.with_extension("json.tmp");
    std::fs::write(
        &tmp,
        serde_json::to_vec_pretty(&p).map_err(io::Error::other)?,
    )?;
    std::fs::rename(&tmp, &path).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

/// Lee el móvil y dice si se cumple la comprobación. Un ajuste ausente o vacío es «no».
pub fn run_check(adb: &Adb, c: &SlideCheck) -> Result<bool, AdbError> {
    let value = |ns, key: &str| -> Result<Option<String>, AdbError> {
        Ok(match read_setting(adb, ns, key)? {
            SettingValue::Value(v) if !v.trim().is_empty() => Some(v.trim().to_string()),
            _ => None,
        })
    };
    Ok(match c {
        SlideCheck::Setting {
            namespace,
            key,
            equals,
        } => value(*namespace, key)?.is_some_and(|v| v == *equals),
        SlideCheck::DefaultImeIsGboard => {
            value(crate::profiles::Namespace::Secure, "default_input_method")?
                .is_some_and(|v| is_gboard_ime(&v))
        }
        SlideCheck::PackageEnabled { package } => {
            let st = adb.package_state(package)?;
            st.installed && !st.disabled
        }
        SlideCheck::PackageInstalled { package } => adb.package_state(package)?.installed,
    })
}

/// Abre una pantalla de Ajustes en el móvil. No cambia nada en él, así que no va al historial.
pub fn open_on_phone(adb: &Adb, o: &OpenOnPhone) -> Result<(), String> {
    let cmd = WriteCommand::OpenSettings {
        action: o.action.clone(),
        package: o.package.clone(),
    };
    match adb.shell_write(&cmd) {
        Ok(out) if Adb::am_start_ok(&out) => Ok(()),
        Ok(out) => Err(format!(
            "No se pudo abrir la pantalla en el móvil: {}",
            crate::debloat::detail_of(&[out.stdout, out.stderr])
        )),
        Err(AdbError::DeviceLost(_)) => {
            Err("Se perdió la conexión con el móvil. Vuelve a conectarlo y repite.".into())
        }
        Err(e) => Err(e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adb::{Adb, PackageState};
    use crate::profiles::{Namespace, OpenOnPhone, SlideCheck};
    use crate::session::{sanitize_serial, SessionStore, StepId};
    use crate::test_support::{devices_ready, fixture_runner, fx, x500_snapshot, PhoneSim, SERIAL};
    use std::path::PathBuf;

    fn sim() -> PhoneSim {
        let base = fixture_runner("x500", "vivo-originos7", &fx("getprop.txt"), true, &[]);
        base.on_ok(
            &format!("adb -s {SERIAL} devices -l"),
            &devices_ready(SERIAL),
        );
        PhoneSim::new(base, SERIAL, &x500_snapshot().packages)
    }

    fn adb(sim: &PhoneSim) -> Adb<'_> {
        Adb::new(sim, PathBuf::from("adb")).with_serial(SERIAL.to_string())
    }

    #[test]
    fn progress_roundtrip_and_damaged_file() {
        let dir = tempfile::tempdir().unwrap();
        let store = SessionStore::new(dir.path().join("root"));
        assert_eq!(load_progress(&store, SERIAL), DeviceProgress::default());

        let mut p = DeviceProgress::default();
        p.steps.insert(StepId::InstallApps, StepMark::Done);
        p.steps.insert(StepId::InstallerBypass, StepMark::Skipped);
        p.guides_done.insert("tts-voz-google".into());
        p.keyboard_chosen = true;
        // La hora de guardado la pone siempre save_progress, aunque venga una vieja.
        p.updated = "2026-12-14T10:00:00Z".into();
        save_progress(&store, SERIAL, &p).unwrap();
        let got = load_progress(&store, SERIAL);
        assert!(
            !got.updated.is_empty() && got.updated != p.updated,
            "{}",
            got.updated
        );
        let same = |mut a: DeviceProgress, b: &DeviceProgress| {
            a.updated = b.updated.clone();
            a == *b
        };
        assert!(same(got, &p));
        // Guardar otra vez sustituye el archivo.
        p.guides_done.insert("launcher".into());
        save_progress(&store, SERIAL, &p).unwrap();
        assert!(same(load_progress(&store, SERIAL), &p));

        std::fs::write(store.progress_path(SERIAL), "esto no es json {").unwrap();
        assert_eq!(load_progress(&store, SERIAL), DeviceProgress::default());
    }

    #[test]
    fn progress_path_is_per_serial_and_sanitized() {
        let store = SessionStore::new(PathBuf::from("root"));
        let evil = "../..\\x/y";
        let expected = PathBuf::from("root")
            .join("sessions")
            .join(sanitize_serial(evil))
            .join("progress.json");
        assert_eq!(store.progress_path(evil), expected);
        assert!(!sanitize_serial(evil).contains('/'));

        let dir = tempfile::tempdir().unwrap();
        let store = SessionStore::new(dir.path().to_path_buf());
        let p = DeviceProgress {
            keyboard_chosen: true,
            ..Default::default()
        };
        save_progress(&store, evil, &p).unwrap();
        assert!(store.progress_path(evil).starts_with(dir.path()));
        assert!(load_progress(&store, evil).keyboard_chosen);
        assert!(!load_progress(&store, SERIAL).keyboard_chosen);
    }

    #[test]
    fn checks_read_the_phone() {
        let sim = sim();
        let a = adb(&sim);
        let tts = SlideCheck::Setting {
            namespace: Namespace::Secure,
            key: "tts_default_synth".into(),
            equals: "com.google.android.tts".into(),
        };
        sim.set_setting(
            "secure",
            "tts_default_synth",
            Some("com.google.android.tts"),
        );
        assert!(run_check(&a, &tts).unwrap());
        sim.set_setting("secure", "tts_default_synth", Some("com.vivo.tts"));
        assert!(!run_check(&a, &tts).unwrap());
        // Ajuste ausente (null) o vacío: no es un error, es «no».
        sim.set_setting("secure", "tts_default_synth", None);
        assert!(!run_check(&a, &tts).unwrap());
        sim.set_setting("secure", "tts_default_synth", Some(""));
        assert!(!run_check(&a, &tts).unwrap());

        // El teclado de Vivo no es Gboard; el oficial y uno modificado sí.
        let ime = |v: Option<&str>| sim.set_setting("secure", "default_input_method", v);
        ime(Some("com.vivo.ai.ime.nex/.Service"));
        assert!(!run_check(&a, &SlideCheck::DefaultImeIsGboard).unwrap());
        ime(Some(
            "com.google.android.inputmethod.latin/com.android.inputmethod.latin.LatinIME",
        ));
        assert!(run_check(&a, &SlideCheck::DefaultImeIsGboard).unwrap());
        ime(Some(
            "it.mod.com.google.android.inputmethod.latin/.LatinIME",
        ));
        assert!(run_check(&a, &SlideCheck::DefaultImeIsGboard).unwrap());
        ime(None);
        assert!(!run_check(&a, &SlideCheck::DefaultImeIsGboard).unwrap());

        let pkg = "com.example.nuevo";
        let installed = SlideCheck::PackageInstalled {
            package: pkg.into(),
        };
        let enabled = SlideCheck::PackageEnabled {
            package: pkg.into(),
        };
        assert!(!run_check(&a, &installed).unwrap());
        assert!(!run_check(&a, &enabled).unwrap());
        sim.set_state(
            pkg,
            PackageState {
                installed: true,
                disabled: true,
            },
        );
        assert!(run_check(&a, &installed).unwrap());
        assert!(!run_check(&a, &enabled).unwrap());
        sim.set_state(
            pkg,
            PackageState {
                installed: true,
                disabled: false,
            },
        );
        assert!(run_check(&a, &enabled).unwrap());
    }

    #[test]
    fn open_on_phone_runs_only_the_validated_command() {
        let sim = sim();
        let a = adb(&sim);
        let open = OpenOnPhone {
            action: "android.settings.APPLICATION_DETAILS_SETTINGS".into(),
            package: Some("com.google.android.tts".into()),
        };
        sim.swallow_write(
            "am start -a android.settings.APPLICATION_DETAILS_SETTINGS -d package:com.google.android.tts",
        );
        open_on_phone(&a, &open).unwrap();
        assert!(sim.calls().iter().any(|c| c.ends_with(
            "am start -a android.settings.APPLICATION_DETAILS_SETTINGS -d package:com.google.android.tts"
        )));
        let before = sim.calls().len();
        let bad = OpenOnPhone {
            action: "android.settings.X;reboot".into(),
            package: None,
        };
        assert!(open_on_phone(&a, &bad).is_err());
        assert_eq!(sim.calls().len(), before, "no debe llegar nada a adb");
    }

    #[test]
    fn an_error_printed_by_am_start_is_a_failure_even_with_exit_code_0() {
        let open = OpenOnPhone {
            action: "android.settings.TTS_SETTINGS".into(),
            package: None,
        };
        let cmd = "am start -a android.settings.TTS_SETTINGS";
        for (stdout, stderr) in [
            (
                "Starting: Intent { act=android.settings.TTS_SETTINGS }\n",
                "Error: Activity not started, unable to resolve Intent\n",
            ),
            (
                "Error: Activity not started, unable to resolve Intent\n",
                "",
            ),
        ] {
            let sim = sim();
            let a = adb(&sim);
            let mut out = crate::runner::CommandOutput::ok(stdout);
            out.stderr = stderr.into();
            sim.answer_write(cmd, out);
            let err = open_on_phone(&a, &open).unwrap_err();
            assert!(err.contains("No se pudo abrir la pantalla"), "{err}");
            assert!(err.contains("unable to resolve Intent"), "{err}");
        }
    }
}
