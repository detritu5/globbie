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

/// Aspecto de la app: Tinta (oscuro), Viñeta (cómic claro), Globo (claro y redondo),
/// Recreativa (terminal retro con mueble de los 80) o Grok (oscuro y sobrio).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    Tinta,
    Vineta,
    Globo,
    Recreativa,
    Grok,
}

/// Idioma de la interfaz. Sin elegir (`None` en los ajustes), la app sigue el de Windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    Es,
    En,
}

/// Tipo de letra: la del tema, una de lectura fácil o la de Windows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FontChoice {
    #[default]
    Theme,
    Legible,
    System,
}

/// Tamaño del texto de la interfaz.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TextSize {
    Small,
    #[default]
    Normal,
    Large,
    Larger,
}

/// Lo que se elige en «Ajustes» además del nivel: se guarda de una vez.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub theme: Theme,
    pub language: Option<Language>,
    pub font: FontChoice,
    pub text_size: TextSize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub level: Level,
    pub sdk_license_sha256: Option<String>,
    pub theme: Theme,
    pub language: Option<Language>,
    pub font: FontChoice,
    pub text_size: TextSize,
}

impl AppSettings {
    pub fn set_preferences(&mut self, p: Preferences) {
        self.theme = p.theme;
        self.language = p.language;
        self.font = p.font;
        self.text_size = p.text_size;
    }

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
        let bytes = serde_json::to_vec_pretty(self).map_err(io::Error::other)?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, bytes)?;
        std::fs::rename(&tmp, path)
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
        assert_eq!(s.theme, Theme::Tinta);
        assert_eq!(s.language, None);
        let saved = AppSettings {
            level: Level::Avanzado,
            sdk_license_sha256: Some("ab".into()),
            theme: Theme::Vineta,
            language: Some(Language::En),
            font: FontChoice::Legible,
            text_size: TextSize::Larger,
        };
        saved.save(&p).unwrap();
        assert_eq!(AppSettings::load(&p), saved);
    }

    #[test]
    fn old_settings_file_keeps_level_and_gets_default_preferences() {
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path().join("settings.json");
        std::fs::write(&p, r#"{"level":"intermedio","sdk_license_sha256":"cd"}"#).unwrap();
        let s = AppSettings::load(&p);
        assert_eq!(s.level, Level::Intermedio);
        assert_eq!(s.sdk_license_sha256.as_deref(), Some("cd"));
        assert_eq!(s.theme, Theme::Tinta);
        assert_eq!(s.language, None);
        assert_eq!(s.font, FontChoice::Theme);
        assert_eq!(s.text_size, TextSize::Normal);
    }

    #[test]
    fn arcade_theme_survives_save_and_load() {
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path().join("settings.json");
        let mut s = AppSettings::default();
        s.set_preferences(serde_json::from_str(r#"{"theme":"recreativa"}"#).unwrap());
        s.save(&p).unwrap();
        assert_eq!(AppSettings::load(&p).theme, Theme::Recreativa);
    }

    #[test]
    fn grok_theme_survives_save_and_load() {
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path().join("settings.json");
        let mut s = AppSettings::default();
        s.set_preferences(serde_json::from_str(r#"{"theme":"grok"}"#).unwrap());
        s.save(&p).unwrap();
        assert_eq!(AppSettings::load(&p).theme, Theme::Grok);
    }

    #[test]
    fn preferences_change_only_their_fields() {
        let mut s = AppSettings {
            level: Level::Avanzado,
            sdk_license_sha256: Some("ab".into()),
            ..AppSettings::default()
        };
        s.set_preferences(Preferences {
            theme: Theme::Globo,
            language: Some(Language::Es),
            font: FontChoice::System,
            text_size: TextSize::Small,
        });
        assert_eq!(s.level, Level::Avanzado);
        assert_eq!(s.sdk_license_sha256.as_deref(), Some("ab"));
        assert_eq!(s.theme, Theme::Globo);
        assert_eq!(s.language, Some(Language::Es));
        assert_eq!(s.font, FontChoice::System);
        assert_eq!(s.text_size, TextSize::Small);
        let json = serde_json::to_value(&s).unwrap();
        assert_eq!(json["theme"], "globo");
        assert_eq!(json["language"], "es");
        assert_eq!(json["font"], "system");
        assert_eq!(json["text_size"], "small");
    }
}
