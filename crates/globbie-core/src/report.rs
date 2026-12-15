//! Informe final (paso 9): el único sitio que dice si el móvil se puede reiniciar.

use std::collections::BTreeMap;

use serde::Serialize;

use crate::adb::Adb;
use crate::debloat::{check_device, StopReason};
use crate::journal::{ChangeStatus, Journal, TweakStatus};
use crate::profiles::Profile;
use crate::progress::StepMark;
use crate::restore::{batch_installs, restorable, restorable_tweaks, RestoreTarget};
use crate::safety::Action;
use crate::safety::{postcheck, PostCheck, Problem};
use crate::session::StepId;
use crate::snapshot::Snapshot;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", content = "detail", rename_all = "snake_case")]
pub enum Verdict {
    #[serde(rename = "PASS_READY_TO_REBOOT")]
    PassReadyToReboot,
    NotReady {
        reasons: Vec<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FinalReport {
    pub verdict: Verdict,
    pub model: String,
    pub uninstalled: usize,
    /// Apps de `/data/preload` que el usuario desinstaló aceptando la ventana del móvil.
    pub uninstalled_on_phone: usize,
    pub disabled: usize,
    pub protected: Vec<String>,
    pub failed: Vec<String>,
    pub pending: Vec<String>,
    /// Cambios cuya última restauración no salió: no cuentan como quitados ni desactivados.
    pub restore_failed: Vec<String>,
    pub restored: usize,
    /// Ajustes (frase en español) que fallaron o cuya restauración no salió.
    pub tweaks_failed: Vec<String>,
    /// Ajustes sin confirmar (el móvil se desconectó a mitad).
    pub tweaks_pending: Vec<String>,
    /// Pasos marcados como hechos u omitidos en `progress.json` (no cambian el veredicto).
    pub steps: BTreeMap<StepId, StepMark>,
    pub postcheck: Option<PostCheck>,
}

/// Vuelve a comprobar el móvil al abrir el informe (solo lecturas): el conectado tiene que ser
/// el de `original`, y nadie más. `crash_baseline` es el registro de crashes de la copia de esta
/// ejecución (o de la original). `Err`: no está el móvil (`DeviceLost`) o es otro
/// (`WrongDevice`); un post-check con problemas es `Ok` con ellos.
pub fn recheck(
    adb: &Adb,
    profile: &Profile,
    original: &Snapshot,
    crash_baseline: &str,
) -> Result<PostCheck, StopReason> {
    if let Some(reason) = check_device(adb, &original.serial) {
        return Err(reason);
    }
    let pc = postcheck(adb, profile, original, crash_baseline);
    if pc.problems.contains(&Problem::DeviceLost) {
        return Err(StopReason::DeviceLost);
    }
    Ok(pc)
}

/// Paquetes sin repetir, en el orden en que aparecen.
fn push_unique(list: &mut Vec<String>, pkg: &str) {
    if !list.iter().any(|p| p == pkg) {
        list.push(pkg.to_string());
    }
}

/// Lote de la última alerta roja si sigue sin resolver: queda algo por restaurar de los lotes
/// hasta el suyo. Mientras, no se escribe nada más en el móvil (solo restaurar) y el informe no
/// da el `PASS`.
pub fn unresolved_alert(journal: &Journal) -> Option<u64> {
    let batch = journal.alert_batch()?;
    let unresolved = restorable(journal, RestoreTarget::All)
        .iter()
        .any(|c| c.batch <= batch)
        || restorable_tweaks(journal, RestoreTarget::All)
            .iter()
            .any(|t| t.batch <= batch);
    // Una alerta de una tanda de instalaciones (lote sin cambios ni ajustes) sigue abierta
    // mientras quede alguna de sus apps por quitar.
    let only_installs = !journal.changes().iter().any(|c| c.batch == batch)
        && !journal.tweaks().iter().any(|t| t.batch == batch);
    let installs = only_installs && !batch_installs(journal, batch).is_empty();
    (unresolved || installs).then_some(batch)
}

/// Informe final. Solo da `PassReadyToReboot` si hay cambios en el historial, la última
/// comprobación existe y salió limpia, no queda ningún cambio `Pending` ni `Failed` sin
/// restaurar (los dos se pueden quitar de en medio restaurándolos), ninguna restauración
/// fallida, y si hubo una alerta roja, todo lo de los lotes hasta el suyo está restaurado
/// (la alerta se queda en el historial: la comprobación de una restauración posterior no ve
/// los crashes de antes). Los protegidos por el sistema se listan, pero no impiden el `PASS`.
pub fn final_report(
    current: &Snapshot,
    journal: &Journal,
    last_postcheck: Option<&PostCheck>,
    steps: &BTreeMap<StepId, StepMark>,
) -> FinalReport {
    let changes = journal.changes();
    let (mut uninstalled, mut uninstalled_on_phone, mut disabled, mut restored) = (0, 0, 0, 0);
    let (mut protected, mut failed, mut pending) = (Vec::new(), Vec::new(), Vec::new());
    let mut restore_failed = Vec::new();
    for c in &changes {
        if journal.restored(c.id) {
            restored += 1;
            continue;
        }
        if journal.restore_failed(c.id) {
            push_unique(&mut restore_failed, &c.package);
            continue;
        }
        match &c.status {
            ChangeStatus::Done { after, .. }
                if !after.installed && c.action == Action::UninstallOnPhone =>
            {
                uninstalled_on_phone += 1
            }
            ChangeStatus::Done { after, .. } if !after.installed => uninstalled += 1,
            ChangeStatus::Done { after, .. } if after.disabled => disabled += 1,
            ChangeStatus::Done { .. } => {}
            ChangeStatus::Pending => push_unique(&mut pending, &c.package),
            ChangeStatus::Protected { .. } => push_unique(&mut protected, &c.package),
            ChangeStatus::Failed { .. } => push_unique(&mut failed, &c.package),
        }
    }

    // Ajustes: los restaurados no cuentan; los `Failed` y `Pending` sin restaurar, sí.
    let tweaks = journal.tweaks();
    let (mut tweaks_failed, mut tweaks_pending) = (Vec::new(), Vec::new());
    for t in &tweaks {
        if journal.restored(t.id) {
            restored += 1;
            continue;
        }
        let label = t.tweak.label_es();
        if journal.restore_failed(t.id) {
            push_unique(&mut tweaks_failed, &label);
            continue;
        }
        match &t.status {
            TweakStatus::Done => {}
            TweakStatus::Pending => push_unique(&mut tweaks_pending, &label),
            TweakStatus::Failed { .. } => push_unique(&mut tweaks_failed, &label),
        }
    }

    let mut reasons = Vec::new();
    if changes.is_empty() && tweaks.is_empty() {
        reasons.push("Todavía no se ha hecho ningún cambio.".to_string());
    } else {
        match last_postcheck {
            None => reasons
                .push("Todavía no se ha comprobado el móvil después de los cambios.".to_string()),
            Some(pc) if !pc.ok() => {
                let problems: Vec<String> = pc.problems.iter().map(|p| p.message_es()).collect();
                reasons.push(format!(
                    "La última comprobación encontró problemas: {}",
                    problems.join(" ")
                ));
            }
            Some(_) => {}
        }
    }
    if let Some(batch) = unresolved_alert(journal) {
        reasons.push(format!(
            "Hubo una alerta roja: restaura todos los cambios hasta el lote {batch} antes de reiniciar."
        ));
    }
    if !pending.is_empty() {
        reasons.push(format!(
            "Hay cambios sin confirmar: {}.",
            pending.join(", ")
        ));
    }
    if !failed.is_empty() {
        reasons.push(format!("Hay cambios que fallaron: {}.", failed.join(", ")));
    }
    if !restore_failed.is_empty() {
        reasons.push(format!(
            "Hay cambios que no se pudieron restaurar: {}.",
            restore_failed.join(", ")
        ));
    }
    if !tweaks_pending.is_empty() {
        reasons.push(format!(
            "Hay ajustes sin confirmar: {}.",
            tweaks_pending.join(", ")
        ));
    }
    if !tweaks_failed.is_empty() {
        reasons.push(format!(
            "Hay ajustes que fallaron o que no se pudieron restaurar: {}.",
            tweaks_failed.join(", ")
        ));
    }
    let verdict = if reasons.is_empty() {
        Verdict::PassReadyToReboot
    } else {
        Verdict::NotReady { reasons }
    };

    FinalReport {
        verdict,
        model: current.device.model.clone(),
        uninstalled,
        uninstalled_on_phone,
        disabled,
        protected,
        failed,
        pending,
        restore_failed,
        restored,
        tweaks_failed,
        tweaks_pending,
        steps: steps.clone(),
        postcheck: last_postcheck.cloned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::adb::PackageState;
    use crate::journal::{AlertEntry, ChangeEntry, RestoreEntry};
    use crate::session::SessionStore;
    use crate::test_support::{a57_snapshot, SERIAL};

    const GONE: PackageState = PackageState {
        installed: false,
        disabled: false,
    };
    const OFF: PackageState = PackageState {
        installed: true,
        disabled: true,
    };

    struct Hist {
        store: SessionStore,
        _dir: tempfile::TempDir,
    }

    impl Hist {
        fn new() -> Hist {
            let dir = tempfile::tempdir().unwrap();
            Hist {
                store: SessionStore::new(dir.path().to_path_buf()),
                _dir: dir,
            }
        }

        fn journal(&self) -> Journal {
            Journal::open(&self.store, SERIAL).unwrap()
        }

        fn change(&self, id: u64, pkg: &str, status: ChangeStatus) {
            self.change_in(1, id, pkg, status);
        }

        fn change_in(&self, batch: u64, id: u64, pkg: &str, status: ChangeStatus) {
            self.change_as(Action::Uninstall, batch, id, pkg, status);
        }

        fn change_as(&self, action: Action, batch: u64, id: u64, pkg: &str, status: ChangeStatus) {
            self.journal()
                .record_change(&ChangeEntry {
                    id,
                    batch,
                    ts: "2026-12-13T12:00:00Z".into(),
                    session: "20261213-120000".into(),
                    package: pkg.into(),
                    name: None,
                    action,
                    original: PackageState {
                        installed: true,
                        disabled: false,
                    },
                    status,
                })
                .unwrap();
        }

        fn restore(&self, of: u64, ok: bool) {
            self.journal()
                .record_restore(&RestoreEntry {
                    of,
                    ts: "2026-12-13T13:00:00Z".into(),
                    ok,
                    detail: String::new(),
                })
                .unwrap();
        }
    }

    fn done(after: PackageState, fallback: bool) -> ChangeStatus {
        ChangeStatus::Done { after, fallback }
    }

    fn clean() -> PostCheck {
        PostCheck { problems: vec![] }
    }

    fn reasons(r: &FinalReport) -> &[String] {
        match &r.verdict {
            Verdict::NotReady { reasons } => reasons,
            Verdict::PassReadyToReboot => panic!("se esperaba NotReady"),
        }
    }

    #[test]
    fn report_counts_phone_uninstalls_apart() {
        let snap = a57_snapshot();
        let h = Hist::new();
        h.change(1, "a.quitado", done(GONE, false));
        // El usuario aceptó la ventana del móvil.
        h.change_as(
            Action::UninstallOnPhone,
            2,
            2,
            "b.taobao",
            done(GONE, false),
        );
        h.change_as(Action::UninstallOnPhone, 2, 3, "c.vhome", done(GONE, false));
        // No aceptó: la app quedó desactivada otra vez.
        h.change_as(Action::UninstallOnPhone, 2, 4, "d.saltada", done(OFF, true));
        // Aceptada pero restaurada después: ya no cuenta.
        h.change_as(
            Action::UninstallOnPhone,
            2,
            5,
            "e.vuelta",
            done(GONE, false),
        );
        h.restore(5, true);
        let r = final_report(&snap, &h.journal(), Some(&clean()), &Default::default());
        assert_eq!(r.verdict, Verdict::PassReadyToReboot);
        assert_eq!(r.uninstalled, 1);
        assert_eq!(r.uninstalled_on_phone, 2);
        assert_eq!(r.disabled, 1);
        assert_eq!(r.restored, 1);
        let v = serde_json::to_value(&r).unwrap();
        assert_eq!(v["uninstalled_on_phone"], 2);
    }

    #[test]
    fn report_pass_only_with_clean_postcheck_and_no_pending() {
        let snap = a57_snapshot();

        // Sin cambios todavía.
        let h = Hist::new();
        let r = final_report(&snap, &h.journal(), Some(&clean()), &Default::default());
        assert_eq!(reasons(&r), ["Todavía no se ha hecho ningún cambio."]);
        assert_eq!(r.model, snap.device.model);

        // Cambios hechos y comprobación limpia: se puede reiniciar.
        h.change(1, "a.quitado", done(GONE, false));
        h.change(2, "b.desactivado", done(OFF, false));
        h.change(3, "c.capa2", done(OFF, true));
        h.change(4, "d.restaurado", done(GONE, false));
        h.restore(4, true);
        let j = h.journal();
        let r = final_report(&snap, &j, Some(&clean()), &Default::default());
        assert_eq!(r.verdict, Verdict::PassReadyToReboot);
        assert_eq!((r.uninstalled, r.disabled, r.restored), (1, 2, 1));
        assert!(r.pending.is_empty() && r.failed.is_empty() && r.protected.is_empty());
        assert_eq!(r.postcheck, Some(clean()));

        // Sin comprobación después de los cambios.
        let r = final_report(&snap, &j, None, &Default::default());
        assert_eq!(
            reasons(&r),
            ["Todavía no se ha comprobado el móvil después de los cambios."]
        );

        // La última comprobación encontró problemas.
        let dirty = PostCheck {
            problems: vec![Problem::SystemUiDown],
        };
        let r = final_report(&snap, &j, Some(&dirty), &Default::default());
        let rs = reasons(&r);
        assert_eq!(rs.len(), 1);
        assert!(
            rs[0].starts_with("La última comprobación encontró problemas: "),
            "{}",
            rs[0]
        );
        assert!(
            rs[0].contains(&Problem::SystemUiDown.message_es()),
            "{}",
            rs[0]
        );

        // Un cambio sin confirmar y otro fallido.
        h.change(5, "e.pendiente", ChangeStatus::Pending);
        h.change(
            6,
            "f.fallido",
            ChangeStatus::Failed {
                detail: "sin respuesta".into(),
            },
        );
        let r = final_report(&snap, &h.journal(), Some(&clean()), &Default::default());
        assert_eq!(r.pending, ["e.pendiente"]);
        assert_eq!(r.failed, ["f.fallido"]);
        assert_eq!(
            reasons(&r),
            [
                "Hay cambios sin confirmar: e.pendiente.",
                "Hay cambios que fallaron: f.fallido.",
            ]
        );

        // Un pendiente ya restaurado deja de contar.
        h.restore(5, true);
        let r = final_report(&snap, &h.journal(), Some(&clean()), &Default::default());
        assert!(r.pending.is_empty());
        assert_eq!(r.restored, 2);
        assert_eq!(reasons(&r), ["Hay cambios que fallaron: f.fallido."]);

        // Un fallido restaurado tampoco: se vuelve a poder reiniciar.
        h.restore(6, true);
        let r = final_report(&snap, &h.journal(), Some(&clean()), &Default::default());
        assert!(r.failed.is_empty());
        assert_eq!(r.restored, 3);
        assert_eq!(r.verdict, Verdict::PassReadyToReboot);
    }

    #[test]
    fn report_lists_protected_without_failing() {
        let snap = a57_snapshot();
        let h = Hist::new();
        h.change(1, "a.quitado", done(GONE, false));
        h.change(
            2,
            "b.protegido",
            ChangeStatus::Protected {
                detail: "Failure [-1000]".into(),
            },
        );
        let r = final_report(&snap, &h.journal(), Some(&clean()), &Default::default());
        assert_eq!(r.verdict, Verdict::PassReadyToReboot);
        assert_eq!(r.protected, ["b.protegido"]);
        assert!(r.failed.is_empty());
        assert_eq!(r.uninstalled, 1);
    }

    #[test]
    fn red_alert_blocks_pass_until_everything_up_to_its_batch_is_restored() {
        let snap = a57_snapshot();
        let h = Hist::new();
        h.change_in(1, 1, "a.lote1", done(GONE, false));
        h.change_in(
            1,
            2,
            "b.protegido",
            ChangeStatus::Protected {
                detail: "Failure [-1000]".into(),
            },
        );
        h.change_in(2, 3, "c.lote2", done(OFF, false));
        h.journal()
            .record_alert(&AlertEntry {
                batch: 2,
                ts: "2026-12-13T12:30:00Z".into(),
            })
            .unwrap();
        let alert =
            "Hubo una alerta roja: restaura todos los cambios hasta el lote 2 antes de reiniciar.";

        // Se restauró el último lote y esa comprobación salió limpia: no basta, el crash
        // pudo venir del lote 1.
        h.restore(3, true);
        let r = final_report(&snap, &h.journal(), Some(&clean()), &Default::default());
        assert_eq!(reasons(&r), [alert]);

        // Con todo restaurado (el protegido nunca cambió nada) ya se puede.
        h.restore(1, true);
        let r = final_report(&snap, &h.journal(), Some(&clean()), &Default::default());
        assert_eq!(r.verdict, Verdict::PassReadyToReboot);

        // Un lote posterior a la alerta no la reabre.
        h.change_in(3, 4, "d.lote3", done(GONE, false));
        let r = final_report(&snap, &h.journal(), Some(&clean()), &Default::default());
        assert_eq!(r.verdict, Verdict::PassReadyToReboot);
    }

    #[test]
    fn an_alert_is_unresolved_while_something_up_to_its_batch_is_left_to_restore() {
        let h = Hist::new();
        assert_eq!(unresolved_alert(&h.journal()), None);
        h.change_in(1, 1, "a.lote1", done(GONE, false));
        h.change_in(2, 2, "b.lote2", done(OFF, false));
        h.journal()
            .record_alert(&AlertEntry {
                batch: 1,
                ts: "2026-12-13T12:30:00Z".into(),
            })
            .unwrap();
        assert_eq!(unresolved_alert(&h.journal()), Some(1));
        // Lo del lote 2 (posterior a la alerta) no la mantiene abierta.
        h.restore(1, true);
        assert_eq!(unresolved_alert(&h.journal()), None);
    }

    #[test]
    fn red_alert_with_a_failed_restore_is_not_ready() {
        let snap = a57_snapshot();
        let h = Hist::new();
        h.change_in(1, 1, "a.quitado", done(GONE, false));
        h.journal()
            .record_alert(&AlertEntry {
                batch: 1,
                ts: "2026-12-13T12:30:00Z".into(),
            })
            .unwrap();
        h.restore(1, false);
        let r = final_report(&snap, &h.journal(), Some(&clean()), &Default::default());
        assert!(
            reasons(&r).contains(
                &"Hubo una alerta roja: restaura todos los cambios hasta el lote 1 antes de reiniciar."
                    .to_string()
            ),
            "{:?}",
            reasons(&r)
        );
    }

    #[test]
    fn a_failed_restore_is_not_ready_and_not_counted_as_done() {
        let snap = a57_snapshot();
        let h = Hist::new();
        h.change(1, "a.quitado", done(GONE, false));
        h.change(2, "b.sin_volver", done(GONE, false));
        h.change(3, "c.desactivado", done(OFF, false));
        h.restore(2, false);
        h.restore(3, false);
        let r = final_report(&snap, &h.journal(), Some(&clean()), &Default::default());
        assert_eq!((r.uninstalled, r.disabled, r.restored), (1, 0, 0));
        assert_eq!(r.restore_failed, ["b.sin_volver", "c.desactivado"]);
        assert_eq!(
            reasons(&r),
            ["Hay cambios que no se pudieron restaurar: b.sin_volver, c.desactivado."]
        );
        // Un segundo intento que sale bien lo arregla.
        h.restore(2, true);
        h.restore(3, true);
        let r = final_report(&snap, &h.journal(), Some(&clean()), &Default::default());
        assert_eq!(r.verdict, Verdict::PassReadyToReboot);
        assert!(r.restore_failed.is_empty());
    }

    // --- volver a comprobar el móvil al abrir el informe ---

    fn recheck_env(
        env: &crate::debloat::tests::Env,
        baseline: &str,
    ) -> Result<PostCheck, StopReason> {
        let adb = crate::adb::Adb::new(&env.sim, std::path::PathBuf::from("adb"))
            .with_serial(SERIAL.to_string());
        recheck(&adb, &env.profile, &env.snap, baseline)
    }

    #[test]
    fn recheck_reads_the_phone_and_writes_nothing() {
        let env = crate::debloat::tests::Env::a57();
        let pc = recheck_env(&env, "").unwrap();
        assert_eq!(pc, clean());
        assert!(env.sim.writes().is_empty());
        assert_eq!(env.postchecks(), 1);
    }

    #[test]
    fn recheck_counts_crashes_after_the_baseline() {
        use crate::runner::CommandOutput;
        use crate::test_support::{fx_in, key};
        let crash = fx_in("crash", "systemui_java.txt");
        let env = crate::debloat::tests::Env::a57();
        env.sim
            .base
            .on(&key("logcat -d -b crash"), CommandOutput::ok(&crash));
        // La primera lectura del registro sale limpia; las siguientes traen el crash.
        assert_eq!(recheck_env(&env, "").unwrap(), clean());
        // Base vacía (la de la copia): el crash de systemui es nuevo y sale en rojo.
        let pc = recheck_env(&env, "").unwrap();
        assert_eq!(
            pc.problems,
            vec![Problem::NewCrash {
                process: "com.android.systemui".into(),
                count: 1
            }]
        );
        // Si ya estaba en la base, no cuenta.
        assert_eq!(recheck_env(&env, &crash).unwrap(), clean());
    }

    #[test]
    fn recheck_without_the_right_phone_stops() {
        use crate::test_support::devices_ready;
        let env = crate::debloat::tests::Env::new(&devices_ready("RFOTHER999"), &[]);
        assert_eq!(recheck_env(&env, ""), Err(StopReason::WrongDevice));
        assert_eq!(env.postchecks(), 0);

        let env = crate::debloat::tests::Env::a57();
        env.sim.lose_on("pm list packages -d");
        assert_eq!(recheck_env(&env, ""), Err(StopReason::DeviceLost));
    }

    #[test]
    fn verdict_serializes_with_kind() {
        assert_eq!(
            serde_json::to_value(Verdict::PassReadyToReboot).unwrap(),
            serde_json::json!({"kind": "PASS_READY_TO_REBOOT"})
        );
        assert_eq!(
            serde_json::to_value(Verdict::NotReady {
                reasons: vec!["x".into()]
            })
            .unwrap(),
            serde_json::json!({"kind": "not_ready", "detail": {"reasons": ["x"]}})
        );
    }

    #[test]
    fn report_blocks_pass_on_failed_tweak() {
        use crate::journal::{TweakEntry, TweakStatus};
        use crate::profiles::Namespace;
        use crate::session::StepId;
        use crate::snapshot::SettingValue;
        use crate::tweaks::{Tweak, TweakState};

        let snap = a57_snapshot();
        let h = Hist::new();
        h.change(1, "a.quitado", done(GONE, false));
        let tweak = Tweak::Setting {
            namespace: Namespace::Global,
            key: "package_verifier_enable".into(),
            value: "0".into(),
        };
        let record = |id: u64, status: TweakStatus| {
            h.journal()
                .record_tweak(&TweakEntry {
                    id,
                    batch: 2,
                    ts: "2026-12-14T12:00:00Z".into(),
                    session: "20261214-120000".into(),
                    step: StepId::InstallerBypass,
                    tweak: tweak.clone(),
                    original: TweakState::Setting(SettingValue::Absent),
                    status,
                })
                .unwrap();
        };
        record(
            2,
            TweakStatus::Failed {
                detail: "el móvil no ha cambiado el valor".into(),
            },
        );
        let r = final_report(&snap, &h.journal(), Some(&clean()), &Default::default());
        assert_eq!(r.tweaks_failed, [tweak.label_es()]);
        assert!(r.tweaks_pending.is_empty());
        let rs = reasons(&r);
        assert_eq!(rs.len(), 1);
        assert!(rs[0].contains(&tweak.label_es()), "{}", rs[0]);

        // Una restauración fallida también bloquea.
        h.restore(2, false);
        let r = final_report(&snap, &h.journal(), Some(&clean()), &Default::default());
        assert_eq!(r.tweaks_failed, [tweak.label_es()]);
        assert!(matches!(r.verdict, Verdict::NotReady { .. }));

        // Sin confirmar (el móvil se desconectó).
        record(3, TweakStatus::Pending);
        let r = final_report(&snap, &h.journal(), Some(&clean()), &Default::default());
        assert_eq!(r.tweaks_pending, [tweak.label_es()]);
        assert!(reasons(&r).iter().any(|m| m.contains("sin confirmar")));

        // Restaurados bien: vuelve a depender solo de lo demás.
        h.restore(2, true);
        h.restore(3, true);
        let r = final_report(&snap, &h.journal(), Some(&clean()), &Default::default());
        assert!(r.tweaks_failed.is_empty() && r.tweaks_pending.is_empty());
        assert_eq!(r.verdict, Verdict::PassReadyToReboot);
        assert_eq!(r.restored, 2);

        // Un ajuste hecho (Done) no bloquea.
        record(4, TweakStatus::Done);
        let r = final_report(&snap, &h.journal(), Some(&clean()), &Default::default());
        assert_eq!(r.verdict, Verdict::PassReadyToReboot);
    }

    #[test]
    fn report_lists_step_marks() {
        use crate::progress::StepMark;
        use crate::session::StepId;
        use std::collections::BTreeMap;
        let h = Hist::new();
        h.change(1, "com.example.p1", done(GONE, false));
        let snap = a57_snapshot();
        let mut steps = BTreeMap::new();
        steps.insert(StepId::InstallApps, StepMark::Done);
        steps.insert(StepId::InstallerBypass, StepMark::Skipped);
        let r = final_report(&snap, &h.journal(), Some(&clean()), &steps);
        assert_eq!(r.steps, steps);
        // Las marcas no cambian el veredicto.
        assert_eq!(r.verdict, Verdict::PassReadyToReboot);
        let json = serde_json::to_value(&r).unwrap();
        assert_eq!(json["steps"]["install_apps"], "done");
        assert_eq!(json["steps"]["installer_bypass"], "skipped");
        let none = final_report(&snap, &h.journal(), Some(&clean()), &Default::default());
        assert!(none.steps.is_empty());
    }
}
