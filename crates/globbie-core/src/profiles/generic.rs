//! Perfil a medida para un móvil sin perfil propio (o con uno sin confirmar).
//!
//! Decisión de Detri (31 dic 2026): la app principal sigue siempre después del paso 3, sea cual
//! sea el móvil. Para saber qué sobra se cruzan las apps que hay en él con la lista de UAD-ng (la
//! de Canta) y con las listas de nuestras marcas. Las reglas de Globbie mandan sobre UAD-ng:
//!
//! - nunca entra un intocable de **ninguna** marca, un Tier 4, ni lo que el móvil está usando;
//! - nunca entra lo que UAD-ng marca «Expert» o «Unsafe», ni lo que nadie ha clasificado;
//! - todo se **desactiva** (`pm disable-user`, se deshace con `pm enable`): nada se desinstala;
//! - solo sale marcado lo «Recommended» de fábrica que ninguna regla deja para elegir.

use std::collections::{BTreeMap, BTreeSet};

use regex::Regex;
use serde::{Deserialize, Serialize};

use super::{check_profile, DebloatPackage, DebloatTier, MatchResult, PkgReason, Profile};
use crate::safety_labels::Removal;
use crate::snapshot::Snapshot;

/// Reglas del perfil genérico (`generic` en su `profile.json`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GenericRules {
    /// Trozos del nombre de paquete que lo dejan fuera de la lista (llamadas, SIM, huella…).
    #[serde(default)]
    pub never_contains: Vec<String>,
    /// Igual, pero el trozo entre puntos tiene que ser exactamente ese (`ims`, `stk`).
    #[serde(default)]
    pub never_segments: Vec<String>,
    /// Apps que mucha gente usa: salen para elegir, nunca marcadas.
    #[serde(default)]
    pub optional_contains: Vec<String>,
    #[serde(default)]
    pub optional_prefixes: Vec<String>,
    /// Propiedad y patrón que dicen que la ROM es china: solo entonces hay paso 5.
    #[serde(default)]
    pub china_props: Vec<(String, String)>,
}

impl GenericRules {
    fn never(&self, pkg: &str) -> bool {
        let pkg = pkg.to_ascii_lowercase();
        self.never_contains.iter().any(|t| pkg.contains(t.as_str()))
            || pkg
                .split('.')
                .any(|s| self.never_segments.iter().any(|n| n == s))
    }

    fn optional(&self, pkg: &str) -> bool {
        let pkg = pkg.to_ascii_lowercase();
        self.optional_contains
            .iter()
            .any(|t| pkg.contains(t.as_str()))
            || self
                .optional_prefixes
                .iter()
                .any(|p| pkg.starts_with(p.as_str()))
    }

    fn is_chinese_rom(&self, props: &BTreeMap<String, String>) -> bool {
        self.china_props.iter().any(|(key, pattern)| {
            props
                .get(key)
                .is_some_and(|v| Regex::new(pattern).is_ok_and(|re| re.is_match(v.trim())))
        })
    }
}

/// Como `match_profile`, pero un móvil sin perfil que permita cambios nunca se queda fuera:
/// recibe `Generic`. Si la marca y la ROM encajan y solo falta confirmar el modelo, la base es el
/// perfil de la marca (sus ajustes, guías y catálogo); si no, el genérico.
pub fn match_or_generic(profiles: &[Profile], props: &BTreeMap<String, String>) -> MatchResult {
    let known = super::match_profile(profiles, props);
    let Some(generic) = profiles.iter().find(|p| p.generic.is_some()) else {
        return known;
    };
    let reason = match &known {
        MatchResult::Supported { profile_id, .. } => {
            if profiles
                .iter()
                .any(|p| p.id == *profile_id && p.allows_writes())
            {
                return known;
            }
            None
        }
        MatchResult::UnsupportedVersion { reason, .. } => Some(reason.clone()),
        MatchResult::Generic { .. } | MatchResult::NoProfile => None,
    };
    let same_rom = profiles.iter().find(|p| {
        let mut any_model = (*p).clone();
        any_model.match_rules.models.clear();
        matches!(
            check_profile(&any_model, props),
            Some(MatchResult::Supported { .. })
        )
    });
    MatchResult::Generic {
        profile_id: same_rom.unwrap_or(generic).id.clone(),
        reason,
    }
}

/// Intocables de todas las marcas juntas: en un móvil desconocido no se sabe cuál manda.
pub fn every_untouchable(profiles: &[Profile]) -> BTreeSet<String> {
    profiles.iter().flat_map(Profile::all_untouchable).collect()
}

/// ¿Tiene paso 5 este móvil? El perfil genérico solo lo usa si la ROM es china.
pub fn needs_installer_step(profile: &Profile, props: &BTreeMap<String, String>) -> bool {
    profile.has_installer_step()
        && profile
            .generic
            .as_ref()
            .is_none_or(|g| g.is_chinese_rom(props))
}

/// Ajustes de Android que nombran la app que hace algo ahora mismo.
const IN_USE_SETTINGS: &[&str] = &[
    "default_input_method",
    "enabled_accessibility_services",
    "sms_default_application",
    "dialer_default_application",
    "autofill_service",
    "credential_service",
    "credential_service_primary",
    "nfc_payment_default_component",
];

/// Paquetes que el móvil está usando para algo que no puede faltar (teclado, SMS, contraseñas…).
fn in_use(snap: &Snapshot) -> BTreeSet<String> {
    let saved = snap.settings_all.get("secure").into_iter().flat_map(|m| {
        m.iter()
            .filter(|(k, _)| IN_USE_SETTINGS.contains(&k.as_str()))
            .map(|(_, v)| v.as_str())
    });
    let ime = crate::safety::default_keyboard(snap);
    saved
        .chain(ime.as_deref())
        .flat_map(|v| v.split([':', '/', ';', ',']))
        .filter(|p| snap.packages.all.contains(*p))
        .map(str::to_string)
        .collect()
}

/// El perfil con el que se trabaja en un móvil `Generic`: la base con la lista de limpieza hecha
/// para lo que hay en él. `uad` es la lista de UAD-ng; sin ella solo salen, para elegir, las apps
/// que ya conocen nuestras marcas. `None` si el móvil tiene su propio perfil.
pub fn profile_for(
    profiles: &[Profile],
    snap: &Snapshot,
    uad: Option<&BTreeMap<String, Removal>>,
) -> Option<Profile> {
    let MatchResult::Generic { profile_id, .. } = &snap.profile_match else {
        return None;
    };
    let rules = profiles.iter().find_map(|p| p.generic.clone())?;
    let mut out = profiles.iter().find(|p| p.id == *profile_id)?.clone();

    if out.generic.is_some() {
        if rules.is_chinese_rom(&snap.props) {
            require_installer_tools(&mut out.apps);
        } else {
            out.settings.installer_bypass_flags.clear();
            out.installer_bypass_guides.clear();
        }
    }

    let untouchable = every_untouchable(profiles);
    let own = out.all_untouchable();
    // Se suman sin mezclarlos con los «vitales» de la base, que además se buscan uno a uno.
    out.untouchable
        .critical_ui_hardware_originos
        .extend(untouchable.difference(&own).map(|p| PkgReason {
            package: p.clone(),
            reason: "Intocable en otra marca.".into(),
        }));

    // Lo que ya sabemos de cada paquete por las listas de las marcas.
    let mut listed: BTreeMap<&str, (u8, &DebloatPackage)> = BTreeMap::new();
    for p in profiles {
        for (idx, (tier, _)) in p.debloat.tiers().iter().enumerate() {
            for e in &tier.packages {
                let keep = !matches!(
                    e.policy.as_deref(),
                    None | Some("DISABLE" | "UNINSTALL_ON_PHONE")
                );
                let tier = if keep { 4 } else { idx as u8 + 1 };
                // Si dos marcas no coinciden, gana la más prudente.
                let known = listed.entry(e.package.as_str()).or_insert((tier, e));
                if tier > known.0 {
                    *known = (tier, e);
                }
            }
        }
    }
    let reserved: BTreeSet<&str> = out
        .settings
        .installer_verifier_freeze
        .iter()
        .map(|f| f.package.as_str())
        .chain(
            out.settings
                .installer_network_block
                .iter()
                .map(|f| f.package.as_str()),
        )
        .collect();
    let used = in_use(snap);

    let mut tiers: [Vec<DebloatPackage>; 4] = Default::default();
    let present = snap.packages.all.union(&snap.packages.uninstalled_user0);
    for pkg in present {
        let pkg = pkg.as_str();
        if untouchable.contains(pkg) || reserved.contains(pkg) {
            continue;
        }
        let known = listed.get(pkg);
        let entry = |notes: Option<&str>| DebloatPackage {
            package: pkg.to_string(),
            policy: Some("DISABLE".into()),
            notes: notes.map(str::to_string),
            ..known.map(|(_, e)| (*e).clone()).unwrap_or_default()
        };
        let own_notes = known.and_then(|(_, e)| e.notes.as_deref());
        if known.is_some_and(|(t, _)| *t == 4) {
            tiers[3].push(entry(own_notes));
            continue;
        }
        let overlay = snap
            .package_paths
            .get(pkg)
            .is_some_and(|p| p.contains("/overlay/"));
        // Chrome, Firefox… son el navegador que queda al quitar el de la marca: no se ofrecen.
        let good_browser = crate::safety::KNOWN_BROWSERS.contains(&pkg);
        if overlay || good_browser || rules.never(pkg) || used.contains(pkg) {
            continue;
        }
        let level = uad.and_then(|u| u.get(pkg));
        let recommended = match (level, known) {
            (Some(Removal::Expert | Removal::Unsafe), _) | (None, None) => continue,
            (Some(Removal::Recommended), _) => true,
            (Some(Removal::Advanced), _) | (None, Some(_)) => false,
        };
        let brand_tier = known.map_or(2, |(t, _)| *t);
        let preselect = recommended
            && brand_tier < 3
            && snap.packages.system.contains(pkg)
            && !snap.packages.third_party.contains(pkg)
            && !rules.optional(pkg);
        let tier = if preselect { brand_tier } else { 3 };
        tiers[tier as usize - 1].push(entry(own_notes));
    }

    let [t1, t2, t3, t4] = tiers;
    let tier = |auto_execute, packages| DebloatTier {
        auto_execute,
        packages,
    };
    out.debloat.tier_1_telemetry_and_active_cn_bloat = tier(true, t1);
    out.debloat.tier_2_cn_plugins_and_setup_junk = tier(true, t2);
    out.debloat.tier_3_optional_ask_user = tier(false, t3);
    out.debloat.tier_4_keep_or_restrict_only = tier(false, t4);
    out.tested = false;
    out.generic = Some(rules);
    Some(out)
}

/// En una ROM china el paso 5 necesita estas dos herramientas: salen marcadas y se exigen.
fn require_installer_tools(apps: &mut serde_json::Value) {
    let tools = apps
        .get_mut("github_core_tools")
        .and_then(|v| v.as_array_mut());
    for app in tools.into_iter().flatten() {
        let needed = matches!(
            app.get("id").and_then(|v| v.as_str()),
            Some("shevery" | "installerx_revived")
        );
        if needed {
            app["priority"] = 1.into();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::debloat::{plan_debloat, ItemStatus};
    use crate::edition::Edition;
    use crate::profiles::{validate_profile, Namespace};
    use crate::safety::{
        policy_action, precheck, precheck_tweak, Action, ChangeRequest, Rejection, WriteContext,
    };
    use crate::session::StepId;
    use crate::settings::Level;
    use crate::snapshot::{PackageLists, SettingSnapshot, SettingValue};
    use crate::test_support::{a57_snapshot, profiles, x500_snapshot};
    use crate::tweaks::Tweak;

    fn set(names: &[&str]) -> BTreeSet<String> {
        names.iter().map(|n| n.to_string()).collect()
    }

    fn uad(pairs: &[(&str, Removal)]) -> BTreeMap<String, Removal> {
        pairs.iter().map(|(p, r)| (p.to_string(), *r)).collect()
    }

    /// Móvil de una marca que Globbie no conoce, con estas apps de fábrica y estas del usuario.
    fn unknown(system: &[&str], user: &[&str]) -> Snapshot {
        let mut s = a57_snapshot();
        s.props = [
            ("ro.product.brand", "acme"),
            ("ro.product.model", "Acme 1"),
            ("ro.build.version.release", "17"),
            ("ro.product.locale", "en-US"),
        ]
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .into();
        s.packages = PackageLists {
            all: set(system).union(&set(user)).cloned().collect(),
            system: set(system),
            third_party: set(user),
            disabled: BTreeSet::new(),
            uninstalled_user0: BTreeSet::new(),
        };
        s.package_paths.clear();
        s.settings_all.clear();
        s.settings = vec![SettingSnapshot {
            namespace: Namespace::Secure,
            key: "default_input_method".into(),
            value: SettingValue::Value("com.acme.teclado/.Ime".into()),
        }];
        s.rematch(&profiles());
        s
    }

    fn tier_of(p: &Profile, pkg: &str) -> Option<u8> {
        policy_action(p, pkg).map(|(t, _)| t)
    }

    #[test]
    fn a_phone_without_profile_can_go_on_and_testers_cannot() {
        let ps = profiles();
        let s = unknown(&["com.acme.ads"], &[]);
        assert_eq!(
            s.profile_match,
            MatchResult::Generic {
                profile_id: "generico".into(),
                reason: None
            }
        );
        let sum = s.summary_in(&ps, Edition::Principal);
        assert!(sum.writes_allowed);
        assert!(!sum.installer_step);
        assert!(!s.summary_in(&ps, Edition::Testers).writes_allowed);
    }

    #[test]
    fn a_phone_with_its_own_confirmed_profile_keeps_it() {
        let ps = profiles();
        for s in [a57_snapshot(), x500_snapshot()] {
            assert!(matches!(s.profile_match, MatchResult::Supported { .. }));
            assert!(profile_for(&ps, &s, None).is_none());
        }
    }

    #[test]
    fn an_unconfirmed_model_uses_its_brand_settings_and_only_disables() {
        let ps = profiles();
        let mut s = x500_snapshot();
        s.props.insert("ro.product.model".into(), "V9999A".into());
        s.rematch(&ps);
        let MatchResult::Generic { profile_id, reason } = &s.profile_match else {
            panic!("{:?}", s.profile_match);
        };
        assert_eq!(profile_id, "vivo-originos7");
        assert!(reason.as_ref().unwrap().contains("V9999A"));
        let p = profile_for(&ps, &s, None).unwrap();
        assert!(p.has_installer_step());
        assert!(!p.debloat.tier_3_optional_ask_user.packages.is_empty());
        for (tier, _) in p.debloat.tiers().iter().take(3) {
            for e in &tier.packages {
                assert_eq!(policy_action(&p, &e.package).unwrap().1, Action::Disable);
            }
        }
        // El perfil de la marca tal cual no abre escrituras en un modelo sin confirmar.
        let raw = ps.iter().find(|p| p.id == "vivo-originos7").unwrap();
        assert!(!s.profile_match.allows_writes_with(raw));
        assert!(s.profile_match.allows_writes_with(&p));
    }

    #[test]
    fn another_android_version_or_region_uses_the_generic_base_with_the_reason() {
        let ps = profiles();
        let mut s = x500_snapshot();
        s.props
            .insert("ro.build.version.release".into(), "18".into());
        s.rematch(&ps);
        assert!(matches!(
            &s.profile_match,
            MatchResult::Generic { profile_id, reason: Some(r) }
                if profile_id == "generico" && r.contains("18")
        ));
        // Sigue siendo una ROM china: tiene paso 5 y sus dos herramientas.
        assert!(s.summary_in(&ps, Edition::Principal).installer_step);
        let p = profile_for(&ps, &s, None).unwrap();
        assert!(p.has_installer_step());
        let catalog = crate::catalog::parse_catalog(&p.apps).unwrap();
        let must: Vec<_> = catalog
            .github
            .iter()
            .filter(|a| a.priority == 1)
            .map(|a| a.id.as_str())
            .collect();
        assert_eq!(must, ["shevery", "installerx_revived"]);
    }

    #[test]
    fn a_global_phone_does_not_touch_the_installer_checks() {
        let ps = profiles();
        let s = unknown(&["com.acme.ads"], &[]);
        let p = profile_for(&ps, &s, None).unwrap();
        assert!(!p.has_installer_step());
        let ctx = WriteContext {
            profile: &p,
            current: &s,
            original: Some(&s),
        };
        let t = Tweak::Setting {
            namespace: Namespace::Global,
            key: "package_verifier_enable".into(),
            value: "0".into(),
        };
        assert_eq!(
            precheck_tweak(&ctx, &t, StepId::InstallerBypass),
            Err(Rejection::SettingNotInProfile)
        );
    }

    #[test]
    fn uad_levels_decide_and_globbie_rules_win() {
        use Removal::*;
        let ps = profiles();
        let system = [
            "com.acme.ads",
            "com.acme.calculator",
            "com.acme.advanced",
            "com.acme.expert",
            "com.acme.unsafe",
            "com.acme.unlisted",
            "com.acme.teclado",
            "com.acme.launcher",
            "org.acme.ims",
            "com.acme.skin",
            "com.google.android.apps.maps",
            "com.google.android.as",
            "com.facebook.appmanager",
            "com.vivo.abe",
            "com.miui.securitycenter",
            "com.android.packageinstaller",
        ];
        let mut s = unknown(&system, &["com.acme.chat"]);
        s.package_paths
            .insert("com.acme.skin".into(), "/product/overlay/skin.apk".into());
        // UAD-ng dice «Recommended» de todo menos de cuatro.
        let mut list: BTreeMap<String, Removal> = system
            .iter()
            .chain(&["com.acme.chat", "com.acme.not_here"])
            .map(|p| (p.to_string(), Recommended))
            .collect();
        list.extend(uad(&[
            ("com.acme.advanced", Advanced),
            ("com.acme.expert", Expert),
            ("com.acme.unsafe", Unsafe),
        ]));
        list.remove("com.acme.unlisted");
        let p = profile_for(&ps, &s, Some(&list)).unwrap();
        assert!(validate_profile(&p).is_empty());

        assert_eq!(tier_of(&p, "com.acme.ads"), Some(2));
        assert_eq!(tier_of(&p, "com.facebook.appmanager"), Some(1));
        for optional in [
            "com.acme.calculator",
            "com.acme.advanced",
            "com.acme.chat",
            "com.google.android.apps.maps",
        ] {
            assert_eq!(tier_of(&p, optional), Some(3), "{optional}");
        }
        let ctx = WriteContext {
            profile: &p,
            current: &s,
            original: Some(&s),
        };
        for (never, why) in [
            ("com.acme.expert", Rejection::NotInProfile),
            ("com.acme.unsafe", Rejection::NotInProfile),
            ("com.acme.unlisted", Rejection::NotInProfile),
            ("com.acme.teclado", Rejection::NotInProfile),
            ("com.acme.launcher", Rejection::NotInProfile),
            ("org.acme.ims", Rejection::NotInProfile),
            ("com.acme.skin", Rejection::NotInProfile),
            ("com.google.android.as", Rejection::KeepTier),
            ("com.vivo.abe", Rejection::Untouchable),
            ("com.miui.securitycenter", Rejection::Untouchable),
            ("com.android.packageinstaller", Rejection::Untouchable),
        ] {
            assert_eq!(tier_of(&p, never), None, "{never}");
            let req = ChangeRequest {
                package: never.into(),
                action: Action::Disable,
            };
            assert_eq!(precheck(&ctx, &req, &[]), Err(why), "{never}");
        }
        let uninstall = ChangeRequest {
            package: "com.acme.ads".into(),
            action: Action::Uninstall,
        };
        assert_eq!(precheck(&ctx, &uninstall, &[]), Err(Rejection::WrongAction));

        let plan = plan_debloat(&ctx, Level::Avanzado);
        assert!(plan.generic);
        assert!(plan
            .items
            .iter()
            .all(|i| i.status != ItemStatus::NotPresent && i.action == Action::Disable));
        let marked: Vec<_> = plan
            .items
            .iter()
            .filter(|i| i.status == ItemStatus::Proposed { selected: true })
            .map(|i| i.package.as_str())
            .collect();
        assert_eq!(marked, ["com.facebook.appmanager", "com.acme.ads"]);
    }

    #[test]
    fn the_brand_browser_is_offered_only_if_chrome_stays() {
        let ps = profiles();
        let list = uad(&[
            ("com.android.chrome", Removal::Recommended),
            ("com.acme.browser", Removal::Recommended),
        ]);
        let status = |system: &[&str]| {
            let s = unknown(system, &[]);
            let p = profile_for(&ps, &s, Some(&list)).unwrap();
            assert_eq!(tier_of(&p, "com.android.chrome"), None);
            let ctx = WriteContext {
                profile: &p,
                current: &s,
                original: Some(&s),
            };
            let plan = plan_debloat(&ctx, Level::Avanzado);
            assert_eq!(plan.items.len(), 1);
            plan.items[0].status.clone()
        };
        assert_eq!(
            status(&["com.acme.browser", "com.android.chrome"]),
            ItemStatus::Proposed { selected: false }
        );
        assert_eq!(
            status(&["com.acme.browser"]),
            ItemStatus::Blocked(Rejection::NoOtherBrowser)
        );
    }

    #[test]
    fn without_the_uad_list_nothing_is_preselected() {
        let ps = profiles();
        let s = unknown(&["com.acme.ads", "com.facebook.appmanager"], &[]);
        let p = profile_for(&ps, &s, None).unwrap();
        assert_eq!(tier_of(&p, "com.acme.ads"), None);
        assert_eq!(tier_of(&p, "com.facebook.appmanager"), Some(3));
    }

    /// Copias reales, que no se suben al repositorio:
    /// `GLOBBIE_REAL="a.json:b.json" GLOBBIE_UAD=uad.json cargo test real_phones -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_phones_can_go_on() {
        let ps = profiles();
        let raw: BTreeMap<String, serde_json::Value> = serde_json::from_str(
            &std::fs::read_to_string(std::env::var("GLOBBIE_UAD").unwrap()).unwrap(),
        )
        .unwrap();
        let list: BTreeMap<String, Removal> = raw
            .into_iter()
            .filter_map(|(k, v)| {
                let level = v.get("removal")?.as_str()?.to_lowercase();
                Some((k, serde_json::from_value(level.into()).ok()?))
            })
            .collect();
        for path in std::env::var("GLOBBIE_REAL").unwrap().split(':') {
            let mut s: Snapshot =
                serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
            s.rematch(&ps);
            assert!(s.summary_in(&ps, Edition::Principal).writes_allowed);
            println!("\n## {} {:?}", s.device.model, s.profile_match);
            for uad in [Some(&list), None] {
                let p = profile_for(&ps, &s, uad).unwrap();
                assert!(validate_profile(&p).is_empty());
                let ctx = WriteContext {
                    profile: &p,
                    current: &s,
                    original: Some(&s),
                };
                let plan = plan_debloat(&ctx, Level::Avanzado);
                let names = |want: fn(&ItemStatus) -> bool| -> Vec<&str> {
                    plan.items
                        .iter()
                        .filter(|i| want(&i.status))
                        .map(|i| i.package.as_str())
                        .collect()
                };
                let marked = names(|s| matches!(s, ItemStatus::Proposed { selected: true }));
                let optional = names(|s| matches!(s, ItemStatus::Proposed { selected: false }));
                let blocked = names(|s| matches!(s, ItemStatus::Blocked(_)));
                println!("uad={} marcadas {} {marked:?}", uad.is_some(), marked.len());
                println!("para elegir {} {optional:?}", optional.len());
                println!("bloqueadas {blocked:?} protegidas {}", plan.protected_count);
            }
        }
    }
}
