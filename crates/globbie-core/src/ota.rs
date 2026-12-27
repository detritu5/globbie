//! Comprobar tras actualizar: cruza el historial de Globbie con el estado actual del móvil
//! (solo lecturas) y vuelve a aplicar lo que la actualización deshizo, por el mismo camino
//! que la limpieza y `apply_tweaks`.

use std::collections::BTreeMap;
use std::io;

use serde::{Deserialize, Serialize};

use crate::adb::{Adb, AdbError, PackageState};
use crate::debloat::{
    apply_debloat_requests, check_device, ApplyOutcome, ItemResult, Progress, StopReason,
};
use crate::edition::Edition;
use crate::journal::{ChangeEntry, ChangeStatus, Journal, TweakEntry, TweakStatus};
use crate::profiles::Profile;
use crate::report::unresolved_alert;
use crate::safety::{Action, ChangeRequest, PostCheck, WriteContext};
use crate::snapshot::{SettingValue, Snapshot};
use crate::tweaks::{
    apply_tweaks, package_info, read_state, DataPolicy, Tweak, TweakResult, TweakState,
};

/// App que Globbie dejó quitada o desactivada y ahora está otra vez.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ReturnedApp {
    pub id: u64,
    pub package: String,
    pub name: Option<String>,
    pub action: Action,
}

/// Ajuste cuyo estado actual ya no es el que Globbie dejó.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ReturnedTweak {
    pub id: u64,
    pub tweak: Tweak,
    pub label: String,
    pub now: String,
    pub target: String,
}

/// Algo que no se pudo leer: nunca se da por bueno.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct UncheckedItem {
    pub label: String,
    pub reason: String,
}

/// Resultado de la comprobación de solo lectura.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct OtaRecheck {
    /// Compilación de antes y de ahora, si cambió.
    pub build_changed: Option<(String, String)>,
    pub apps: Vec<ReturnedApp>,
    pub tweaks: Vec<ReturnedTweak>,
    /// Cortafuegos y bloqueo de red: Android los apaga al reiniciar. Solo informa.
    pub reboot: Vec<ReturnedTweak>,
    pub unchecked: Vec<UncheckedItem>,
    /// Lote de una alerta roja sin resolver, si la hay.
    pub alert: Option<u64>,
}

/// Lo que el usuario marcó para volver a aplicar.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct OtaSelection {
    pub packages: Vec<String>,
    pub tweak_ids: Vec<u64>,
}

/// Resumen de volver a aplicar.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct OtaApplyOutcome {
    pub applied: Vec<String>,
    pub already: Vec<String>,
    /// Nombre y motivo.
    pub failed: Vec<(String, String)>,
    /// Apps de `/data/preload` que hay que desinstalar en el móvil.
    pub on_phone: Vec<String>,
    pub batches: Vec<u64>,
    pub stopped: Option<StopReason>,
    pub last_postcheck: Option<PostCheck>,
}

fn is_reboot_tweak(t: &Tweak) -> bool {
    matches!(t, Tweak::Firewall | Tweak::NetworkBlock { .. })
}

fn app_returned(change: &ChangeEntry, state: PackageState) -> bool {
    let disabled_fallback = matches!(
        change.status,
        ChangeStatus::Done {
            after: PackageState {
                installed: true,
                disabled: true,
            },
            fallback: true,
        }
    );
    match change.action {
        Action::Disable | Action::Uninstall => state.installed && !state.disabled,
        Action::UninstallOnPhone if disabled_fallback => state.installed && !state.disabled,
        Action::UninstallOnPhone => state.installed,
    }
}

fn package_name(profile: &Profile, entry: &ChangeEntry) -> Option<String> {
    entry.name.clone().or_else(|| {
        profile
            .debloat
            .tiers()
            .iter()
            .flat_map(|(t, _)| &t.packages)
            .find(|p| p.package == entry.package)
            .and_then(|p| p.name.clone())
    })
}

/// Texto corto del estado de un ajuste, para «Ahora» y «Globbie lo dejó en».
pub fn tweak_state_es(state: &TweakState) -> String {
    match state {
        TweakState::Setting(SettingValue::Value(v)) => v.clone(),
        TweakState::Setting(SettingValue::Absent) => "sin valor".into(),
        TweakState::Doze { whitelisted: true } => "fuera del ahorro de batería".into(),
        TweakState::Doze { whitelisted: false } => "en el ahorro de batería".into(),
        TweakState::AppOp { mode } => mode.clone(),
        TweakState::Ime { enabled: true } => "activado".into(),
        TweakState::Ime { enabled: false } => "desactivado".into(),
        TweakState::DefaultIme { id: Some(id) } => id.clone(),
        TweakState::DefaultIme { id: None } => "ninguno".into(),
        TweakState::Firewall { enabled: true } => "encendido".into(),
        TweakState::Firewall { enabled: false } => "apagado".into(),
        TweakState::Network { blocked: true } => "sin internet".into(),
        TweakState::Network { blocked: false } => "con internet".into(),
        TweakState::Permission { granted: true } => "concedido".into(),
        TweakState::Permission { granted: false } => "no concedido".into(),
        TweakState::BackgroundData {
            policy: DataPolicy::Allowed,
        } => "permitidos".into(),
        TweakState::BackgroundData {
            policy: DataPolicy::Denied,
        } => "denegados".into(),
        TweakState::BackgroundData {
            policy: DataPolicy::Unset,
        } => "sin decidir".into(),
    }
}

fn latest_done_changes(journal: &Journal) -> Vec<ChangeEntry> {
    let mut by_pkg: BTreeMap<String, ChangeEntry> = BTreeMap::new();
    for c in journal.changes() {
        if !matches!(c.status, ChangeStatus::Done { .. }) {
            continue;
        }
        match by_pkg.get(&c.package) {
            Some(prev) if prev.id > c.id => {}
            _ => {
                by_pkg.insert(c.package.clone(), c);
            }
        }
    }
    by_pkg
        .into_values()
        .filter(|c| !journal.restored(c.id))
        .collect()
}

fn tweak_key(t: &Tweak) -> String {
    // El UID cambia si se reinstala la app: dos entradas del mismo paquete son el mismo ajuste.
    if let Tweak::BackgroundData { package, .. } = t {
        return format!("background_data:{package}");
    }
    serde_json::to_string(t).unwrap_or_else(|_| t.label_es())
}

fn latest_done_tweaks(journal: &Journal) -> Vec<TweakEntry> {
    let mut by_key: BTreeMap<String, TweakEntry> = BTreeMap::new();
    for t in journal.tweaks() {
        if t.status != TweakStatus::Done {
            continue;
        }
        let key = tweak_key(&t.tweak);
        match by_key.get(&key) {
            Some(prev) if prev.id > t.id => {}
            _ => {
                by_key.insert(key, t);
            }
        }
    }
    by_key
        .into_values()
        .filter(|t| !journal.restored(t.id))
        .collect()
}

fn build_id(snap: &Snapshot) -> String {
    snap.device.build_display.clone()
}

/// Compara el historial de este móvil con lo que hay ahora. Solo lecturas: no escribe nada.
pub fn ota_recheck(
    adb: &Adb,
    profile: &Profile,
    current: &Snapshot,
    previous: Option<&Snapshot>,
    journal: &Journal,
) -> Result<OtaRecheck, AdbError> {
    let build_changed = previous.and_then(|prev| {
        let before = build_id(prev);
        let now = build_id(current);
        (before != now).then_some((before, now))
    });
    let untouchable = profile.all_untouchable();
    let mut apps = Vec::new();
    let mut tweaks = Vec::new();
    let mut reboot = Vec::new();
    let mut unchecked = Vec::new();

    for change in latest_done_changes(journal) {
        if untouchable.contains(&change.package) {
            continue;
        }
        match adb.package_state(&change.package) {
            Err(AdbError::DeviceLost(e)) => return Err(AdbError::DeviceLost(e)),
            Err(e) => unchecked.push(UncheckedItem {
                label: change
                    .name
                    .clone()
                    .unwrap_or_else(|| change.package.clone()),
                reason: e.to_string(),
            }),
            Ok(state) if app_returned(&change, state) => apps.push(ReturnedApp {
                id: change.id,
                package: change.package.clone(),
                name: package_name(profile, &change),
                action: change.action,
            }),
            Ok(_) => {}
        }
    }

    for entry in latest_done_tweaks(journal) {
        let label = entry.tweak.label_es();
        // Si la app se reinstaló, su UID puede pertenecer ahora a otra app: resolvemos el UID
        // actual antes de consultar o proponer `netpolicy`.
        let tweak = match &entry.tweak {
            Tweak::BackgroundData { package, .. } => match package_info(adb, package) {
                Err(AdbError::DeviceLost(e)) => return Err(AdbError::DeviceLost(e)),
                Err(e) => {
                    unchecked.push(UncheckedItem {
                        label,
                        reason: e.to_string(),
                    });
                    continue;
                }
                Ok(None) => continue,
                Ok(Some(info)) => Tweak::BackgroundData {
                    package: package.clone(),
                    uid: info.uid,
                },
            },
            other => other.clone(),
        };
        match read_state(adb, &tweak) {
            Err(AdbError::DeviceLost(e)) => return Err(AdbError::DeviceLost(e)),
            Err(e) => unchecked.push(UncheckedItem {
                label,
                reason: e.to_string(),
            }),
            Ok(now) if now != tweak.target() => {
                let item = ReturnedTweak {
                    id: entry.id,
                    tweak: tweak.clone(),
                    label,
                    now: tweak_state_es(&now),
                    target: tweak_state_es(&tweak.target()),
                };
                if is_reboot_tweak(&tweak) {
                    reboot.push(item);
                } else {
                    tweaks.push(item);
                }
            }
            Ok(_) => {}
        }
    }

    Ok(OtaRecheck {
        build_changed,
        apps,
        tweaks,
        reboot,
        unchecked,
        alert: unresolved_alert(journal),
    })
}

fn empty_apply(stopped: Option<StopReason>) -> OtaApplyOutcome {
    OtaApplyOutcome {
        applied: Vec::new(),
        already: Vec::new(),
        failed: Vec::new(),
        on_phone: Vec::new(),
        batches: Vec::new(),
        stopped,
        last_postcheck: None,
    }
}

fn item_label_app(profile: &Profile, pkg: &str) -> String {
    profile
        .debloat
        .tiers()
        .iter()
        .flat_map(|(t, _)| &t.packages)
        .find(|p| p.package == pkg)
        .and_then(|p| p.name.clone())
        .unwrap_or_else(|| pkg.to_string())
}

fn absorb_debloat(out: &mut OtaApplyOutcome, profile: &Profile, applied: ApplyOutcome) {
    out.batches.extend(applied.batches.iter().copied());
    if applied.last_postcheck.is_some() {
        out.last_postcheck = applied.last_postcheck.clone();
    }
    if applied.stopped.is_some() {
        out.stopped = applied.stopped.clone();
    }
    for (pkg, result) in applied.results {
        let label = item_label_app(profile, &pkg);
        match result {
            ItemResult::Uninstalled
            | ItemResult::Disabled
            | ItemResult::DisabledFallback
            | ItemResult::UninstalledOnPhone => {
                out.applied.push(label);
            }
            ItemResult::AlreadyDone | ItemResult::NotPresent => out.already.push(label),
            ItemResult::WaitingOnPhone | ItemResult::SkippedOnPhone => out.on_phone.push(label),
            ItemResult::Rejected(r) => out.failed.push((label, r.message_es().to_string())),
            ItemResult::Protected(d) | ItemResult::Failed(d) => out.failed.push((label, d)),
        }
    }
}

fn absorb_tweaks(out: &mut OtaApplyOutcome, tweaks: crate::tweaks::TweakOutcome) {
    out.batches.extend(tweaks.batches.iter().copied());
    if tweaks.last_postcheck.is_some() {
        out.last_postcheck = tweaks.last_postcheck.clone();
    }
    if tweaks.stopped.is_some() {
        out.stopped = tweaks.stopped.clone();
    }
    for (tweak, result) in tweaks.results {
        let label = tweak.label_es();
        match result {
            TweakResult::Applied => out.applied.push(label),
            TweakResult::AlreadyDone => out.already.push(label),
            TweakResult::Rejected(r) => out.failed.push((label, r.message_es().to_string())),
            TweakResult::Failed(d) => out.failed.push((label, d)),
        }
    }
}

/// Vuelve a aplicar lo seleccionado. Apps por `apply_debloat_requests` (verificador, historial
/// antes de cada cambio, post-check por lote) y ajustes por `apply_tweaks`. El cortafuegos y
/// el bloqueo de red no se tocan aquí. Sin escrituras si la edición es de testers, el perfil
/// es de solo lectura o hay una alerta roja sin resolver.
pub fn apply_ota(
    adb: &Adb,
    ctx: &WriteContext,
    journal: &mut Journal,
    session: &str,
    selection: &OtaSelection,
    progress: &mut dyn FnMut(&Progress),
) -> io::Result<OtaApplyOutcome> {
    if !Edition::CURRENT.allows_writes() {
        return Ok(empty_apply(None));
    }
    if unresolved_alert(journal).is_some() {
        return Ok(empty_apply(None));
    }
    if let Some(reason) = check_device(adb, ctx.current.serial.as_str()) {
        return Ok(empty_apply(Some(reason)));
    }

    let report = match ota_recheck(adb, ctx.profile, ctx.current, None, journal) {
        Ok(r) => r,
        Err(AdbError::DeviceLost(_)) => return Ok(empty_apply(Some(StopReason::DeviceLost))),
        Err(e) => {
            let mut out = empty_apply(None);
            out.failed.push(("comprobación".into(), e.to_string()));
            return Ok(out);
        }
    };

    let wanted_pkgs: std::collections::BTreeSet<&str> =
        selection.packages.iter().map(String::as_str).collect();
    let wanted_tweaks: std::collections::BTreeSet<u64> =
        selection.tweak_ids.iter().copied().collect();

    let mut requests = Vec::new();
    let mut on_phone = Vec::new();
    for app in &report.apps {
        if !wanted_pkgs.contains(app.package.as_str()) {
            continue;
        }
        if ctx.profile.all_untouchable().contains(&app.package) {
            continue;
        }
        if app.action == Action::UninstallOnPhone {
            on_phone.push(item_label_app(ctx.profile, &app.package));
            continue;
        }
        requests.push(ChangeRequest {
            package: app.package.clone(),
            action: app.action,
        });
    }

    let mut by_step: BTreeMap<crate::session::StepId, Vec<Tweak>> = BTreeMap::new();
    let done = latest_done_tweaks(journal);
    for item in &report.tweaks {
        if !wanted_tweaks.contains(&item.id) {
            continue;
        }
        if is_reboot_tweak(&item.tweak) {
            continue;
        }
        let step = done
            .iter()
            .find(|e| e.id == item.id)
            .map(|e| e.step)
            .unwrap_or(crate::session::StepId::Debloat);
        by_step.entry(step).or_default().push(item.tweak.clone());
    }

    let mut out = empty_apply(None);
    out.on_phone = on_phone;

    if !requests.is_empty() {
        let applied = apply_debloat_requests(adb, ctx, journal, session, &requests, progress)?;
        absorb_debloat(&mut out, ctx.profile, applied);
        if out.stopped.is_some() {
            return Ok(out);
        }
    }

    for (step, tweaks) in by_step {
        let applied = apply_tweaks(adb, ctx, journal, session, step, &tweaks, progress)?;
        absorb_tweaks(&mut out, applied);
        if out.stopped.is_some() {
            return Ok(out);
        }
    }

    Ok(out)
}

/// Atajo para las pruebas y para saber si hay algo que ofrecer.
pub fn recheck_offers_card(r: &OtaRecheck) -> bool {
    r.build_changed.is_some() || !r.apps.is_empty() || !r.tweaks.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    use crate::adb::Adb;
    use crate::debloat::apply_debloat;
    use crate::journal::{
        ChangeEntry, ChangeStatus, Journal, RestoreEntry, TweakEntry, TweakStatus,
    };
    use crate::profiles::Namespace;
    use crate::runner::FakeRunner;
    use crate::session::{SessionStore, StepId};
    use crate::test_support::{
        a57_snapshot, bundled_profile, devices_ready, fixture_runner, fx, fx_in, key, vivo_profile,
        x500_snapshot, PhoneSim, SERIAL,
    };

    const FB: &str = "com.facebook.appmanager";
    const OMC: &str = "com.samsung.android.app.omcagent";
    const VHOME: &str = "com.vivo.vhome";
    const SYSTEMUI: &str = "com.android.systemui";
    const SESSION: &str = "20261224-100000";

    struct Env {
        profile: Profile,
        snap: Snapshot,
        sim: PhoneSim,
        store: SessionStore,
        _dir: tempfile::TempDir,
    }

    impl Env {
        fn a57() -> Env {
            let base: FakeRunner = fixture_runner(
                "a57",
                "samsung-oneui",
                &fx_in("a57", "getprop.txt"),
                true,
                &[],
            );
            base.on_ok(&key("pidof com.android.systemui"), "1234\n");
            base.on_ok(
                &format!("adb -s {SERIAL} devices -l"),
                &devices_ready(SERIAL),
            );
            let snap = a57_snapshot();
            let sim = PhoneSim::new(base, SERIAL, &snap.packages);
            let dir = tempfile::tempdir().unwrap();
            Env {
                profile: bundled_profile("samsung-oneui"),
                snap,
                sim,
                store: SessionStore::new(dir.path().to_path_buf()),
                _dir: dir,
            }
        }

        fn x500() -> Env {
            let base: FakeRunner =
                fixture_runner("x500", "vivo-originos7", &fx("getprop.txt"), true, &[]);
            base.on_ok(&key("pidof com.android.systemui"), "1234\n");
            base.on_ok(
                &format!("adb -s {SERIAL} devices -l"),
                &devices_ready(SERIAL),
            );
            let snap = x500_snapshot();
            let sim = PhoneSim::new(base, SERIAL, &snap.packages);
            let dir = tempfile::tempdir().unwrap();
            Env {
                profile: vivo_profile(),
                snap,
                sim,
                store: SessionStore::new(dir.path().to_path_buf()),
                _dir: dir,
            }
        }

        fn adb(&self) -> Adb<'_> {
            Adb::new(&self.sim, PathBuf::from("adb")).with_serial(SERIAL.to_string())
        }

        fn ctx(&self) -> WriteContext<'_> {
            WriteContext {
                profile: &self.profile,
                current: &self.snap,
                original: Some(&self.snap),
            }
        }

        fn journal(&self) -> Journal {
            Journal::open(&self.store, SERIAL).unwrap()
        }

        fn apply_debloat(&self, pkgs: &[&str]) {
            let selection: Vec<String> = pkgs.iter().map(|s| s.to_string()).collect();
            apply_debloat(
                &self.adb(),
                &self.ctx(),
                &mut self.journal(),
                SESSION,
                &selection,
                &mut |_| {},
            )
            .unwrap();
        }

        fn apply_tweak(&self, step: StepId, tweak: Tweak) {
            apply_tweaks(
                &self.adb(),
                &self.ctx(),
                &mut self.journal(),
                SESSION,
                step,
                &[tweak],
                &mut |_| {},
            )
            .unwrap();
        }

        fn recheck(&self) -> OtaRecheck {
            ota_recheck(
                &self.adb(),
                &self.profile,
                &self.snap,
                Some(&self.snap),
                &self.journal(),
            )
            .unwrap()
        }

        fn apply_ota(&self, packages: &[&str], tweak_ids: &[u64]) -> OtaApplyOutcome {
            apply_ota(
                &self.adb(),
                &self.ctx(),
                &mut self.journal(),
                SESSION,
                &OtaSelection {
                    packages: packages.iter().map(|s| s.to_string()).collect(),
                    tweak_ids: tweak_ids.to_vec(),
                },
                &mut |_| {},
            )
            .unwrap()
        }
    }

    fn enabled() -> PackageState {
        PackageState {
            installed: true,
            disabled: false,
        }
    }

    #[test]
    fn detects_disabled_app_that_came_back() {
        let env = Env::a57();
        env.apply_debloat(&[FB]);
        env.sim.set_state(FB, enabled());
        let r = env.recheck();
        assert_eq!(r.apps.len(), 1);
        assert_eq!(r.apps[0].package, FB);
        assert_eq!(r.apps[0].action, Action::Disable);
        assert!(env.sim.writes().iter().all(|w| !w.contains("enable")));
    }

    #[test]
    fn detects_user0_uninstall_that_came_back() {
        let env = Env::a57();
        env.apply_debloat(&[OMC]);
        env.sim.set_state(OMC, enabled());
        let r = env.recheck();
        assert_eq!(r.apps.len(), 1);
        assert_eq!(r.apps[0].package, OMC);
        assert_eq!(r.apps[0].action, Action::Uninstall);
    }

    #[test]
    fn detects_uninstall_on_phone_that_came_back() {
        let env = Env::x500();
        let mut journal = env.journal();
        journal
            .record_change(&ChangeEntry {
                id: 1,
                batch: 1,
                ts: "2026-12-24T10:00:00Z".into(),
                session: SESSION.into(),
                package: VHOME.into(),
                name: Some("Vivo Smart Remote IoT Hub".into()),
                action: Action::UninstallOnPhone,
                original: enabled(),
                status: ChangeStatus::Done {
                    after: PackageState {
                        installed: false,
                        disabled: false,
                    },
                    fallback: false,
                },
            })
            .unwrap();
        env.sim.set_state(VHOME, enabled());
        let r = env.recheck();
        assert!(r
            .apps
            .iter()
            .any(|a| a.package == VHOME && a.action == Action::UninstallOnPhone));
    }

    #[test]
    fn detects_returned_setting() {
        let env = Env::x500();
        let tweak = Tweak::Setting {
            namespace: Namespace::Global,
            key: "package_verifier_enable".into(),
            value: "0".into(),
        };
        env.apply_tweak(StepId::InstallerBypass, tweak.clone());
        env.sim
            .set_setting("global", "package_verifier_enable", Some("1"));
        let r = env.recheck();
        assert_eq!(r.tweaks.len(), 1);
        assert_eq!(r.tweaks[0].tweak, tweak);
        assert_eq!(r.tweaks[0].now, "1");
        assert_eq!(r.tweaks[0].target, "0");
    }

    #[test]
    fn ignores_change_the_user_restored() {
        let env = Env::a57();
        env.apply_debloat(&[FB]);
        let id = env.journal().changes()[0].id;
        let mut journal = env.journal();
        journal
            .record_restore(&RestoreEntry {
                of: id,
                ts: "2026-12-24T11:00:00Z".into(),
                ok: true,
                detail: String::new(),
            })
            .unwrap();
        env.sim.set_state(FB, enabled());
        let r = env.recheck();
        assert!(r.apps.is_empty(), "{:?}", r.apps);
    }

    #[test]
    fn ignores_apps_globbie_never_touched() {
        let env = Env::a57();
        env.sim.set_state(FB, enabled());
        let r = env.recheck();
        assert!(r.apps.is_empty());
        assert!(r.tweaks.is_empty());
    }

    #[test]
    fn firewall_goes_to_reboot_group_not_tweaks() {
        let env = Env::x500();
        env.apply_tweak(StepId::InstallerBypass, Tweak::Firewall);
        env.sim.set_firewall(false, &[]);
        let r = env.recheck();
        assert!(r.tweaks.is_empty(), "{:?}", r.tweaks);
        assert_eq!(r.reboot.len(), 1);
        assert_eq!(r.reboot[0].tweak, Tweak::Firewall);
    }

    #[test]
    fn failed_read_goes_to_unchecked() {
        let env = Env::x500();
        let tweak = Tweak::NotificationPermission {
            package: "com.example.missing.pkg".into(),
        };
        let mut journal = env.journal();
        journal
            .record_tweak(&TweakEntry {
                id: 1,
                batch: 1,
                ts: "2026-12-24T10:00:00Z".into(),
                session: SESSION.into(),
                step: StepId::Notifications,
                tweak,
                original: TweakState::Permission { granted: false },
                status: TweakStatus::Done,
            })
            .unwrap();
        let r = env.recheck();
        assert!(
            r.unchecked
                .iter()
                .any(|u| u.label.contains("com.example.missing.pkg") || u.label.contains("avisos")),
            "{:?}",
            r.unchecked
        );
        assert!(r.tweaks.is_empty());
    }

    #[test]
    fn untouchable_never_applicable() {
        let env = Env::a57();
        let mut journal = env.journal();
        journal
            .record_change(&ChangeEntry {
                id: 1,
                batch: 1,
                ts: "2026-12-24T10:00:00Z".into(),
                session: SESSION.into(),
                package: SYSTEMUI.into(),
                name: Some("System UI".into()),
                action: Action::Disable,
                original: enabled(),
                status: ChangeStatus::Done {
                    after: PackageState {
                        installed: true,
                        disabled: true,
                    },
                    fallback: false,
                },
            })
            .unwrap();
        env.sim.set_state(SYSTEMUI, enabled());
        let r = env.recheck();
        assert!(r.apps.iter().all(|a| a.package != SYSTEMUI));
        let before = env.sim.writes().len();
        let out = env.apply_ota(&[SYSTEMUI], &[]);
        assert!(out.applied.is_empty());
        assert_eq!(env.sim.writes().len(), before);
    }

    #[test]
    fn reapply_goes_through_verifier_and_journal() {
        let env = Env::a57();
        env.apply_debloat(&[FB]);
        env.sim.set_state(FB, enabled());
        let writes_before = env.sim.writes().len();
        let out = env.apply_ota(&[FB], &[]);
        assert_eq!(out.stopped, None);
        assert_eq!(out.applied.len(), 1);
        let writes = env.sim.writes();
        assert!(
            writes.len() > writes_before,
            "tenía que volver a desactivar: {writes:?}"
        );
        assert!(writes
            .iter()
            .any(|w| w.contains("disable-user") && w.contains(FB)));
        let journal = env.journal();
        let done: Vec<_> = journal
            .changes()
            .into_iter()
            .filter(|c| c.package == FB && matches!(c.status, ChangeStatus::Done { .. }))
            .collect();
        assert!(done.len() >= 2, "el nuevo cambio queda en el historial");
        assert!(
            env.sim
                .calls()
                .iter()
                .any(|c| c.contains("pidof com.android.systemui")),
            "post-check tras el lote"
        );
    }

    #[test]
    fn verifier_rejection_writes_nothing_for_that_app() {
        let env = Env::a57();
        let mut journal = env.journal();
        journal
            .record_change(&ChangeEntry {
                id: 1,
                batch: 1,
                ts: "2026-12-24T10:00:00Z".into(),
                session: SESSION.into(),
                package: "com.example.not.in.profile".into(),
                name: None,
                action: Action::Uninstall,
                original: enabled(),
                status: ChangeStatus::Done {
                    after: PackageState {
                        installed: false,
                        disabled: false,
                    },
                    fallback: false,
                },
            })
            .unwrap();
        env.sim.set_state("com.example.not.in.profile", enabled());
        let r = env.recheck();
        assert!(r
            .apps
            .iter()
            .any(|a| a.package == "com.example.not.in.profile"));
        let before = env.sim.writes();
        let out = env.apply_ota(&["com.example.not.in.profile"], &[]);
        assert!(out.applied.is_empty());
        assert!(!out.failed.is_empty(), "{out:?}");
        assert_eq!(env.sim.writes(), before);
    }

    #[test]
    fn unresolved_alert_blocks_reapply() {
        let env = Env::a57();
        env.apply_debloat(&[FB]);
        env.sim.set_state(FB, enabled());
        let mut journal = env.journal();
        journal
            .record_alert(&crate::journal::AlertEntry {
                batch: 1,
                ts: "2026-12-24T12:00:00Z".into(),
            })
            .unwrap();
        let r = env.recheck();
        assert!(r.alert.is_some());
        let before = env.sim.writes();
        let out = env.apply_ota(&[FB], &[]);
        assert!(out.applied.is_empty());
        assert_eq!(env.sim.writes(), before);
    }

    #[test]
    fn device_lost_stops_reapply() {
        let env = Env::a57();
        env.apply_debloat(&[FB]);
        env.sim.set_state(FB, enabled());
        env.sim.lose_on("logcat -d -b crash");
        let out = env.apply_ota(&[FB], &[]);
        assert_eq!(out.stopped, Some(StopReason::DeviceLost));
    }

    #[test]
    fn read_only_profile_writes_nothing_on_reapply() {
        let mut env = Env::a57();
        env.apply_debloat(&[FB]);
        env.sim.set_state(FB, enabled());
        env.profile.match_rules.models.clear();
        let before = env.sim.writes();
        let out = env.apply_ota(&[FB], &[]);
        assert!(out.applied.is_empty());
        assert_eq!(env.sim.writes(), before);
    }

    #[test]
    fn reapply_setting_goes_through_apply_tweaks() {
        let env = Env::x500();
        let tweak = Tweak::Setting {
            namespace: Namespace::Global,
            key: "package_verifier_enable".into(),
            value: "0".into(),
        };
        env.apply_tweak(StepId::InstallerBypass, tweak);
        env.sim
            .set_setting("global", "package_verifier_enable", Some("1"));
        let id = env.journal().tweaks()[0].id;
        let writes_before = env.sim.writes().len();
        let out = env.apply_ota(&[], &[id]);
        assert_eq!(out.stopped, None);
        assert_eq!(out.applied.len(), 1);
        let writes = env.sim.writes();
        assert!(writes.len() > writes_before);
        assert!(writes
            .iter()
            .any(|w| w.contains("settings put global package_verifier_enable 0")));
        assert!(env.journal().tweaks().len() >= 2);
    }

    #[test]
    fn apply_does_not_touch_firewall() {
        let env = Env::x500();
        env.apply_tweak(StepId::InstallerBypass, Tweak::Firewall);
        env.sim.set_firewall(false, &[]);
        let id = env.journal().tweaks()[0].id;
        let before = env.sim.writes();
        let out = env.apply_ota(&[], &[id]);
        assert!(out.applied.is_empty());
        assert_eq!(env.sim.writes(), before);
        assert!(!env.sim.firewall().0);
    }

    #[test]
    fn uninstall_on_phone_is_not_removed_from_pc() {
        let env = Env::x500();
        let mut journal = env.journal();
        journal
            .record_change(&ChangeEntry {
                id: 1,
                batch: 1,
                ts: "2026-12-24T10:00:00Z".into(),
                session: SESSION.into(),
                package: VHOME.into(),
                name: Some("Vivo Smart Remote IoT Hub".into()),
                action: Action::UninstallOnPhone,
                original: enabled(),
                status: ChangeStatus::Done {
                    after: PackageState {
                        installed: false,
                        disabled: false,
                    },
                    fallback: false,
                },
            })
            .unwrap();
        env.sim.set_state(VHOME, enabled());
        let before = env.sim.writes();
        let out = env.apply_ota(&[VHOME], &[]);
        assert!(!out.on_phone.is_empty());
        assert!(out.applied.is_empty());
        assert_eq!(env.sim.writes(), before);
    }

    #[test]
    fn recheck_sends_no_writes() {
        let env = Env::a57();
        env.apply_debloat(&[FB]);
        let writes = env.sim.writes();
        env.sim.set_state(FB, enabled());
        let _ = env.recheck();
        assert_eq!(env.sim.writes(), writes);
    }

    #[test]
    fn build_change_is_reported() {
        let env = Env::a57();
        let mut previous = env.snap.clone();
        previous.device.build_display = "OLD-BUILD".into();
        let r = ota_recheck(
            &env.adb(),
            &env.profile,
            &env.snap,
            Some(&previous),
            &env.journal(),
        )
        .unwrap();
        assert_eq!(
            r.build_changed,
            Some(("OLD-BUILD".into(), env.snap.device.build_display.clone()))
        );
    }

    #[cfg(feature = "testers")]
    #[test]
    fn read_only_ota_apply_sends_no_write() {
        let env = Env::a57();
        let mut journal = env.journal();
        journal
            .record_change(&ChangeEntry {
                id: 1,
                batch: 1,
                ts: "2026-12-24T10:00:00Z".into(),
                session: SESSION.into(),
                package: FB.into(),
                name: Some("Facebook App Manager".into()),
                action: Action::Disable,
                original: enabled(),
                status: ChangeStatus::Done {
                    after: PackageState {
                        installed: true,
                        disabled: true,
                    },
                    fallback: false,
                },
            })
            .unwrap();
        env.sim.set_state(FB, enabled());
        let before = env.sim.writes();
        let out = env.apply_ota(&[FB], &[]);
        assert!(out.applied.is_empty());
        assert_eq!(env.sim.writes(), before);
    }

    #[test]
    fn testers_or_principal_recheck_never_writes() {
        let env = Env::x500();
        let _ = env.recheck();
        assert!(env.sim.writes().is_empty());
    }

    #[test]
    fn background_data_recheck_uses_current_uid_and_never_touches_stale_uid() {
        let env = Env::a57();
        let pkg = "com.whatsapp";
        let old_uid = 10111;
        let new_uid = 10999;
        // La app se reinstaló y ahora tiene `new_uid`; `old_uid` ya puede ser otra app.
        env.sim.set_state(pkg, enabled());
        env.sim.set_info(pkg, new_uid, &[], false);
        env.sim.set_data_policy(old_uid, None);
        env.sim.set_data_policy(new_uid, None);

        let mut journal = env.journal();
        journal
            .record_tweak(&TweakEntry {
                id: 1,
                batch: 1,
                ts: "2026-12-24T10:00:00Z".into(),
                session: SESSION.into(),
                step: crate::session::StepId::Notifications,
                tweak: Tweak::BackgroundData {
                    package: pkg.into(),
                    uid: old_uid,
                },
                original: TweakState::BackgroundData {
                    policy: DataPolicy::Unset,
                },
                status: TweakStatus::Done,
            })
            .unwrap();

        let recheck = env.recheck();
        assert_eq!(recheck.tweaks.len(), 1);
        assert_eq!(
            recheck.tweaks[0].tweak,
            Tweak::BackgroundData {
                package: pkg.into(),
                uid: new_uid,
            }
        );

        #[cfg(not(feature = "testers"))]
        {
            let out = env.apply_ota(&[], &[1]);
            assert!(out.failed.is_empty(), "{:?}", out.failed);
            assert_eq!(out.applied.len(), 1);
            let writes = env.sim.writes();
            assert!(
                writes.iter().any(|w| w.contains(&new_uid.to_string())),
                "debe aplicar sobre el UID nuevo: {writes:?}"
            );
            assert!(
                !writes.iter().any(|w| w.contains(&old_uid.to_string())),
                "no debe tocar nunca el UID antiguo: {writes:?}"
            );
        }
    }

    #[test]
    fn skipped_on_phone_fallback_is_not_reported_as_returned() {
        let env = Env::x500();
        let pkg = "com.taobao.taobao";
        let disabled = PackageState {
            installed: true,
            disabled: true,
        };
        env.sim.set_state(pkg, disabled);
        let mut journal = env.journal();
        journal
            .record_change(&ChangeEntry {
                id: 1,
                batch: 1,
                ts: "2026-12-24T10:00:00Z".into(),
                session: SESSION.into(),
                package: pkg.into(),
                name: Some("Taobao".into()),
                action: Action::UninstallOnPhone,
                original: enabled(),
                status: ChangeStatus::Done {
                    after: disabled,
                    fallback: true,
                },
            })
            .unwrap();
        // Sigue desactivada: no debe dar falso positivo en «Comprobar tras actualizar».
        assert!(env.recheck().apps.is_empty());
        // Si una OTA la reactiva, entonces sí aparece.
        env.sim.set_state(pkg, enabled());
        assert_eq!(env.recheck().apps.len(), 1);
    }

    #[test]
    fn restoring_latest_pass_does_not_resurrect_older_done_entry() {
        let env = Env::a57();
        let disabled = PackageState {
            installed: true,
            disabled: true,
        };
        env.sim.set_state(FB, enabled());
        let mut journal = env.journal();
        for (id, batch) in [(1, 1), (2, 2)] {
            journal
                .record_change(&ChangeEntry {
                    id,
                    batch,
                    ts: "2026-12-24T10:00:00Z".into(),
                    session: SESSION.into(),
                    package: FB.into(),
                    name: Some("Facebook App Manager".into()),
                    action: Action::Disable,
                    original: enabled(),
                    status: ChangeStatus::Done {
                        after: disabled,
                        fallback: false,
                    },
                })
                .unwrap();
        }
        // El usuario restaura la última pasada (id 2): la entrada vieja (id 1) no debe resucitar.
        journal
            .record_restore(&crate::journal::RestoreEntry {
                of: 2,
                ts: "2026-12-24T11:00:00Z".into(),
                ok: true,
                detail: "Restaurada".into(),
            })
            .unwrap();
        assert!(env.recheck().apps.is_empty());
    }
}
