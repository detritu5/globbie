//! Ajustes de la app (`settings.json`).

use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    #[default]
    Novato,
    Intermedio,
    Avanzado,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub level: Level,
    pub sdk_license_sha256: Option<String>,
}

impl AppSettings {
    /// Archivo ausente o roto = valores por defecto.
    pub fn load(path: &Path) -> AppSettings {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(
            path,
            serde_json::to_vec_pretty(self).map_err(io::Error::other)?,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_default_when_missing_or_corrupt() {
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path().join("settings.json");
        let s = AppSettings::load(&p);
        assert_eq!(s.level, Level::Novato);
        assert_eq!(s.sdk_license_sha256, None);
        std::fs::write(&p, "{no json").unwrap();
        let s = AppSettings::load(&p);
        assert_eq!(s.level, Level::Novato);
        assert_eq!(s.sdk_license_sha256, None);
        let saved = AppSettings {
            level: Level::Avanzado,
            sdk_license_sha256: Some("ab".into()),
        };
        saved.save(&p).unwrap();
        assert_eq!(AppSettings::load(&p), saved);
    }
}
