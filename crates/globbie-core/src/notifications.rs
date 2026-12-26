//! Paso 7: notificaciones. Saca de Doze y da permisos de segundo plano a las apps que tienen
//! que avisar aunque el móvil esté parado, y deja la lista de las «4 reglas manuales» del paso 8.

use std::collections::{BTreeMap, BTreeSet};
use std::io;

use serde::Serialize;

use crate::adb::{Adb, AdbError, AppOp, AppOpMode, APP_UIDS};
use crate::bypass::Gate;
use crate::catalog::Catalog;
use crate::debloat::Progress;
use crate::journal::{Journal, TweakStatus};
use crate::profiles::Profile;
use crate::safety::WriteContext;
use crate::session::StepId;
use crate::settings::Level;
use crate::snapshot::Snapshot;
use crate::tweaks::{
    apply_tweaks, chosen_in_settings, package_info, read_state, Tweak, TweakOutcome,
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NotifRow {
    pub package: String,
    pub name: Option<String>,
    pub preselected: bool,
    /// En la lista blanca de Doze (lo único que se puede ver sin preguntar al móvil).
    pub done: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NotifPlan {
    pub rows: Vec<NotifRow>,
    /// Apps instaladas por el usuario que se pueden añadir en cualquier nivel, sin las de `rows`.
    pub user_apps: Vec<NotifRow>,
    /// Apps del sistema que se pueden añadir, sin las de `rows`, los intocables ni las capas de
    /// recursos. Vacía en Novato.
    pub system_apps: Vec<NotifRow>,
    /// Permisos especiales que esta ROM no guarda por ADB: no se intentan.
    pub refused_ops: Vec<AppOp>,
}

/// Los cuatro ajustes básicos de una app, en el orden de `plan.md`. Son los que mira la puerta.
pub fn notif_tweaks(package: &str) -> [Tweak; 4] {
    let op = |op| Tweak::AppOp {
        package: package.to_string(),
        op,
        mode: AppOpMode::Allow,
    };
    [
        Tweak::DozeAllow {
            package: package.to_string(),
        },
        op(AppOp::RunInBackground),
        op(AppOp::RunAnyInBackground),
        op(AppOp::WakeLock),
    ]
}

/// ¿Es uno de los ajustes extra del paso 7 (no de los cuatro básicos)?
pub fn is_extra(t: &Tweak) -> bool {
    matches!(
        t,
        Tweak::NotificationPermission { .. }
            | Tweak::BackgroundData { .. }
            | Tweak::AppOp {
                op: AppOp::UseFullScreenIntent
                    | AppOp::ScheduleExactAlarm
                    | AppOp::AutoRevokePermissionsIfUnused,
                ..
            }
    )
}

/// Ajustes extra que tienen sentido en una app, según lo que ella misma pide (solo lecturas):
/// permiso de avisos, avisos a pantalla completa, alarmas exactas, no perder permisos por falta
/// de uso y datos en segundo plano. Si algo no se puede leer, no se intenta.
///
/// No hacen falta ni `am set-standby-bucket` (fuera de Doze, Android ya no limita la app por
/// uso) ni `cmd app_hibernation` (solo la despierta una vez; lo que la excluye es
/// `AUTO_REVOKE_PERMISSIONS_IF_UNUSED`).
fn extra_tweaks(adb: &Adb, ctx: &WriteContext, package: &str) -> Vec<Tweak> {
    let refused = &ctx.profile.settings.notif_appops_refused_by_rom;
    let Ok(Some(info)) = package_info(adb, package) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    // Con identidad compartida, el permiso también es de otras apps; fijado, no se puede cambiar.
    if !info.shared && matches!(info.notifications, Some((_, false))) {
        out.push(Tweak::NotificationPermission {
            package: package.to_string(),
        });
    }
    let asks = |p: &str| info.requested.contains(&format!("android.permission.{p}"));
    let ops = [
        (
            AppOp::UseFullScreenIntent,
            AppOpMode::Allow,
            asks("USE_FULL_SCREEN_INTENT"),
        ),
        (
            AppOp::ScheduleExactAlarm,
            AppOpMode::Allow,
            asks("SCHEDULE_EXACT_ALARM"),
        ),
        // Android no retira permisos a las apps del sistema.
        (
            AppOp::AutoRevokePermissionsIfUnused,
            AppOpMode::Ignore,
            !ctx.current.packages.system.contains(package),
        ),
    ];
    for (op, mode, wanted) in ops {
        // Van por identidad: con identidad compartida cambiarían también para otras apps.
        if wanted
            && !refused.contains(&op)
            && !info.shared
            && matches!(chosen_in_settings(adb, package, op), Ok(false))
        {
            out.push(Tweak::AppOp {
                package: package.to_string(),
                op,
                mode,
            });
        }
    }
    if APP_UIDS.contains(&info.uid) {
        out.push(Tweak::BackgroundData {
            package: package.to_string(),
            uid: info.uid,
        });
    }
    out
}

/// Nombre legible de los paquetes que Globbie conoce: listas del perfil y catálogo (que manda).
fn known_names<'a>(profile: &'a Profile, catalog: &'a Catalog) -> BTreeMap<&'a str, &'a str> {
    let debloat = &profile.debloat;
    let mut names = BTreeMap::new();
    for tier in [
        &debloat.tier_1_telemetry_and_active_cn_bloat,
        &debloat.tier_2_cn_plugins_and_setup_junk,
        &debloat.tier_3_optional_ask_user,
        &debloat.tier_4_keep_or_restrict_only,
    ] {
        for p in &tier.packages {
            if let Some(name) = &p.name {
                names.insert(p.package.as_str(), name.as_str());
            }
        }
    }
    for a in &catalog.optional {
        names.insert(a.package.as_str(), a.name.as_str());
    }
    for a in &catalog.google {
        names.insert(a.package.as_str(), a.name.as_str());
    }
    for a in &catalog.github {
        names.insert(a.package.as_str(), a.name.as_str());
    }
    names
}

/// Candidatos del perfil y apps del catálogo con `whitelist_pem`, solo los que están instalados
/// y activos ahora (el verificador rechazaría el resto). Aparte, las demás apps activas para que
/// el usuario elija: en Novato, solo las suyas. No toca el móvil.
pub fn plan_notifications(
    profile: &Profile,
    catalog: &Catalog,
    current: &Snapshot,
    level: Level,
) -> NotifPlan {
    let names = known_names(profile, catalog);
    let from_catalog = catalog
        .github
        .iter()
        .filter(|a| a.whitelist_pem)
        .map(|a| a.package.as_str())
        .chain(
            catalog
                .google
                .iter()
                .filter(|a| a.whitelist_pem)
                .map(|a| a.package.as_str()),
        );
    let candidates = profile
        .settings
        .default_pem_whitelist_candidates
        .iter()
        .map(String::as_str)
        .chain(from_catalog);

    let p = &current.packages;
    let row = |pkg: &str, preselected: bool| NotifRow {
        package: pkg.to_string(),
        name: names.get(pkg).map(|n| n.to_string()),
        preselected,
        done: current.deviceidle_whitelist.iter().any(|w| w == pkg),
    };
    let mut seen = BTreeSet::new();
    let rows = candidates
        .filter(|pkg| p.all.contains(*pkg) && !p.disabled.contains(*pkg) && seen.insert(*pkg))
        .map(|pkg| row(pkg, true))
        .collect();

    let system_allowed = level != Level::Novato;
    let untouchable = profile.all_untouchable();
    let (mut user_apps, mut system_apps) = (Vec::new(), Vec::new());
    // `all` y `disabled` están recién leídos; `system` es de la copia. Así, una app instalada
    // después de la copia (por ejemplo, en el paso 4) también sale, entre las del usuario.
    for pkg in p.all.difference(&p.disabled) {
        // Intocables y capas de recursos fuera de las dos listas, aunque `system` llegara corta.
        if seen.contains(pkg.as_str()) || untouchable.contains(pkg) || is_overlay(current, pkg) {
            continue;
        }
        if !p.system.contains(pkg) {
            user_apps.push(row(pkg, false));
        } else if system_allowed {
            system_apps.push(row(pkg, false));
        }
    }
    NotifPlan {
        rows,
        user_apps,
        system_apps,
        refused_ops: profile.settings.notif_appops_refused_by_rom.clone(),
    }
}

/// Capa de recursos (colores, iconos…): no tiene código, así que no hay nada que blindar.
fn is_overlay(current: &Snapshot, pkg: &str) -> bool {
    current
        .package_paths
        .get(pkg)
        .is_some_and(|path| path.contains("/overlay/"))
}

/// Aplica en el paso 7 los cuatro ajustes básicos de cada app y los extra que le sirvan.
pub fn apply_notifications(
    adb: &Adb,
    ctx: &WriteContext,
    journal: &mut Journal,
    session: &str,
    packages: &[String],
    progress: &mut dyn FnMut(&Progress),
) -> io::Result<TweakOutcome> {
    let tweaks: Vec<Tweak> = packages
        .iter()
        .flat_map(|p| {
            let extras = extra_tweaks(adb, ctx, p);
            notif_tweaks(p).into_iter().chain(extras)
        })
        .collect();
    apply_tweaks(
        adb,
        ctx,
        journal,
        session,
        StepId::Notifications,
        &tweaks,
        progress,
    )
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ManualRules {
    pub package: String,
    pub name: Option<String>,
}

/// Ajustes básicos del paso 7 anotados por paquete, sin los ya restaurados (ya no cuentan).
fn notif_entries(journal: &Journal) -> BTreeMap<String, Vec<(Tweak, TweakStatus)>> {
    let mut by_pkg: BTreeMap<String, Vec<(Tweak, TweakStatus)>> = BTreeMap::new();
    for e in journal.tweaks() {
        if e.step != StepId::Notifications || is_extra(&e.tweak) || journal.restored(e.id) {
            continue;
        }
        let package = match &e.tweak {
            Tweak::DozeAllow { package } | Tweak::AppOp { package, .. } => package.clone(),
            _ => continue,
        };
        by_pkg.entry(package).or_default().push((e.tweak, e.status));
    }
    by_pkg
}

/// Apps blindadas en el paso 7 para la lista de reglas manuales del paso 8: las que tienen
/// anotados como `Done` sus 4 ajustes. Lo que ya estaba hecho (`AlreadyDone`) no deja línea.
pub fn manual_rules(journal: &Journal) -> Vec<ManualRules> {
    notif_entries(journal)
        .into_iter()
        .filter(|(package, entries)| {
            notif_tweaks(package).iter().all(|t| {
                entries
                    .iter()
                    .any(|(e, st)| e == t && *st == TweakStatus::Done)
            })
        })
        .map(|(package, _)| ManualRules {
            package,
            name: None,
        })
        .collect()
}

/// Abierta si cada app tocada en el paso tiene sus 4 ajustes en el valor objetivo, leído de nuevo.
pub fn notifications_gate(adb: &Adb, journal: &Journal) -> Result<Gate, AdbError> {
    let mut reasons = Vec::new();
    for package in notif_entries(journal).into_keys() {
        // Una app que se quitó después del paso 7 ya no tiene nada que comprobar.
        if !adb.package_state(&package)?.installed {
            continue;
        }
        for t in notif_tweaks(&package) {
            match read_state(adb, &t) {
                Ok(state) if state == t.target() => {}
                Ok(_) => reasons.push(format!("Falta por aplicar: {}.", t.label_es())),
                Err(AdbError::DeviceLost(m)) => return Err(AdbError::DeviceLost(m)),
                Err(e) => reasons.push(format!("No se pudo comprobar: {}. {}", t.label_es(), e)),
            }
        }
    }
    Ok(Gate {
        open: reasons.is_empty(),
        reasons,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::parse_catalog;
    use crate::debloat::{apply_debloat, ItemResult};
    use crate::runner::FakeRunner;
    use crate::session::SessionStore;
    use crate::test_support::{
        devices_ready, fixture_runner, fx, key, vivo_profile, x500_snapshot, PhoneSim, SERIAL,
        VERB_DISABLE, VERB_UNINSTALL,
    };
    use crate::tweaks::TweakResult;
    use std::path::PathBuf;

    struct Env {
        profile: Profile,
        catalog: Catalog,
        snap: Snapshot,
        sim: PhoneSim,
        store: SessionStore,
        _dir: tempfile::TempDir,
    }

    impl Env {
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
            let mut profile = vivo_profile();
            // Como si la ROM los guardase: así se prueba el mecanismo para otros perfiles.
            profile.settings.notif_appops_refused_by_rom.clear();
            Env {
                catalog: parse_catalog(&profile.apps).unwrap(),
                profile,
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

        fn plan(&self, level: Level) -> NotifPlan {
            plan_notifications(&self.profile, &self.catalog, &self.snap, level)
        }
    }

    fn packages(plan: &NotifPlan) -> Vec<&str> {
        plan.rows.iter().map(|r| r.package.as_str()).collect()
    }

    #[test]
    fn vivo_candidates_installed_only() {
        let mut env = Env::x500();
        let plan = env.plan(Level::Novato);
        let pkgs = packages(&plan);
        for p in [
            "com.android.vending",
            "com.hamondev.shevery",
            "com.rosan.installer.x.revived",
        ] {
            assert!(pkgs.contains(&p), "falta {p}: {pkgs:?}");
        }
        // GMS viene desactivado de fábrica; WhatsApp está redactado en la copia.
        assert!(!pkgs.contains(&"com.google.android.gms"));
        assert!(!pkgs.contains(&"com.whatsapp"));
        assert!(plan.rows.iter().all(|r| r.preselected));
        // Sin repetidos (GMS está en el perfil y en el catálogo).
        let unique: BTreeSet<_> = pkgs.iter().collect();
        assert_eq!(unique.len(), pkgs.len());
        let shevery = plan
            .rows
            .iter()
            .find(|r| r.package == "com.hamondev.shevery")
            .unwrap();
        assert!(shevery
            .name
            .as_deref()
            .is_some_and(|n| n.starts_with("Shevery")));

        // Con GMS habilitado, aparece.
        env.snap.packages.disabled.remove("com.google.android.gms");
        assert!(packages(&env.plan(Level::Novato)).contains(&"com.google.android.gms"));
    }

    #[test]
    fn done_means_in_the_doze_whitelist() {
        let mut env = Env::x500();
        env.snap.deviceidle_whitelist = vec!["com.android.vending".into()];
        let plan = env.plan(Level::Novato);
        let done = |p: &str| plan.rows.iter().find(|r| r.package == p).unwrap().done;
        assert!(done("com.android.vending"));
        assert!(!done("com.hamondev.shevery"));
    }

    #[test]
    fn extra_apps_are_listed_by_user_and_system() {
        let mut env = Env::x500();
        // Instalada después de la copia: solo está en `all`, que se vuelve a leer del móvil.
        env.snap.packages.all.insert("com.example.nueva".into());
        env.snap.packages.disabled.insert("com.vivo.gallery".into());
        let plan = env.plan(Level::Intermedio);
        let has = |rows: &[NotifRow], p: &str| rows.iter().any(|r| r.package == p);

        for p in ["com.example.userapp062", "com.example.nueva"] {
            assert!(has(&plan.user_apps, p), "falta {p}");
            assert!(!has(&plan.system_apps, p), "{p} no es del sistema");
        }
        assert!(has(&plan.system_apps, "com.android.mms"));
        assert!(!has(&plan.user_apps, "com.android.mms"));
        // Ni intocables, ni desactivadas, ni capas de recursos.
        for p in [
            "com.android.systemui",
            "com.android.packageinstaller",
            "com.vivo.abe",
            "com.vivo.gallery",
            "com.juphoon.cloud.sdkoverlay",
        ] {
            assert!(!has(&plan.system_apps, p), "{p} no se ofrece");
            assert!(!has(&plan.user_apps, p), "{p} no se ofrece");
        }
        // Nada marcado de antemano ni repetido con las propuestas.
        for r in plan.user_apps.iter().chain(&plan.system_apps) {
            assert!(!r.preselected);
            assert!(!has(&plan.rows, &r.package), "{} repetida", r.package);
        }
        // Las que conoce el perfil llevan nombre.
        let share = plan
            .system_apps
            .iter()
            .find(|r| r.package == "com.vivo.easyshare")
            .unwrap();
        assert_eq!(share.name.as_deref(), Some("EasyShare"));
    }

    #[test]
    fn untouchable_is_never_offered_even_if_not_listed_as_system() {
        let mut env = Env::x500();
        assert!(env.snap.packages.all.contains("com.vivo.abe"));
        // Si la lista de apps del sistema llegara incompleta, un intocable no debe colarse
        // como app del usuario.
        env.snap.packages.system.remove("com.vivo.abe");
        for level in [Level::Novato, Level::Intermedio, Level::Avanzado] {
            let plan = env.plan(level);
            let offered = plan.user_apps.iter().chain(&plan.system_apps);
            assert!(
                !offered.into_iter().any(|r| r.package == "com.vivo.abe"),
                "{level:?}"
            );
        }
    }

    #[test]
    fn novato_can_only_add_user_apps() {
        let env = Env::x500();
        let novato = env.plan(Level::Novato);
        let avanzado = env.plan(Level::Avanzado);
        assert!(!novato.user_apps.is_empty());
        assert_eq!(novato.user_apps, avanzado.user_apps);
        assert!(novato.system_apps.is_empty());
        assert!(!avanzado.system_apps.is_empty());
    }

    #[test]
    fn notif_tweaks_order() {
        let t = notif_tweaks("a.b");
        let op = |op| Tweak::AppOp {
            package: "a.b".into(),
            op,
            mode: AppOpMode::Allow,
        };
        assert_eq!(
            t,
            [
                Tweak::DozeAllow {
                    package: "a.b".into()
                },
                op(AppOp::RunInBackground),
                op(AppOp::RunAnyInBackground),
                op(AppOp::WakeLock),
            ]
        );
    }

    #[test]
    fn apply_and_gate() {
        let env = Env::x500();
        let shevery = "com.hamondev.shevery".to_string();
        let mut journal = env.journal();
        // Sin nada anotado no hay nada que comprobar.
        assert!(notifications_gate(&env.adb(), &journal).unwrap().open);

        let out = apply_notifications(
            &env.adb(),
            &env.ctx(),
            &mut journal,
            "20261214-170000",
            std::slice::from_ref(&shevery),
            &mut |_| {},
        )
        .unwrap();
        assert_eq!(out.stopped, None);
        assert_eq!(out.results.len(), 4);
        for t in notif_tweaks(&shevery) {
            let r = out.results.iter().find(|(x, _)| *x == t).unwrap();
            assert_eq!(r.1, TweakResult::Applied, "{t:?}");
        }
        let gate = notifications_gate(&env.adb(), &journal).unwrap();
        assert_eq!(gate.reasons, Vec::<String>::new());
        assert!(gate.open);
        assert_eq!(
            manual_rules(&journal),
            vec![ManualRules {
                package: shevery.clone(),
                name: None
            }]
        );

        // Si el móvil pierde un permiso, la puerta se cierra.
        env.sim.set_appop(&shevery, "WAKE_LOCK", "default");
        let gate = notifications_gate(&env.adb(), &journal).unwrap();
        assert!(!gate.open);
        assert_eq!(gate.reasons.len(), 1);
    }

    const ALL_ASKED: [&str; 3] = [
        "POST_NOTIFICATIONS",
        "USE_FULL_SCREEN_INTENT",
        "SCHEDULE_EXACT_ALARM",
    ];

    fn shield(env: &Env, pkg: &str) -> TweakOutcome {
        apply_notifications(
            &env.adb(),
            &env.ctx(),
            &mut env.journal(),
            "20261222-020000",
            &[pkg.to_string()],
            &mut |_| {},
        )
        .unwrap()
    }

    #[test]
    fn extras_are_applied_recorded_and_restored() {
        let env = Env::x500();
        let pkg = "com.hamondev.shevery";
        env.sim.set_info(pkg, 10425, &ALL_ASKED, false);
        env.sim.set_data_policy(10425, Some(false));
        let out = shield(&env, pkg);
        assert_eq!(out.stopped, None);
        assert_eq!(out.results.len(), 9);
        assert!(
            out.results.iter().all(|(_, r)| *r == TweakResult::Applied),
            "{:?}",
            out.results
        );
        let writes = env.sim.writes();
        for w in [
            format!("pm grant --user 0 {pkg} android.permission.POST_NOTIFICATIONS"),
            format!("cmd appops set --uid {pkg} USE_FULL_SCREEN_INTENT allow"),
            format!("cmd appops set --uid {pkg} SCHEDULE_EXACT_ALARM allow"),
            format!("cmd appops set --uid {pkg} AUTO_REVOKE_PERMISSIONS_IF_UNUSED ignore"),
            "cmd netpolicy add restrict-background-whitelist 10425".to_string(),
        ] {
            assert!(writes.contains(&w), "falta {w}: {writes:?}");
        }
        // La segunda vez no escribe nada.
        let again = shield(&env, pkg);
        assert!(again
            .results
            .iter()
            .all(|(_, r)| *r == TweakResult::AlreadyDone));
        assert_eq!(env.sim.writes().len(), writes.len());

        // Restaurar devuelve lo que había, también el «no» del ahorro de datos.
        let r = crate::restore::restore(
            &env.adb(),
            &env.profile,
            &env.snap,
            &mut env.journal(),
            crate::restore::RestoreTarget::All,
            Default::default(),
        )
        .unwrap();
        assert!(r.failed.is_empty(), "{:?}", r.failed);
        let after = env.sim.writes()[writes.len()..].to_vec();
        for w in [
            format!("pm revoke --user 0 {pkg} android.permission.POST_NOTIFICATIONS"),
            format!("cmd appops set --uid {pkg} SCHEDULE_EXACT_ALARM default"),
            format!("cmd appops set --uid {pkg} AUTO_REVOKE_PERMISSIONS_IF_UNUSED default"),
            "cmd netpolicy add restrict-background-blacklist 10425".to_string(),
        ] {
            assert!(after.contains(&w), "falta {w}: {after:?}");
        }
    }

    #[test]
    fn a_shared_identity_keeps_its_special_permissions() {
        let env = Env::x500();
        let pkg = "com.hamondev.shevery";
        env.sim.set_info(pkg, 10425, &ALL_ASKED, false);
        env.sim.share_identity(pkg);
        let out = shield(&env, pkg);
        // Los cuatro básicos y los datos en segundo plano; nada que cambie permisos de otras apps.
        assert_eq!(out.results.len(), 5, "{:?}", out.results);
        assert!(env
            .sim
            .writes()
            .iter()
            .all(|w| !w.contains("--uid") && !w.contains("pm grant")));
    }

    /// Prueba real del 22 dic: OriginOS 7 no guardó el permiso y el usuario lo activa a mano.
    #[test]
    fn restoring_a_permission_that_was_never_saved_keeps_the_users_choice() {
        let env = Env::x500();
        let pkg = "com.hamondev.shevery";
        env.sim.set_info(pkg, 10425, &ALL_ASKED, true);
        env.sim.swallow_write(&format!(
            "cmd appops set --uid {pkg} USE_FULL_SCREEN_INTENT allow"
        ));
        let out = shield(&env, pkg);
        assert_eq!(
            out.results
                .iter()
                .filter(|(_, r)| matches!(r, TweakResult::Failed(_)))
                .count(),
            1
        );
        env.sim.set_uid_mode(pkg, "USE_FULL_SCREEN_INTENT", "allow");
        let n = env.sim.writes().len();
        let r = crate::restore::restore(
            &env.adb(),
            &env.profile,
            &env.snap,
            &mut env.journal(),
            crate::restore::RestoreTarget::All,
            Default::default(),
        )
        .unwrap();
        assert!(r.failed.is_empty(), "{:?}", r.failed);
        let after = env.sim.writes()[n..].to_vec();
        assert!(
            after.iter().all(|w| !w.contains("USE_FULL_SCREEN_INTENT")),
            "{after:?}"
        );
        assert!(after
            .iter()
            .any(|w| w.contains("--uid") && w.contains("SCHEDULE_EXACT_ALARM default")));
    }

    /// Vivo real, 22 dic: ni por paquete ni con `--uid`; el perfil de fábrica no los intenta.
    #[test]
    fn permissions_the_rom_ignores_are_not_tried() {
        let mut env = Env::x500();
        env.profile = vivo_profile();
        let pkg = "com.hamondev.shevery";
        env.sim.set_info(pkg, 10425, &ALL_ASKED, false);
        assert_eq!(env.plan(Level::Novato).refused_ops.len(), 3);
        let out = shield(&env, pkg);
        // Los cuatro básicos, el permiso de avisos y los datos en segundo plano.
        assert_eq!(out.results.len(), 6, "{:?}", out.results);
        assert!(env.sim.writes().iter().all(|w| !w.contains("--uid")));
    }

    #[test]
    fn extras_only_when_the_app_asks_for_them() {
        let env = Env::x500();
        let pkg = "com.hamondev.shevery";
        env.sim.set_info(pkg, 1000, &[], false);
        // Ni permisos que no pide ni el UID del sistema: solo queda no perder permisos.
        let out = shield(&env, pkg);
        assert_eq!(out.results.len(), 5);
        assert!(env
            .sim
            .writes()
            .iter()
            .all(|w| !w.contains("netpolicy") && !w.contains("pm grant")));
    }

    #[test]
    fn a_refused_extra_does_not_close_the_gate() {
        let env = Env::x500();
        let pkg = "com.hamondev.shevery";
        env.sim.set_info(pkg, 10425, &ALL_ASKED, true);
        env.sim
            .swallow_write("cmd netpolicy add restrict-background-whitelist 10425");
        let out = shield(&env, pkg);
        assert_eq!(
            out.results
                .iter()
                .filter(|(t, r)| is_extra(t) && matches!(r, TweakResult::Failed(_)))
                .count(),
            1
        );
        let journal = env.journal();
        assert!(notifications_gate(&env.adb(), &journal).unwrap().open);
        assert_eq!(manual_rules(&journal).len(), 1);
    }

    #[test]
    fn restoring_never_touches_the_uid_of_a_reinstalled_app() {
        let env = Env::x500();
        let pkg = "com.hamondev.shevery";
        env.sim.set_info(pkg, 10425, &[], true);
        shield(&env, pkg);
        // Se reinstala con otro UID, y el antiguo pasa a otra app.
        env.sim.set_info(pkg, 10600, &[], true);
        let n = env.sim.writes().len();
        let r = crate::restore::restore(
            &env.adb(),
            &env.profile,
            &env.snap,
            &mut env.journal(),
            crate::restore::RestoreTarget::All,
            Default::default(),
        )
        .unwrap();
        assert!(r.failed.is_empty(), "{:?}", r.failed);
        assert!(env.sim.writes()[n..]
            .iter()
            .all(|w| !w.contains("netpolicy")));
    }

    #[test]
    fn an_app_uninstalled_after_step_7_does_not_break_the_gate() {
        let env = Env::x500();
        let shevery = "com.hamondev.shevery".to_string();
        let mut journal = env.journal();
        apply_notifications(
            &env.adb(),
            &env.ctx(),
            &mut journal,
            "20261214-170000",
            std::slice::from_ref(&shevery),
            &mut |_| {},
        )
        .unwrap();
        // El usuario quita Shevery después: ya no hay nada que comprobar de ella.
        env.sim.set_state(
            &shevery,
            crate::adb::PackageState {
                installed: false,
                disabled: false,
            },
        );
        let gate = notifications_gate(&env.adb(), &journal).unwrap();
        assert!(gate.open, "{:?}", gate.reasons);
    }

    #[test]
    fn one_of_four_done_is_not_a_manual_rule() {
        let env = Env::x500();
        let shevery = "com.hamondev.shevery".to_string();
        // Los tres permisos ya estaban: solo Doze deja línea `Done` en el historial.
        for op in ["RUN_IN_BACKGROUND", "RUN_ANY_IN_BACKGROUND", "WAKE_LOCK"] {
            env.sim.set_appop(&shevery, op, "allow");
        }
        let mut journal = env.journal();
        let out = apply_notifications(
            &env.adb(),
            &env.ctx(),
            &mut journal,
            "20261214-170000",
            std::slice::from_ref(&shevery),
            &mut |_| {},
        )
        .unwrap();
        assert_eq!(journal.tweaks().len(), 1);
        assert_eq!(
            out.results
                .iter()
                .filter(|(_, r)| *r == TweakResult::AlreadyDone)
                .count(),
            3
        );
        assert!(manual_rules(&journal).is_empty());
        // La puerta sí está abierta: los 4 ajustes están en su valor.
        assert!(notifications_gate(&env.adb(), &journal).unwrap().open);
    }

    #[test]
    fn restored_lines_do_not_keep_the_gate_closed() {
        let env = Env::x500();
        let shevery = "com.hamondev.shevery".to_string();
        let mut journal = env.journal();
        apply_notifications(
            &env.adb(),
            &env.ctx(),
            &mut journal,
            "20261214-170000",
            std::slice::from_ref(&shevery),
            &mut |_| {},
        )
        .unwrap();
        // Se restauran los 4 ajustes: el móvil vuelve a su valor y el historial lo dice.
        env.sim.set_appop(&shevery, "RUN_IN_BACKGROUND", "default");
        env.sim
            .set_appop(&shevery, "RUN_ANY_IN_BACKGROUND", "default");
        env.sim.set_appop(&shevery, "WAKE_LOCK", "default");
        for e in journal.tweaks() {
            journal
                .record_restore(&crate::journal::RestoreEntry {
                    of: e.id,
                    ts: String::new(),
                    ok: true,
                    detail: String::new(),
                })
                .unwrap();
        }
        assert!(notifications_gate(&env.adb(), &journal).unwrap().open);
        assert!(manual_rules(&journal).is_empty());
    }

    #[test]
    fn failed_tweak_is_not_a_manual_rule() {
        let env = Env::x500();
        let shevery = "com.hamondev.shevery".to_string();
        env.sim
            .swallow_write(&format!("cmd appops set {shevery} WAKE_LOCK allow"));
        let mut journal = env.journal();
        apply_notifications(
            &env.adb(),
            &env.ctx(),
            &mut journal,
            "20261214-170000",
            std::slice::from_ref(&shevery),
            &mut |_| {},
        )
        .unwrap();
        assert!(manual_rules(&journal).is_empty());
        assert!(!notifications_gate(&env.adb(), &journal).unwrap().open);
    }

    fn protected_env() -> Env {
        let mut env = Env::x500();
        // Como si la ROM aceptase capa 3: así se prueba el mecanismo para otros perfiles.
        env.profile.settings.layer3_appops_refused_by_rom.clear();
        for p in ["com.vivo.globalsearch", "com.vivo.magazine"] {
            env.sim.refuse(
                p,
                VERB_UNINSTALL,
                "Failure [DELETE_FAILED_INTERNAL_ERROR]\n",
            );
            env.sim
                .refuse(p, VERB_DISABLE, "Exception: no root permission\n");
        }
        env
    }

    fn debloat(env: &Env, selection: &[&str]) -> crate::debloat::ApplyOutcome {
        let sel: Vec<String> = selection.iter().map(|s| s.to_string()).collect();
        let mut journal = env.journal();
        apply_debloat(
            &env.adb(),
            &env.ctx(),
            &mut journal,
            "20261214-170000",
            &sel,
            &mut |_| {},
        )
        .unwrap()
    }

    #[test]
    fn layer3_on_protected() {
        let env = protected_env();
        let out = debloat(&env, &["com.vivo.globalsearch"]);
        assert!(
            matches!(out.results[0].1, ItemResult::Protected(_)),
            "{:?}",
            out.results
        );
        let l3 = out.layer3.expect("capa 3");
        assert_eq!(l3.stopped, None);
        assert_eq!(l3.results.len(), 2);
        assert!(l3.results.iter().all(|(_, r)| *r == TweakResult::Applied));
        let entries = env.journal().tweaks();
        assert_eq!(entries.len(), 2);
        assert!(entries.iter().all(|e| e.step == StepId::Debloat
            && matches!(
                &e.tweak,
                Tweak::AppOp { package, mode: AppOpMode::Ignore, .. }
                    if package == "com.vivo.globalsearch"
            )));
        assert_eq!(
            entries
                .iter()
                .map(|e| e.original.clone())
                .collect::<Vec<_>>(),
            vec![
                crate::tweaks::TweakState::AppOp {
                    mode: "default".into()
                };
                2
            ]
        );
    }

    #[test]
    fn layer3_skips_ops_refused_by_originos7() {
        // Con el perfil real de Vivo, OriginOS 7 ignora ambos appops de capa 3: no se intentan,
        // no dejan `TweakStatus::Failed` en el historial y `layer3` queda en `None`.
        let env = Env::x500();
        env.sim.refuse(
            "com.vivo.globalsearch",
            VERB_UNINSTALL,
            "Failure [DELETE_FAILED_INTERNAL_ERROR]\n",
        );
        env.sim.refuse(
            "com.vivo.globalsearch",
            VERB_DISABLE,
            "Exception: no root permission\n",
        );
        let out = debloat(&env, &["com.vivo.globalsearch"]);
        assert!(matches!(out.results[0].1, ItemResult::Protected(_)));
        assert!(out.layer3.is_none());
        assert_eq!(out.stopped, None);
        assert!(
            env.sim.writes().iter().all(|w| !w.contains("appops")),
            "{:?}",
            env.sim.writes()
        );
        assert!(env.journal().tweaks().is_empty());
    }

    #[test]
    fn layer3_skips_only_the_refused_op() {
        let mut env = protected_env();
        env.profile.settings.layer3_appops_refused_by_rom = vec![AppOp::RunInBackground];
        let out = debloat(&env, &["com.vivo.globalsearch"]);
        let l3 = out.layer3.expect("solo queda la otra op");
        assert_eq!(l3.results.len(), 1);
        assert!(matches!(
            &l3.results[0],
            (
                Tweak::AppOp {
                    package,
                    op: AppOp::RunAnyInBackground,
                    mode: AppOpMode::Ignore,
                },
                TweakResult::Applied,
            ) if package == "com.vivo.globalsearch"
        ));
        assert!(env
            .sim
            .writes()
            .iter()
            .all(|w| !w.contains("RUN_IN_BACKGROUND")));
    }

    #[test]
    fn layer3_device_lost_is_lifted_to_the_outcome() {
        let env = protected_env();
        // Uninstall y disable llegan; el móvil se pierde con la primera orden de la capa 3.
        env.sim.lose_after_writes(3);
        let out = debloat(&env, &["com.vivo.globalsearch"]);
        assert!(matches!(out.results[0].1, ItemResult::Protected(_)));
        assert_eq!(out.stopped, Some(crate::debloat::StopReason::DeviceLost));
        let l3 = out.layer3.expect("capa 3 completa");
        assert_eq!(l3.stopped, out.stopped);
        assert_eq!(out.batches.len(), 2);
    }

    #[test]
    fn layer3_journal_failure_is_lifted_and_keeps_results() {
        let env = protected_env();
        let path = env.store.journal_path(SERIAL);
        env.sim.before_write(move |w| {
            if w.contains("appops") && path.is_file() {
                std::fs::remove_file(&path).unwrap();
                std::fs::create_dir(&path).unwrap();
            }
        });
        let out = debloat(&env, &["com.vivo.globalsearch"]);
        assert!(
            matches!(
                out.stopped,
                Some(crate::debloat::StopReason::JournalFailed(_))
            ),
            "{:?}",
            out.stopped
        );
        // Lo ya hecho en la limpieza no se pierde.
        assert!(matches!(out.results[0].1, ItemResult::Protected(_)));
        assert!(out.layer3.is_some());
    }

    #[test]
    fn no_layer3_without_protected() {
        let mut env = Env::x500();
        // Como si la ROM aceptase capa 3: si no, en Vivo la capa 3 nunca sale y no se prueba nada.
        env.profile.settings.layer3_appops_refused_by_rom.clear();
        let out = debloat(&env, &["com.vivo.magazine"]);
        assert!(matches!(out.results[0].1, ItemResult::Uninstalled));
        assert!(out.layer3.is_none());
    }

    #[test]
    fn untouchable_never_reaches_layer3() {
        let env = protected_env();
        let untouchable = env
            .profile
            .all_untouchable()
            .into_iter()
            .find(|p| env.snap.packages.all.contains(p))
            .unwrap()
            .to_string();
        env.sim.refuse(&untouchable, VERB_UNINSTALL, "Failure\n");
        env.sim.refuse(&untouchable, VERB_DISABLE, "Failure\n");
        let out = debloat(&env, &[&untouchable, "com.vivo.globalsearch"]);
        assert!(matches!(
            out.results
                .iter()
                .find(|(p, _)| *p == untouchable)
                .unwrap()
                .1,
            ItemResult::Rejected(_)
        ));
        let l3 = out.layer3.expect("capa 3 de globalsearch");
        assert!(l3.results.iter().all(|(t, _)| matches!(
            t,
            Tweak::AppOp { package, .. } if package == "com.vivo.globalsearch"
        )));
        assert!(env
            .sim
            .writes()
            .iter()
            .all(|w| !(w.contains("appops") && w.contains(&untouchable))));
    }

    #[test]
    fn no_layer3_when_cleanup_stopped() {
        let env = protected_env();
        // La limpieza se para al perder el móvil tras la primera orden.
        env.sim.lose_after_writes(1);
        let out = debloat(&env, &["com.vivo.globalsearch", "com.vivo.magazine"]);
        assert!(out.stopped.is_some());
        assert!(out.layer3.is_none());
    }
}
