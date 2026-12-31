//! Perfiles de marca y ROM: carga, validación y reconocimiento del móvil.

mod generic;
mod validate;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::adb::WriteCommand;

pub use generic::{
    every_untouchable, match_or_generic, needs_installer_step, profile_for, GenericRules,
};
pub use validate::{validate_profile, ProfileIssue};

#[derive(Debug, thiserror::Error)]
pub enum ProfileError {
    #[error("no se pudo leer {path}: {source}")]
    Io {
        path: String,
        source: std::io::Error,
    },
    #[error("JSON no válido en {path}: {source}")]
    Json {
        path: String,
        source: serde_json::Error,
    },
    #[error("el perfil {profile_id} no es válido: {message}")]
    Invalid { profile_id: String, message: String },
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PkgReason {
    pub package: String,
    #[serde(default)]
    pub reason: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UntouchableList {
    #[serde(default)]
    pub critical_bootloop_and_permissions: Vec<PkgReason>,
    #[serde(default)]
    pub critical_ui_hardware_originos: Vec<PkgReason>,
    #[serde(default)]
    pub critical_google_gms: Vec<PkgReason>,
    #[serde(default)]
    pub conditional_hardware_keep: Vec<PkgReason>,
}

impl UntouchableList {
    fn iter(&self) -> impl Iterator<Item = &PkgReason> {
        self.critical_bootloop_and_permissions
            .iter()
            .chain(&self.critical_ui_hardware_originos)
            .chain(&self.critical_google_gms)
            .chain(&self.conditional_hardware_keep)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DebloatPackage {
    pub package: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub soc: Option<String>,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub policy: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DebloatTier {
    #[serde(default)]
    pub auto_execute: bool,
    #[serde(default)]
    pub packages: Vec<DebloatPackage>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DebloatList {
    #[serde(default)]
    pub tier_1_telemetry_and_active_cn_bloat: DebloatTier,
    #[serde(default)]
    pub tier_2_cn_plugins_and_setup_junk: DebloatTier,
    #[serde(default)]
    pub tier_3_optional_ask_user: DebloatTier,
    #[serde(default)]
    pub tier_4_keep_or_restrict_only: DebloatTier,
}

impl DebloatList {
    pub(crate) fn tiers(&self) -> [(&DebloatTier, &'static str); 4] {
        [
            (
                &self.tier_1_telemetry_and_active_cn_bloat,
                "tier_1_telemetry_and_active_cn_bloat",
            ),
            (
                &self.tier_2_cn_plugins_and_setup_junk,
                "tier_2_cn_plugins_and_setup_junk",
            ),
            (&self.tier_3_optional_ask_user, "tier_3_optional_ask_user"),
            (
                &self.tier_4_keep_or_restrict_only,
                "tier_4_keep_or_restrict_only",
            ),
        ]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Namespace {
    Global,
    Secure,
    System,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettingFlag {
    pub namespace: Namespace,
    pub key: String,
    pub target_value: String,
    pub default_rollback_value: String,
    #[serde(default)]
    pub purpose: String,
    /// La capa del fabricante acepta la orden pero no guarda el valor (visto en un móvil
    /// real): el paso 5 lo enseña como «no se puede» y no lo intenta.
    #[serde(default)]
    pub refused_by_rom: bool,
}

/// Verificador de instalaciones de la marca que el paso 5 congela con `pm disable-user`
/// (Vivo: `com.vivo.appfilter`; OPPO/ColorOS: `com.oplus.appdetail`). Nunca se desinstala.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FreezeSpec {
    pub package: String,
    /// Cómo se llama en la pantalla («el filtro de instalación de Vivo»).
    #[serde(default)]
    pub name: Option<String>,
    /// La capa del fabricante no deja desactivarlo sin root (visto en un móvil real): el paso 5
    /// lo enseña como «no se puede», no lo intenta y no lo exige para seguir.
    #[serde(default)]
    pub refused_by_rom: bool,
}

/// App a la que el paso 5 deja sin internet (p. ej. el instalador de Vivo, para que no haga el
/// escaneo en la nube ni pida la huella).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetworkBlockSpec {
    pub package: String,
    #[serde(default)]
    pub name: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettingsFlags {
    #[serde(default)]
    pub installer_bypass_flags: Vec<SettingFlag>,
    #[serde(default)]
    pub default_pem_whitelist_candidates: Vec<String>,
    /// Verificadores de instalación de la marca que el paso 5 congela antes de la limpieza.
    #[serde(default)]
    pub installer_verifier_freeze: Vec<FreezeSpec>,
    /// Apps a las que el paso 5 corta internet por ADB (cortafuegos de Android, cadena 3) cuando
    /// el verificador no se puede congelar. No cambia el paquete; Android lo deshace al reiniciar.
    #[serde(default)]
    pub installer_network_block: Vec<NetworkBlockSpec>,
    /// Dónde lee la app el inicio automático y el asociado de la capa de la marca (OriginOS).
    #[serde(default)]
    pub autostart: Option<crate::autostart::AutostartProviders>,
    /// Operaciones de AppOps de la capa 3 de limpieza (`ignore`) que la capa del fabricante
    /// acepta pero no guarda sin root (comprobado en un móvil real): la limpieza no las intenta
    /// y el informe final no bloquea por sus fallos anteriores en el historial.
    #[serde(default)]
    pub layer3_appops_refused_by_rom: Vec<crate::adb::AppOp>,
    /// Permisos especiales del paso 7 que la capa del fabricante acepta por ADB pero no guarda
    /// (comprobado en un móvil real): el paso 7 no los intenta y explica qué se pone a mano.
    #[serde(default)]
    pub notif_appops_refused_by_rom: Vec<crate::adb::AppOp>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MatchRules {
    pub brand: Vec<String>,
    #[serde(default)]
    pub models: Vec<String>,
    pub android_major: u32,
    pub rom_props: Vec<String>,
    pub rom_pattern: String,
    /// Región de la ROM (opcional). Se mira la primera de estas propiedades que tenga valor;
    /// si no casa con `region_pattern`, el móvil no es de este perfil (p. ej. un OPPO con la
    /// ROM europea EUEX no usa las listas de la ROM china). Si no hay ninguna, no se decide
    /// por la región.
    #[serde(default)]
    pub region_props: Vec<String>,
    #[serde(default)]
    pub region_pattern: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    pub id: String,
    pub display_name: String,
    pub tested: bool,
    #[serde(rename = "match")]
    pub match_rules: MatchRules,
    pub soc_props: Vec<String>,
    pub untouchable: UntouchableList,
    /// Intocables genéricos de `_common`, que se suman a los del perfil.
    #[serde(default)]
    pub common_untouchable: UntouchableList,
    pub debloat: DebloatList,
    pub settings: SettingsFlags,
    pub apps: serde_json::Value,
    /// Guías (en `guides/`) del paso 8, en el orden en que se enseñan.
    #[serde(default)]
    pub phone_settings_guides: Vec<String>,
    /// Guías (en `guides/`) del paso 5, que hay que confirmar para seguir.
    #[serde(default)]
    pub installer_bypass_guides: Vec<String>,
    /// Solo en el perfil genérico y en los que `profile_for` hace a medida de un móvil.
    #[serde(default)]
    pub generic: Option<GenericRules>,
}

impl Profile {
    /// Intocables del perfil más los genéricos de `_common`.
    pub fn all_untouchable(&self) -> BTreeSet<String> {
        self.untouchable
            .iter()
            .chain(self.common_untouchable.iter())
            .map(|p| p.package.clone())
            .collect()
    }

    /// Todo paquete que el perfil menciona en alguna lista.
    pub fn listed_packages(&self) -> BTreeSet<String> {
        let mut set = self.all_untouchable();
        for (tier, _) in self.debloat.tiers() {
            set.extend(tier.packages.iter().map(|p| p.package.clone()));
        }
        // El filtro de instalación de Vivo se lee siempre en los perfiles de Vivo.
        if self
            .match_rules
            .brand
            .iter()
            .any(|b| b.eq_ignore_ascii_case("vivo"))
        {
            set.insert("com.vivo.appfilter".to_string());
        }
        set.extend(
            self.settings
                .installer_verifier_freeze
                .iter()
                .map(|f| f.package.clone()),
        );
        set.extend(
            self.settings
                .installer_network_block
                .iter()
                .map(|f| f.package.clone()),
        );
        collect_packages(&self.apps, &mut set);
        set
    }

    /// El verificador de instalaciones que el paso 5 congela, si `pkg` es uno.
    pub fn verifier_freeze(&self, pkg: &str) -> Option<&FreezeSpec> {
        self.settings
            .installer_verifier_freeze
            .iter()
            .find(|f| f.package == pkg)
    }

    /// ¿Es `pkg` una app a la que el paso 5 corta internet?
    pub fn blocks_network_of(&self, pkg: &str) -> bool {
        self.settings
            .installer_network_block
            .iter()
            .any(|f| f.package == pkg)
    }

    /// Ajustes que la app puede tocar (y por tanto debe guardar para restaurar).
    pub fn setting_keys(&self) -> Vec<(Namespace, String)> {
        let mut keys: Vec<_> = self
            .settings
            .installer_bypass_flags
            .iter()
            .map(|f| (f.namespace, f.key.clone()))
            .collect();
        keys.push((Namespace::Secure, "default_input_method".to_string()));
        keys
    }

    /// ¿Tiene este perfil algo que hacer o enseñar en el paso 5?
    pub fn has_installer_step(&self) -> bool {
        !self.settings.installer_bypass_flags.is_empty()
            || !self.settings.installer_verifier_freeze.is_empty()
            || !self.settings.installer_network_block.is_empty()
            || !self.installer_bypass_guides.is_empty()
    }

    /// Un perfil sin modelos confirmados no puede habilitar escrituras.
    pub fn allows_writes(&self) -> bool {
        !self.match_rules.models.is_empty()
    }

    /// ¿La ROM ignora esta operación de AppOps en la capa 3 de la limpieza?
    pub fn layer3_op_refused(&self, op: crate::adb::AppOp) -> bool {
        self.settings.layer3_appops_refused_by_rom.contains(&op)
    }
}

/// Recoge cada cadena bajo una clave `package` y cada cadena de los arrays bajo `packages`.
fn collect_packages(v: &serde_json::Value, out: &mut BTreeSet<String>) {
    match v {
        serde_json::Value::Object(map) => {
            for (k, child) in map {
                match (k.as_str(), child) {
                    ("package", serde_json::Value::String(s)) => {
                        out.insert(s.clone());
                    }
                    ("packages", serde_json::Value::Array(items)) => {
                        for item in items {
                            if let serde_json::Value::String(s) = item {
                                out.insert(s.clone());
                            }
                        }
                    }
                    _ => {}
                }
                collect_packages(child, out);
            }
        }
        serde_json::Value::Array(items) => items.iter().for_each(|i| collect_packages(i, out)),
        _ => {}
    }
}

#[derive(Deserialize)]
struct ProfileFile {
    id: String,
    display_name: String,
    #[serde(default)]
    tested: bool,
    #[serde(rename = "match")]
    match_rules: MatchRules,
    #[serde(default)]
    soc_props: Vec<String>,
    #[serde(default)]
    phone_settings_guides: Vec<String>,
    #[serde(default)]
    installer_bypass_guides: Vec<String>,
    #[serde(default)]
    generic: Option<GenericRules>,
    files: ProfileFiles,
}

#[derive(Deserialize)]
struct ProfileFiles {
    untouchable: String,
    debloat: String,
    settings: String,
    apps: String,
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T, ProfileError> {
    let shown = path.display().to_string();
    let text = std::fs::read_to_string(path).map_err(|source| ProfileError::Io {
        path: shown.clone(),
        source,
    })?;
    serde_json::from_str(&text).map_err(|source| ProfileError::Json {
        path: shown,
        source,
    })
}

/// Carga cada subcarpeta con `profile.json` (salvo `_common`) y la valida.
pub fn load_profiles(dir: &Path) -> Result<Vec<Profile>, ProfileError> {
    let common_path = dir.join("_common").join("untouchable.json");
    // Los intocables comunes son obligatorios: sin ellos la carga falla.
    let common: UntouchableList = read_json(&common_path)?;
    if common.iter().next().is_none() {
        return Err(ProfileError::Invalid {
            profile_id: "_common".into(),
            message: "la lista de intocables comunes está vacía".into(),
        });
    }

    let entries = std::fs::read_dir(dir).map_err(|source| ProfileError::Io {
        path: dir.display().to_string(),
        source,
    })?;
    let mut folders: Vec<_> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.is_dir()
                && p.file_name().is_some_and(|n| n != "_common")
                && p.join("profile.json").is_file()
        })
        .collect();
    folders.sort();

    let mut profiles = Vec::new();
    for folder in folders {
        let file: ProfileFile = read_json(&folder.join("profile.json"))?;
        let profile = Profile {
            id: file.id,
            display_name: file.display_name,
            tested: file.tested,
            match_rules: file.match_rules,
            soc_props: file.soc_props,
            untouchable: read_json(&folder.join(&file.files.untouchable))?,
            common_untouchable: common.clone(),
            debloat: read_json(&folder.join(&file.files.debloat))?,
            settings: read_json(&folder.join(&file.files.settings))?,
            apps: read_json(&folder.join(&file.files.apps))?,
            phone_settings_guides: file.phone_settings_guides,
            installer_bypass_guides: file.installer_bypass_guides,
            generic: file.generic,
        };
        if let Some(issue) = validate_profile(&profile).into_iter().next() {
            return Err(ProfileError::Invalid {
                profile_id: issue.profile_id,
                message: issue.message,
            });
        }
        profiles.push(profile);
    }
    Ok(profiles)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MatchResult {
    Supported {
        profile_id: String,
        tested: bool,
    },
    UnsupportedVersion {
        profile_id: String,
        reason: String,
    },
    /// Sin perfil propio que permita cambios: se trabaja con uno a medida (`profile_for`) hecho
    /// sobre `profile_id`. `reason`: por qué no vale el perfil de su marca, si lo hay.
    Generic {
        profile_id: String,
        reason: Option<String>,
    },
    NoProfile,
}

impl MatchResult {
    pub fn profile_id(&self) -> Option<&str> {
        match self {
            MatchResult::Supported { profile_id, .. }
            | MatchResult::UnsupportedVersion { profile_id, .. }
            | MatchResult::Generic { profile_id, .. } => Some(profile_id),
            MatchResult::NoProfile => None,
        }
    }

    /// ¿Se puede cambiar algo en este móvil con `profile`? En uno `Generic` solo vale el perfil
    /// hecho a su medida, nunca el de la marca tal cual.
    pub fn allows_writes_with(&self, profile: &Profile) -> bool {
        self.profile_id() == Some(profile.id.as_str())
            && match self {
                MatchResult::Supported { .. } => profile.allows_writes(),
                MatchResult::Generic { .. } => profile.generic.is_some(),
                MatchResult::UnsupportedVersion { .. } | MatchResult::NoProfile => false,
            }
    }
}

fn android_major(release: &str) -> Option<u32> {
    let digits: String = release
        .trim()
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse().ok()
}

fn check_profile(p: &Profile, props: &BTreeMap<String, String>) -> Option<MatchResult> {
    let get = |k: &str| props.get(k).map(|v| v.trim()).unwrap_or("");
    let brand = get("ro.product.brand");
    if !p
        .match_rules
        .brand
        .iter()
        .any(|b| b.eq_ignore_ascii_case(brand))
    {
        return None;
    }
    let unsupported = |reason: String| {
        Some(MatchResult::UnsupportedVersion {
            profile_id: p.id.clone(),
            reason,
        })
    };

    let region = p
        .match_rules
        .region_props
        .iter()
        .map(|k| get(k))
        .find(|v| !v.is_empty());
    if let (Some(region), Some(pattern)) = (region, &p.match_rules.region_pattern) {
        let same = Regex::new(pattern)
            .map(|re| re.is_match(region))
            .unwrap_or(false);
        if !same {
            return unsupported(format!(
                "La ROM de este móvil es de otra región ({region}): el perfil «{}» no vale para ella.",
                p.display_name
            ));
        }
    }

    let model = get("ro.product.model");
    if !p.match_rules.models.is_empty() && !p.match_rules.models.iter().any(|m| m == model) {
        return unsupported(format!(
            "El modelo {model} no está confirmado todavía para este perfil."
        ));
    }

    let wanted = p.match_rules.android_major;
    match android_major(get("ro.build.version.release")) {
        Some(v) if v == wanted => {}
        Some(v) => {
            return unsupported(format!(
                "Android {v} no está soportado todavía (este perfil es para Android {wanted})."
            ))
        }
        None => {
            return unsupported(format!(
                "No se pudo leer la versión de Android (este perfil es para Android {wanted})."
            ))
        }
    }

    let rom = p
        .match_rules
        .rom_props
        .iter()
        .map(|k| get(k))
        .find(|v| !v.is_empty())
        .unwrap_or("");
    let matches = Regex::new(&p.match_rules.rom_pattern)
        .map(|re| re.is_match(rom))
        .unwrap_or(false);
    if !matches {
        return unsupported(if rom.is_empty() {
            "No se reconoce la versión del sistema del móvil todavía.".to_string()
        } else {
            format!("La versión del sistema «{rom}» no está soportada todavía.")
        });
    }

    Some(MatchResult::Supported {
        profile_id: p.id.clone(),
        tested: p.tested,
    })
}

/// Busca el perfil que encaja con las propiedades del móvil.
pub fn match_profile(profiles: &[Profile], props: &BTreeMap<String, String>) -> MatchResult {
    let mut first_unsupported = None;
    for p in profiles {
        match check_profile(p, props) {
            Some(m @ MatchResult::Supported { .. }) => return m,
            Some(m) => {
                first_unsupported.get_or_insert(m);
            }
            None => {}
        }
    }
    first_unsupported.unwrap_or(MatchResult::NoProfile)
}

// ---- Guías en diapositivas --------------------------------------------------------

/// Zona de la ilustración que hay que tocar, en % de su ancho y alto.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// Pantalla de Ajustes que la diapositiva puede abrir en el móvil («Abrir en el móvil»).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenOnPhone {
    pub action: String,
    #[serde(default)]
    pub package: Option<String>,
}

/// Lo que la app lee del móvil para saber si el usuario ya hizo lo que pide la diapositiva.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "detail", rename_all = "snake_case")]
pub enum SlideCheck {
    Setting {
        namespace: Namespace,
        key: String,
        equals: String,
    },
    DefaultImeIsGboard,
    PackageEnabled {
        package: String,
    },
    PackageInstalled {
        package: String,
    },
}

/// Máximo de minutos que una diapositiva puede pedir esperar.
const MAX_WAIT_MINUTES: u32 = 60;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Slide {
    pub illustration: String,
    pub title: String,
    pub body: Vec<String>,
    #[serde(default)]
    pub highlight: Option<Rect>,
    #[serde(default)]
    pub only_novato: bool,
    #[serde(default)]
    pub open: Option<OpenOnPhone>,
    #[serde(default)]
    pub check: Option<SlideCheck>,
    #[serde(default)]
    pub wait_minutes: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Guide {
    pub id: String,
    pub title: String,
    pub slides: Vec<Slide>,
}

/// Diapositiva con el texto de su SVG, lista para la interfaz.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SlideDto {
    pub illustration: String,
    pub title: String,
    pub body: Vec<String>,
    pub highlight: Option<Rect>,
    pub only_novato: bool,
    pub open: Option<OpenOnPhone>,
    pub check: Option<SlideCheck>,
    pub wait_minutes: Option<u32>,
    pub svg: String,
}

/// Textos de una diapositiva en otro idioma. El SVG solo viene si hay ilustración propia.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SlideLocaleDto {
    pub title: String,
    pub body: Vec<String>,
    pub svg: Option<String>,
}

/// Título y diapositivas de una guía en otro idioma, ya con el español de respaldo.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GuideLocaleDto {
    pub title: String,
    pub slides: Vec<SlideLocaleDto>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GuideDto {
    pub id: String,
    pub title: String,
    pub slides: Vec<SlideDto>,
    /// Inglés, si hay `guides/en/<id>.json`. Si falta, la interfaz enseña el español.
    #[serde(default)]
    pub en: Option<GuideLocaleDto>,
}

/// Archivo opcional `guides/en/<id>.json`: solo título y textos, en el mismo orden.
#[derive(Debug, Default, Deserialize)]
struct GuideEnglishFile {
    #[serde(default)]
    title: String,
    #[serde(default)]
    slides: Vec<SlideEnglishFile>,
}

#[derive(Debug, Default, Deserialize)]
struct SlideEnglishFile {
    #[serde(default)]
    title: String,
    #[serde(default)]
    body: Vec<String>,
}

/// Nombre de un solo tramo, sin `..`, barras ni mayúsculas: `^[a-z0-9][a-z0-9-]*$`,
/// con `.svg` al final si `svg` es cierto. Así nada sale de la carpeta de perfiles.
fn is_safe_name(name: &str, svg: bool) -> bool {
    let stem = if svg {
        match name.strip_suffix(".svg") {
            Some(stem) => stem,
            None => return false,
        }
    } else {
        name
    };
    let mut chars = stem.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

fn check_name(profile_id: &str, what: &str, name: &str, svg: bool) -> Result<(), ProfileError> {
    if is_safe_name(name, svg) {
        Ok(())
    } else {
        Err(ProfileError::Invalid {
            profile_id: profile_id.to_string(),
            message: format!("{what} «{name}» no es un nombre válido"),
        })
    }
}

/// Carpeta de lo que vale para todas las marcas (intocables comunes y la guía para conectar,
/// que se enseña antes de saber qué móvil es).
pub const COMMON_PROFILE: &str = "_common";

/// Lee `<profiles_dir>/<profile_id>/guides/<guide_id>.json` y añade a cada diapositiva
/// el SVG de `<profiles_dir>/<profile_id>/illustrations/<illustration>`. `profile_id` puede ser
/// [`COMMON_PROFILE`].
///
/// El JSON actual es el español. Si existe `guides/en/<guide_id>.json`, se carga también
/// el inglés; un texto o una ilustración que falte se rellena con el español. Un archivo
/// inglés ilegible no tumba la guía: se queda el español.
pub fn load_guide(
    profiles_dir: &Path,
    profile_id: &str,
    guide_id: &str,
) -> Result<GuideDto, ProfileError> {
    if profile_id != COMMON_PROFILE {
        check_name(profile_id, "el perfil", profile_id, false)?;
    }
    check_name(profile_id, "la guía", guide_id, false)?;
    let folder = profiles_dir.join(profile_id);
    let guide: Guide = read_json(&folder.join("guides").join(format!("{guide_id}.json")))?;

    let mut slides = Vec::with_capacity(guide.slides.len());
    for slide in guide.slides {
        check_name(profile_id, "la ilustración", &slide.illustration, true)?;
        if let Some(open) = &slide.open {
            // Misma regla que usa la orden de escritura antes de llegar a adb.
            let cmd = WriteCommand::OpenSettings {
                action: open.action.clone(),
                package: open.package.clone(),
            };
            if cmd.validate().is_err() {
                return Err(ProfileError::Invalid {
                    profile_id: profile_id.to_string(),
                    message: format!(
                        "la diapositiva «{}» abre una pantalla no válida: «{}»",
                        slide.title, open.action
                    ),
                });
            }
        }
        if slide.wait_minutes.is_some_and(|m| m > MAX_WAIT_MINUTES) {
            return Err(ProfileError::Invalid {
                profile_id: profile_id.to_string(),
                message: format!(
                    "la diapositiva «{}» espera más de {MAX_WAIT_MINUTES} minutos",
                    slide.title
                ),
            });
        }
        let path = folder.join("illustrations").join(&slide.illustration);
        let svg = std::fs::read_to_string(&path).map_err(|source| ProfileError::Io {
            path: path.display().to_string(),
            source,
        })?;
        if !svg.starts_with("<svg") {
            return Err(ProfileError::Invalid {
                profile_id: profile_id.to_string(),
                message: format!("la ilustración «{}» no es un SVG", slide.illustration),
            });
        }
        slides.push(SlideDto {
            illustration: slide.illustration,
            title: slide.title,
            body: slide.body,
            highlight: slide.highlight,
            only_novato: slide.only_novato,
            open: slide.open,
            check: slide.check,
            wait_minutes: slide.wait_minutes,
            svg,
        });
    }
    let en = load_english_locale(&folder, guide_id, &guide.title, &slides);
    Ok(GuideDto {
        id: guide.id,
        title: guide.title,
        slides,
        en,
    })
}

/// Inglés opcional. No exige el archivo: sin él, o si no se puede leer, no hay inglés.
fn load_english_locale(
    folder: &Path,
    guide_id: &str,
    spanish_title: &str,
    slides: &[SlideDto],
) -> Option<GuideLocaleDto> {
    let path = folder
        .join("guides")
        .join("en")
        .join(format!("{guide_id}.json"));
    if !path.is_file() {
        return None;
    }
    let english: GuideEnglishFile = read_json(&path).ok()?;
    let title = nonempty(&english.title)
        .unwrap_or(spanish_title)
        .to_string();
    let slides = slides
        .iter()
        .enumerate()
        .map(|(i, slide)| {
            let overlay = english.slides.get(i);
            let title = overlay
                .and_then(|s| nonempty(&s.title))
                .unwrap_or(slide.title.as_str())
                .to_string();
            let body = overlay
                .map(|s| {
                    s.body
                        .iter()
                        .filter(|line| !line.trim().is_empty())
                        .cloned()
                        .collect::<Vec<_>>()
                })
                .filter(|body| !body.is_empty())
                .unwrap_or_else(|| slide.body.clone());
            SlideLocaleDto {
                title,
                body,
                svg: load_english_svg(folder, &slide.illustration),
            }
        })
        .collect();
    Some(GuideLocaleDto { title, slides })
}

fn nonempty(text: &str) -> Option<&str> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(text)
    }
}

/// SVG inglés opcional: `illustrations/en/<mismo nombre>`. Si falta o no es SVG, `None`.
fn load_english_svg(folder: &Path, illustration: &str) -> Option<String> {
    let path = folder.join("illustrations").join("en").join(illustration);
    let svg = std::fs::read_to_string(path).ok()?;
    svg.starts_with("<svg").then_some(svg)
}

#[cfg(test)]
pub(crate) fn test_profile() -> Profile {
    let pr = |p: &str| PkgReason {
        package: p.into(),
        reason: "motivo".into(),
    };
    Profile {
        id: "test".into(),
        display_name: "Test".into(),
        tested: false,
        match_rules: MatchRules {
            brand: vec!["vivo".into()],
            models: vec![],
            android_major: 17,
            rom_props: vec!["ro.vivo.os.version".into()],
            rom_pattern: r"(?i)(origin\s*os\s*7|^7(\.|$))".into(),
            ..Default::default()
        },
        soc_props: vec![],
        untouchable: UntouchableList {
            critical_ui_hardware_originos: vec![pr("com.vivo.abe")],
            ..Default::default()
        },
        common_untouchable: UntouchableList {
            critical_google_gms: vec![pr("com.google.android.gms")],
            ..Default::default()
        },
        debloat: DebloatList::default(),
        settings: SettingsFlags::default(),
        apps: serde_json::json!({}),
        phone_settings_guides: vec![],
        installer_bypass_guides: vec![],
        generic: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROFILES_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../profiles");

    fn props(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    fn vivo() -> Vec<Profile> {
        load_profiles(Path::new(PROFILES_DIR)).unwrap()
    }

    fn bundled(id: &str) -> Profile {
        vivo().into_iter().find(|p| p.id == id).unwrap()
    }

    const UAD_RECOMMENDED_NOT_LISTED_ON_A57: &[&str] = &[
        "com.samsung.android.vtcamerasettings",
        "com.samsung.ipservice",
        "com.google.android.ondevicepersonalization.services",
        "com.google.android.overlay.modules.healthfitness.forframework",
        "com.knox.vpn.proxyhandler",
        "com.google.android.gms.location.history",
        "com.samsung.android.cameraxservice",
        "com.android.theme.font.notoserifsource",
        "com.samsung.android.bbc.bbcagent",
        "com.samsung.android.shortcutbackupservice",
        "com.google.android.federatedcompute",
        "com.samsung.android.aircommandmanager",
        "com.android.providers.settings.auto_generated_rro_product__",
        "com.samsung.android.dbsc",
        "com.sec.location.nfwlocationprivacy",
        "com.google.android.feedback",
        "com.android.traceur",
        "com.sec.hearingadjust",
        "com.google.android.gms.supervision",
        "com.samsung.android.ipsgeofence",
        "com.samsung.android.hdmapp",
        "com.android.microdroid.empty_payload",
        "com.sec.android.app.billing",
        "com.samsung.android.mdx.kit",
        "com.samsung.sec.android.teegris.tui_service",
        "com.mygalaxy.service",
        "com.google.android.adservices.api",
        "com.samsung.android.sdk.handwriting",
        "com.samsung.android.networkdiagnostic",
        "com.google.mainline.adservices",
        "com.monotype.android.font.samsungone",
        "com.android.hotwordenrollment.okgoogle",
        "com.wsomacp",
        "com.samsung.gpuwatchapp",
        "com.sec.android.app.volumemonitorprovider",
        "com.samsung.android.privateaccesstokens",
        "com.android.hotwordenrollment.xgoogle",
        "com.sec.enterprise.knox.cloudmdm.smdms",
        "com.samsung.android.knox.zt.framework",
        "com.sec.location.nsflp2",
        "com.sec.android.app.ve.vebgm",
        "com.samsung.android.samsungpositioning",
        "com.samsung.android.server.wifi.mobilewips",
        "com.samsung.aasaservice",
        "com.samsung.faceservice",
        "com.monotype.android.font.foundation",
        "com.skms.android.agent",
    ];

    #[test]
    fn every_uad_recommended_a57_package_is_classified() {
        let p = bundled("samsung-oneui");
        let listed = p.listed_packages();
        for pkg in UAD_RECOMMENDED_NOT_LISTED_ON_A57 {
            assert!(listed.contains(*pkg), "{pkg} sin clasificar");
        }
        let tier4: Vec<&str> = p
            .debloat
            .tier_4_keep_or_restrict_only
            .packages
            .iter()
            .map(|e| e.package.as_str())
            .collect();
        let tier3: Vec<&str> = p
            .debloat
            .tier_3_optional_ask_user
            .packages
            .iter()
            .map(|e| e.package.as_str())
            .collect();
        for pkg in [
            "com.samsung.ipservice",
            "com.skms.android.agent",
            "com.monotype.android.font.foundation",
        ] {
            assert!(tier4.contains(&pkg), "{pkg} debe estar en el Tier 4");
            assert!(!tier3.contains(&pkg), "{pkg} no debe estar en el Tier 3");
        }
        let untouchable = p.all_untouchable();
        for pkg in [
            "com.samsung.faceservice",
            "com.sec.location.nsflp2",
            "com.samsung.android.samsungpositioning",
            "com.samsung.sec.android.teegris.tui_service",
        ] {
            assert!(untouchable.contains(pkg), "{pkg} debe ser intocable");
        }
        assert!(validate_profile(&p).is_empty());
    }

    #[test]
    fn bundled_profiles_load_and_validate() {
        let profiles = vivo();
        let ids: Vec<_> = profiles.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "generico",
                "honor-magicos",
                "oppo-coloros",
                "samsung-oneui",
                "vivo-originos7"
            ]
        );
        let p = &bundled("vivo-originos7");
        assert!(validate_profile(p).is_empty());
        let untouchable = p.all_untouchable();
        assert!(untouchable.contains("com.vivo.abe"));
        assert!(untouchable.contains("com.android.systemui"));
        let listed = p.listed_packages();
        assert!(listed.contains("com.vivo.appfilter"));
        assert!(listed.contains("com.kitsumed.shizucallrecorder"));
        assert!(listed.contains("com.baba.callvault"));
        assert!(p
            .setting_keys()
            .contains(&(Namespace::Secure, "default_input_method".to_string())));
        assert!(p.setting_keys().len() > 1);
    }

    /// Honor y OPPO se escribieron sin copia de un móvil real: solo miran hasta tener un modelo.
    #[test]
    fn honor_and_oppo_profiles_are_read_only_and_keep_the_critical_packages() {
        let honor = bundled("honor-magicos");
        let oppo = bundled("oppo-coloros");
        for p in [&honor, &oppo] {
            assert!(validate_profile(p).is_empty(), "{}", p.id);
            assert!(!p.allows_writes(), "{} no tiene modelo confirmado", p.id);
            assert!(p.has_installer_step(), "{}", p.id);
            assert_eq!(p.settings.installer_bypass_flags.len(), 3);
            assert!(p.settings.autostart.is_none());
            assert!(!p
                .settings
                .default_pem_whitelist_candidates
                .iter()
                .any(|c| c.contains("solcube")));
        }

        let u = honor.all_untouchable();
        for pkg in [
            "com.hihonor.systemmanager",
            "com.hihonor.packageinstaller",
            "com.hihonor.android.launcher",
            "com.hihonor.ddmp",
            "com.hihonor.dsdscardmanager",
            "com.huawei.lbs",
            "com.android.keyguard",
        ] {
            assert!(u.contains(pkg), "{pkg} debe ser intocable en Honor");
        }
        assert!(honor.settings.installer_verifier_freeze.is_empty());
        assert!(honor.blocks_network_of("com.hihonor.packageinstaller"));
        // YOYO se congela, no se borra (manual de Detri).
        for pkg in ["com.hihonor.magicvoice", "com.hihonor.voiceengine"] {
            assert_eq!(
                crate::safety::policy_action(&honor, pkg),
                Some((1, crate::safety::Action::Disable)),
                "{pkg}"
            );
        }

        let u = oppo.all_untouchable();
        for pkg in [
            "com.oplus.appplatform",
            "com.oplus.safecenter",
            "com.oplus.securitypermission",
            "com.coloros.phonemanager",
            "com.oplus.smartengine",
            "com.oplus.metis",
            "com.coloros.sceneservice",
            "com.coloros.bootreg",
        ] {
            assert!(u.contains(pkg), "{pkg} debe ser intocable en OPPO");
        }
        let freeze: Vec<_> = oppo
            .settings
            .installer_verifier_freeze
            .iter()
            .map(|f| f.package.as_str())
            .collect();
        assert_eq!(freeze, ["com.oplus.appdetail"]);
        assert!(oppo.settings.installer_network_block.is_empty());
        // Las apps del sistema de OPPO solo se desactivan; las chinas de usuario se quitan.
        assert_eq!(
            crate::safety::policy_action(&oppo, "com.heytap.browser"),
            Some((2, crate::safety::Action::Disable))
        );
        assert_eq!(
            crate::safety::policy_action(&oppo, "com.ss.android.ugc.aweme"),
            Some((2, crate::safety::Action::Uninstall))
        );
        assert_eq!(crate::safety::policy_action(&oppo, "com.oplus.ota"), None);
    }

    #[test]
    fn honor_and_oppo_are_recognised_by_their_rom() {
        let profiles = vivo();
        let honor = props(&[
            ("ro.product.brand", "HONOR"),
            ("ro.product.model", "WKL-AN20"),
            ("ro.build.version.release", "17"),
            ("ro.build.version.magic", "MagicOS_11.0.0"),
        ]);
        assert_eq!(
            match_profile(&profiles, &honor),
            MatchResult::Supported {
                profile_id: "honor-magicos".into(),
                tested: false
            }
        );
        // Sin ro.build.version.magic, la versión sale del número de compilación.
        let mut by_display = honor.clone();
        by_display.remove("ro.build.version.magic");
        by_display.insert(
            "ro.build.display.id".into(),
            "WKL-AN20 11.0.0.111(SP7C00E110R101P7)".into(),
        );
        assert!(matches!(
            match_profile(&profiles, &by_display),
            MatchResult::Supported { .. }
        ));
        let mut magic10 = honor.clone();
        magic10.insert("ro.build.version.magic".into(), "MagicOS_10.0.0".into());
        assert!(matches!(
            match_profile(&profiles, &magic10),
            MatchResult::UnsupportedVersion { .. }
        ));

        for brand in ["OPPO", "OnePlus"] {
            let oppo = props(&[
                ("ro.product.brand", brand),
                ("ro.product.model", "PLK110"),
                ("ro.build.version.release", "17"),
                ("ro.build.version.oplusrom", "V17.0.0"),
            ]);
            assert_eq!(
                match_profile(&profiles, &oppo),
                MatchResult::Supported {
                    profile_id: "oppo-coloros".into(),
                    tested: false
                },
                "{brand}"
            );
        }
        let coloros16 = props(&[
            ("ro.product.brand", "OPPO"),
            ("ro.build.version.release", "16"),
            ("ro.build.version.oplusrom", "V16.0.0"),
        ]);
        assert!(matches!(
            match_profile(&profiles, &coloros16),
            MatchResult::UnsupportedVersion { .. }
        ));
    }

    #[test]
    fn oppo_global_rom_is_not_the_china_profile() {
        // Copia real de un tester (22 dic 2026): OPPO Find X10 Pro Max con ROM europea
        // (CPH2913EEA, región EUEX). Sus listas no son las de la ROM china.
        let profiles = vivo();
        let eu = props(&[
            ("ro.product.brand", "OPPO"),
            ("ro.product.model", "CPH2913"),
            ("ro.build.version.release", "17"),
            ("ro.build.version.oplusrom", "V17.0.0"),
            ("ro.oplus.pipeline.region", "EUEX"),
            ("ro.oplus.image.my_region.type", "EUEX_all"),
        ]);
        match match_profile(&profiles, &eu) {
            MatchResult::UnsupportedVersion { profile_id, reason } => {
                assert_eq!(profile_id, "oppo-coloros");
                assert!(reason.contains("EUEX"), "{reason}");
                assert!(reason.contains("(China)"), "{reason}");
            }
            other => panic!("{other:?}"),
        }
        // Con la región china sigue siendo su perfil.
        let mut cn = eu.clone();
        cn.insert("ro.oplus.pipeline.region".into(), "CN".into());
        cn.insert("ro.oplus.image.my_region.type".into(), "CN_all".into());
        assert!(matches!(
            match_profile(&profiles, &cn),
            MatchResult::Supported { .. }
        ));
        // Sin ninguna propiedad de región no se decide por ella (como antes).
        let mut unknown = eu.clone();
        unknown.remove("ro.oplus.pipeline.region");
        unknown.remove("ro.oplus.image.my_region.type");
        assert!(matches!(
            match_profile(&profiles, &unknown),
            MatchResult::Supported { .. }
        ));
    }

    fn write_common(root: &Path) {
        std::fs::create_dir_all(root.join("_common")).unwrap();
        std::fs::copy(
            Path::new(PROFILES_DIR).join("_common/untouchable.json"),
            root.join("_common/untouchable.json"),
        )
        .unwrap();
    }

    fn copy_vivo_into(dst_root: &Path) {
        let src = Path::new(PROFILES_DIR).join("vivo-originos7");
        let dst = dst_root.join("vivo-originos7");
        std::fs::create_dir_all(&dst).unwrap();
        for f in std::fs::read_dir(src).unwrap() {
            let f = f.unwrap().path();
            if f.is_file() {
                std::fs::copy(&f, dst.join(f.file_name().unwrap())).unwrap();
            }
        }
    }

    #[test]
    fn missing_common_untouchable_fails_load() {
        let tmp = tempfile::tempdir().unwrap();
        copy_vivo_into(tmp.path());
        assert!(matches!(
            load_profiles(tmp.path()),
            Err(ProfileError::Io { .. })
        ));
    }

    #[test]
    fn unparsable_common_untouchable_fails_load() {
        let tmp = tempfile::tempdir().unwrap();
        copy_vivo_into(tmp.path());
        std::fs::create_dir(tmp.path().join("_common")).unwrap();
        std::fs::write(tmp.path().join("_common/untouchable.json"), "no es json").unwrap();
        assert!(matches!(
            load_profiles(tmp.path()),
            Err(ProfileError::Json { .. })
        ));
    }

    #[test]
    fn empty_common_untouchable_fails_load() {
        let tmp = tempfile::tempdir().unwrap();
        copy_vivo_into(tmp.path());
        std::fs::create_dir(tmp.path().join("_common")).unwrap();
        std::fs::write(
            tmp.path().join("_common/untouchable.json"),
            r#"{"critical_google_gms": []}"#,
        )
        .unwrap();
        match load_profiles(tmp.path()) {
            Err(ProfileError::Invalid { profile_id, .. }) => assert_eq!(profile_id, "_common"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn load_skips_common_and_folders_without_profile_json() {
        let tmp = tempfile::tempdir().unwrap();
        write_common(tmp.path());
        std::fs::create_dir(tmp.path().join("vacia")).unwrap();
        assert!(load_profiles(tmp.path()).unwrap().is_empty());
    }

    #[test]
    fn matches_vivo_android17_originos7() {
        let m = match_profile(
            &vivo(),
            &props(&[
                ("ro.product.brand", "vivo"),
                ("ro.product.model", "V2602A"),
                ("ro.build.version.release", "17"),
                ("ro.vivo.os.version", "7.0"),
            ]),
        );
        assert_eq!(
            m,
            MatchResult::Supported {
                profile_id: "vivo-originos7".into(),
                tested: false
            }
        );
    }

    #[test]
    fn brand_is_case_insensitive() {
        let m = match_profile(
            &vivo(),
            &props(&[
                ("ro.product.brand", "Vivo"),
                ("ro.product.model", "V2602A"),
                ("ro.build.version.release", "17"),
                ("ro.build.display.id", "OriginOS 7.0"),
            ]),
        );
        assert!(matches!(m, MatchResult::Supported { .. }));
    }

    #[test]
    fn android_16_is_unsupported_version() {
        let m = match_profile(
            &vivo(),
            &props(&[
                ("ro.product.brand", "vivo"),
                ("ro.product.model", "V2602A"),
                ("ro.build.version.release", "16"),
                ("ro.vivo.os.version", "6.0"),
            ]),
        );
        assert_eq!(
            m,
            MatchResult::UnsupportedVersion {
                profile_id: "vivo-originos7".into(),
                reason: "Android 16 no está soportado todavía (este perfil es para Android 17)."
                    .into(),
            }
        );
    }

    #[test]
    fn unknown_rom_is_unsupported_version() {
        let m = match_profile(
            &vivo(),
            &props(&[
                ("ro.product.brand", "vivo"),
                ("ro.build.version.release", "17"),
                ("ro.vivo.os.version", "6.1"),
            ]),
        );
        assert!(matches!(m, MatchResult::UnsupportedVersion { .. }));
    }

    #[test]
    fn model_not_in_list_is_unsupported() {
        let mut profiles = vec![bundled("vivo-originos7")];
        profiles[0].match_rules.models = vec!["V2500".into()];
        let m = match_profile(
            &profiles,
            &props(&[
                ("ro.product.brand", "vivo"),
                ("ro.product.model", "V9999"),
                ("ro.build.version.release", "17"),
                ("ro.vivo.os.version", "7.0"),
            ]),
        );
        assert!(matches!(m, MatchResult::UnsupportedVersion { .. }));
    }

    #[test]
    fn other_brand_is_no_profile() {
        let m = match_profile(
            &vivo(),
            &props(&[
                ("ro.product.brand", "xiaomi"),
                ("ro.build.version.release", "17"),
            ]),
        );
        assert_eq!(m, MatchResult::NoProfile);
    }

    #[test]
    fn profile_without_models_disallows_writes() {
        let mut p = test_profile();
        assert!(!p.allows_writes());
        p.match_rules.models.push("V2500".into());
        assert!(p.allows_writes());
    }

    #[test]
    fn listed_packages_collects_package_and_packages_keys() {
        let mut p = test_profile();
        p.apps = serde_json::json!({
            "a": [{"package": "com.a.one", "x": {"packages": ["com.b.two", "com.b.three"]}}],
            "packages": ["com.c.four", 5]
        });
        let listed = p.listed_packages();
        for k in ["com.a.one", "com.b.two", "com.b.three", "com.c.four"] {
            assert!(listed.contains(k), "{k}");
        }
    }

    #[test]
    fn optional_call_recorders_are_exclusive() {
        let p = &bundled("vivo-originos7");
        let opt = p.apps["optional_apps"].as_array().unwrap();
        assert_eq!(opt.len(), 2);
        assert_eq!(opt[0]["exclusive_group"], opt[1]["exclusive_group"]);
        assert_eq!(opt[0]["exclusive_group"], "call_recording");
        let cv = opt.iter().find(|a| a["id"] == "callvault").unwrap();
        assert_eq!(cv["level_min"], "avanzado");
        assert_eq!(cv["warning"], "fork_flagged_by_upstream");
        let sc = opt.iter().find(|a| a["id"] == "shizucallrecorder").unwrap();
        assert_eq!(sc["requires"], "com.hamondev.shevery");
    }

    #[test]
    fn invalid_bundled_style_profile_fails_load_with_id() {
        let tmp = tempfile::tempdir().unwrap();
        write_common(tmp.path());
        copy_vivo_into(tmp.path());
        let pj = tmp.path().join("vivo-originos7/profile.json");
        let text = std::fs::read_to_string(&pj)
            .unwrap()
            .replace("(?i)(origin", "((origin");
        std::fs::write(&pj, text).unwrap();
        match load_profiles(tmp.path()) {
            Err(ProfileError::Invalid {
                profile_id,
                message,
            }) => {
                assert_eq!(profile_id, "vivo-originos7");
                assert!(message.contains("rom_pattern"));
            }
            other => panic!("{other:?}"),
        }
    }
    #[test]
    fn samsung_profile_confirms_a57_and_has_no_vivo_packages() {
        let p = bundled("samsung-oneui");
        assert!(!p.tested);
        assert_eq!(p.match_rules.models, ["SM-A576B"]);
        assert!(validate_profile(&p).is_empty());
        let untouchable = p.all_untouchable();
        assert!(untouchable.contains("com.sec.android.app.launcher"));
        assert!(untouchable.contains("com.android.systemui"));
        let listed = p.listed_packages();
        assert!(!listed.iter().any(|pkg| pkg.starts_with("com.vivo.")));
        assert!(p.settings.installer_bypass_flags.is_empty());
    }

    #[test]
    fn installer_verifier_and_network_block_are_per_brand() {
        let vivo = bundled("vivo-originos7");
        let freeze: Vec<&str> = vivo
            .settings
            .installer_verifier_freeze
            .iter()
            .map(|f| f.package.as_str())
            .collect();
        assert_eq!(freeze, ["com.vivo.appfilter"]);
        assert!(vivo.verifier_freeze("com.vivo.appfilter").is_some());
        // En Vivo el instalador solo se queda sin internet: el paquete sigue siendo intocable.
        assert!(vivo.blocks_network_of("com.android.packageinstaller"));
        assert!(vivo
            .all_untouchable()
            .contains("com.android.packageinstaller"));
        assert!(vivo
            .verifier_freeze("com.android.packageinstaller")
            .is_none());
        let samsung = bundled("samsung-oneui");
        assert!(samsung.settings.installer_verifier_freeze.is_empty());
        assert!(samsung.settings.installer_network_block.is_empty());
    }

    #[test]
    fn common_untouchables_cover_core_packages_seen_on_real_phones() {
        let common = bundled("vivo-originos7").common_untouchable;
        let names: BTreeSet<_> = common.iter().map(|p| p.package.as_str()).collect();
        for pkg in [
            "com.google.android.packageinstaller",
            "com.android.shell",
            "com.android.server.telecom",
            "com.android.providers.telephony",
            "com.google.android.ext.services",
            "com.google.android.networkstack",
            "com.google.android.connectivity.resources",
        ] {
            assert!(names.contains(pkg), "{pkg}");
        }
    }

    #[test]
    fn matches_samsung_android17_oneui9() {
        let m = match_profile(
            &vivo(),
            &props(&[
                ("ro.product.brand", "samsung"),
                ("ro.product.model", "SM-A576B"),
                ("ro.build.version.release", "17"),
                ("ro.build.version.oneui", "90000"),
            ]),
        );
        assert_eq!(
            m,
            MatchResult::Supported {
                profile_id: "samsung-oneui".into(),
                tested: false
            }
        );
    }

    #[test]
    fn samsung_on_android_16_is_unsupported_version() {
        let m = match_profile(
            &vivo(),
            &props(&[
                ("ro.product.brand", "samsung"),
                ("ro.build.version.release", "16"),
                ("ro.build.version.oneui", "80500"),
            ]),
        );
        assert!(matches!(
            m,
            MatchResult::UnsupportedVersion { ref profile_id, .. } if profile_id == "samsung-oneui"
        ));
    }

    #[test]
    fn bundled_samsung_guide_loads() {
        let g = load_guide(Path::new(PROFILES_DIR), "samsung-oneui", "connect-usb").unwrap();
        assert_eq!(g.id, "connect-usb");
        assert_eq!(g.slides.len(), 5);
        for s in &g.slides {
            assert!(s.svg.starts_with("<svg"), "{}", s.illustration);
            assert!(
                !s.svg.contains("vivo") && !s.svg.contains("OriginOS"),
                "{}",
                s.illustration
            );
            assert!(!s.title.is_empty() && !s.body.is_empty());
            if let Some(r) = &s.highlight {
                assert!(r.x >= 0.0 && r.y >= 0.0 && r.x + r.w <= 100.0 && r.y + r.h <= 100.0);
            }
        }
        assert!(g
            .slides
            .iter()
            .any(|s| s.body.iter().any(|l| l.contains("Bloqueador automático"))));
    }

    #[test]
    fn bundled_guides_load() {
        let g = load_guide(Path::new(PROFILES_DIR), "vivo-originos7", "connect-usb").unwrap();
        let common = load_guide(Path::new(PROFILES_DIR), COMMON_PROFILE, "connect-usb").unwrap();
        let wireless =
            load_guide(Path::new(PROFILES_DIR), COMMON_PROFILE, "connect-wireless").unwrap();
        assert_eq!(wireless.slides.len(), 4);
        assert!(wireless.slides.iter().all(|s| !s.only_novato
            && s.open.is_none()
            && s.check.is_none()
            && s.wait_minutes.is_none()));
        assert_eq!(
            wireless.slides[0].title,
            "Conecta el móvil a la misma Wi-Fi"
        );
        assert_eq!(
            wireless.en.as_ref().map(|e| e.title.as_str()),
            Some("Connect the phone without a cable")
        );
        let wireless_text: String = wireless
            .slides
            .iter()
            .flat_map(|s| s.body.clone())
            .collect();
        assert!(wireless_text.contains("Vincular dispositivo con código"));
        assert!(!wireless_text.contains("QR"));
        assert_eq!(common.slides.len(), 5);
        assert!(common.slides.iter().all(|s| s.svg.contains("<svg")));
        // Antes de conectar no se sabe la marca: la guía común las nombra todas.
        let text: String = common.slides.iter().flat_map(|s| s.body.clone()).collect();
        for brand in [
            "Vivo", "Samsung", "Xiaomi", "OPPO", "OnePlus", "Realme", "Honor",
        ] {
            assert!(text.contains(brand), "{brand}");
        }
        assert_eq!(g.id, "connect-usb");
        assert_eq!(g.slides.len(), 5);
        for s in &g.slides {
            assert!(s.svg.starts_with("<svg"), "{}", s.illustration);
            assert!(!s.title.is_empty() && !s.body.is_empty());
            if let Some(r) = &s.highlight {
                assert!(r.x >= 0.0 && r.y >= 0.0 && r.x + r.w <= 100.0 && r.y + r.h <= 100.0);
            }
        }
        assert!(g.slides.iter().any(|s| s.only_novato));
        assert!(g.slides.iter().any(|s| !s.only_novato));
    }

    fn write_guide(root: &Path, illustration: &str) {
        let dir = root.join("p");
        std::fs::create_dir_all(dir.join("guides")).unwrap();
        std::fs::create_dir_all(dir.join("illustrations")).unwrap();
        std::fs::write(
            dir.join("illustrations/ok.svg"),
            r#"<svg xmlns="http://www.w3.org/2000/svg"/>"#,
        )
        .unwrap();
        let guide = serde_json::json!({
            "id": "g", "title": "Guía",
            "slides": [{ "illustration": illustration, "title": "T", "body": ["b"] }]
        });
        std::fs::write(dir.join("guides/g.json"), guide.to_string()).unwrap();
    }

    #[test]
    fn missing_illustration_is_error() {
        let tmp = tempfile::tempdir().unwrap();
        write_guide(tmp.path(), "ok.svg");
        let g = load_guide(tmp.path(), "p", "g").unwrap();
        assert!(g.slides[0].highlight.is_none() && !g.slides[0].only_novato);
        write_guide(tmp.path(), "no-existe.svg");
        assert!(matches!(
            load_guide(tmp.path(), "p", "g"),
            Err(ProfileError::Io { .. })
        ));
    }

    #[test]
    fn guide_names_cannot_escape_profiles_dir() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("profiles");
        write_guide(&root, "ok.svg");
        // Un SVG fuera de la carpeta de perfiles, al que apuntan los intentos.
        std::fs::write(tmp.path().join("fuera.svg"), "<svg/>").unwrap();
        for (profile, guide) in [
            ("..", "g"),
            ("../profiles/p", "g"),
            ("p", "../p/guides/g"),
            ("p", "..\\g"),
            ("p", "a/g"),
            ("P", "g"),
            ("", "g"),
            ("p", "g.json"),
        ] {
            assert!(
                matches!(
                    load_guide(&root, profile, guide),
                    Err(ProfileError::Invalid { .. })
                ),
                "{profile} {guide}"
            );
        }
        for illustration in [
            "../../../fuera.svg",
            "..\\..\\fuera.svg",
            "/fuera.svg",
            "ok.png",
            ".svg",
        ] {
            write_guide(&root, illustration);
            assert!(
                matches!(
                    load_guide(&root, "p", "g"),
                    Err(ProfileError::Invalid { .. })
                ),
                "{illustration}"
            );
        }
    }

    fn write_extras_guide(root: &Path, extras: serde_json::Value) {
        write_guide(root, "ok.svg");
        let mut slide =
            serde_json::json!({ "illustration": "ok.svg", "title": "T", "body": ["b"] });
        slide
            .as_object_mut()
            .unwrap()
            .extend(extras.as_object().unwrap().clone());
        let guide = serde_json::json!({ "id": "g", "title": "Guía", "slides": [slide] });
        std::fs::write(
            root.join("p").join("guides").join("g.json"),
            guide.to_string(),
        )
        .unwrap();
    }

    #[test]
    fn slide_extras_parse_and_validate() {
        let tmp = tempfile::tempdir().unwrap();
        for check in [
            serde_json::json!({ "kind": "setting", "detail": {
                "namespace": "secure", "key": "tts_default_synth", "equals": "com.google.android.tts" } }),
            serde_json::json!({ "kind": "default_ime_is_gboard" }),
            serde_json::json!({ "kind": "package_enabled", "detail": { "package": "com.a.b" } }),
            serde_json::json!({ "kind": "package_installed", "detail": { "package": "com.a.b" } }),
        ] {
            write_extras_guide(
                tmp.path(),
                serde_json::json!({
                    "open": { "action": "android.settings.APPLICATION_DETAILS_SETTINGS",
                              "package": "com.google.android.tts" },
                    "check": check,
                    "wait_minutes": 30
                }),
            );
            let g = load_guide(tmp.path(), "p", "g").unwrap();
            let s = &g.slides[0];
            assert_eq!(
                s.open,
                Some(OpenOnPhone {
                    action: "android.settings.APPLICATION_DETAILS_SETTINGS".into(),
                    package: Some("com.google.android.tts".into()),
                })
            );
            assert!(s.check.is_some());
            assert_eq!(s.wait_minutes, Some(30));
        }
        write_extras_guide(tmp.path(), serde_json::json!({ "wait_minutes": 60 }));
        assert!(load_guide(tmp.path(), "p", "g").is_ok());

        let invalid = |extras: serde_json::Value| {
            write_extras_guide(tmp.path(), extras);
            matches!(
                load_guide(tmp.path(), "p", "g"),
                Err(ProfileError::Invalid { .. })
            )
        };
        assert!(invalid(
            serde_json::json!({ "open": { "action": "android.settings.X;reboot" } })
        ));
        assert!(invalid(serde_json::json!({
            "open": { "action": "android.settings.WIFI_SETTINGS", "package": "x;y" }
        })));
        assert!(invalid(
            serde_json::json!({ "open": { "action": "otra.cosa" } })
        ));
        assert!(invalid(serde_json::json!({ "wait_minutes": 90 })));
        assert!(invalid(serde_json::json!({ "wait_minutes": 61 })));
    }

    #[test]
    fn old_guides_still_load() {
        for profile in ["vivo-originos7", "samsung-oneui"] {
            let g = load_guide(Path::new(PROFILES_DIR), profile, "connect-usb").unwrap();
            for s in &g.slides {
                assert!(s.open.is_none() && s.check.is_none() && s.wait_minutes.is_none());
            }
        }
    }

    fn write_english(root: &Path, json: &str) {
        let dir = root.join("p").join("guides").join("en");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("g.json"), json).unwrap();
    }

    fn bundled_guide_ids() -> Vec<(String, String)> {
        let mut all = vec![
            (COMMON_PROFILE.into(), "connect-usb".into()),
            (COMMON_PROFILE.into(), "connect-wireless".into()),
        ];
        for profile in [
            "vivo-originos7",
            "samsung-oneui",
            "honor-magicos",
            "oppo-coloros",
        ] {
            let dir = Path::new(PROFILES_DIR).join(profile).join("guides");
            for entry in std::fs::read_dir(&dir).unwrap() {
                let name = entry.unwrap().file_name();
                let name = name.to_string_lossy();
                if let Some(id) = name.strip_suffix(".json") {
                    all.push((profile.into(), id.into()));
                }
            }
        }
        all
    }

    #[test]
    fn bundled_english_guides_load() {
        let all = bundled_guide_ids();
        assert_eq!(all.len(), 19);
        for (profile, id) in &all {
            let g = load_guide(Path::new(PROFILES_DIR), profile, id)
                .unwrap_or_else(|e| panic!("la guía {id} de {profile} no carga: {e}"));
            let en =
                g.en.unwrap_or_else(|| panic!("la guía {id} de {profile} no tiene inglés"));
            assert_eq!(en.slides.len(), g.slides.len(), "{profile}/{id}");
            assert!(!en.title.is_empty(), "{profile}/{id}");
            assert_ne!(en.title, g.title, "{profile}/{id}");
            for (spanish, english) in g.slides.iter().zip(&en.slides) {
                assert!(
                    !english.title.is_empty() && !english.body.is_empty(),
                    "{id}"
                );
                let svg = english
                    .svg
                    .as_ref()
                    .unwrap_or_else(|| panic!("{profile}/{id}: falta el SVG en inglés"));
                assert!(svg.starts_with("<svg"), "{}", spanish.illustration);
                assert_ne!(svg, &spanish.svg, "{profile}/{}", spanish.illustration);
            }
        }
        let common = load_guide(Path::new(PROFILES_DIR), COMMON_PROFILE, "connect-usb").unwrap();
        assert_eq!(common.title, "Conectar el móvil por cable USB");
        assert_eq!(
            common.en.unwrap().title,
            "Connect the phone with a USB cable"
        );
    }

    #[test]
    fn bundled_english_illustrations_are_used() {
        let g = load_guide(Path::new(PROFILES_DIR), COMMON_PROFILE, "connect-usb").unwrap();
        assert!(g.slides[0]
            .svg
            .contains("Ajustes de Samsung: Acerca del teléfono"));
        let en_svg = g.en.unwrap().slides[0].svg.clone().expect("SVG en inglés");
        assert!(en_svg.contains("Samsung Settings: «Acerca del teléfono»"));
        assert!(
            en_svg.contains(">Ajustes<"),
            "la pantalla dibujada sigue en español"
        );
    }

    #[test]
    fn guide_with_english_loads_english_texts() {
        let tmp = tempfile::tempdir().unwrap();
        write_guide(tmp.path(), "ok.svg");
        write_english(
            tmp.path(),
            r#"{ "title": "English guide", "slides": [{ "title": "English slide", "body": ["English body"] }] }"#,
        );
        let g = load_guide(tmp.path(), "p", "g").unwrap();
        assert_eq!(g.title, "Guía");
        assert_eq!(g.slides[0].title, "T");
        let en = g.en.expect("la guía de prueba tiene inglés");
        assert_eq!(en.title, "English guide");
        assert_eq!(en.slides[0].title, "English slide");
        assert_eq!(en.slides[0].body, ["English body"]);
        assert!(en.slides[0].svg.is_none());
    }

    #[test]
    fn guide_without_english_falls_back_to_spanish() {
        let tmp = tempfile::tempdir().unwrap();
        write_guide(tmp.path(), "ok.svg");
        let g = load_guide(tmp.path(), "p", "g").unwrap();
        assert!(g.en.is_none());
        assert_eq!(g.title, "Guía");
        assert_eq!(g.slides[0].title, "T");
        assert_eq!(g.slides[0].body, ["b"]);
    }

    #[test]
    fn partial_or_broken_english_falls_back_to_spanish() {
        let tmp = tempfile::tempdir().unwrap();
        write_guide(tmp.path(), "ok.svg");
        write_english(tmp.path(), "{ esto no es json");
        let broken = load_guide(tmp.path(), "p", "g").unwrap();
        assert!(broken.en.is_none());
        assert_eq!(broken.slides[0].title, "T");

        write_english(
            tmp.path(),
            r#"{ "title": "  ", "slides": [{ "title": "", "body": [] }] }"#,
        );
        let empty = load_guide(tmp.path(), "p", "g").unwrap();
        let en = empty.en.expect("el archivo existe");
        assert_eq!(en.title, "Guía");
        assert_eq!(en.slides[0].title, "T");
        assert_eq!(en.slides[0].body, ["b"]);
    }

    #[test]
    fn english_illustration_is_used_when_present() {
        let tmp = tempfile::tempdir().unwrap();
        write_guide(tmp.path(), "ok.svg");
        write_english(
            tmp.path(),
            r#"{ "title": "English guide", "slides": [{ "title": "English slide", "body": ["English body"] }] }"#,
        );
        let en_dir = tmp.path().join("p").join("illustrations").join("en");
        std::fs::create_dir_all(&en_dir).unwrap();
        std::fs::write(
            en_dir.join("ok.svg"),
            r#"<svg xmlns="http://www.w3.org/2000/svg"><text>EN</text></svg>"#,
        )
        .unwrap();
        let g = load_guide(tmp.path(), "p", "g").unwrap();
        let svg = g.en.unwrap().slides[0]
            .svg
            .clone()
            .expect("hay SVG en inglés");
        assert!(svg.contains("EN"));
        assert!(!g.slides[0].svg.contains("EN"));
    }

    #[test]
    fn every_phone_guide_loads() {
        let mut all: Vec<(String, String)> = Vec::new();
        for p in vivo() {
            for id in p
                .phone_settings_guides
                .iter()
                .chain(&p.installer_bypass_guides)
            {
                all.push((p.id.clone(), id.clone()));
            }
        }
        all.push(("vivo-originos7".into(), "servicios-google".into()));
        assert!(all.iter().any(|(p, _)| p == "honor-magicos"));
        assert!(all.iter().any(|(p, _)| p == "oppo-coloros"));
        for (profile, id) in &all {
            let g = load_guide(Path::new(PROFILES_DIR), profile, id)
                .unwrap_or_else(|e| panic!("la guía {id} de {profile} no carga: {e}"));
            assert!(g.slides.len() >= 2, "{id} tiene menos de 2 diapositivas");
            for s in &g.slides {
                if let Some(r) = &s.highlight {
                    let inside = r.x >= 0.0
                        && r.y >= 0.0
                        && r.w > 0.0
                        && r.h > 0.0
                        && r.x + r.w <= 100.0
                        && r.y + r.h <= 100.0;
                    assert!(
                        inside,
                        "{id}: «{}» tiene un resaltado fuera del 0–100",
                        s.title
                    );
                }
                assert!(
                    !s.body.is_empty() && s.body.len() <= 4,
                    "{id}: «{}»",
                    s.title
                );
                assert!(
                    s.svg.contains(r#"viewBox="0 0 360 780""#),
                    "{id}: «{}» no usa el marco 360x780",
                    s.illustration
                );
            }
        }
        let launcher = load_guide(Path::new(PROFILES_DIR), "vivo-originos7", "launcher").unwrap();
        assert_eq!(launcher.slides.last().unwrap().wait_minutes, Some(30));
    }

    fn guide_titles(id: &str) -> Vec<String> {
        load_guide(Path::new(PROFILES_DIR), "vivo-originos7", id)
            .unwrap()
            .slides
            .into_iter()
            .map(|s| s.title)
            .collect()
    }

    #[test]
    fn installerx_guide_pairs_shevery_before_anything_that_needs_it() {
        let titles = guide_titles("installerx-shevery");
        assert_eq!(
            titles,
            [
                "Busca Vincular dispositivo con código",
                "Escribe el código de 6 dígitos",
                "Deja Shevery listo",
                "Elige Shizuku como Authorizer",
                "Autoriza InstallerX Revived en Shevery",
                "Abre los .apk con InstallerX",
            ]
        );
        let g = load_guide(
            Path::new(PROFILES_DIR),
            "vivo-originos7",
            "installerx-shevery",
        )
        .unwrap();
        assert_eq!(
            g.slides[0].open.as_ref().map(|o| o.action.as_str()),
            Some("android.settings.APPLICATION_DEVELOPMENT_SETTINGS")
        );
    }

    #[test]
    fn tts_guide_opens_the_voice_screen_on_the_slide_that_looks_for_it() {
        let g = load_guide(Path::new(PROFILES_DIR), "vivo-originos7", "tts-voz-google").unwrap();
        assert!(g.slides[0].open.is_none());
        assert_eq!(g.slides[1].title, "Abre Salida de texto a voz");
        assert_eq!(
            g.slides[1].open.as_ref().map(|o| o.action.as_str()),
            Some("com.android.settings.TTS_SETTINGS")
        );
    }

    #[test]
    fn vivo_profile_lists_phone_guides() {
        assert_eq!(bundled("vivo-originos7").phone_settings_guides.len(), 7);
        assert!(bundled("samsung-oneui").phone_settings_guides.is_empty());
    }

    #[test]
    fn vivo_installer_step_guides_and_what_originos_refuses() {
        let vivo = bundled("vivo-originos7");
        assert_eq!(
            vivo.installer_bypass_guides,
            [
                "instalador-seguridad",
                "installerx-shevery",
                "cortar-red-instalador"
            ]
        );
        // Una guía va en un solo paso.
        assert!(vivo
            .installer_bypass_guides
            .iter()
            .all(|g| !vivo.phone_settings_guides.contains(g)));
        // Visto en el X500 real (16 dic): ni los 3 ajustes ni el congelado se quedan.
        assert!(vivo
            .settings
            .installer_bypass_flags
            .iter()
            .all(|f| f.refused_by_rom));
        assert!(vivo
            .settings
            .installer_verifier_freeze
            .iter()
            .all(|f| f.refused_by_rom));
        assert!(vivo.layer3_op_refused(crate::adb::AppOp::RunInBackground));
        assert!(vivo.layer3_op_refused(crate::adb::AppOp::RunAnyInBackground));
        assert!(!vivo.layer3_op_refused(crate::adb::AppOp::WakeLock));
        assert_eq!(
            vivo.settings.notif_appops_refused_by_rom,
            [
                crate::adb::AppOp::UseFullScreenIntent,
                crate::adb::AppOp::ScheduleExactAlarm,
                crate::adb::AppOp::AutoRevokePermissionsIfUnused,
            ]
        );
        assert!(vivo.has_installer_step());
        let samsung = bundled("samsung-oneui");
        assert!(samsung.installer_bypass_guides.is_empty());
        assert!(!samsung.has_installer_step());
        for other in ["samsung-oneui", "honor-magicos", "oppo-coloros"] {
            assert!(
                bundled(other)
                    .settings
                    .layer3_appops_refused_by_rom
                    .is_empty(),
                "{other}"
            );
        }
    }
}
