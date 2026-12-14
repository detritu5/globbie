//! Deshacer cambios del historial: cada paquete vuelve al estado de la copia original
//! (`original_snapshot.json`), leyendo antes y después el estado real del móvil. Mismas
//! reglas que la limpieza: móvil correcto, lotes de `BATCH_SIZE` y post-check tras cada lote.

use std::io;

use serde::{Deserialize, Serialize};

use crate::adb::{Adb, AdbError, PackageState, WriteCommand};
use crate::debloat::{
    attempt, check_batch, check_device, detail_of, Attempt, StopReason, BATCH_SIZE,
};
use crate::journal::{ChangeEntry, ChangeStatus, Journal, RestoreEntry};
use crate::profiles::Profile;
use crate::safety::PostCheck;
use crate::session::now_rfc3339;
use crate::snapshot::Snapshot;

/// Qué se restaura: un cambio (`id`), un lote o todo lo que Globbie cambió.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "detail", rename_all = "snake_case")]
pub enum RestoreTarget {
    Change(u64),
    Batch(u64),
    All,
}

impl RestoreTarget {
    fn covers(&self, c: &ChangeEntry) -> bool {
        match self {
            RestoreTarget::Change(id) => c.id == *id,
            RestoreTarget::Batch(b) => c.batch == *b,
            RestoreTarget::All => true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct RestoreOutcome {
    /// Paquetes que han quedado como en la copia original.
    pub restored: Vec<String>,
    /// Paquete y motivo, en español.
    pub failed: Vec<(String, String)>,
    pub postcheck: Option<PostCheck>,
    pub stopped: Option<StopReason>,
}

/// Lo que pasó al restaurar un paquete.
enum Step {
    /// Terminado: `ok` si quedó como en la copia original. `wrote`: se mandó alguna orden.
    Finished {
        ok: bool,
        detail: String,
        wrote: bool,
    },
    /// Se perdió el móvil.
    Lost,
}

fn finished(ok: bool, detail: impl Into<String>, wrote: bool) -> Step {
    Step::Finished {
        ok,
        detail: detail.into(),
        wrote,
    }
}

/// `state` coincide con `target` (el de la copia original). Si no está instalado, no hay más.
fn matches(state: PackageState, target: PackageState) -> bool {
    state.installed == target.installed && (!target.installed || state.disabled == target.disabled)
}

/// Lleva un paquete al estado de la copia original. Solo manda `install-existing` si en la
/// copia estaba instalado, y `disable-user` si en la copia estaba desactivado: nunca quita nada.
/// Un intocable del perfil (también los comunes) no se desactiva nunca, ni aunque la copia
/// original diga que estaba desactivado.
fn restore_one(adb: &Adb, profile: &Profile, original: &Snapshot, change: &ChangeEntry) -> Step {
    let pkg = change.package.as_str();
    // Manda la copia original, aunque el historial diga otra cosa.
    let Some(target) = PackageState::from_lists(&original.packages, pkg) else {
        return finished(
            false,
            "Este paquete no está en la copia original del móvil, así que no se toca.",
            false,
        );
    };
    let mut state = match adb.package_state(pkg) {
        Ok(st) => st,
        Err(AdbError::DeviceLost(_)) => return Step::Lost,
        Err(e) => {
            return finished(
                false,
                format!("No se pudo leer el estado del paquete: {e}"),
                false,
            )
        }
    };
    if matches(state, target) {
        return finished(true, "Ya estaba como en la copia original.", false);
    }

    let mut outputs = Vec::new();
    let mut wrote = false;
    let mut send = |cmd: WriteCommand, outputs: &mut Vec<String>| -> Result<PackageState, Step> {
        wrote = true;
        match attempt(adb, &cmd, outputs) {
            Attempt::State(st) => Ok(st),
            Attempt::Lost => Err(Step::Lost),
            Attempt::Unreadable(e) => Err(finished(
                false,
                format!("No se pudo leer el estado del paquete después de restaurarlo: {e}"),
                true,
            )),
        }
    };
    let package = pkg.to_string();
    if target.installed && !state.installed {
        state = match send(
            WriteCommand::InstallExisting {
                package: package.clone(),
            },
            &mut outputs,
        ) {
            Ok(st) => st,
            Err(step) => return step,
        };
    }
    if target.installed && state.installed && state.disabled != target.disabled {
        if target.disabled && profile.all_untouchable().contains(pkg) {
            // `outputs` no está vacío si ya se mandó `install-existing`.
            return finished(
                false,
                "Es una pieza vital del sistema: Globbie no la desactiva nunca, tampoco al restaurar.",
                !outputs.is_empty(),
            );
        }
        let cmd = if target.disabled {
            WriteCommand::Disable { package }
        } else {
            WriteCommand::Enable { package }
        };
        state = match send(cmd, &mut outputs) {
            Ok(st) => st,
            Err(step) => return step,
        };
    }

    if matches(state, target) {
        return finished(true, "Restaurado como en la copia original.", wrote);
    }
    let detail = if !target.installed {
        "En la copia original no estaba instalado y al restaurar no se quita nada.".to_string()
    } else {
        let said = detail_of(&outputs);
        if said.is_empty() {
            "El móvil no ha vuelto al estado de la copia original.".to_string()
        } else {
            format!("El móvil no ha vuelto al estado de la copia original: {said}")
        }
    };
    finished(false, detail, wrote)
}

/// Cambios del objetivo que `restore` tocaría, del más antiguo al más nuevo: los que siguen
/// sin restaurar y en `Pending`, `Done` o `Failed` (`Protected` nunca cambió nada). Vacío si
/// no hay nada que restaurar (id desconocido, solo protegidos o ya restaurados).
pub fn restorable(journal: &Journal, target: RestoreTarget) -> Vec<ChangeEntry> {
    journal
        .changes()
        .into_iter()
        .filter(|c| target.covers(c))
        .filter(|c| {
            matches!(
                c.status,
                ChangeStatus::Pending | ChangeStatus::Done { .. } | ChangeStatus::Failed { .. }
            )
        })
        .filter(|c| !journal.restored(c.id))
        .collect()
}

/// Restaura los cambios del objetivo que siguen sin restaurar (`Pending`, `Done` o `Failed`:
/// en los tres el móvil pudo cambiar; `Protected` nunca cambió nada), del más
/// nuevo al más antiguo, en lotes de `BATCH_SIZE` con post-check después de cada lote. Cada
/// paquete vuelve al estado de `original`, leyendo antes el estado real del móvil.
///
/// Se para como la limpieza: otro móvil o una copia de otro móvil → `WrongDevice` sin escribir
/// nada; móvil perdido → `DeviceLost`; post-check con problemas → `RedAlert`. Si el historial no
/// se puede escribir, se hace antes el post-check de lo ya mandado y se para con
/// `JournalFailed` (o con la alerta roja si el post-check falla); se devuelve `Ok` con lo hecho.
pub fn restore(
    adb: &Adb,
    profile: &Profile,
    original: &Snapshot,
    journal: &mut Journal,
    target: RestoreTarget,
) -> io::Result<RestoreOutcome> {
    let mut outcome = RestoreOutcome::default();

    // El móvil conectado es el de la copia original, y nadie más.
    if let Some(reason) = check_device(adb, &original.serial) {
        outcome.stopped = Some(reason);
        return Ok(outcome);
    }
    // Crashes de antes, para que el post-check solo cuente los nuevos.
    let Ok(baseline) = adb.shell_read(&["logcat", "-d", "-b", "crash"]) else {
        outcome.stopped = Some(StopReason::DeviceLost);
        return Ok(outcome);
    };

    let mut todo = restorable(journal, target);
    todo.reverse();
    // Una alerta roja al restaurar cubre todo el historial: hay que restaurarlo entero.
    let alert_batch = journal.changes().iter().map(|c| c.batch).max().unwrap_or(0);

    for chunk in todo.chunks(BATCH_SIZE) {
        let mut wrote = false;
        for change in chunk {
            let (ok, detail, w) = match restore_one(adb, profile, original, change) {
                Step::Finished { ok, detail, wrote } => (ok, detail, wrote),
                Step::Lost => {
                    outcome.stopped = Some(StopReason::DeviceLost);
                    return Ok(outcome);
                }
            };
            wrote |= w;
            let pkg = change.package.clone();
            if ok {
                outcome.restored.push(pkg);
            } else {
                outcome.failed.push((pkg, detail.clone()));
            }
            let entry = RestoreEntry {
                of: change.id,
                ts: now_rfc3339(),
                ok,
                detail,
            };
            if let Err(error) = journal.record_restore(&entry) {
                // Lo ya mandado en este lote se comprueba antes de parar.
                if wrote {
                    let (pc, stop) =
                        check_batch(adb, profile, original, &baseline, journal, alert_batch);
                    outcome.postcheck = Some(pc);
                    if stop.is_some() {
                        outcome.stopped = stop;
                        return Ok(outcome);
                    }
                }
                outcome.stopped = Some(StopReason::JournalFailed(error.to_string()));
                return Ok(outcome);
            }
        }
        let (pc, stop) = check_batch(adb, profile, original, &baseline, journal, alert_batch);
        outcome.postcheck = Some(pc);
        if stop.is_some() {
            outcome.stopped = stop;
            return Ok(outcome);
        }
    }
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    use crate::adb::PackageState;
    use crate::debloat::tests::{break_journal_on_first_write, Env, OMC, RUBIN, TEN};
    use crate::journal::{ChangeEntry, ChangeStatus};
    use crate::runner::CommandOutput;
    use crate::safety::{Action, Problem};
    use crate::test_support::{devices_ready, fx_in, key, SERIAL, VERB_UNINSTALL};

    const MAPS: &str = "com.google.android.apps.maps";
    const MAPSAGENT: &str = "com.samsung.android.mapsagent";
    const CCINFO: &str = "com.sec.android.CcInfo";

    const ON: PackageState = PackageState {
        installed: true,
        disabled: false,
    };
    const OFF: PackageState = PackageState {
        installed: true,
        disabled: true,
    };
    const GONE: PackageState = PackageState {
        installed: false,
        disabled: false,
    };

    impl Env {
        fn restore(&self, target: RestoreTarget) -> RestoreOutcome {
            self.restore_from(&self.snap, target)
        }

        /// Restaura tomando `original` como copia original.
        fn restore_from(&self, original: &Snapshot, target: RestoreTarget) -> RestoreOutcome {
            let adb = Adb::new(&self.sim, PathBuf::from("adb")).with_serial(SERIAL.to_string());
            let mut journal = self.journal();
            restore(&adb, &self.profile, original, &mut journal, target).unwrap()
        }

        /// Escribe a mano un cambio en el historial (como si la app se hubiera cerrado).
        fn record(&self, id: u64, batch: u64, pkg: &str, action: Action, status: ChangeStatus) {
            let mut journal = self.journal();
            journal
                .record_change(&ChangeEntry {
                    id,
                    batch,
                    ts: "2026-12-13T12:00:00Z".into(),
                    session: "20261213-120000".into(),
                    package: pkg.into(),
                    name: None,
                    action,
                    original: ON,
                    status,
                })
                .unwrap();
        }
    }

    fn writes_after(env: &Env, n: usize) -> Vec<String> {
        env.sim.writes()[n..].to_vec()
    }

    #[test]
    fn restore_reinstalls_and_matches_original() {
        let env = Env::a57();
        env.apply(&[OMC, RUBIN]);
        assert_eq!(env.sim.state_of(OMC), Some(GONE));
        assert_eq!(env.sim.state_of(RUBIN), Some(OFF));
        let n = env.sim.writes().len();

        let out = env.restore(RestoreTarget::All);
        assert_eq!(out.stopped, None);
        assert_eq!(out.restored, vec![RUBIN.to_string(), OMC.to_string()]);
        assert!(out.failed.is_empty());
        assert_eq!(out.postcheck, Some(PostCheck { problems: vec![] }));
        assert_eq!(env.sim.state_of(OMC), Some(ON));
        assert_eq!(env.sim.state_of(RUBIN), Some(ON));
        assert_eq!(
            writes_after(&env, n),
            [
                format!("pm enable --user 0 {RUBIN}"),
                format!("cmd package install-existing --user 0 {OMC}"),
            ]
        );
        let journal = env.journal();
        assert!(journal.changes().iter().all(|c| journal.restored(c.id)));

        // Lo restaurado ya no se vuelve a tocar.
        let n = env.sim.writes().len();
        let again = env.restore(RestoreTarget::All);
        assert!(again.restored.is_empty() && again.failed.is_empty());
        assert_eq!(env.sim.writes().len(), n);
    }

    #[test]
    fn restore_keeps_originally_disabled_package_disabled() {
        let env = Env::a57();
        // Maps venía desactivado de fábrica y su acción es quitarlo.
        assert!(env.snap.packages.disabled.contains(MAPS));
        env.apply(&[MAPS]);
        assert_eq!(env.sim.state_of(MAPS).map(|s| s.installed), Some(false));
        let n = env.sim.writes().len();

        let out = env.restore(RestoreTarget::All);
        assert_eq!(out.restored, vec![MAPS.to_string()]);
        // Al volver, Android lo trae activado: hay que desactivarlo como estaba.
        assert_eq!(
            writes_after(&env, n),
            [
                format!("cmd package install-existing --user 0 {MAPS}"),
                format!("pm disable-user --user 0 {MAPS}"),
            ]
        );
        assert_eq!(env.sim.state_of(MAPS), Some(OFF));
    }

    #[test]
    fn restore_sends_disable_only_when_original_was_disabled() {
        let env = Env::a57();
        // OMC no se deja quitar y se desactiva (capa 2); mapsagent se quita.
        env.sim.refuse(OMC, VERB_UNINSTALL, "Failure [-1000]\n");
        env.apply(&[OMC, MAPSAGENT]);
        assert_eq!(env.sim.state_of(OMC), Some(OFF));
        let n = env.sim.writes().len();

        let out = env.restore(RestoreTarget::All);
        assert_eq!(out.restored.len(), 2);
        let w = writes_after(&env, n);
        assert_eq!(
            w,
            [
                format!("cmd package install-existing --user 0 {MAPSAGENT}"),
                format!("pm enable --user 0 {OMC}"),
            ]
        );
        assert!(!w.iter().any(|c| c.starts_with("pm disable-user")));

        // Manda la copia original, no lo que diga el historial: si en ella estaba
        // desactivado, se deja desactivado.
        let env = Env::a57();
        env.apply(&[MAPSAGENT]);
        let mut original = env.snap.clone();
        original.packages.disabled.insert(MAPSAGENT.into());
        let n = env.sim.writes().len();
        let out = env.restore_from(&original, RestoreTarget::All);
        assert_eq!(out.restored, vec![MAPSAGENT.to_string()]);
        assert_eq!(
            writes_after(&env, n),
            [
                format!("cmd package install-existing --user 0 {MAPSAGENT}"),
                format!("pm disable-user --user 0 {MAPSAGENT}"),
            ]
        );
    }

    #[test]
    fn restore_never_disables_an_untouchable() {
        const SYSUI: &str = "com.android.systemui";
        let env = Env::a57();
        assert!(env.profile.all_untouchable().contains(SYSUI));
        // Una copia original rara con systemui desactivado, y un cambio suyo en el historial:
        // restaurar no lo desactiva nunca.
        let mut original = env.snap.clone();
        original.packages.disabled.insert(SYSUI.into());
        env.record(1, 1, SYSUI, Action::Disable, ChangeStatus::Pending);
        let out = env.restore_from(&original, RestoreTarget::All);
        assert!(out.restored.is_empty());
        assert_eq!(out.failed.len(), 1);
        assert_eq!(out.failed[0].0, SYSUI);
        assert!(out.failed[0].1.contains("vital"), "{}", out.failed[0].1);
        assert!(env.sim.writes().is_empty());
        assert_eq!(env.sim.state_of(SYSUI), Some(ON));
        let journal = env.journal();
        assert!(!journal.restored(1) && journal.restore_failed(1));
    }

    #[test]
    fn restore_skips_package_missing_from_original() {
        let env = Env::a57();
        env.apply(&[OMC]);
        let mut original = env.snap.clone();
        original.packages.all.remove(OMC);
        let n = env.sim.writes().len();
        let out = env.restore_from(&original, RestoreTarget::All);
        assert!(out.restored.is_empty());
        assert_eq!(out.failed.len(), 1);
        assert_eq!(out.failed[0].0, OMC);
        assert!(
            out.failed[0].1.contains("copia original"),
            "{}",
            out.failed[0].1
        );
        assert_eq!(env.sim.writes().len(), n);
        assert_eq!(env.sim.state_of(OMC), Some(GONE));
        let journal = env.journal();
        assert!(!journal.restored(journal.changes()[0].id));
    }

    #[test]
    fn restore_pending_change_works() {
        let env = Env::a57();
        // La app se cerró: OMC llegó a quitarse; con RUBIN la orden nunca salió.
        env.record(1, 1, OMC, Action::Uninstall, ChangeStatus::Pending);
        env.record(2, 1, RUBIN, Action::Disable, ChangeStatus::Pending);
        env.sim.set_state(OMC, GONE);

        let out = env.restore(RestoreTarget::Batch(1));
        assert_eq!(out.stopped, None);
        assert_eq!(out.restored, vec![RUBIN.to_string(), OMC.to_string()]);
        assert_eq!(
            env.sim.writes(),
            [format!("cmd package install-existing --user 0 {OMC}")]
        );
        assert_eq!(env.sim.state_of(OMC), Some(ON));
        assert_eq!(env.sim.state_of(RUBIN), Some(ON));
        let journal = env.journal();
        assert!(journal.restored(1) && journal.restored(2));
    }

    #[test]
    fn restore_failed_change_returns_to_original() {
        let env = Env::a57();
        let failed = || ChangeStatus::Failed {
            detail: "adb tardó demasiado".into(),
        };
        // La orden llegó y OMC sí se quitó; la de RUBIN no cambió nada.
        env.record(1, 1, OMC, Action::Uninstall, failed());
        env.record(2, 1, RUBIN, Action::Disable, failed());
        env.sim.set_state(OMC, GONE);

        let out = env.restore(RestoreTarget::All);
        assert_eq!(out.stopped, None);
        assert_eq!(out.restored, vec![RUBIN.to_string(), OMC.to_string()]);
        assert!(out.failed.is_empty());
        assert_eq!(
            env.sim.writes(),
            [format!("cmd package install-existing --user 0 {OMC}")]
        );
        assert_eq!(env.sim.state_of(OMC), Some(ON));
        assert_eq!(env.sim.state_of(RUBIN), Some(ON));
        let journal = env.journal();
        assert!(journal.restored(1) && journal.restored(2));
    }

    #[test]
    fn restore_never_picks_protected_changes() {
        let env = Env::a57();
        env.record(
            1,
            1,
            OMC,
            Action::Uninstall,
            ChangeStatus::Protected {
                detail: "Failure [-1000]".into(),
            },
        );
        // Aunque el estado real no coincida, un protegido no se toca.
        env.sim.set_state(OMC, GONE);
        let out = env.restore(RestoreTarget::All);
        assert!(out.restored.is_empty() && out.failed.is_empty());
        assert!(env.sim.writes().is_empty());
        assert!(!env.journal().restored(1));
    }

    #[test]
    fn restore_is_noop_when_already_original() {
        let env = Env::a57();
        env.apply(&[OMC]);
        // Alguien lo volvió a instalar a mano.
        env.sim.set_state(OMC, ON);
        let n = env.sim.writes().len();
        let out = env.restore(RestoreTarget::All);
        assert_eq!(out.restored, vec![OMC.to_string()]);
        assert_eq!(env.sim.writes().len(), n);
        let journal = env.journal();
        assert!(journal.restored(journal.changes()[0].id));
    }

    #[test]
    fn restore_batch_only_touches_that_batch() {
        let env = Env::a57();
        let applied = env.apply(&TEN);
        let (first, second) = (applied.batches[0], applied.batches[1]);
        let n = env.sim.writes().len();

        let out = env.restore(RestoreTarget::Batch(second));
        assert_eq!(out.restored, vec![TEN[9].to_string(), TEN[8].to_string()]);
        let w = writes_after(&env, n);
        assert_eq!(w.len(), 2);
        for pkg in &TEN[..8] {
            assert!(!w.iter().any(|c| c.ends_with(&format!(" {pkg}"))), "{pkg}");
        }
        let journal = env.journal();
        for c in journal.changes() {
            assert_eq!(journal.restored(c.id), c.batch == second, "{}", c.package);
        }

        // Un solo cambio del primer lote.
        let id = journal
            .changes()
            .into_iter()
            .find(|c| c.batch == first && c.package == OMC)
            .unwrap()
            .id;
        let n = env.sim.writes().len();
        let out = env.restore(RestoreTarget::Change(id));
        assert_eq!(out.restored, vec![OMC.to_string()]);
        assert_eq!(
            writes_after(&env, n),
            [format!("cmd package install-existing --user 0 {OMC}")]
        );
    }

    #[test]
    fn restore_all_goes_in_reverse_order() {
        let env = Env::a57();
        env.apply(&TEN);
        let n = env.sim.writes().len();
        let checks = env.postchecks();

        let out = env.restore(RestoreTarget::All);
        assert_eq!(out.stopped, None);
        let reversed: Vec<String> = TEN.iter().rev().map(|s| s.to_string()).collect();
        assert_eq!(out.restored, reversed);
        let order: Vec<String> = writes_after(&env, n)
            .iter()
            .map(|c| c.rsplit(' ').next().unwrap().to_string())
            .collect();
        assert_eq!(order, reversed);
        // Diez cambios: dos lotes, dos post-checks.
        assert_eq!(env.postchecks() - checks, 2);
        for pkg in TEN {
            assert_eq!(env.sim.state_of(pkg), Some(ON), "{pkg}");
        }
    }

    #[test]
    fn restore_never_touches_unjournaled_packages() {
        // Ya quitado (CcInfo) y ya desactivado (rubin) antes de Globbie.
        let env = Env::with(&devices_ready(SERIAL), &[], |_, snap| {
            snap.packages.all.remove(CCINFO);
            snap.packages.uninstalled_user0.insert(CCINFO.into());
            snap.packages.disabled.insert(RUBIN.into());
        });
        env.apply(&[OMC, CCINFO, RUBIN, MAPSAGENT]);
        assert_eq!(env.journal().changes().len(), 2);
        let n = env.sim.writes().len();

        let out = env.restore(RestoreTarget::All);
        assert_eq!(out.restored, vec![MAPSAGENT.to_string(), OMC.to_string()]);
        let w = writes_after(&env, n);
        assert_eq!(w.len(), 2);
        assert!(!w.iter().any(|c| c.contains(CCINFO) || c.contains(RUBIN)));
        assert_eq!(env.sim.state_of(CCINFO), Some(GONE));
        assert_eq!(env.sim.state_of(RUBIN), Some(OFF));
    }

    #[test]
    fn restore_stops_on_red_alert_after_batch() {
        let env = Env::a57();
        env.apply(&TEN);
        let n = env.sim.writes().len();
        // La base de crashes de la restauración sale limpia; el post-check del lote 1, no.
        env.sim.base.on(
            &key("logcat -d -b crash"),
            CommandOutput::ok(&fx_in("crash", "systemui_java.txt")),
        );
        let out = env.restore(RestoreTarget::All);
        let Some(StopReason::RedAlert(pc)) = &out.stopped else {
            panic!("{:?}", out.stopped);
        };
        assert_eq!(
            pc.problems,
            vec![Problem::NewCrash {
                process: "com.android.systemui".into(),
                count: 1
            }]
        );
        assert_eq!(out.postcheck.as_ref(), Some(pc));
        assert_eq!(out.restored.len(), 8);
        assert_eq!(writes_after(&env, n).len(), 8);
        // Los dos primeros de la limpieza (los últimos al restaurar) no se tocan.
        for pkg in &TEN[..2] {
            assert_ne!(env.sim.state_of(pkg), Some(ON), "{pkg}");
        }
        // La alerta cubre todos los lotes del historial: hay que restaurarlo todo.
        let journal = env.journal();
        let newest = journal.changes().iter().map(|c| c.batch).max();
        assert_eq!(journal.alert_batch(), newest);
    }

    #[test]
    fn restore_with_wrong_device_writes_nothing() {
        let env = Env::new(&devices_ready("RFOTHER999"), &[]);
        let done = ChangeStatus::Done {
            after: GONE,
            fallback: false,
        };
        env.record(1, 1, OMC, Action::Uninstall, done);
        env.sim.set_state(OMC, GONE);
        let out = env.restore(RestoreTarget::All);
        assert_eq!(out.stopped, Some(StopReason::WrongDevice));
        assert!(out.restored.is_empty());
        assert!(env.sim.writes().is_empty());
        assert!(!env.journal().restored(1));

        // Copia original de otro móvil, aunque el conectado sea el del historial.
        let env = Env::a57();
        env.apply(&[OMC]);
        let n = env.sim.writes().len();
        let mut other = env.snap.clone();
        other.serial = "RFOTHER999".into();
        let out = env.restore_from(&other, RestoreTarget::All);
        assert_eq!(out.stopped, Some(StopReason::WrongDevice));
        assert_eq!(env.sim.writes().len(), n);
        assert_eq!(env.sim.state_of(OMC), Some(GONE));
    }

    #[test]
    fn restore_device_lost_stops_without_postcheck() {
        let env = Env::a57();
        env.apply(&[OMC, RUBIN]);
        let checks = env.postchecks();
        env.sim.lose_on(&format!("pm enable --user 0 {RUBIN}"));
        let out = env.restore(RestoreTarget::All);
        assert_eq!(out.stopped, Some(StopReason::DeviceLost));
        assert!(out.restored.is_empty());
        assert_eq!(env.postchecks(), checks);
        assert_eq!(env.sim.state_of(OMC), Some(GONE));
        let journal = env.journal();
        assert!(journal.changes().iter().all(|c| !journal.restored(c.id)));
    }

    #[test]
    fn journal_failure_after_restore_write_still_runs_postcheck() {
        let env = Env::a57();
        env.apply(&[OMC, RUBIN]);
        let (n, checks) = (env.sim.writes().len(), env.postchecks());
        break_journal_on_first_write(&env);
        let out = env.restore(RestoreTarget::All);
        assert!(
            matches!(out.stopped, Some(StopReason::JournalFailed(_))),
            "{:?}",
            out.stopped
        );
        assert_eq!(env.postchecks() - checks, 1);
        assert_eq!(out.postcheck, Some(PostCheck { problems: vec![] }));
        // RUBIN sí volvió (el móvil manda); OMC ya no se toca.
        assert_eq!(out.restored, vec![RUBIN.to_string()]);
        assert_eq!(writes_after(&env, n).len(), 1);
        assert_eq!(env.sim.state_of(OMC), Some(GONE));
    }

    #[test]
    fn target_serializes_with_kind_and_detail() {
        assert_eq!(
            serde_json::to_value(RestoreTarget::Change(3)).unwrap(),
            serde_json::json!({"kind": "change", "detail": 3})
        );
        assert_eq!(
            serde_json::to_value(RestoreTarget::All).unwrap(),
            serde_json::json!({"kind": "all"})
        );
        assert_eq!(
            serde_json::from_value::<RestoreTarget>(
                serde_json::json!({"kind": "batch", "detail": 2})
            )
            .unwrap(),
            RestoreTarget::Batch(2)
        );
    }
}
