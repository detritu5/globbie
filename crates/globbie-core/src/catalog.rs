//! Catálogo de apps tipado a partir de `profile.apps` (`apps_catalog.json`).

use crate::settings::Level;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AssetMode {
    #[default]
    SingleReleaseApk,
    AllMatchingApks,
}

/// App que se descarga de GitHub Releases.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GithubApp {
    pub id: String,
    pub name: String,
    pub package: String,
    #[serde(default)]
    pub secondary_package: Option<String>,
    pub github_repo: String,
    #[serde(default)]
    pub asset_mode: AssetMode,
    #[serde(default)]
    pub asset_prefer_regex: String,
    #[serde(default)]
    pub asset_exclude_regex: String,
    #[serde(default)]
    pub priority: u8,
    #[serde(default)]
    pub whitelist_pem: bool,
}

/// App de Google: se instala desde Play Store o con un archivo del usuario (nunca se descarga).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GoogleApp {
    pub id: String,
    pub name: String,
    pub package: String,
    #[serde(default)]
    pub priority: u8,
    #[serde(default)]
    pub whitelist_pem: bool,
}

/// App opcional: solo se instala si el usuario la marca.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OptionalApp {
    pub id: String,
    pub name: String,
    pub package: String,
    pub github_repo: String,
    #[serde(default)]
    pub asset_prefer_regex: Option<String>,
    pub level_min: Level,
    #[serde(default)]
    pub exclusive_group: Option<String>,
    #[serde(default)]
    pub requires: Option<String>,
    #[serde(default)]
    pub warning: Option<String>,
}

/// App recomendada para instalar desde Play Store una vez activados los servicios de Google.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayApp {
    pub package: String,
    #[serde(default)]
    pub role: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Catalog {
    pub github: Vec<GithubApp>,
    pub google: Vec<GoogleApp>,
    pub optional: Vec<OptionalApp>,
    pub play_after_gms: Vec<PlayApp>,
}

fn section<T: serde::de::DeserializeOwned>(
    apps: &serde_json::Value,
    key: &str,
) -> Result<Vec<T>, String> {
    match apps.get(key) {
        None | Some(serde_json::Value::Null) => Ok(vec![]),
        Some(v) => serde_json::from_value(v.clone())
            .map_err(|e| format!("catálogo de apps: sección «{key}» no válida: {e}")),
    }
}

/// Lee el catálogo; las secciones que falten quedan vacías (el de Samsung no trae ninguna).
pub fn parse_catalog(apps: &serde_json::Value) -> Result<Catalog, String> {
    Ok(Catalog {
        github: section(apps, "github_core_tools")?,
        google: section(apps, "google_apps_apkmirror")?,
        optional: section(apps, "optional_apps")?,
        play_after_gms: section(apps, "play_store_recommended_post_gms")?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profiles::load_profiles;
    use std::path::Path;

    fn apps_of(id: &str) -> serde_json::Value {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../profiles");
        load_profiles(Path::new(dir))
            .unwrap()
            .into_iter()
            .find(|p| p.id == id)
            .unwrap()
            .apps
    }

    #[test]
    fn parses_vivo_catalog() {
        let c = parse_catalog(&apps_of("vivo-originos7")).unwrap();
        assert_eq!(c.github.len(), 13);
        assert_eq!(c.google.len(), 9);
        assert_eq!(c.optional.len(), 2);
        assert_eq!(c.play_after_gms.len(), 7);
        let mi = c
            .github
            .iter()
            .find(|a| a.id == "micts_and_vistrigger")
            .unwrap();
        assert_eq!(
            mi.secondary_package.as_deref(),
            Some("com.parallelc.vistrigger")
        );
        assert_eq!(mi.asset_mode, AssetMode::AllMatchingApks);
        let shevery = c.github.iter().find(|a| a.id == "shevery").unwrap();
        assert_eq!(shevery.asset_mode, AssetMode::SingleReleaseApk);
        assert!(shevery.whitelist_pem);
        let cv = c
            .optional
            .iter()
            .find(|a| a.id.contains("callvault"))
            .unwrap();
        assert_eq!(cv.level_min, Level::Avanzado);
        assert_eq!(cv.exclusive_group.as_deref(), Some("call_recording"));
        let sc = c
            .optional
            .iter()
            .find(|a| a.id == "shizucallrecorder")
            .unwrap();
        assert_eq!(sc.level_min, Level::Intermedio);
        assert_eq!(sc.requires.as_deref(), Some("com.hamondev.shevery"));
    }

    #[test]
    fn parses_samsung_catalog() {
        let c = parse_catalog(&apps_of("samsung-oneui")).unwrap();
        assert!(c.github.is_empty() && c.google.is_empty());
    }

    #[test]
    fn bad_section_is_an_error() {
        let v = serde_json::json!({"github_core_tools": [{"id": "x"}]});
        assert!(parse_catalog(&v).unwrap_err().contains("github_core_tools"));
    }
}
