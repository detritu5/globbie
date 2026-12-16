//! Paso 5: quitar el bloqueo del instalador. Los ajustes del verificador de paquetes, el
//! congelado del filtro de instalación de Vivo (`com.vivo.appfilter`, solo `pm disable-user`) y
//! el «blindaje» de InstallerX Revived para que el ahorro de batería no lo mate.
//!
//! Lo que la capa del fabricante no deja hacer sin root (`refused_by_rom` en el perfil, visto en
//! un móvil real) se enseña como «no se puede» y no se intenta. En su lugar el perfil trae guías
//! (`installer_bypass_guides`) que la app pide confirmar antes de seguir.

use std::io;

use serde::Serialize;

use crate::adb::{Adb, AdbError, AppOp, AppOpMode, WriteCommand};
use crate::debloat::{apply_debloat, ApplyOutcome, ItemStatus, Progress};
use crate::journal::Journal;
use crate::profiles::{Profile, SettingFlag};
use crate::safety::{
    postcheck, precheck, precheck_tweak, Action, ChangeRequest, Rejection, WriteContext,
};
use crate::session::StepId;
use crate::snapshot::{SettingValue, Snapshot};
use crate::tweaks::{apply_tweaks, Tweak, TweakOutcome};

/// El instalador que sustituye al de Vivo una vez congelado el filtro.
pub const INSTALLERX: &str = "com.rosan.installer.x.revived";
/// El instalador del sistema: no se toca nunca, solo se comprueba que sigue ahí.
const PACKAGE_INSTALLER: &str = "com.android.packageinstaller";

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", content = "detail", rename_all = "snake_case")]
pub enum BypassItem {
    Flag(SettingFlag),
    Freeze { package: String },
    Shield { package: String },
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BypassPlan {
    pub items: Vec<(BypassItem, ItemStatus)>,
    /// `false` si el perfil no tiene nada que hacer en este paso (Samsung).
    pub needed: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BypassOutcome {
    pub tweaks: TweakOutcome,
    pub freeze: Option<ApplyOutcome>,
}

/// Puerta del paso: si está abierta se puede seguir; si no, los motivos en español.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Gate {
    pub open: bool,
    pub reasons: Vec<String>,
}

fn flag_tweak(f: &SettingFlag) -> Tweak {
    Tweak::Setting {
        namespace: f.namespace,
        key: f.key.clone(),
        value: f.target_value.clone(),
    }
}

/// Doze y los dos permisos de segundo plano de InstallerX Revived, en este orden.
fn shield_tweaks() -> [Tweak; 3] {
    let package = INSTALLERX.to_string();
    [
        Tweak::DozeAllow {
            package: package.clone(),
        },
        Tweak::AppOp {
            package: package.clone(),
            op: AppOp::RunInBackground,
            mode: AppOpMode::Allow,
        },
        Tweak::AppOp {
            package,
            op: AppOp::RunAnyInBackground,
            mode: AppOpMode::Allow,
        },
    ]
}

fn freeze_request(package: &str) -> ChangeRequest {
    ChangeRequest {
        package: package.to_string(),
        action: Action::Disable,
    }
}

fn tweak_status(ctx: &WriteContext, t: &Tweak, done: bool) -> ItemStatus {
    if done {
        return ItemStatus::AlreadyDone;
    }
    match precheck_tweak(ctx, t, StepId::InstallerBypass) {
        Ok(()) => ItemStatus::Proposed { selected: true },
        Err(r) => ItemStatus::Blocked(r),
    }
}

/// Los ajustes del verificador que el móvil sí guarda (los demás ni se intentan).
fn usable_flags(profile: &Profile) -> impl Iterator<Item = &SettingFlag> {
    profile
        .settings
        .installer_bypass_flags
        .iter()
        .filter(|f| !f.refused_by_rom)
}

/// Qué haría el paso con la copia actual. No toca el móvil.
pub fn plan_bypass(ctx: &WriteContext) -> BypassPlan {
    let settings = &ctx.profile.settings;
    let needed = ctx.profile.has_installer_step();
    let mut items = Vec::new();
    if !needed {
        return BypassPlan { items, needed };
    }
    let pkgs = &ctx.current.packages;

    for f in &settings.installer_bypass_flags {
        let done = ctx.current.settings.iter().any(|s| {
            s.namespace == f.namespace
                && s.key == f.key
                && s.value == SettingValue::Value(f.target_value.clone())
        });
        let status = if f.refused_by_rom && !done {
            ItemStatus::Blocked(Rejection::RefusedByRom)
        } else {
            tweak_status(ctx, &flag_tweak(f), done)
        };
        items.push((BypassItem::Flag(f.clone()), status));
    }

    if let Some(spec) = &settings.vivo_appfilter_freeze {
        let status = if !pkgs.all.contains(&spec.package) {
            ItemStatus::NotPresent
        } else if pkgs.disabled.contains(&spec.package) {
            ItemStatus::AlreadyDone
        } else if spec.refused_by_rom {
            ItemStatus::Blocked(Rejection::RefusedByRom)
        } else {
            let req = freeze_request(&spec.package);
            match precheck(ctx, &req, std::slice::from_ref(&req)) {
                Ok(()) => ItemStatus::Proposed { selected: true },
                Err(r) => ItemStatus::Blocked(r),
            }
        };
        items.push((
            BypassItem::Freeze {
                package: spec.package.clone(),
            },
            status,
        ));
    }

    let installed = pkgs.all.contains(INSTALLERX);
    for t in shield_tweaks() {
        let status = if installed {
            let whitelisted = matches!(&t, Tweak::DozeAllow { package }
                if ctx.current.deviceidle_whitelist.contains(package));
            tweak_status(ctx, &t, whitelisted)
        } else {
            ItemStatus::NotPresent
        };
        items.push((
            BypassItem::Shield {
                package: INSTALLERX.to_string(),
            },
            status,
        ));
    }
    BypassPlan { items, needed }
}

fn empty_outcome() -> TweakOutcome {
    TweakOutcome {
        results: Vec::new(),
        batches: Vec::new(),
        stopped: None,
        last_postcheck: None,
    }
}

fn merge(into: &mut TweakOutcome, next: TweakOutcome) {
    into.results.extend(next.results);
    into.batches.extend(next.batches);
    into.stopped = next.stopped;
    if next.last_postcheck.is_some() {
        into.last_postcheck = next.last_postcheck;
    }
}

/// Hace el paso 5 en el orden de `plan.md` (fase 2): ajustes del verificador, congelar el
/// filtro de Vivo y blindar InstallerX Revived. Sin InstallerX instalado no hace nada (la puerta
/// lo explica). Si una fase se para (alerta roja, móvil perdido…) no sigue con la siguiente.
pub fn apply_bypass(
    adb: &Adb,
    ctx: &WriteContext,
    journal: &mut Journal,
    session: &str,
    progress: &mut dyn FnMut(&Progress),
) -> io::Result<BypassOutcome> {
    let settings = &ctx.profile.settings;
    let mut out = BypassOutcome {
        tweaks: empty_outcome(),
        freeze: None,
    };
    if !ctx.profile.has_installer_step() || !ctx.current.packages.all.contains(INSTALLERX) {
        return Ok(out);
    }
    let step = StepId::InstallerBypass;

    // 2. Ajustes del verificador de paquetes.
    let flags: Vec<Tweak> = usable_flags(ctx.profile).map(flag_tweak).collect();
    if !flags.is_empty() {
        out.tweaks = apply_tweaks(adb, ctx, journal, session, step, &flags, progress)?;
        if out.tweaks.stopped.is_some() {
            return Ok(out);
        }
    }

    // 3. Parar y congelar el filtro de instalación (solo `pm disable-user`, nunca `uninstall`).
    if let Some(spec) = settings
        .vivo_appfilter_freeze
        .as_ref()
        .filter(|s| !s.refused_by_rom)
    {
        let pkg = spec.package.as_str();
        let pkgs = &ctx.current.packages;
        let req = freeze_request(pkg);
        if pkgs.all.contains(pkg)
            && !pkgs.disabled.contains(pkg)
            && precheck(ctx, &req, std::slice::from_ref(&req)).is_ok()
        {
            // Parar el proceso no cambia nada que haya que deshacer: queda en la consola,
            // no en el historial. Si falla, `apply_debloat` lo notará (móvil perdido).
            let _ = adb.shell_write(&WriteCommand::ForceStop {
                package: pkg.to_string(),
            });
        }
        let freeze = apply_debloat(adb, ctx, journal, session, &[pkg.to_string()], progress)?;
        let stopped = freeze.stopped.is_some();
        out.freeze = Some(freeze);
        if stopped {
            return Ok(out);
        }
    }

    // 4. Blindar InstallerX Revived para que Doze no lo duerma.
    let shield = apply_tweaks(adb, ctx, journal, session, step, &shield_tweaks(), progress)?;
    merge(&mut out.tweaks, shield);
    Ok(out)
}

/// Salida de una lectura que vale «vacío» si la orden falla sin perder el móvil
/// (`pm path` sale con 1 si no encuentra el paquete).
fn read_or_empty(adb: &Adb, argv: &[&str]) -> Result<String, AdbError> {
    match adb.shell_read(argv) {
        Err(AdbError::Failed { .. }) => Ok(String::new()),
        other => other,
    }
}

/// ¿Se puede pasar al paso siguiente? Lee el móvil: InstallerX instalado, filtro de Vivo
/// congelado (si el móvil deja), instalador del sistema intacto y post-check sin problemas.
/// Las guías del paso las comprueba quien llama (están en el progreso guardado).
pub fn bypass_gate(adb: &Adb, profile: &Profile, original: &Snapshot) -> Result<Gate, AdbError> {
    let settings = &profile.settings;
    let mut reasons = Vec::new();
    if !profile.has_installer_step() {
        return Ok(Gate {
            open: true,
            reasons,
        });
    }

    if !adb.package_state(INSTALLERX)?.installed {
        reasons.push("Falta InstallerX Revived: instálalo en el paso 4.".to_string());
    }
    if let Some(spec) = settings
        .vivo_appfilter_freeze
        .as_ref()
        .filter(|s| !s.refused_by_rom)
    {
        let disabled =
            crate::adb::parse_package_list(&adb.shell_read(&["pm", "list", "packages", "-d"])?);
        if !disabled.contains(&spec.package) {
            reasons.push(format!(
                "El filtro de instalación de Vivo ({}) sigue activo: falta congelarlo.",
                spec.package
            ));
        }
    }
    if read_or_empty(adb, &["pm", "path", PACKAGE_INSTALLER])?
        .trim()
        .is_empty()
    {
        reasons.push(format!(
            "No se encuentra el instalador del sistema ({PACKAGE_INSTALLER}); el móvil no está bien."
        ));
    }
    // Los fallos que ya había antes de este paso no cuentan: solo el estado de ahora.
    let baseline = adb.shell_read(&["logcat", "-d", "-b", "crash"])?;
    reasons.extend(
        postcheck(adb, profile, original, &baseline)
            .problems
            .iter()
            .map(|p| p.message_es()),
    );
    Ok(Gate {
        open: reasons.is_empty(),
        reasons,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runner::CommandOutput;
    use crate::session::SessionStore;
    use crate::test_support::{
        a57_snapshot, bundled_profile, devices_ready, fixture_runner, fx, key, vivo_profile,
        x500_snapshot, PhoneSim, SERIAL,
    };
    use std::path::PathBuf;

    struct Env {
        profile: Profile,
        /// Copia original (la real del Vivo).
        original: Snapshot,
        /// Copia actual, con los cambios que haga cada prueba.
        current: Snapshot,
        sim: PhoneSim,
        store: SessionStore,
        _dir: tempfile::TempDir,
    }

    /// El perfil de Vivo como si el móvil sí dejara cambiar el verificador y congelar el
    /// filtro: así se prueba el mecanismo, que otros perfiles pueden usar.
    fn rom_that_allows(mut p: Profile) -> Profile {
        for f in &mut p.settings.installer_bypass_flags {
            f.refused_by_rom = false;
        }
        if let Some(f) = &mut p.settings.vivo_appfilter_freeze {
            f.refused_by_rom = false;
        }
        p
    }

    impl Env {
        fn new(overrides: &[(&str, CommandOutput)], edit: impl FnOnce(&mut Snapshot)) -> Env {
            let base = fixture_runner(
                "x500",
                "vivo-originos7",
                &fx("getprop.txt"),
                true,
                overrides,
            );
            base.on_ok(&key("pidof com.android.systemui"), "1234\n");
            base.on_ok(
                &format!("adb -s {SERIAL} devices -l"),
                &devices_ready(SERIAL),
            );
            let original = x500_snapshot();
            let mut current = original.clone();
            edit(&mut current);
            let sim = PhoneSim::new(base, SERIAL, &current.packages);
            let dir = tempfile::tempdir().unwrap();
            Env {
                profile: rom_that_allows(vivo_profile()),
                original,
                current,
                sim,
                store: SessionStore::new(dir.path().to_path_buf()),
                _dir: dir,
            }
        }

        fn x500() -> Env {
            Env::new(&[], |_| {})
        }

        /// El perfil tal cual: lo que OriginOS 7 hizo en el X500 real.
        fn originos7() -> Env {
            let mut env = Env::new(&[], |_| {});
            env.profile = vivo_profile();
            env
        }

        fn adb(&self) -> Adb<'_> {
            Adb::new(&self.sim, PathBuf::from("adb")).with_serial(SERIAL.to_string())
        }

        fn ctx(&self) -> WriteContext<'_> {
            WriteContext {
                profile: &self.profile,
                current: &self.current,
                original: Some(&self.original),
            }
        }

        fn apply(&self) -> BypassOutcome {
            let mut journal = Journal::open(&self.store, SERIAL).unwrap();
            apply_bypass(
                &self.adb(),
                &self.ctx(),
                &mut journal,
                "20261214-160000",
                &mut |_| {},
            )
            .unwrap()
        }

        fn gate(&self) -> Gate {
            bypass_gate(&self.adb(), &self.profile, &self.original).unwrap()
        }
    }

    #[test]
    fn plan_bypass_lists_flags_freeze_and_shield() {
        let env = Env::x500();
        let plan = plan_bypass(&env.ctx());
        assert!(plan.needed);
        let kinds: Vec<&str> = plan
            .items
            .iter()
            .map(|(i, _)| match i {
                BypassItem::Flag(_) => "flag",
                BypassItem::Freeze { .. } => "freeze",
                BypassItem::Shield { .. } => "shield",
            })
            .collect();
        assert_eq!(
            kinds,
            ["flag", "flag", "flag", "freeze", "shield", "shield", "shield"]
        );
        let flag_keys: Vec<&str> = plan
            .items
            .iter()
            .filter_map(|(i, _)| match i {
                BypassItem::Flag(f) => Some(f.key.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(
            flag_keys,
            [
                "package_verifier_enable",
                "verifier_verify_adb_installs",
                "package_verifier_user_consent"
            ]
        );
        assert!(plan.items.iter().any(|(i, _)| matches!(i,
            BypassItem::Freeze { package } if package == "com.vivo.appfilter")));
        assert!(plan.items.iter().all(|(i, _)| match i {
            BypassItem::Shield { package } => package == INSTALLERX,
            _ => true,
        }));
        // Todo se puede hacer en el Vivo real.
        assert!(plan
            .items
            .iter()
            .all(|(_, s)| *s == ItemStatus::Proposed { selected: true }));
    }

    #[test]
    fn plan_marks_freeze_done_and_shield_missing() {
        let env = Env::new(&[], |s| {
            s.packages.disabled.insert("com.vivo.appfilter".into());
            s.packages.all.remove(INSTALLERX);
        });
        let plan = plan_bypass(&env.ctx());
        let freeze = plan
            .items
            .iter()
            .find(|(i, _)| matches!(i, BypassItem::Freeze { .. }));
        assert_eq!(freeze.map(|(_, s)| s), Some(&ItemStatus::AlreadyDone));
        assert!(plan
            .items
            .iter()
            .filter(|(i, _)| matches!(i, BypassItem::Shield { .. }))
            .all(|(_, s)| *s == ItemStatus::NotPresent));
    }

    #[test]
    fn samsung_needs_no_bypass() {
        let snap = a57_snapshot();
        let profile = bundled_profile("samsung-oneui");
        let ctx = WriteContext {
            profile: &profile,
            current: &snap,
            original: Some(&snap),
        };
        let plan = plan_bypass(&ctx);
        assert!(!plan.needed);
        assert!(plan.items.is_empty());
    }

    #[test]
    fn apply_bypass_order() {
        let env = Env::x500();
        let out = env.apply();
        assert_eq!(out.tweaks.stopped, None);
        assert_eq!(out.tweaks.results.len(), 6);
        assert!(out
            .tweaks
            .results
            .iter()
            .all(|(_, r)| *r == crate::tweaks::TweakResult::Applied));
        let freeze = out.freeze.expect("congela el filtro");
        assert_eq!(freeze.stopped, None);
        assert_eq!(
            freeze.results,
            vec![(
                "com.vivo.appfilter".to_string(),
                crate::debloat::ItemResult::Disabled
            )]
        );
        let writes = env.sim.writes();
        assert_eq!(
            writes,
            vec![
                "settings put global package_verifier_enable 0",
                "settings put global verifier_verify_adb_installs 0",
                "settings put secure package_verifier_user_consent -1",
                "am force-stop com.vivo.appfilter",
                "pm disable-user --user 0 com.vivo.appfilter",
                "dumpsys deviceidle whitelist +com.rosan.installer.x.revived",
                "cmd appops set com.rosan.installer.x.revived RUN_IN_BACKGROUND allow",
                "cmd appops set com.rosan.installer.x.revived RUN_ANY_IN_BACKGROUND allow",
            ]
        );
        assert!(writes.iter().all(|w| !w.contains("packageinstaller")));
        // El historial lleva los ajustes y el congelado.
        let journal = Journal::open(&env.store, SERIAL).unwrap();
        assert_eq!(journal.tweaks().len(), 6);
        assert!(journal
            .changes()
            .iter()
            .any(|c| c.package == "com.vivo.appfilter" && c.action == Action::Disable));
    }

    #[test]
    fn apply_bypass_needs_installerx() {
        let env = Env::new(&[], |s| {
            s.packages.all.remove(INSTALLERX);
        });
        let out = env.apply();
        assert!(env.sim.writes().is_empty());
        assert_eq!(out.tweaks, empty_outcome());
        assert_eq!(out.freeze, None);
        let gate = env.gate();
        assert!(!gate.open);
        assert!(gate
            .reasons
            .contains(&"Falta InstallerX Revived: instálalo en el paso 4.".to_string()));
    }

    #[test]
    fn gate_closed_if_packageinstaller_missing() {
        let env = Env::new(
            &[(
                "pm path com.android.packageinstaller",
                CommandOutput::ok(""),
            )],
            |_| {},
        );
        let gate = env.gate();
        assert!(!gate.open);
        assert!(gate
            .reasons
            .iter()
            .any(|r| r.contains("com.android.packageinstaller")));
    }

    #[test]
    fn gate_opens_after_applying_the_step() {
        let env = Env::x500();
        assert!(!env.gate().open, "el filtro de Vivo sigue activo");
        env.apply();
        let gate = env.gate();
        assert!(gate.open, "{:?}", gate.reasons);
        assert!(gate.reasons.is_empty());
    }

    #[test]
    fn originos7_shows_what_it_refuses_and_only_shields_installerx() {
        let env = Env::originos7();
        let plan = plan_bypass(&env.ctx());
        assert!(plan.needed);
        let refused: Vec<&BypassItem> = plan
            .items
            .iter()
            .filter(|(_, s)| *s == ItemStatus::Blocked(Rejection::RefusedByRom))
            .map(|(i, _)| i)
            .collect();
        assert_eq!(refused.len(), 4, "3 ajustes y el filtro de Vivo");
        assert!(plan
            .items
            .iter()
            .filter(|(i, _)| matches!(i, BypassItem::Shield { .. }))
            .all(|(_, s)| *s == ItemStatus::Proposed { selected: true }));

        let out = env.apply();
        assert_eq!(out.freeze, None, "ni lo intenta");
        assert_eq!(
            env.sim.writes(),
            vec![
                "dumpsys deviceidle whitelist +com.rosan.installer.x.revived",
                "cmd appops set com.rosan.installer.x.revived RUN_IN_BACKGROUND allow",
                "cmd appops set com.rosan.installer.x.revived RUN_ANY_IN_BACKGROUND allow",
            ]
        );
        // El filtro sigue activo, pero eso ya no cierra la puerta.
        let gate = env.gate();
        assert!(gate.open, "{:?}", gate.reasons);
    }

    #[test]
    fn a_refused_flag_that_is_somehow_set_shows_as_done() {
        let mut env = Env::new(&[], |s| {
            s.settings.push(crate::snapshot::SettingSnapshot {
                namespace: crate::profiles::Namespace::Global,
                key: "package_verifier_enable".into(),
                value: SettingValue::Value("0".into()),
            });
        });
        env.profile = vivo_profile();
        let plan = plan_bypass(&env.ctx());
        let status = plan.items.iter().find_map(|(i, s)| match i {
            BypassItem::Flag(f) if f.key == "package_verifier_enable" => Some(s),
            _ => None,
        });
        assert_eq!(status, Some(&ItemStatus::AlreadyDone));
    }

    #[test]
    fn samsung_gate_is_open() {
        let snap = a57_snapshot();
        let profile = bundled_profile("samsung-oneui");
        let r = crate::runner::FakeRunner::new();
        let adb = Adb::new(&r, PathBuf::from("adb"));
        let gate = bypass_gate(&adb, &profile, &snap).unwrap();
        assert!(gate.open);
        assert!(r.calls().is_empty());
    }
}
