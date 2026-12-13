//! Verificador de seguridad: revisa cada cambio antes de tocar el móvil.
//!
//! `precheck` es la puerta por la que pasa toda escritura. La primera regla que falla gana.

use serde::{Deserialize, Serialize};

use crate::adb::PackageState;
use crate::profiles::{MatchResult, Profile};
use crate::snapshot::{SettingValue, Snapshot, Soc};

/// Lo que se hace con un paquete: quitarlo para el usuario 0 o desactivarlo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Uninstall,
    Disable,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangeRequest {
    pub package: String,
    pub action: Action,
}

/// Todo lo que el verificador necesita saber del móvil y del perfil.
pub struct WriteContext<'a> {
    pub profile: &'a Profile,
    pub current: &'a Snapshot,
    pub original: Option<&'a Snapshot>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Rejection {
    NoOriginalSnapshot,
    ReadOnlyDevice,
    Untouchable,
    NotInProfile,
    KeepTier,
    WrongAction,
    NotInOriginal,
    AppfilterOnlyDisable,
    NoOtherBrowser,
    NoOtherKeyboard,
    QualcommOnMediaTek,
}

impl Rejection {
    pub fn message_es(&self) -> &'static str {
        match self {
            Rejection::NoOriginalSnapshot => "Falta la copia de seguridad inicial de este móvil.",
            Rejection::ReadOnlyDevice => {
                "Este móvil todavía no está confirmado: solo se puede mirar, no cambiar."
            }
            Rejection::Untouchable => "Es una pieza vital del sistema: no se toca nunca.",
            Rejection::NotInProfile => "No está en la lista de apps que Globbie sabe quitar.",
            Rejection::KeepTier => "Es una app que conviene dejar tal cual.",
            Rejection::WrongAction => "Esta app solo se puede desactivar, no quitar del todo.",
            Rejection::NotInOriginal => {
                "Esta app no estaba en el móvil cuando se hizo la copia de seguridad."
            }
            Rejection::AppfilterOnlyDisable => {
                "El filtro de instalación de Vivo solo se puede desactivar, nunca quitar."
            }
            Rejection::NoOtherBrowser => {
                "Es tu único navegador: primero instala otro navegador y vuelve a intentarlo."
            }
            Rejection::NoOtherKeyboard => {
                "Es el teclado que usas ahora: primero pon otro teclado como predeterminado."
            }
            Rejection::QualcommOnMediaTek => {
                "Es una pieza para móviles Qualcomm y este móvil lleva MediaTek."
            }
        }
    }
}

const KNOWN_BROWSERS: &[&str] = &[
    "com.android.chrome",
    "org.mozilla.firefox",
    "org.mozilla.fennec_fdroid",
    "com.brave.browser",
    "com.microsoft.emmx",
    "com.opera.browser",
    "com.duckduckgo.mobile.android",
    "com.vivaldi.browser",
    "app.vanadium.browser",
    "com.sec.android.app.sbrowser",
    "com.kiwibrowser.browser",
];

const APPFILTER: &str = "com.vivo.appfilter";

/// Nivel (1 a 3) y acción de un paquete según el perfil. `None` si es Tier 4, `KEEP*` o
/// no está en ninguna lista. Sin `policy` se quita; con `"DISABLE"` solo se desactiva.
pub fn policy_action(profile: &Profile, pkg: &str) -> Option<(u8, Action)> {
    for (idx, (tier, _)) in profile.debloat.tiers().iter().enumerate().take(3) {
        if let Some(p) = tier.packages.iter().find(|p| p.package == pkg) {
            return match p.policy.as_deref() {
                None => Some((idx as u8 + 1, Action::Uninstall)),
                Some("DISABLE") => Some((idx as u8 + 1, Action::Disable)),
                Some(_) => None,
            };
        }
    }
    None
}

fn in_tier4(profile: &Profile, pkg: &str) -> bool {
    profile
        .debloat
        .tier_4_keep_or_restrict_only
        .packages
        .iter()
        .any(|p| p.package == pkg)
}

fn is_browser(pkg: &str) -> bool {
    pkg.contains("browser")
}

fn is_keyboard(pkg: &str) -> bool {
    pkg.split('.').any(|seg| {
        seg == "ime"
            || ["inputmethod", "honeyboard", "keyboard"]
                .iter()
                .any(|k| seg.contains(k))
    }) || pkg.contains("sogou")
        || pkg.contains("baidu.input")
}

/// Paquete del teclado predeterminado (`default_input_method` es `paquete/.Clase`).
fn default_keyboard(current: &Snapshot) -> Option<String> {
    current.settings.iter().find_map(|s| {
        if s.key != "default_input_method" {
            return None;
        }
        match &s.value {
            SettingValue::Value(v) => v.split('/').next().map(str::to_string),
            SettingValue::Absent => None,
        }
    })
}

fn usable_now(current: &Snapshot, pkg: &str) -> bool {
    current.packages.all.contains(pkg) && !current.packages.disabled.contains(pkg)
}

/// Revisa un cambio antes de hacerlo. `plan` es el lote completo del que forma parte.
pub fn precheck(
    ctx: &WriteContext,
    req: &ChangeRequest,
    plan: &[ChangeRequest],
) -> Result<(), Rejection> {
    let pkg = req.package.as_str();
    let original = ctx.original.ok_or(Rejection::NoOriginalSnapshot)?;

    let supported_here = matches!(
        &ctx.current.profile_match,
        MatchResult::Supported { profile_id, .. } if *profile_id == ctx.profile.id
    );
    if !supported_here || !ctx.profile.allows_writes() {
        return Err(Rejection::ReadOnlyDevice);
    }
    if ctx.profile.all_untouchable().contains(pkg) {
        return Err(Rejection::Untouchable);
    }
    if in_tier4(ctx.profile, pkg) {
        return Err(Rejection::KeepTier);
    }
    let Some((_, allowed)) = policy_action(ctx.profile, pkg) else {
        return Err(Rejection::NotInProfile);
    };
    if req.action == Action::Uninstall && allowed == Action::Disable {
        return Err(Rejection::WrongAction);
    }
    if pkg == APPFILTER && req.action == Action::Uninstall {
        return Err(Rejection::AppfilterOnlyDisable);
    }
    if PackageState::from_lists(&original.packages, pkg).is_none() {
        return Err(Rejection::NotInOriginal);
    }
    if is_browser(pkg) {
        let other = KNOWN_BROWSERS.iter().any(|b| {
            *b != pkg && usable_now(ctx.current, b) && !plan.iter().any(|r| r.package == *b)
        });
        if !other {
            return Err(Rejection::NoOtherBrowser);
        }
    }
    if is_keyboard(pkg) {
        // Hace falta un teclado predeterminado que siga siendo utilizable después del cambio.
        // Sin ajuste legible no se puede demostrar, así que también se rechaza.
        let blocked = match default_keyboard(ctx.current) {
            None => true,
            Some(def) => {
                def == pkg
                    || plan.iter().any(|r| r.package == def)
                    || !usable_now(ctx.current, &def)
            }
        };
        if blocked {
            return Err(Rejection::NoOtherKeyboard);
        }
    }
    if (pkg.starts_with("com.qti.") || pkg.starts_with("com.qualcomm."))
        && ctx.current.device.soc == Soc::MediaTek
    {
        return Err(Rejection::QualcommOnMediaTek);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profiles::DebloatPackage;
    use crate::snapshot::SettingSnapshot;
    use crate::test_support::{a57_snapshot, bundled_profile};

    use Action::{Disable, Uninstall};

    const RUBIN: &str = "com.samsung.android.rubin.app";

    fn req(package: &str, action: Action) -> ChangeRequest {
        ChangeRequest {
            package: package.into(),
            action,
        }
    }

    /// Perfil, copia actual y copia original del A57 real.
    struct Fixture {
        profile: Profile,
        current: Snapshot,
        original: Option<Snapshot>,
    }

    impl Fixture {
        fn a57() -> Fixture {
            let s = a57_snapshot();
            Fixture {
                profile: bundled_profile("samsung-oneui"),
                original: Some(s.clone()),
                current: s,
            }
        }

        fn ctx(&self) -> WriteContext<'_> {
            WriteContext {
                profile: &self.profile,
                current: &self.current,
                original: self.original.as_ref(),
            }
        }

        fn check(&self, r: &ChangeRequest, plan: &[ChangeRequest]) -> Result<(), Rejection> {
            precheck(&self.ctx(), r, plan)
        }

        /// Mete un paquete en el Tier 1 del perfil y en el móvil (actual y original).
        fn add_to_tier1(&mut self, pkg: &str, policy: Option<&str>) {
            self.profile
                .debloat
                .tier_1_telemetry_and_active_cn_bloat
                .packages
                .push(DebloatPackage {
                    package: pkg.into(),
                    policy: policy.map(str::to_string),
                    ..Default::default()
                });
            self.install(pkg);
        }

        fn install(&mut self, pkg: &str) {
            self.current.packages.all.insert(pkg.into());
            if let Some(o) = self.original.as_mut() {
                o.packages.all.insert(pkg.into());
            }
        }

        fn set_default_keyboard(&mut self, value: &str) {
            for s in &mut self.current.settings {
                if s.key == "default_input_method" {
                    s.value = SettingValue::Value(value.into());
                    return;
                }
            }
            panic!("la copia no trae default_input_method");
        }
    }

    #[test]
    fn a57_baseline_accepts_a_disable_package() {
        let f = Fixture::a57();
        assert_eq!(f.check(&req(RUBIN, Disable), &[]), Ok(()));
    }

    #[test]
    fn rejects_without_original() {
        let mut f = Fixture::a57();
        f.original = None;
        assert_eq!(
            f.check(&req(RUBIN, Disable), &[]),
            Err(Rejection::NoOriginalSnapshot)
        );
    }

    #[test]
    fn rejects_read_only_profile() {
        let mut f = Fixture::a57();
        f.profile.match_rules.models.clear();
        assert_eq!(
            f.check(&req(RUBIN, Disable), &[]),
            Err(Rejection::ReadOnlyDevice)
        );
    }

    #[test]
    fn rejects_when_the_phone_matched_another_profile() {
        let mut f = Fixture::a57();
        f.profile = bundled_profile("vivo-originos7");
        f.profile.match_rules.models.push("X500".into());
        assert_eq!(
            f.check(&req(RUBIN, Disable), &[]),
            Err(Rejection::ReadOnlyDevice)
        );
        f.profile = bundled_profile("samsung-oneui");
        f.current.profile_match = MatchResult::NoProfile;
        assert_eq!(
            f.check(&req(RUBIN, Disable), &[]),
            Err(Rejection::ReadOnlyDevice)
        );
    }

    #[test]
    fn rejects_untouchable() {
        let mut f = Fixture::a57();
        let pkg = "com.samsung.android.kgclient";
        assert_eq!(
            f.check(&req(pkg, Disable), &[]),
            Err(Rejection::Untouchable)
        );
        // Aunque se meta a mano en un tier.
        f.add_to_tier1(pkg, None);
        assert_eq!(
            f.check(&req(pkg, Uninstall), &[]),
            Err(Rejection::Untouchable)
        );
    }

    #[test]
    fn rejects_tier4_and_unknown() {
        let f = Fixture::a57();
        let keep = f.profile.debloat.tier_4_keep_or_restrict_only.packages[0]
            .package
            .clone();
        assert_eq!(f.check(&req(&keep, Disable), &[]), Err(Rejection::KeepTier));
        assert_eq!(
            f.check(&req("com.example.nada", Disable), &[]),
            Err(Rejection::NotInProfile)
        );
    }

    #[test]
    fn disable_policy_cannot_be_uninstalled() {
        let f = Fixture::a57();
        assert!(matches!(
            policy_action(&f.profile, RUBIN),
            Some((_, Disable))
        ));
        assert_eq!(
            f.check(&req(RUBIN, Uninstall), &[]),
            Err(Rejection::WrongAction)
        );
        assert_eq!(f.check(&req(RUBIN, Disable), &[]), Ok(()));
    }

    #[test]
    fn uninstall_policy_may_fall_back_to_disable() {
        let mut f = Fixture::a57();
        f.add_to_tier1("com.example.bloat", None);
        assert_eq!(
            policy_action(&f.profile, "com.example.bloat"),
            Some((1, Uninstall))
        );
        assert_eq!(f.check(&req("com.example.bloat", Uninstall), &[]), Ok(()));
        assert_eq!(f.check(&req("com.example.bloat", Disable), &[]), Ok(()));
    }

    #[test]
    fn policy_action_ignores_tier4_keep_and_unknown() {
        let f = Fixture::a57();
        let keep = &f.profile.debloat.tier_4_keep_or_restrict_only.packages[0].package;
        assert_eq!(policy_action(&f.profile, keep), None);
        assert_eq!(policy_action(&f.profile, "com.example.nada"), None);
    }

    #[test]
    fn vivo_appfilter_only_disable() {
        let mut f = Fixture::a57();
        f.add_to_tier1(APPFILTER, None);
        assert_eq!(
            f.check(&req(APPFILTER, Uninstall), &[]),
            Err(Rejection::AppfilterOnlyDisable)
        );
        assert_eq!(f.check(&req(APPFILTER, Disable), &[]), Ok(()));
    }

    #[test]
    fn browser_needs_another_browser() {
        let mut f = Fixture::a57();
        f.add_to_tier1("com.vivo.browser", None);
        // El A57 trae Chrome: se quita para probar el caso del único navegador.
        f.current.packages.all.remove("com.android.chrome");
        let r = req("com.vivo.browser", Uninstall);
        assert_eq!(f.check(&r, &[]), Err(Rejection::NoOtherBrowser));

        f.install("com.android.chrome");
        assert_eq!(f.check(&r, &[]), Ok(()));

        // Chrome en el mismo plan: no cuenta.
        let plan = [r.clone(), req("com.android.chrome", Disable)];
        assert_eq!(f.check(&r, &plan), Err(Rejection::NoOtherBrowser));

        // Chrome desactivado: tampoco cuenta.
        f.current
            .packages
            .disabled
            .insert("com.android.chrome".into());
        assert_eq!(f.check(&r, &[]), Err(Rejection::NoOtherBrowser));
    }

    #[test]
    fn keyboard_rule_accepts_modified_gboard() {
        let mut f = Fixture::a57();
        f.add_to_tier1("com.sohu.inputmethod.sogou", None);
        f.install("dev.jason.com.google.android.inputmethod.latin");
        f.set_default_keyboard("dev.jason.com.google.android.inputmethod.latin/.LatinIME");
        assert_eq!(
            f.check(&req("com.sohu.inputmethod.sogou", Uninstall), &[]),
            Ok(())
        );
    }

    #[test]
    fn keyboard_rule_blocks_removing_the_default() {
        let mut f = Fixture::a57();
        f.add_to_tier1("com.sohu.inputmethod.sogou", None);
        f.set_default_keyboard("com.sohu.inputmethod.sogou/.SogouIME");
        assert_eq!(
            f.check(&req("com.sohu.inputmethod.sogou", Uninstall), &[]),
            Err(Rejection::NoOtherKeyboard)
        );
    }

    #[test]
    fn keyboard_rule_blocks_when_the_default_is_in_the_plan_or_unusable() {
        let mut f = Fixture::a57();
        f.add_to_tier1("com.sohu.inputmethod.sogou", None);
        f.install("dev.jason.com.google.android.inputmethod.latin");
        f.set_default_keyboard("dev.jason.com.google.android.inputmethod.latin/.LatinIME");
        let r = req("com.sohu.inputmethod.sogou", Uninstall);
        let plan = [
            r.clone(),
            req("dev.jason.com.google.android.inputmethod.latin", Disable),
        ];
        assert_eq!(f.check(&r, &plan), Err(Rejection::NoOtherKeyboard));

        f.current
            .packages
            .disabled
            .insert("dev.jason.com.google.android.inputmethod.latin".into());
        assert_eq!(f.check(&r, &[]), Err(Rejection::NoOtherKeyboard));

        f.current
            .packages
            .all
            .remove("dev.jason.com.google.android.inputmethod.latin");
        assert_eq!(f.check(&r, &[]), Err(Rejection::NoOtherKeyboard));
    }

    #[test]
    fn keyboard_rule_blocks_when_the_default_is_unknown() {
        let mut f = Fixture::a57();
        f.add_to_tier1("com.sohu.inputmethod.sogou", None);
        f.current
            .settings
            .retain(|s: &SettingSnapshot| s.key != "default_input_method");
        assert_eq!(
            f.check(&req("com.sohu.inputmethod.sogou", Uninstall), &[]),
            Err(Rejection::NoOtherKeyboard)
        );
    }

    #[test]
    fn qualcomm_skipped_on_mediatek() {
        let mut f = Fixture::a57();
        f.add_to_tier1("com.qualcomm.qti.example", None);
        f.add_to_tier1("com.qti.example", None);
        f.current.device.soc = Soc::Qualcomm;
        assert_eq!(
            f.check(&req("com.qualcomm.qti.example", Uninstall), &[]),
            Ok(())
        );
        f.current.device.soc = Soc::MediaTek;
        assert_eq!(
            f.check(&req("com.qualcomm.qti.example", Uninstall), &[]),
            Err(Rejection::QualcommOnMediaTek)
        );
        assert_eq!(
            f.check(&req("com.qti.example", Uninstall), &[]),
            Err(Rejection::QualcommOnMediaTek)
        );
    }

    #[test]
    fn package_missing_from_original_is_rejected() {
        let mut f = Fixture::a57();
        f.add_to_tier1("com.example.nuevo", None);
        f.original
            .as_mut()
            .unwrap()
            .packages
            .all
            .remove("com.example.nuevo");
        assert_eq!(
            f.check(&req("com.example.nuevo", Uninstall), &[]),
            Err(Rejection::NotInOriginal)
        );
    }

    #[test]
    fn package_uninstalled_for_user0_in_original_is_known_to_it() {
        let mut f = Fixture::a57();
        f.add_to_tier1("com.example.viejo", None);
        let o = f.original.as_mut().unwrap();
        o.packages.all.remove("com.example.viejo");
        o.packages
            .uninstalled_user0
            .insert("com.example.viejo".into());
        assert_eq!(f.check(&req("com.example.viejo", Disable), &[]), Ok(()));
    }

    #[test]
    fn from_lists_reports_state() {
        let f = Fixture::a57();
        let l = &f.current.packages;
        let disabled = l.disabled.iter().next().unwrap();
        let st = PackageState::from_lists(l, disabled).unwrap();
        assert!(st.installed && st.disabled);
        assert_eq!(PackageState::from_lists(l, "com.example.nada"), None);
        let mut l2 = l.clone();
        l2.uninstalled_user0.insert("com.example.fuera".into());
        let st = PackageState::from_lists(&l2, "com.example.fuera").unwrap();
        assert!(!st.installed && !st.disabled);
    }

    #[test]
    fn serializes_as_plain_strings() {
        assert_eq!(serde_json::to_string(&Uninstall).unwrap(), "\"uninstall\"");
        assert_eq!(
            serde_json::to_string(&Rejection::NoOtherKeyboard).unwrap(),
            "\"no_other_keyboard\""
        );
        for r in [
            Rejection::NoOriginalSnapshot,
            Rejection::ReadOnlyDevice,
            Rejection::Untouchable,
            Rejection::NotInProfile,
            Rejection::KeepTier,
            Rejection::WrongAction,
            Rejection::NotInOriginal,
            Rejection::AppfilterOnlyDisable,
            Rejection::NoOtherBrowser,
            Rejection::NoOtherKeyboard,
            Rejection::QualcommOnMediaTek,
        ] {
            assert!(!r.message_es().is_empty());
        }
    }
}
