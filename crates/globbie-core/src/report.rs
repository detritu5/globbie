//! Informe final (paso 9): el único sitio que dice si el móvil se puede reiniciar.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;

use crate::adb::{Adb, AdbError, AppOpMode};
use crate::debloat::{check_device, StopReason};
use crate::journal::{ChangeEntry, ChangeStatus, Journal, TweakEntry, TweakStatus};
use crate::notifications::is_extra;
use crate::profiles::Profile;
use crate::progress::StepMark;
use crate::restore::{batch_installs, restorable, restorable_tweaks, RestoreTarget};
use crate::safety::Action;
use crate::safety::{postcheck, PostCheck, Problem};
use crate::session::StepId;
use crate::snapshot::Snapshot;
use crate::tweaks::{read_state, Tweak};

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

/// Cómo quedó un paquete la última vez que Globbie lo tocó.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    Uninstalled,
    UninstalledOnPhone,
    Disabled,
    Protected,
}

/// Paquetes sin repetir, en el orden en que aparecen.
fn push_unique(list: &mut Vec<String>, pkg: &str) {
    if !list.iter().any(|p| p == pkg) {
        list.push(pkg.to_string());
    }
}

/// ¿Este fallo antiguo de ajuste quedó superado por otro posterior del mismo ajuste que sí se
/// aplicó (`Done`) o se restauró limpiamente?
fn is_superseded(entry: &TweakEntry, tweaks: &[TweakEntry], journal: &Journal) -> bool {
    tweaks.iter().any(|later| {
        later.id > entry.id
            && later.tweak == entry.tweak
            && (later.status == TweakStatus::Done || journal.restored(later.id))
    })
}

/// ¿Este fallo o pendiente antiguo de un paquete quedó superado por una entrada posterior del
/// mismo paquete que terminó en `Done` o se restauró limpiamente (sin restauración fallida)?
pub(crate) fn change_is_superseded(
    entry: &ChangeEntry,
    changes: &[ChangeEntry],
    journal: &Journal,
) -> bool {
    changes.iter().any(|later| {
        later.id > entry.id
            && later.package == entry.package
            && !journal.restore_failed(later.id)
            && (matches!(later.status, ChangeStatus::Done { .. }) || journal.restored(later.id))
    })
}

/// ¿El fallo corresponde a un ajuste que el perfil marca expresamente como ignorado por la ROM
/// sin root (flags del paso 5 con `refused_by_rom` o `AppOp` `ignore` de la capa 3 en
/// `layer3_appops_refused_by_rom`)?
fn is_refused_by_rom(profile: &Profile, entry: &TweakEntry) -> bool {
    match &entry.tweak {
        Tweak::Setting {
            namespace,
            key,
            value,
        } => {
            entry.step == StepId::InstallerBypass
                && profile.settings.installer_bypass_flags.iter().any(|f| {
                    f.refused_by_rom
                        && f.namespace == *namespace
                        && f.key == *key
                        && f.target_value == *value
                })
        }
        Tweak::AppOp {
            op,
            mode: AppOpMode::Ignore,
            ..
        } => entry.step == StepId::Debloat && profile.layer3_op_refused(*op),
        _ => false,
    }
}

/// Ajuste extra del paso 7: ayuda a que lleguen los avisos, pero cada ROM admite los que quiere.
/// Si falla, el paso 7 lo cuenta y el informe no se bloquea.
fn is_optional(entry: &TweakEntry) -> bool {
    entry.step == StepId::Notifications && is_extra(&entry.tweak)
}

/// Comprueba en el móvil (solo lecturas) los ajustes `Failed` que siguen bloqueando el informe
/// y devuelve los `id` cuyo valor real **ahora mismo** ya coincide con su objetivo (por ejemplo
/// un `AppOp allow` grabado antes del arreglo de Android 17 `Default mode: allow` que ya está
/// activo y no dejó una entrada `Done` nueva porque `apply_tweaks` lo vio como `AlreadyDone`).
/// Los ajustes `Pending`, las restauraciones fallidas y los que siguen sin coincidir no entran.
pub fn verified_tweaks(
    adb: &Adb,
    profile: &Profile,
    journal: &Journal,
) -> Result<BTreeSet<u64>, StopReason> {
    let tweaks = journal.tweaks();
    let mut verified = BTreeSet::new();
    // Cada ajuste se lee una sola vez aunque tenga varios fallos antiguos en el historial.
    let mut seen: Vec<(&Tweak, bool)> = Vec::new();
    for t in &tweaks {
        if journal.restored(t.id) || journal.restore_failed(t.id) {
            continue;
        }
        if !matches!(t.status, TweakStatus::Failed { .. })
            || is_superseded(t, &tweaks, journal)
            || is_refused_by_rom(profile, t)
            || is_optional(t)
        {
            continue;
        }
        let ok = match seen.iter().find(|(tw, _)| **tw == t.tweak) {
            Some((_, ok)) => *ok,
            None => {
                let ok = match read_state(adb, &t.tweak) {
                    Ok(now) => now == t.tweak.target(),
                    Err(AdbError::DeviceLost(_)) => return Err(StopReason::DeviceLost),
                    Err(_) => false,
                };
                seen.push((&t.tweak, ok));
                ok
            }
        };
        if ok {
            verified.insert(t.id);
        }
    }
    Ok(verified)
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
/// los crashes de antes). Los protegidos por el sistema se listan, pero no impiden el `PASS`,
/// y los fallos de ajustes marcados como `refused_by_rom` en el perfil, superados después o
/// verificados en directo (`verified`) no lo bloquean.
///
/// Las cifras y los protegidos son los de ahora: `current` tiene que llevar las listas de
/// paquetes recién leídas (`Snapshot::refreshed`), no las de la copia.
pub fn final_report(
    current: &Snapshot,
    profile: &Profile,
    journal: &Journal,
    last_postcheck: Option<&PostCheck>,
    verified: &BTreeSet<u64>,
    steps: &BTreeMap<StepId, StepMark>,
) -> FinalReport {
    let changes = journal.changes();
    let mut restored = 0;
    // Último resultado de cada paquete: el historial guarda todas las pasadas y una app pudo
    // desactivarse primero y desinstalarse después.
    let mut last: BTreeMap<&str, Outcome> = BTreeMap::new();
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
                last.insert(&c.package, Outcome::UninstalledOnPhone);
            }
            ChangeStatus::Done { after, .. } if !after.installed => {
                last.insert(&c.package, Outcome::Uninstalled);
            }
            ChangeStatus::Done { after, .. } if after.disabled => {
                last.insert(&c.package, Outcome::Disabled);
            }
            ChangeStatus::Done { .. } => {}
            ChangeStatus::Pending => {
                if !change_is_superseded(c, &changes, journal) {
                    push_unique(&mut pending, &c.package);
                }
            }
            ChangeStatus::Protected { .. } => {
                last.insert(&c.package, Outcome::Protected);
                push_unique(&mut protected, &c.package);
            }
            ChangeStatus::Failed { .. } => {
                if !change_is_superseded(c, &changes, journal) {
                    push_unique(&mut failed, &c.package);
                }
            }
        }
    }

    // Solo cuenta lo que sigue así en el móvil: el usuario puede haber quitado, reactivado o
    // reinstalado apps por su cuenta desde entonces.
    let now = &current.packages;
    let count = |want: Outcome| {
        last.iter()
            .filter(|(pkg, o)| {
                **o == want
                    && match want {
                        Outcome::Disabled => now.disabled.contains(**pkg),
                        _ => !now.all.contains(**pkg),
                    }
            })
            .count()
    };
    let uninstalled = count(Outcome::Uninstalled);
    let uninstalled_on_phone = count(Outcome::UninstalledOnPhone);
    let disabled = count(Outcome::Disabled);
    protected.retain(|p| last.get(p.as_str()) == Some(&Outcome::Protected) && now.all.contains(p));

    // Ajustes: los restaurados no cuentan; los `Pending` y restauraciones fallidas bloquean
    // siempre; los `Failed` bloquean salvo que estén superados después, marcados `refused_by_rom`
    // o verificados en directo en el móvil.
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
            TweakStatus::Failed { .. } => {
                if !verified.contains(&t.id)
                    && !is_superseded(t, &tweaks, journal)
                    && !is_refused_by_rom(profile, t)
                    && !is_optional(t)
                {
                    push_unique(&mut tweaks_failed, &label);
                }
            }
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

    use crate::adb::{AppOp, PackageState};
    use crate::journal::{AlertEntry, ChangeEntry, RestoreEntry};
    use crate::profiles::Namespace;
    use crate::session::SessionStore;
    use crate::snapshot::SettingValue;
    use crate::test_support::{a57_snapshot, bundled_profile, vivo_profile, x500_snapshot, SERIAL};
    use crate::tweaks::{DataPolicy, TweakState};

    const GONE: PackageState = PackageState {
        installed: false,
        disabled: false,
    };
    const OFF: PackageState = PackageState {
        installed: true,
        disabled: true,
    };

    /// La copia con las listas de paquetes como si el móvil tuviera ahora estas apps.
    fn phone_with(installed: &[&str], disabled: &[&str]) -> Snapshot {
        let mut snap = a57_snapshot();
        for p in installed.iter().chain(disabled) {
            snap.packages.all.insert(p.to_string());
        }
        for p in disabled {
            snap.packages.disabled.insert(p.to_string());
        }
        snap
    }

    fn samsung() -> Profile {
        bundled_profile("samsung-oneui")
    }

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

        fn tweak(&self, id: u64, step: StepId, tweak: Tweak, status: TweakStatus) {
            let original = match &tweak {
                Tweak::Setting { .. } => TweakState::Setting(SettingValue::Absent),
                Tweak::DozeAllow { .. } => TweakState::Doze { whitelisted: false },
                Tweak::AppOp { .. } => TweakState::AppOp {
                    mode: "default".into(),
                },
                Tweak::EnableIme { .. } => TweakState::Ime { enabled: false },
                Tweak::DefaultIme { .. } => TweakState::DefaultIme { id: None },
                Tweak::Firewall => TweakState::Firewall { enabled: false },
                Tweak::NetworkBlock { .. } => TweakState::Network { blocked: false },
                Tweak::NotificationPermission { .. } => TweakState::Permission { granted: false },
                Tweak::BackgroundData { .. } => TweakState::BackgroundData {
                    policy: DataPolicy::Unset,
                },
            };
            self.journal()
                .record_tweak(&TweakEntry {
                    id,
                    batch: 2,
                    ts: "2026-12-16T12:00:00Z".into(),
                    session: "20261216-120000".into(),
                    step,
                    tweak,
                    original,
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

    fn failed_tweak() -> TweakStatus {
        TweakStatus::Failed {
            detail: "el móvil no ha cambiado el valor".into(),
        }
    }

    fn report(
        snap: &Snapshot,
        prof: &Profile,
        journal: &Journal,
        pc: Option<&PostCheck>,
    ) -> FinalReport {
        final_report(
            snap,
            prof,
            journal,
            pc,
            &BTreeSet::new(),
            &Default::default(),
        )
    }

    fn reasons(r: &FinalReport) -> &[String] {
        match &r.verdict {
            Verdict::NotReady { reasons } => reasons,
            Verdict::PassReadyToReboot => panic!("se esperaba NotReady"),
        }
    }

    #[test]
    fn report_counts_phone_uninstalls_apart() {
        let snap = phone_with(&["e.vuelta"], &["d.saltada"]);
        let prof = samsung();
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
        let r = report(&snap, &prof, &h.journal(), Some(&clean()));
        assert_eq!(r.verdict, Verdict::PassReadyToReboot);
        assert_eq!(r.uninstalled, 1);
        assert_eq!(r.uninstalled_on_phone, 2);
        assert_eq!(r.disabled, 1);
        assert_eq!(r.restored, 1);
        let v = serde_json::to_value(&r).unwrap();
        assert_eq!(v["uninstalled_on_phone"], 2);
    }

    /// Prueba real del 22 dic: el informe sumaba el historial entero (85 desactivadas cuando en
    /// el móvil había 45) y seguía listando apps protegidas que ya no estaban.
    #[test]
    fn report_counts_what_the_phone_has_now() {
        let snap = phone_with(
            &["c.reactivada", "g.protegida", "i.reinstalada"],
            &["a.desactivada"],
        );
        let protected = || ChangeStatus::Protected {
            detail: "no root permission".into(),
        };
        let h = Hist::new();
        // Dos pasadas sobre la misma app cuentan una vez.
        h.change_in(1, 1, "a.desactivada", done(OFF, true));
        h.change_in(2, 2, "a.desactivada", done(OFF, true));
        // Desactivada y luego desinstalada desde el móvil: solo cuenta como desinstalada.
        h.change_in(1, 3, "b.widget", done(OFF, true));
        h.change_as(
            Action::UninstallOnPhone,
            2,
            4,
            "b.widget",
            done(GONE, false),
        );
        // Cambiadas después por el usuario, fuera de Globbie.
        h.change(5, "c.reactivada", done(OFF, true));
        h.change(6, "d.quitada.a.mano", done(OFF, true));
        h.change(7, "i.reinstalada", done(GONE, false));
        // Protegidas: solo las que siguen en el móvil.
        h.change(8, "g.protegida", protected());
        h.change(9, "h.protegida.quitada", protected());
        let r = report(&snap, &samsung(), &h.journal(), Some(&clean()));
        assert_eq!(r.verdict, Verdict::PassReadyToReboot);
        assert_eq!(
            (r.uninstalled, r.uninstalled_on_phone, r.disabled),
            (0, 1, 1)
        );
        assert_eq!(r.protected, ["g.protegida"]);
    }

    #[test]
    fn report_pass_only_with_clean_postcheck_and_no_pending() {
        let snap = phone_with(&["d.restaurado"], &["b.desactivado", "c.capa2"]);
        let prof = samsung();

        // Sin cambios todavía.
        let h = Hist::new();
        let r = report(&snap, &prof, &h.journal(), Some(&clean()));
        assert_eq!(reasons(&r), ["Todavía no se ha hecho ningún cambio."]);
        assert_eq!(r.model, snap.device.model);

        // Cambios hechos y comprobación limpia: se puede reiniciar.
        h.change(1, "a.quitado", done(GONE, false));
        h.change(2, "b.desactivado", done(OFF, false));
        h.change(3, "c.capa2", done(OFF, true));
        h.change(4, "d.restaurado", done(GONE, false));
        h.restore(4, true);
        let j = h.journal();
        let r = report(&snap, &prof, &j, Some(&clean()));
        assert_eq!(r.verdict, Verdict::PassReadyToReboot);
        assert_eq!((r.uninstalled, r.disabled, r.restored), (1, 2, 1));
        assert!(r.pending.is_empty() && r.failed.is_empty() && r.protected.is_empty());
        assert_eq!(r.postcheck, Some(clean()));

        // Sin comprobación después de los cambios.
        let r = report(&snap, &prof, &j, None);
        assert_eq!(
            reasons(&r),
            ["Todavía no se ha comprobado el móvil después de los cambios."]
        );

        // La última comprobación encontró problemas.
        let dirty = PostCheck {
            problems: vec![Problem::SystemUiDown],
        };
        let r = report(&snap, &prof, &j, Some(&dirty));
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
        let r = report(&snap, &prof, &h.journal(), Some(&clean()));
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
        let r = report(&snap, &prof, &h.journal(), Some(&clean()));
        assert!(r.pending.is_empty());
        assert_eq!(r.restored, 2);
        assert_eq!(reasons(&r), ["Hay cambios que fallaron: f.fallido."]);

        // Un fallido restaurado tampoco: se vuelve a poder reiniciar.
        h.restore(6, true);
        let r = report(&snap, &prof, &h.journal(), Some(&clean()));
        assert!(r.failed.is_empty());
        assert_eq!(r.restored, 3);
        assert_eq!(r.verdict, Verdict::PassReadyToReboot);
    }

    #[test]
    fn report_lists_protected_without_failing() {
        let snap = phone_with(&["b.protegido"], &[]);
        let prof = samsung();
        let h = Hist::new();
        h.change(1, "a.quitado", done(GONE, false));
        h.change(
            2,
            "b.protegido",
            ChangeStatus::Protected {
                detail: "Failure [-1000]".into(),
            },
        );
        let r = report(&snap, &prof, &h.journal(), Some(&clean()));
        assert_eq!(r.verdict, Verdict::PassReadyToReboot);
        assert_eq!(r.protected, ["b.protegido"]);
        assert!(r.failed.is_empty());
        assert_eq!(r.uninstalled, 1);
    }

    #[test]
    fn red_alert_blocks_pass_until_everything_up_to_its_batch_is_restored() {
        let snap = a57_snapshot();
        let prof = samsung();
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
        let r = report(&snap, &prof, &h.journal(), Some(&clean()));
        assert_eq!(reasons(&r), [alert]);

        // Con todo restaurado (el protegido nunca cambió nada) ya se puede.
        h.restore(1, true);
        let r = report(&snap, &prof, &h.journal(), Some(&clean()));
        assert_eq!(r.verdict, Verdict::PassReadyToReboot);

        // Un lote posterior a la alerta no la reabre.
        h.change_in(3, 4, "d.lote3", done(GONE, false));
        let r = report(&snap, &prof, &h.journal(), Some(&clean()));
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
        let prof = samsung();
        let h = Hist::new();
        h.change_in(1, 1, "a.quitado", done(GONE, false));
        h.journal()
            .record_alert(&AlertEntry {
                batch: 1,
                ts: "2026-12-13T12:30:00Z".into(),
            })
            .unwrap();
        h.restore(1, false);
        let r = report(&snap, &prof, &h.journal(), Some(&clean()));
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
        let prof = samsung();
        let h = Hist::new();
        h.change(1, "a.quitado", done(GONE, false));
        h.change(2, "b.sin_volver", done(GONE, false));
        h.change(3, "c.desactivado", done(OFF, false));
        h.restore(2, false);
        h.restore(3, false);
        let r = report(&snap, &prof, &h.journal(), Some(&clean()));
        assert_eq!((r.uninstalled, r.disabled, r.restored), (1, 0, 0));
        assert_eq!(r.restore_failed, ["b.sin_volver", "c.desactivado"]);
        assert_eq!(
            reasons(&r),
            ["Hay cambios que no se pudieron restaurar: b.sin_volver, c.desactivado."]
        );
        // Un segundo intento que sale bien lo arregla.
        h.restore(2, true);
        h.restore(3, true);
        let r = report(&snap, &prof, &h.journal(), Some(&clean()));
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
        let snap = a57_snapshot();
        let prof = samsung();
        let h = Hist::new();
        h.change(1, "a.quitado", done(GONE, false));
        let tweak = Tweak::Setting {
            namespace: Namespace::Global,
            key: "package_verifier_enable".into(),
            value: "0".into(),
        };
        h.tweak(2, StepId::InstallerBypass, tweak.clone(), failed_tweak());
        let r = report(&snap, &prof, &h.journal(), Some(&clean()));
        assert_eq!(r.tweaks_failed, [tweak.label_es()]);
        assert!(r.tweaks_pending.is_empty());
        let rs = reasons(&r);
        assert_eq!(rs.len(), 1);
        assert!(rs[0].contains(&tweak.label_es()), "{}", rs[0]);

        // Una restauración fallida también bloquea.
        h.restore(2, false);
        let r = report(&snap, &prof, &h.journal(), Some(&clean()));
        assert_eq!(r.tweaks_failed, [tweak.label_es()]);
        assert!(matches!(r.verdict, Verdict::NotReady { .. }));

        // Sin confirmar (el móvil se desconectó).
        h.tweak(
            3,
            StepId::InstallerBypass,
            tweak.clone(),
            TweakStatus::Pending,
        );
        let r = report(&snap, &prof, &h.journal(), Some(&clean()));
        assert_eq!(r.tweaks_pending, [tweak.label_es()]);
        assert!(reasons(&r).iter().any(|m| m.contains("sin confirmar")));

        // Restaurados bien: vuelve a depender solo de lo demás.
        h.restore(2, true);
        h.restore(3, true);
        let r = report(&snap, &prof, &h.journal(), Some(&clean()));
        assert!(r.tweaks_failed.is_empty() && r.tweaks_pending.is_empty());
        assert_eq!(r.verdict, Verdict::PassReadyToReboot);
        assert_eq!(r.restored, 2);

        // Un ajuste hecho (Done) no bloquea.
        h.tweak(4, StepId::InstallerBypass, tweak, TweakStatus::Done);
        let r = report(&snap, &prof, &h.journal(), Some(&clean()));
        assert_eq!(r.verdict, Verdict::PassReadyToReboot);
    }

    #[test]
    fn report_waives_refused_by_rom_and_superseded_tweaks_on_vivo() {
        // Caso real del Vivo X500 Pro Max (18 dic): 3 flags del paso 5 (`refused_by_rom`),
        // appops `ignore` de capa 3 (`layer3_appops_refused_by_rom`) y un `allow` de InstallerX
        // que falló antes del arreglo de Android 17 y luego se aplicó bien.
        let snap = x500_snapshot();
        let vivo = vivo_profile();
        let h = Hist::new();
        h.change(1, "com.vivo.magazine", done(OFF, true));

        let mut next_id = 2;
        for f in &vivo.settings.installer_bypass_flags {
            h.tweak(
                next_id,
                StepId::InstallerBypass,
                Tweak::Setting {
                    namespace: f.namespace,
                    key: f.key.clone(),
                    value: f.target_value.clone(),
                },
                failed_tweak(),
            );
            next_id += 1;
        }
        for op in [AppOp::RunInBackground, AppOp::RunAnyInBackground] {
            h.tweak(
                next_id,
                StepId::Debloat,
                Tweak::AppOp {
                    package: "com.vivo.globalsearch".into(),
                    op,
                    mode: AppOpMode::Ignore,
                },
                failed_tweak(),
            );
            next_id += 1;
        }
        let installerx_op = Tweak::AppOp {
            package: "com.rosan.installer.x.revived".into(),
            op: AppOp::RunInBackground,
            mode: AppOpMode::Allow,
        };
        h.tweak(
            next_id,
            StepId::InstallerBypass,
            installerx_op.clone(),
            failed_tweak(),
        );
        next_id += 1;
        // Aplicado con éxito más adelante: supera el fallo anterior.
        h.tweak(
            next_id,
            StepId::Notifications,
            installerx_op,
            TweakStatus::Done,
        );

        let r = report(&snap, &vivo, &h.journal(), Some(&clean()));
        assert!(r.tweaks_failed.is_empty(), "{:?}", r.tweaks_failed);
        assert_eq!(r.verdict, Verdict::PassReadyToReboot);
    }

    #[test]
    fn a_rom_that_refuses_an_extra_of_step_7_does_not_block_the_report() {
        let (snap, vivo) = (x500_snapshot(), vivo_profile());
        let h = Hist::new();
        h.change(1, "com.vivo.magazine", done(OFF, true));
        let extra = Tweak::BackgroundData {
            package: "com.whatsapp".into(),
            uid: 10500,
        };
        h.tweak(2, StepId::Notifications, extra.clone(), failed_tweak());
        let r = report(&snap, &vivo, &h.journal(), Some(&clean()));
        assert_eq!(r.verdict, Verdict::PassReadyToReboot);
        // Sin confirmar (se fue el cable a mitad) sí bloquea.
        h.tweak(3, StepId::Notifications, extra, TweakStatus::Pending);
        let r = report(&snap, &vivo, &h.journal(), Some(&clean()));
        assert!(matches!(r.verdict, Verdict::NotReady { .. }));
    }

    #[test]
    fn report_still_blocks_real_failures_pending_and_later_regressions() {
        let snap = x500_snapshot();
        let vivo = vivo_profile();

        // 1. Un `AppOp allow` fallido (sin superar) NUNCA se perdona por `layer3_appops_refused_by_rom`.
        let h = Hist::new();
        h.change(1, "com.vivo.magazine", done(OFF, true));
        let allow_op = Tweak::AppOp {
            package: "com.whatsapp".into(),
            op: AppOp::RunInBackground,
            mode: AppOpMode::Allow,
        };
        h.tweak(2, StepId::Notifications, allow_op.clone(), failed_tweak());
        let r = report(&snap, &vivo, &h.journal(), Some(&clean()));
        assert_eq!(r.tweaks_failed, [allow_op.label_es()]);
        assert!(matches!(r.verdict, Verdict::NotReady { .. }));

        // 2. Un fallo superado por un `Done` pero seguido de otro `Failed` más nuevo SÍ bloquea.
        h.tweak(
            3,
            StepId::Notifications,
            allow_op.clone(),
            TweakStatus::Done,
        );
        let r = report(&snap, &vivo, &h.journal(), Some(&clean()));
        assert_eq!(r.verdict, Verdict::PassReadyToReboot);
        h.tweak(4, StepId::Notifications, allow_op.clone(), failed_tweak());
        let r = report(&snap, &vivo, &h.journal(), Some(&clean()));
        assert_eq!(r.tweaks_failed, [allow_op.label_es()]);
        assert!(matches!(r.verdict, Verdict::NotReady { .. }));

        // 3. Un fallo antiguo superado por un segundo fallo posterior restaurado (sin `Done`
        //    intermedio) queda despejado al restaurar el más reciente.
        let h_restored = Hist::new();
        h_restored.change(1, "com.vivo.magazine", done(OFF, true));
        h_restored.tweak(2, StepId::Notifications, allow_op.clone(), failed_tweak());
        h_restored.tweak(3, StepId::Notifications, allow_op, failed_tweak());
        h_restored.restore(3, true);
        let r = report(&snap, &vivo, &h_restored.journal(), Some(&clean()));
        assert!(r.tweaks_failed.is_empty(), "{:?}", r.tweaks_failed);
        assert_eq!(r.verdict, Verdict::PassReadyToReboot);

        // 4. Un `Pending` (desconexión) en un ajuste `refused_by_rom` SIGUE bloqueando.
        let h2 = Hist::new();
        h2.change(1, "com.vivo.magazine", done(OFF, true));
        let layer3_op = Tweak::AppOp {
            package: "com.vivo.globalsearch".into(),
            op: AppOp::RunInBackground,
            mode: AppOpMode::Ignore,
        };
        h2.tweak(2, StepId::Debloat, layer3_op.clone(), TweakStatus::Pending);
        let r = report(&snap, &vivo, &h2.journal(), Some(&clean()));
        assert_eq!(r.tweaks_pending, [layer3_op.label_es()]);
        assert!(matches!(r.verdict, Verdict::NotReady { .. }));

        // 5. En un perfil que NO marca capa 3 como rechazada (Samsung), el mismo fallo SÍ bloquea.
        let h3 = Hist::new();
        h3.change(1, "a.quitado", done(GONE, false));
        h3.tweak(2, StepId::Debloat, layer3_op.clone(), failed_tweak());
        let r = report(&a57_snapshot(), &samsung(), &h3.journal(), Some(&clean()));
        assert_eq!(r.tweaks_failed, [layer3_op.label_es()]);
        assert!(matches!(r.verdict, Verdict::NotReady { .. }));
    }

    #[test]
    fn verified_tweaks_clears_android17_default_allow_and_keeps_real_failures() {
        use crate::test_support::{fixture_runner, fx, PhoneSim};

        let snap = x500_snapshot();
        let vivo = vivo_profile();
        let base = fixture_runner("x500", "vivo-originos7", &fx("getprop.txt"), true, &[]);
        let sim = PhoneSim::new(base, SERIAL, &snap.packages);
        sim.appops_like_android17();
        let adb = Adb::new(&sim, std::path::PathBuf::from("adb")).with_serial(SERIAL.to_string());

        // Caso exacto del 18 dic en el Vivo X500: el `allow` de InstallerX falló antes del
        // arreglo de Android 17 (`Default mode: allow`) y nunca dejó un `Done` posterior porque
        // al repetir el paso sale como `AlreadyDone`. También hay un flag `refused_by_rom`.
        let h = Hist::new();
        h.change(1, "com.vivo.magazine", done(OFF, true));
        let installerx_op = Tweak::AppOp {
            package: "com.rosan.installer.x.revived".into(),
            op: AppOp::RunInBackground,
            mode: AppOpMode::Allow,
        };
        h.tweak(2, StepId::InstallerBypass, installerx_op, failed_tweak());
        let refused_flag = &vivo.settings.installer_bypass_flags[0];
        h.tweak(
            3,
            StepId::InstallerBypass,
            Tweak::Setting {
                namespace: refused_flag.namespace,
                key: refused_flag.key.clone(),
                value: refused_flag.target_value.clone(),
            },
            failed_tweak(),
        );

        let j = h.journal();
        let verified = verified_tweaks(&adb, &vivo, &j).unwrap();
        assert_eq!(verified, BTreeSet::from([2]));
        assert!(sim.writes().is_empty(), "solo debe hacer lecturas");
        assert!(
            sim.calls().iter().all(|c| !c.contains("settings get")),
            "los ajustes refused_by_rom ni se consultan: {:?}",
            sim.calls()
        );
        let r = final_report(
            &snap,
            &vivo,
            &j,
            Some(&clean()),
            &verified,
            &Default::default(),
        );
        assert!(r.tweaks_failed.is_empty(), "{:?}", r.tweaks_failed);
        assert_eq!(r.verdict, Verdict::PassReadyToReboot);

        // Un fallo real que sigue sin cumplirse en el móvil NO se verifica y bloquea el `PASS`.
        let doze = Tweak::DozeAllow {
            package: "com.hamondev.shevery".into(),
        };
        h.tweak(4, StepId::Notifications, doze.clone(), failed_tweak());
        let j = h.journal();
        let verified = verified_tweaks(&adb, &vivo, &j).unwrap();
        assert_eq!(verified, BTreeSet::from([2]));
        let r = final_report(
            &snap,
            &vivo,
            &j,
            Some(&clean()),
            &verified,
            &Default::default(),
        );
        assert_eq!(r.tweaks_failed, [doze.label_es()]);
        assert!(matches!(r.verdict, Verdict::NotReady { .. }));

        // Dos fallos antiguos del mismo ajuste (como en el Vivo el 21 dic): se lee una vez.
        h.tweak(
            5,
            StepId::Notifications,
            Tweak::AppOp {
                package: "com.rosan.installer.x.revived".into(),
                op: AppOp::RunInBackground,
                mode: AppOpMode::Allow,
            },
            failed_tweak(),
        );
        let before = sim.calls().len();
        let verified = verified_tweaks(&adb, &vivo, &h.journal()).unwrap();
        assert_eq!(verified, BTreeSet::from([2, 5]));
        let reads = sim.calls()[before..]
            .iter()
            .filter(|c| c.contains("appops get com.rosan.installer.x.revived"))
            .count();
        assert_eq!(reads, 1);
        let j = h.journal();

        // Si el móvil se desconecta al comprobar, devuelve `DeviceLost`.
        sim.lose_on("cmd appops get com.rosan.installer.x.revived RUN_IN_BACKGROUND");
        assert_eq!(
            verified_tweaks(&adb, &vivo, &j),
            Err(StopReason::DeviceLost)
        );
    }

    #[test]
    fn report_lists_step_marks() {
        use crate::progress::StepMark;
        use crate::session::StepId;
        use std::collections::BTreeMap;
        let h = Hist::new();
        h.change(1, "com.example.p1", done(GONE, false));
        let snap = a57_snapshot();
        let prof = samsung();
        let mut steps = BTreeMap::new();
        steps.insert(StepId::InstallApps, StepMark::Done);
        steps.insert(StepId::InstallerBypass, StepMark::Skipped);
        let r = final_report(
            &snap,
            &prof,
            &h.journal(),
            Some(&clean()),
            &BTreeSet::new(),
            &steps,
        );
        assert_eq!(r.steps, steps);
        // Las marcas no cambian el veredicto.
        assert_eq!(r.verdict, Verdict::PassReadyToReboot);
        let json = serde_json::to_value(&r).unwrap();
        assert_eq!(json["steps"]["install_apps"], "done");
        assert_eq!(json["steps"]["installer_bypass"], "skipped");
        let none = report(&snap, &prof, &h.journal(), Some(&clean()));
        assert!(none.steps.is_empty());
    }

    #[test]
    fn superseded_failed_and_pending_changes_do_not_block_gate_or_report() {
        let h = Hist::new();
        // Un intento fallido y otro pendiente sobre paquetes que luego terminan en Done.
        h.change(
            1,
            "com.example.p1",
            ChangeStatus::Failed {
                detail: "timeout".into(),
            },
        );
        h.change(2, "com.example.p1", done(GONE, false));
        h.change(3, "com.example.p2", ChangeStatus::Pending);
        h.change(4, "com.example.p2", done(GONE, false));

        let journal = h.journal();
        let gate = crate::debloat::debloat_gate(&journal);
        assert!(
            gate.open,
            "la puerta debe abrirse tras reintento exitoso: {:?}",
            gate.reasons
        );

        let snap = a57_snapshot();
        let prof = samsung();
        let r = report(&snap, &prof, &journal, Some(&clean()));
        assert_eq!(r.verdict, Verdict::PassReadyToReboot);
        assert!(r.failed.is_empty());
        assert!(r.pending.is_empty());
    }
}
