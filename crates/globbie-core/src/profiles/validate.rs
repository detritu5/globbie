//! Validación de perfiles cargados.

use regex::Regex;

use super::Profile;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileIssue {
    pub profile_id: String,
    pub message: String,
}

const PACKAGE_RULE: &str = r"^[A-Za-z][A-Za-z0-9_]*(\.[A-Za-z0-9_]+)+$";

pub fn validate_profile(p: &Profile) -> Vec<ProfileIssue> {
    let mut issues = Vec::new();
    let mut issue = |message: String| {
        issues.push(ProfileIssue {
            profile_id: p.id.clone(),
            message,
        })
    };

    let untouchable = p.all_untouchable();
    if untouchable.is_empty() {
        issue("la lista de intocables está vacía".into());
    }

    for (tier, name) in p.debloat.tiers() {
        for pkg in &tier.packages {
            if untouchable.contains(&pkg.package) {
                issue(format!(
                    "{} es intocable pero aparece en {name}",
                    pkg.package
                ));
            }
        }
    }

    // Congelar es cambiar el paquete: nunca uno intocable (el instalador del sistema, i Manager…).
    // A esos solo se les puede cortar internet (`installer_network_block`).
    for f in &p.settings.installer_verifier_freeze {
        if untouchable.contains(&f.package) {
            issue(format!(
                "{} es intocable pero aparece en installer_verifier_freeze",
                f.package
            ));
        }
    }

    let rule = Regex::new(PACKAGE_RULE).expect("regla de paquetes válida");
    for pkg in p.listed_packages() {
        if pkg != "android" && !rule.is_match(&pkg) {
            issue(format!("nombre de paquete no válido: {pkg}"));
        }
    }

    match (
        &p.match_rules.region_pattern,
        p.match_rules.region_props.is_empty(),
    ) {
        (Some(re), _) => {
            if let Err(e) = Regex::new(re) {
                issue(format!("region_pattern no compila: {e}"));
            }
        }
        (None, false) => issue("region_props sin region_pattern: no hay con qué comparar".into()),
        (None, true) => {}
    }
    if let Err(e) = Regex::new(&p.match_rules.rom_pattern) {
        issue(format!("rom_pattern no compila: {e}"));
    }

    issues
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profiles::{test_profile, DebloatPackage};

    fn pkg(name: &str) -> DebloatPackage {
        DebloatPackage {
            package: name.into(),
            ..Default::default()
        }
    }

    #[test]
    fn valid_profile_has_no_issues() {
        assert!(validate_profile(&test_profile()).is_empty());
    }

    #[test]
    fn untouchable_in_tier_is_rejected() {
        let mut p = test_profile();
        p.debloat
            .tier_2_cn_plugins_and_setup_junk
            .packages
            .push(pkg("com.vivo.abe"));
        let issues = validate_profile(&p);
        assert_eq!(issues.len(), 1);
        assert!(issues[0].message.contains("com.vivo.abe"));
        assert_eq!(issues[0].profile_id, "test");
    }

    #[test]
    fn untouchable_from_common_in_tier_is_rejected() {
        let mut p = test_profile();
        p.debloat
            .tier_1_telemetry_and_active_cn_bloat
            .packages
            .push(pkg("com.google.android.gms"));
        assert!(validate_profile(&p)
            .iter()
            .any(|i| i.message.contains("com.google.android.gms")));
    }

    #[test]
    fn untouchable_verifier_freeze_is_rejected() {
        let mut p = test_profile();
        p.settings
            .installer_verifier_freeze
            .push(crate::profiles::FreezeSpec {
                package: "com.vivo.abe".into(),
                name: None,
                refused_by_rom: false,
            });
        let issues = validate_profile(&p);
        assert_eq!(issues.len(), 1);
        assert!(issues[0].message.contains("installer_verifier_freeze"));
    }

    #[test]
    fn bad_package_name_is_rejected() {
        let mut p = test_profile();
        p.debloat
            .tier_3_optional_ask_user
            .packages
            .push(pkg("no es un paquete"));
        p.debloat
            .tier_3_optional_ask_user
            .packages
            .push(pkg("solouna"));
        let issues = validate_profile(&p);
        assert_eq!(issues.len(), 2);
    }

    #[test]
    fn bad_region_pattern_is_rejected() {
        let mut p = test_profile();
        p.match_rules.region_props = vec!["ro.oplus.pipeline.region".into()];
        p.match_rules.region_pattern = Some("(sin cerrar".into());
        let issues = validate_profile(&p);
        assert!(issues.iter().any(|i| i.message.contains("region_pattern")));
        // Propiedades de región sin patrón: no hay con qué comparar.
        p.match_rules.region_pattern = None;
        let issues = validate_profile(&p);
        assert!(issues.iter().any(|i| i.message.contains("region_pattern")));
    }

    #[test]
    fn bad_rom_pattern_is_rejected() {
        let mut p = test_profile();
        p.match_rules.rom_pattern = "(sin cerrar".into();
        let issues = validate_profile(&p);
        assert!(issues.iter().any(|i| i.message.contains("rom_pattern")));
    }

    #[test]
    fn empty_untouchable_is_rejected() {
        let mut p = test_profile();
        p.untouchable = Default::default();
        p.common_untouchable = Default::default();
        assert!(validate_profile(&p)
            .iter()
            .any(|i| i.message.contains("intocables")));
    }
}
