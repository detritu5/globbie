//! Copia de seguridad de solo lectura del estado del móvil.
//!
//! `capture_snapshot` lo construye todo en memoria; solo si termina bien se llama a
//! `save_snapshot`. Así un fallo a mitad (móvil desconectado, `unauthorized`) no deja nada guardado.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use thiserror::Error;
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

use crate::adb::guard::is_read_only_shell;
use crate::adb::{
    parse_getprop, parse_package_list, parse_package_paths, parse_settings_list, Adb, AdbError,
    PackageState,
};
use crate::edition::Edition;
use crate::profiles::{
    every_untouchable, match_or_generic, needs_installer_step, MatchResult, Namespace, Profile,
};
use crate::session::{SessionDir, SessionStore};

/// Fabricante del SoC. Con serde en `snake_case`: `"media_tek"`, `"qualcomm"`, `"unknown"` y
/// `{"other": "Samsung"}` (variante con dato, etiquetado externo por defecto de serde).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Soc {
    MediaTek,
    Qualcomm,
    Other(String),
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceFacts {
    pub brand: String,
    pub model: String,
    pub device: String,
    pub market_name: Option<String>,
    pub android_release: String,
    pub sdk: u32,
    pub build_display: String,
    pub rom_version: Option<String>,
    pub soc: Soc,
    pub abi: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackageLists {
    pub all: BTreeSet<String>,
    pub system: BTreeSet<String>,
    pub disabled: BTreeSet<String>,
    pub third_party: BTreeSet<String>,
    /// Desinstalados para el usuario 0 pero aún en la imagen (`-u` menos `all`).
    pub uninstalled_user0: BTreeSet<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum SettingValue {
    Value(String),
    Absent,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettingSnapshot {
    pub namespace: Namespace,
    pub key: String,
    pub value: SettingValue,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackagePresence {
    pub package: String,
    pub installed: bool,
    pub disabled: bool,
    pub path: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snapshot {
    pub schema: u32,
    pub captured_at: String,
    pub serial: String,
    pub props: BTreeMap<String, String>,
    pub device: DeviceFacts,
    pub packages: PackageLists,
    pub ime_enabled: Vec<String>,
    pub settings: Vec<SettingSnapshot>,
    pub listed: Vec<PackagePresence>,
    pub deviceidle_whitelist: Vec<String>,
    pub crash_log: String,
    pub profile_match: MatchResult,
    /// Intocables del perfil presentes en el móvil. Se calcula al capturar porque el resumen
    /// no tiene acceso al perfil.
    #[serde(default)]
    pub untouchable_present: usize,
    /// `settings list <ns>` completo: espacio de nombres (`global`, `secure`, `system`) →
    /// clave → valor. Añadido sin cambiar `schema`: las copias anteriores lo leen vacío.
    #[serde(default)]
    pub settings_all: BTreeMap<String, BTreeMap<String, String>>,
    /// `pm list packages -f`: paquete → ruta de su apk.
    #[serde(default)]
    pub package_paths: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SnapshotSummary {
    /// Serial del móvil de la copia.
    pub serial: String,
    /// Marca detectada (`ro.product.brand`).
    pub brand: String,
    pub model: String,
    pub market_name: Option<String>,
    pub rom_version: Option<String>,
    pub android_release: String,
    pub soc: Soc,
    pub package_count: usize,
    pub disabled_count: usize,
    pub third_party_count: usize,
    pub untouchable_present: usize,
    pub profile_match: MatchResult,
    /// Nombre del perfil de limpieza elegido por marca y modelo (p. ej. «Vivo · OriginOS 7»).
    pub profile_name: Option<String>,
    /// El perfil es compatible con este móvil y tiene modelos confirmados: se puede limpiar.
    pub writes_allowed: bool,
    /// El perfil tiene ajustes del instalador (paso 5). Samsung no los necesita.
    pub installer_step: bool,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum SnapshotError {
    #[error("se perdió el móvil durante la copia: {0}")]
    DeviceLost(String),
    #[error(transparent)]
    Adb(AdbError),
    #[error("la copia salió vacía: {0}")]
    Empty(&'static str),
}

impl From<AdbError> for SnapshotError {
    fn from(e: AdbError) -> Self {
        match e {
            AdbError::DeviceLost(s) => SnapshotError::DeviceLost(s),
            other => SnapshotError::Adb(other),
        }
    }
}

impl PackageState {
    /// Estado de un paquete según las listas de una copia: `None` si el móvil nunca lo tuvo
    /// (ni instalado ni desinstalado solo para el usuario 0).
    pub fn from_lists(l: &PackageLists, pkg: &str) -> Option<PackageState> {
        if !l.all.contains(pkg) && !l.uninstalled_user0.contains(pkg) {
            return None;
        }
        Some(PackageState {
            installed: l.all.contains(pkg),
            disabled: l.disabled.contains(pkg),
        })
    }
}

impl Snapshot {
    /// Copia de `self` con lo que el verificador mira del móvil leído otra vez del móvil real:
    /// `all`, `disabled`, `uninstalled_user0` y el teclado predeterminado. Solo lecturas; el
    /// resto (`serial`, `device`, `profile_match`…) queda igual.
    pub fn refreshed(&self, adb: &Adb) -> Result<Snapshot, AdbError> {
        let list = |flag: Option<&str>| -> Result<BTreeSet<String>, AdbError> {
            let mut argv = vec!["pm", "list", "packages"];
            argv.extend(flag);
            Ok(parse_package_list(&adb.shell_read(&argv)?))
        };
        let all = list(None)?;
        let disabled = list(Some("-d"))?;
        let with_uninstalled = list(Some("-u"))?;
        let ime = adb.shell_read(&["settings", "get", "secure", "default_input_method"])?;
        let ime = ime.trim();
        let value = if ime == "null" {
            SettingValue::Absent
        } else {
            SettingValue::Value(ime.to_string())
        };

        let mut fresh = self.clone();
        fresh.packages.uninstalled_user0 = with_uninstalled.difference(&all).cloned().collect();
        fresh.packages.all = all;
        fresh.packages.disabled = disabled;
        let ime_setting = fresh
            .settings
            .iter_mut()
            .find(|s| s.namespace == Namespace::Secure && s.key == "default_input_method");
        match ime_setting {
            Some(s) => s.value = value,
            None => fresh.settings.push(SettingSnapshot {
                namespace: Namespace::Secure,
                key: "default_input_method".to_string(),
                value,
            }),
        }
        Ok(fresh)
    }

    /// Perfil con el que se reconoció el móvil (compatible o de otra versión), si está en
    /// `profiles`.
    pub fn profile_of<'a>(&self, profiles: &'a [Profile]) -> Option<&'a Profile> {
        base_profile(&self.profile_match, profiles)
    }

    /// Vuelve a buscar el perfil con las propiedades guardadas: una copia de una versión anterior
    /// de Globbie pudo quedar «sin perfil».
    pub fn rematch(&mut self, profiles: &[Profile]) {
        self.profile_match = match_or_generic(profiles, &self.props);
    }

    pub fn summary(&self, profiles: &[Profile]) -> SnapshotSummary {
        self.summary_in(profiles, Edition::CURRENT)
    }

    /// Resumen para una edición concreta. En la de testers `writes_allowed` es siempre `false`:
    /// la copia nunca ofrece seguir al paso 4.
    pub fn summary_in(&self, profiles: &[Profile], edition: Edition) -> SnapshotSummary {
        let profile = self.profile_of(profiles);
        SnapshotSummary {
            writes_allowed: edition.allows_writes()
                && match self.profile_match {
                    MatchResult::Supported { .. } => profile.is_some_and(Profile::allows_writes),
                    MatchResult::Generic { .. } => profile.is_some(),
                    MatchResult::UnsupportedVersion { .. } | MatchResult::NoProfile => false,
                },
            installer_step: profile.is_some_and(|p| needs_installer_step(p, &self.props)),
            serial: self.serial.clone(),
            brand: self.device.brand.clone(),
            model: self.device.model.clone(),
            market_name: self.device.market_name.clone(),
            rom_version: self.device.rom_version.clone(),
            android_release: self.device.android_release.clone(),
            soc: self.device.soc.clone(),
            package_count: self.packages.all.len(),
            disabled_count: self.packages.disabled.len(),
            third_party_count: self.packages.third_party.len(),
            untouchable_present: self.untouchable_present,
            profile_match: self.profile_match.clone(),
            profile_name: profile.map(|p| p.display_name.clone()),
        }
    }
}

fn base_profile<'a>(m: &MatchResult, profiles: &'a [Profile]) -> Option<&'a Profile> {
    let id = m.profile_id()?;
    profiles.iter().find(|p| p.id == id)
}

/// Los intocables que cuentan en este móvil: sin perfil propio, los de todas las marcas.
fn untouchables(m: &MatchResult, p: &Profile, profiles: &[Profile]) -> BTreeSet<String> {
    match m {
        MatchResult::Generic { .. } => every_untouchable(profiles),
        _ => p.all_untouchable(),
    }
}

fn prop<'a>(props: &'a BTreeMap<String, String>, k: &str) -> &'a str {
    props.get(k).map(|v| v.trim()).unwrap_or("")
}

fn non_empty(s: &str) -> Option<String> {
    (!s.is_empty()).then(|| s.to_string())
}

fn detect_soc(props: &BTreeMap<String, String>) -> Soc {
    let maker = prop(props, "ro.soc.manufacturer");
    match maker.to_ascii_lowercase().as_str() {
        "mediatek" => return Soc::MediaTek,
        "qti" | "qualcomm" => return Soc::Qualcomm,
        "" => {}
        _ => return Soc::Other(maker.to_string()),
    }
    let hw = prop(props, "ro.hardware").to_ascii_lowercase();
    if hw.starts_with("mt") {
        Soc::MediaTek
    } else if hw.starts_with("qcom") {
        Soc::Qualcomm
    } else {
        Soc::Unknown
    }
}

fn device_facts(props: &BTreeMap<String, String>, profile: Option<&Profile>) -> DeviceFacts {
    let rom_version = profile.and_then(|p| {
        p.match_rules
            .rom_props
            .iter()
            .map(|k| prop(props, k))
            .find(|v| !v.is_empty())
            .map(str::to_string)
    });
    DeviceFacts {
        brand: prop(props, "ro.product.brand").to_string(),
        model: prop(props, "ro.product.model").to_string(),
        device: prop(props, "ro.product.device").to_string(),
        // Vivo guarda el nombre comercial en su propia propiedad.
        market_name: non_empty(prop(props, "ro.product.marketname"))
            .or_else(|| non_empty(prop(props, "ro.vivo.market.name"))),
        android_release: prop(props, "ro.build.version.release").to_string(),
        sdk: prop(props, "ro.build.version.sdk").parse().unwrap_or(0),
        build_display: prop(props, "ro.build.display.id").to_string(),
        rom_version,
        soc: detect_soc(props),
        abi: prop(props, "ro.product.cpu.abi").to_string(),
    }
}

fn ns_str(ns: Namespace) -> &'static str {
    match ns {
        Namespace::Global => "global",
        Namespace::Secure => "secure",
        Namespace::System => "system",
    }
}

/// Paquete de cada línea `system,<pkg>,<uid>` o `user,<pkg>,<uid>`.
fn parse_deviceidle(out: &str) -> Vec<String> {
    out.lines()
        .filter_map(|l| {
            let mut it = l.trim().split(',');
            match (it.next(), it.next()) {
                (Some("system" | "user"), Some(pkg)) if !pkg.is_empty() => Some(pkg.to_string()),
                _ => None,
            }
        })
        .collect()
}

/// Primera ruta de `package:/ruta/base.apk`.
fn parse_pm_path(out: &str) -> Option<String> {
    out.lines()
        .find_map(|l| l.trim().strip_prefix("package:"))
        .filter(|p| !p.is_empty())
        .map(str::to_string)
}

/// Lectura que no es imprescindible para la copia: si falla se sigue sin ella (`None`); la
/// orden ya queda en `commands.jsonl`. Un móvil perdido sí aborta: nunca se guarda a medias.
fn best_effort(r: Result<String, AdbError>) -> Result<Option<String>, SnapshotError> {
    match r {
        Ok(out) => Ok(Some(out)),
        Err(AdbError::DeviceLost(s)) => Err(SnapshotError::DeviceLost(s)),
        Err(_) => Ok(None),
    }
}

/// Avance de una copia de seguridad o lectura rápida (paso 3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BackupProgress {
    pub done: usize,
    pub total: usize,
    /// Fase estable para la interfaz: `props`, `packages`, `settings`, `profile`, `logs`, `saving`.
    pub stage: &'static str,
}

/// Lee el estado del móvil sin escribir nada. Todo queda en memoria hasta `save_snapshot`.
pub fn capture_snapshot(
    adb: &Adb,
    serial: &str,
    profiles: &[Profile],
    now: OffsetDateTime,
) -> Result<Snapshot, SnapshotError> {
    capture_snapshot_with_progress(adb, serial, profiles, now, |_| {})
}

/// Igual que `capture_snapshot`, avisando en cada fase por `on_progress`.
pub fn capture_snapshot_with_progress(
    adb: &Adb,
    serial: &str,
    profiles: &[Profile],
    now: OffsetDateTime,
    mut on_progress: impl FnMut(BackupProgress),
) -> Result<Snapshot, SnapshotError> {
    on_progress(BackupProgress {
        done: 1,
        total: 6,
        stage: "props",
    });
    let props = parse_getprop(&adb.shell_read(&["getprop"])?);
    if props.is_empty() {
        return Err(SnapshotError::Empty("getprop"));
    }
    let profile_match = match_or_generic(profiles, &props);
    let profile = base_profile(&profile_match, profiles);

    on_progress(BackupProgress {
        done: 2,
        total: 6,
        stage: "packages",
    });
    let list = |flags: &[&str]| -> Result<BTreeSet<String>, SnapshotError> {
        let mut argv = vec!["pm", "list", "packages"];
        argv.extend_from_slice(flags);
        Ok(parse_package_list(&adb.shell_read(&argv)?))
    };
    let all = list(&[])?;
    let system = list(&["-s"])?;
    let disabled = list(&["-d"])?;
    let third_party = list(&["-3"])?;
    let with_uninstalled = list(&["-u"])?;
    let package_paths = parse_package_paths(&adb.shell_read(&["pm", "list", "packages", "-f"])?);
    if all.is_empty() {
        return Err(SnapshotError::Empty("pm list packages"));
    }
    let uninstalled_user0 = with_uninstalled.difference(&all).cloned().collect();

    let ime_enabled = adb
        .shell_read(&["ime", "list", "-s"])?
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .collect();

    on_progress(BackupProgress {
        done: 3,
        total: 6,
        stage: "settings",
    });
    let keys = match profile {
        Some(p) => p.setting_keys(),
        None => vec![(Namespace::Secure, "default_input_method".to_string())],
    };
    let mut settings = Vec::new();
    for (ns, key) in keys {
        let out = adb.shell_read(&["settings", "get", ns_str(ns), &key])?;
        let v = out.trim();
        // Solo la salida literal `null` significa «sin valor»; un valor vacío es un valor.
        let value = if v == "null" {
            SettingValue::Absent
        } else {
            SettingValue::Value(v.to_string())
        };
        settings.push(SettingSnapshot {
            namespace: ns,
            key,
            value,
        });
    }

    let mut settings_all = BTreeMap::new();
    for ns in [Namespace::Global, Namespace::Secure, Namespace::System] {
        let out = adb.shell_read(&["settings", "list", ns_str(ns)])?;
        settings_all.insert(ns_str(ns).to_string(), parse_settings_list(&out));
    }

    on_progress(BackupProgress {
        done: 4,
        total: 6,
        stage: "profile",
    });
    let mut listed = Vec::new();
    let mut untouchable_present = 0;
    if let Some(p) = profile {
        for pkg in p.listed_packages() {
            let installed = all.contains(&pkg);
            // La lista de solo lectura exige un nombre con punto; el paquete `android`
            // (sin punto) no pasa y se deja sin ruta en vez de abortar la copia.
            let argv = ["pm", "path", pkg.as_str()];
            let path = if installed && is_read_only_shell(&argv) {
                best_effort(adb.shell_read(&argv))?.and_then(|out| parse_pm_path(&out))
            } else {
                None
            };
            // `dumpsys package` solo queda en `commands.jsonl` (lo registra el runner); no va en
            // snapshot.json. Si falla, se sigue con el siguiente paquete.
            let dump = ["dumpsys", "package", pkg.as_str()];
            if installed && is_read_only_shell(&dump) {
                best_effort(adb.shell_read(&dump))?;
            }
            listed.push(PackagePresence {
                disabled: disabled.contains(&pkg),
                package: pkg,
                installed,
                path,
            });
        }
        untouchable_present = untouchables(&profile_match, p, profiles)
            .intersection(&all)
            .count();
    }

    on_progress(BackupProgress {
        done: 5,
        total: 6,
        stage: "logs",
    });
    let deviceidle_whitelist =
        best_effort(adb.shell_read(&["dumpsys", "deviceidle", "whitelist"]))?
            .map(|out| parse_deviceidle(&out))
            .unwrap_or_default();
    let crash_log =
        best_effort(adb.shell_read(&["logcat", "-d", "-b", "crash"]))?.unwrap_or_default();

    Ok(Snapshot {
        schema: 1,
        captured_at: now
            .format(&Rfc3339)
            .map_err(|_| SnapshotError::Empty("fecha"))?,
        serial: serial.to_string(),
        device: device_facts(&props, profile),
        props,
        packages: PackageLists {
            all,
            system,
            disabled,
            third_party,
            uninstalled_user0,
        },
        ime_enabled,
        settings,
        listed,
        deviceidle_whitelist,
        crash_log,
        profile_match,
        untouchable_present,
        settings_all,
        package_paths,
    })
}

/// Lectura rápida para un móvil que ya tiene copia: vuelve a leer las propiedades (por si hubo
/// una actualización), las listas de apps, los teclados, los ajustes del perfil, Doze y los
/// fallos; lo caro (`dumpsys package` de cada app de las listas y `settings list`) se toma de
/// `base`. Igual que la copia completa: solo lee, no cambia nada.
pub fn quick_snapshot(
    adb: &Adb,
    base: &Snapshot,
    profiles: &[Profile],
    now: OffsetDateTime,
) -> Result<Snapshot, SnapshotError> {
    quick_snapshot_with_progress(adb, base, profiles, now, |_| {})
}

/// Igual que `quick_snapshot`, avisando en cada fase por `on_progress`.
pub fn quick_snapshot_with_progress(
    adb: &Adb,
    base: &Snapshot,
    profiles: &[Profile],
    now: OffsetDateTime,
    mut on_progress: impl FnMut(BackupProgress),
) -> Result<Snapshot, SnapshotError> {
    on_progress(BackupProgress {
        done: 1,
        total: 5,
        stage: "props",
    });
    let props = parse_getprop(&adb.shell_read(&["getprop"])?);
    if props.is_empty() {
        return Err(SnapshotError::Empty("getprop"));
    }
    let profile_match = match_or_generic(profiles, &props);
    let profile = base_profile(&profile_match, profiles);
    on_progress(BackupProgress {
        done: 2,
        total: 5,
        stage: "packages",
    });
    let list = |flags: &[&str]| -> Result<BTreeSet<String>, SnapshotError> {
        let mut argv = vec!["pm", "list", "packages"];
        argv.extend_from_slice(flags);
        Ok(parse_package_list(&adb.shell_read(&argv)?))
    };
    let all = list(&[])?;
    if all.is_empty() {
        return Err(SnapshotError::Empty("pm list packages"));
    }
    let system = list(&["-s"])?;
    let disabled = list(&["-d"])?;
    let third_party = list(&["-3"])?;
    let with_uninstalled = list(&["-u"])?;
    let uninstalled_user0 = with_uninstalled.difference(&all).cloned().collect();
    let ime_enabled = adb
        .shell_read(&["ime", "list", "-s"])?
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .collect();
    on_progress(BackupProgress {
        done: 3,
        total: 5,
        stage: "settings",
    });
    let keys = match profile {
        Some(p) => p.setting_keys(),
        None => vec![(Namespace::Secure, "default_input_method".to_string())],
    };
    let mut settings = Vec::new();
    for (ns, key) in keys {
        let out = adb.shell_read(&["settings", "get", ns_str(ns), &key])?;
        let v = out.trim();
        let value = if v == "null" {
            SettingValue::Absent
        } else {
            SettingValue::Value(v.to_string())
        };
        settings.push(SettingSnapshot {
            namespace: ns,
            key,
            value,
        });
    }
    let (listed, untouchable_present) = match profile {
        Some(p) => {
            let listed = p
                .listed_packages()
                .into_iter()
                .map(|pkg| {
                    let path = base
                        .listed
                        .iter()
                        .find(|l| l.package == pkg)
                        .and_then(|l| l.path.clone());
                    PackagePresence {
                        installed: all.contains(&pkg),
                        disabled: disabled.contains(&pkg),
                        path: path.filter(|_| all.contains(&pkg)),
                        package: pkg,
                    }
                })
                .collect();
            (
                listed,
                untouchables(&profile_match, p, profiles)
                    .intersection(&all)
                    .count(),
            )
        }
        None => (Vec::new(), 0),
    };
    on_progress(BackupProgress {
        done: 4,
        total: 5,
        stage: "logs",
    });
    let deviceidle_whitelist =
        best_effort(adb.shell_read(&["dumpsys", "deviceidle", "whitelist"]))?
            .map(|out| parse_deviceidle(&out))
            .unwrap_or_default();
    let crash_log =
        best_effort(adb.shell_read(&["logcat", "-d", "-b", "crash"]))?.unwrap_or_default();
    Ok(Snapshot {
        schema: 1,
        captured_at: now
            .format(&Rfc3339)
            .map_err(|_| SnapshotError::Empty("fecha"))?,
        serial: base.serial.clone(),
        device: device_facts(&props, profile),
        props,
        packages: PackageLists {
            all,
            system,
            disabled,
            third_party,
            uninstalled_user0,
        },
        ime_enabled,
        settings,
        listed,
        deviceidle_whitelist,
        crash_log,
        profile_match,
        untouchable_present,
        settings_all: base.settings_all.clone(),
        package_paths: base.package_paths.clone(),
    })
}

/// Qué ha cambiado en el móvil desde una copia anterior.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct SnapshotDiff {
    /// Fecha de la copia con la que se compara.
    pub since: String,
    /// Compilación de antes y de ahora, si cambió (una actualización del sistema).
    pub build_changed: Option<(String, String)>,
    pub installed: Vec<String>,
    pub removed: Vec<String>,
    pub disabled: Vec<String>,
    pub enabled: Vec<String>,
}

pub fn diff_snapshots(before: &Snapshot, now: &Snapshot) -> SnapshotDiff {
    let (b, n) = (&before.packages, &now.packages);
    let build = |s: &Snapshot| prop(&s.props, "ro.build.display.id").to_string();
    let (bb, nb) = (build(before), build(now));
    SnapshotDiff {
        since: before.captured_at.clone(),
        build_changed: (bb != nb).then_some((bb, nb)),
        installed: n.all.difference(&b.all).cloned().collect(),
        removed: b.all.difference(&n.all).cloned().collect(),
        disabled: n
            .disabled
            .difference(&b.disabled)
            .filter(|p| b.all.contains(*p))
            .cloned()
            .collect(),
        enabled: b
            .disabled
            .difference(&n.disabled)
            .filter(|p| n.all.contains(*p))
            .cloned()
            .collect(),
    }
}

/// La copia más reciente guardada de este móvil (la de la última sesión con `snapshot.json`) o,
/// si no hay ninguna, la original. `None` si el móvil nunca tuvo copia.
pub fn latest_snapshot(store: &SessionStore, serial: &str) -> io::Result<Option<Snapshot>> {
    let Some(original) = load_original(store, serial)? else {
        return Ok(None);
    };
    let dir = store
        .original_snapshot_path(serial)
        .parent()
        .map(PathBuf::from)
        .unwrap_or_default();
    let mut sessions: Vec<PathBuf> = fs::read_dir(&dir)?
        .filter_map(|e| e.ok())
        .map(|e| e.path().join("snapshot.json"))
        .filter(|p| p.is_file())
        .collect();
    sessions.sort();
    for path in sessions.iter().rev() {
        if let Ok(snap) = fs::read(path)
            .map_err(io::Error::other)
            .and_then(|b| serde_json::from_slice::<Snapshot>(&b).map_err(io::Error::other))
        {
            if snap.serial == serial {
                return Ok(Some(snap));
            }
        }
    }
    Ok(Some(original))
}

/// La copia anterior a la más reciente de este móvil, si hay más de una. Sirve para ver si
/// cambió la compilación; la detección de lo que volvió mira el historial, no esta copia.
pub fn previous_snapshot(store: &SessionStore, serial: &str) -> io::Result<Option<Snapshot>> {
    let Some(_) = load_original(store, serial)? else {
        return Ok(None);
    };
    let dir = store
        .original_snapshot_path(serial)
        .parent()
        .map(PathBuf::from)
        .unwrap_or_default();
    let mut sessions: Vec<PathBuf> = fs::read_dir(&dir)?
        .filter_map(|e| e.ok())
        .map(|e| e.path().join("snapshot.json"))
        .filter(|p| p.is_file())
        .collect();
    sessions.sort();
    let mut found = Vec::new();
    for path in sessions.iter().rev() {
        if let Ok(snap) = fs::read(path)
            .map_err(io::Error::other)
            .and_then(|b| serde_json::from_slice::<Snapshot>(&b).map_err(io::Error::other))
        {
            if snap.serial == serial {
                found.push(snap);
                if found.len() == 2 {
                    return Ok(found.pop());
                }
            }
        }
    }
    Ok(None)
}

fn write_synced(path: &std::path::Path, data: &[u8]) -> io::Result<()> {
    let mut f = File::create(path)?;
    f.write_all(data)?;
    f.sync_all()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedSnapshot {
    pub session_file: PathBuf,
    pub original_written: bool,
}

/// Guarda `snapshot.json` y `getprop.txt` en la sesión y, solo si no existe, `original_snapshot.json`.
pub fn save_snapshot(
    store: &SessionStore,
    session: &SessionDir,
    snap: &Snapshot,
) -> io::Result<SavedSnapshot> {
    session.write_json("snapshot.json", snap)?;
    let getprop: String = snap
        .props
        .iter()
        .map(|(k, v)| format!("[{k}]: [{v}]\n"))
        .collect();
    fs::write(session.path.join("getprop.txt"), getprop)?;

    let original = store.original_snapshot_path(&snap.serial);
    if let Some(dir) = original.parent() {
        fs::create_dir_all(dir)?;
    }
    let data = serde_json::to_vec_pretty(snap).map_err(io::Error::other)?;
    // Se escribe entero en un temporal y se enlaza con el nombre final: el enlace falla con
    // AlreadyExists si ya hay original y, si no, deja un original completo (nunca a medias).
    let tmp = original.with_file_name("original_snapshot.json.tmp");
    let linked = write_synced(&tmp, &data).and_then(|()| fs::hard_link(&tmp, &original));
    let _ = fs::remove_file(&tmp);
    let original_written = match linked {
        Ok(()) => true,
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => false,
        Err(e) => return Err(e),
    };
    Ok(SavedSnapshot {
        session_file: session.path.join("snapshot.json"),
        original_written,
    })
}

/// Copia original del móvil `serial` (`original_snapshot.json`); `None` si todavía no hay.
pub fn load_original(store: &SessionStore, serial: &str) -> io::Result<Option<Snapshot>> {
    match fs::read(store.original_snapshot_path(serial)) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(io::Error::other),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adb::guard::is_read_only_shell;
    use crate::adb::Adb;
    use crate::profiles::{MatchResult, Namespace};
    use crate::runner::{CommandOutput, FakeRunner};
    use crate::session::SessionStore;
    use crate::test_support::*;
    use std::path::PathBuf;
    use time::macros::datetime;

    fn x500_runner(getprop: &str, with_profile: bool) -> FakeRunner {
        x500_runner_with(getprop, with_profile, &[])
    }

    /// Como `x500_runner`, pero `overrides` sustituye la respuesta de esas órdenes.
    fn x500_runner_with(
        getprop: &str,
        with_profile: bool,
        overrides: &[(&str, CommandOutput)],
    ) -> FakeRunner {
        fixture_runner("x500", "vivo-originos7", getprop, with_profile, overrides)
    }

    fn capture(r: &FakeRunner) -> Result<Snapshot, SnapshotError> {
        let adb = Adb::new(r, PathBuf::from("adb")).with_serial(SERIAL.to_string());
        capture_snapshot(
            &adb,
            SERIAL,
            &profiles(),
            datetime!(2026-12-13 10:00:00 UTC),
        )
    }

    #[test]
    fn quick_snapshot_rereads_lists_and_props_and_skips_the_slow_reads() {
        let full = capture(&x500_runner(&fx("getprop.txt"), true)).unwrap();
        let r = x500_runner_with(
            &fx("getprop.txt").replace("PD2602C_A_17.0.15.22.W10", "PD2602C_A_17.0.16.5.W10"),
            true,
            &[],
        );
        let adb = Adb::new(&r, PathBuf::from("adb")).with_serial(SERIAL.to_string());
        let mut base = full.clone();
        // En la copia anterior había una app que ya no está y faltaba una que sí.
        let gone = "com.example.gone".to_string();
        base.packages.all.insert(gone.clone());
        let new_one = base.packages.all.iter().next().unwrap().clone();
        base.packages.all.remove(&new_one);
        let quick =
            quick_snapshot(&adb, &base, &profiles(), datetime!(2026-12-18 19:35:00 UTC)).unwrap();
        assert_eq!(quick.packages.all, full.packages.all);
        assert_eq!(quick.serial, full.serial);
        assert_eq!(quick.profile_match, full.profile_match);
        assert_eq!(quick.settings_all, base.settings_all);
        assert_eq!(quick.untouchable_present, full.untouchable_present);
        // Sin `dumpsys package` ni `settings list`: eso es lo que tarda.
        assert!(r
            .calls()
            .iter()
            .all(|c| !c.contains("dumpsys package") && !c.contains("settings list")));
        let d = diff_snapshots(&base, &quick);
        assert_eq!(
            d.build_changed,
            Some((
                "PD2602C_A_17.0.15.22.W10".to_string(),
                "PD2602C_A_17.0.16.5.W10".to_string()
            ))
        );
        assert_eq!(d.installed, vec![new_one]);
        assert_eq!(d.removed, vec![gone]);
    }

    #[test]
    fn latest_snapshot_prefers_the_newest_session() {
        let tmp = tempfile::tempdir().unwrap();
        let store = SessionStore::new(tmp.path().to_path_buf());
        assert!(latest_snapshot(&store, SERIAL).unwrap().is_none());
        let first = capture(&x500_runner(&fx("getprop.txt"), true)).unwrap();
        let s1 = store
            .open_session(SERIAL, datetime!(2026-12-14 15:06:30 UTC))
            .unwrap();
        save_snapshot(&store, &s1, &first).unwrap();
        let mut second = first.clone();
        second.captured_at = "2026-12-18T19:35:23Z".into();
        let s2 = store
            .open_session(SERIAL, datetime!(2026-12-18 19:35:23 UTC))
            .unwrap();
        save_snapshot(&store, &s2, &second).unwrap();
        let latest = latest_snapshot(&store, SERIAL).unwrap().unwrap();
        assert_eq!(latest.captured_at, "2026-12-18T19:35:23Z");
        // La original no cambia.
        assert_eq!(
            load_original(&store, SERIAL).unwrap().unwrap().captured_at,
            first.captured_at
        );
    }

    #[test]
    fn captures_real_a57_fixture() {
        let r = fixture_runner(
            "a57",
            "samsung-oneui",
            &fx_in("a57", "getprop.txt"),
            true,
            &[],
        );
        let s = capture(&r).unwrap();
        assert_eq!(
            s.profile_match,
            MatchResult::Supported {
                profile_id: "samsung-oneui".into(),
                tested: false
            }
        );
        assert_eq!(s.device.model, "SM-A576B");
        assert_eq!(s.device.rom_version.as_deref(), Some("90000"));
        assert_eq!(s.packages.all.len(), 649);
        assert_eq!(s.packages.system.len(), 473);
        assert_eq!(s.packages.third_party.len(), 176);
        assert_eq!(s.packages.disabled.len(), 14);
        // Los intocables propios del perfil Samsung existen en el A57, salvo los que
        // el perfil protege por si otro modelo los trae.
        let p = bundled_profile("samsung-oneui");
        for pkg in p
            .untouchable
            .critical_bootloop_and_permissions
            .iter()
            .chain(&p.untouchable.critical_ui_hardware_originos)
            .chain(&p.untouchable.conditional_hardware_keep)
        {
            assert!(
                s.packages.all.contains(&pkg.package) || pkg.reason.contains("otros modelos"),
                "{}",
                pkg.package
            );
        }
        // El instalador de paquetes de este móvil es el de Google, y es intocable.
        assert!(s
            .packages
            .all
            .contains("com.google.android.packageinstaller"));
        assert!(!s.packages.all.contains("com.android.packageinstaller"));
        assert!(p
            .all_untouchable()
            .contains("com.google.android.packageinstaller"));
    }

    #[test]
    fn samsung_debloat_lists_mark_packages_not_seen_on_the_a57() {
        let all = crate::adb::parse_package_list(&fx_in("a57", "pm_list_all.txt"));
        let p = bundled_profile("samsung-oneui");
        let mut total = 0;
        for (tier, name) in p.debloat.tiers() {
            for pkg in &tier.packages {
                total += 1;
                let absent_ok = pkg
                    .notes
                    .as_deref()
                    .is_some_and(|n| n.contains("No viene en el A57"));
                assert!(
                    all.contains(&pkg.package) || absent_ok,
                    "{name}: {}",
                    pkg.package
                );
            }
        }
        assert!(total > 0);
        assert!(!p
            .debloat
            .tier_1_telemetry_and_active_cn_bloat
            .packages
            .is_empty());
        assert!(!p.debloat.tier_3_optional_ask_user.auto_execute);
        assert!(!p.debloat.tier_4_keep_or_restrict_only.auto_execute);
    }

    #[test]
    fn captures_x500_fixture() {
        let r = x500_runner(&fx("getprop.txt"), true);
        let s = capture(&r).unwrap();
        assert_eq!(s.schema, 1);
        assert_eq!(s.captured_at, "2026-12-13T10:00:00Z");
        assert_eq!(s.serial, SERIAL);
        assert_eq!(s.device.soc, Soc::MediaTek);
        assert_eq!(s.device.brand, "vivo");
        assert_eq!(s.device.android_release, "17");
        assert_eq!(s.device.sdk, 37);
        assert_eq!(s.device.rom_version.as_deref(), Some("OriginOS 7"));
        assert_eq!(s.device.market_name.as_deref(), Some("vivo X500 Pro Max"));
        assert_eq!(s.device.model, "V2602A");
        assert_eq!(s.device.device, "PD2602");
        assert_eq!(s.device.abi, "arm64-v8a");
        assert!(matches!(s.profile_match, MatchResult::Supported { .. }));
        let af = s
            .listed
            .iter()
            .find(|p| p.package == "com.vivo.appfilter")
            .unwrap();
        assert!(af.installed);
        assert_eq!(
            af.path.as_deref(),
            Some("/system/app/AppFilter/AppFilter.apk")
        );
        let consent = s
            .settings
            .iter()
            .find(|x| x.key == "package_verifier_user_consent")
            .unwrap();
        assert_eq!(consent.namespace, Namespace::Secure);
        assert_eq!(consent.value, SettingValue::Absent);
        // En el Vivo real los servicios de Google vienen desactivados de fábrica.
        assert!(s.packages.disabled.contains("com.google.android.gms"));
        assert!(s.packages.disabled.contains("com.google.android.gsf"));
        assert!(s.packages.uninstalled_user0.is_empty());
        assert_eq!(s.ime_enabled.len(), 2);
        assert!(s
            .deviceidle_whitelist
            .contains(&"com.google.android.gms".to_string()));
        assert!(s
            .deviceidle_whitelist
            .contains(&"com.vivo.appfilter".to_string()));
        assert!(s.crash_log.contains("beginning of crash"));
        assert!(!s.crash_log.contains("FATAL EXCEPTION"));
        assert_eq!(
            s.settings_all.keys().collect::<Vec<_>>(),
            vec!["global", "secure", "system"]
        );
        assert_eq!(s.settings_all["global"]["adb_enabled"], "1");
        assert_eq!(s.settings_all["secure"]["install_non_market_apps"], "1");
        assert_eq!(s.settings_all["system"]["font_scale"], "1.0");
        assert_eq!(s.package_paths.len(), 558);
        assert_eq!(
            s.package_paths["com.taobao.taobao"],
            "/data/preload/com.taobao.taobao/Taobao.apk"
        );
        assert_eq!(
            s.package_paths["com.vivo.appfilter"],
            "/system/app/AppFilter/AppFilter.apk"
        );
        let sum = s.summary(&profiles());
        // La interfaz liga la alerta pendiente al móvil por su serial.
        assert_eq!(sum.serial, s.serial);
        assert_eq!(sum.package_count, 558);
        assert_eq!(sum.disabled_count, 15);
        assert_eq!(sum.third_party_count, 157);
        assert!(sum.untouchable_present > 0);
    }

    #[test]
    fn null_setting_is_absent() {
        let r = x500_runner(&fx("getprop.txt"), true);
        let s = capture(&r).unwrap();
        let enable = s
            .settings
            .iter()
            .find(|x| x.key == "package_verifier_enable")
            .unwrap();
        // El Vivo real responde «null»: el ajuste no existe.
        assert_eq!(enable.value, SettingValue::Absent);
        let ime = s
            .settings
            .iter()
            .find(|x| x.key == "default_input_method")
            .unwrap();
        assert!(matches!(&ime.value, SettingValue::Value(v) if v.starts_with("com.vivo.ai.ime")));
        let json = serde_json::to_value(consent_of(&s)).unwrap();
        assert_eq!(json["kind"], "absent");
    }

    fn consent_of(s: &Snapshot) -> SettingValue {
        s.settings
            .iter()
            .find(|x| x.key == "package_verifier_user_consent")
            .unwrap()
            .value
            .clone()
    }

    #[test]
    fn device_lost_midway_saves_nothing() {
        let r = x500_runner_with(
            &fx("getprop.txt"),
            true,
            &[(
                "pm list packages -d",
                CommandOutput::fail(1, "error: device unauthorized.\n"),
            )],
        );
        let err = capture(&r).unwrap_err();
        assert!(matches!(err, SnapshotError::DeviceLost(_)), "{err:?}");
        let tmp = tempfile::tempdir().unwrap();
        let store = SessionStore::new(tmp.path().to_path_buf());
        let session = store
            .open_session(SERIAL, datetime!(2026-12-13 10:00:00 UTC))
            .unwrap();
        // Con un fallo no se llama a save_snapshot: la sesión queda sin copia.
        assert!(!session.path.join("snapshot.json").exists());
        assert!(!store.original_snapshot_path(SERIAL).exists());
    }

    #[test]
    fn empty_package_list_is_error() {
        let r = x500_runner_with(
            &fx("getprop.txt"),
            true,
            &[("pm list packages", CommandOutput::ok(""))],
        );
        let err = capture(&r).unwrap_err();
        assert!(matches!(err, SnapshotError::Empty(_)), "{err:?}");
    }

    #[test]
    fn original_is_written_once() {
        let r = x500_runner(&fx("getprop.txt"), true);
        let first = capture(&r).unwrap();
        let adb = Adb::new(&r, PathBuf::from("adb")).with_serial(SERIAL.to_string());
        let second = capture_snapshot(
            &adb,
            SERIAL,
            &profiles(),
            datetime!(2026-12-14 08:30:00 UTC),
        )
        .unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let store = SessionStore::new(tmp.path().to_path_buf());
        let s1 = store
            .open_session(SERIAL, datetime!(2026-12-13 10:00:00 UTC))
            .unwrap();
        let s2 = store
            .open_session(SERIAL, datetime!(2026-12-14 08:30:00 UTC))
            .unwrap();
        let a = save_snapshot(&store, &s1, &first).unwrap();
        assert!(a.original_written);
        assert!(!tmp_of(&store).exists());
        assert!(s1.path.join("snapshot.json").exists());
        assert!(s1.path.join("getprop.txt").exists());
        let b = save_snapshot(&store, &s2, &second).unwrap();
        assert!(!b.original_written);
        assert!(s2.path.join("snapshot.json").exists());
        let orig: Snapshot =
            serde_json::from_slice(&std::fs::read(store.original_snapshot_path(SERIAL)).unwrap())
                .unwrap();
        assert_eq!(orig.captured_at, "2026-12-13T10:00:00Z");
    }

    #[test]
    fn unknown_phone_still_captures() {
        let props = fx("getprop.txt").replace("[vivo]", "[xiaomi]");
        let r = crate::test_support::fixture_runner("x500", "generico", &props, true, &[]);
        let s = capture(&r).unwrap();
        assert_eq!(s.profile_match.profile_id(), Some("generico"));
        // Los ajustes que el paso 5 podría cambiar se guardan también aquí, para restaurarlos.
        assert_eq!(s.settings.len(), 4);
        assert!(!s.listed.is_empty());
        assert!(!s.packages.all.is_empty());
        assert!(!s.packages.system.is_empty());
        assert!(!s.packages.disabled.is_empty());
        assert!(!s.packages.third_party.is_empty());
        assert_eq!(s.settings_all.len(), 3);
        assert_eq!(s.package_paths.len(), 558);
    }

    #[test]
    fn capture_uses_only_read_commands() {
        let r = x500_runner(&fx("getprop.txt"), true);
        capture(&r).unwrap();
        let calls = r.calls();
        assert!(calls.len() > 10);
        let prefix = format!("adb -s {SERIAL} shell ");
        for c in calls {
            let rest = c
                .strip_prefix(&prefix)
                .unwrap_or_else(|| panic!("no es shell: {c}"));
            let argv: Vec<&str> = rest.split(' ').collect();
            assert!(is_read_only_shell(&argv), "{c}");
        }
    }

    #[test]
    fn soc_is_inferred_from_hardware_when_manufacturer_missing() {
        let props = fx("getprop.txt").replace("[ro.soc.manufacturer]: [Mediatek]\n", "");
        let r = x500_runner(&props, true);
        assert_eq!(capture(&r).unwrap().device.soc, Soc::MediaTek);
    }

    fn tmp_of(store: &SessionStore) -> PathBuf {
        store
            .original_snapshot_path(SERIAL)
            .with_file_name("original_snapshot.json.tmp")
    }

    fn timeout() -> CommandOutput {
        let mut t = CommandOutput::ok("");
        t.timed_out = true;
        t.exit_code = None;
        t
    }

    #[test]
    fn empty_setting_is_value_not_absent() {
        let r = x500_runner_with(
            &fx("getprop.txt"),
            true,
            &[(
                "settings get global package_verifier_enable",
                CommandOutput::ok("\n"),
            )],
        );
        let s = capture(&r).unwrap();
        let enable = s
            .settings
            .iter()
            .find(|x| x.key == "package_verifier_enable")
            .unwrap();
        assert_eq!(enable.value, SettingValue::Value(String::new()));
        assert_eq!(consent_of(&s), SettingValue::Absent);
    }

    #[test]
    fn dumpsys_package_runs_for_installed_listed_packages_and_is_not_stored() {
        let r = x500_runner(&fx("getprop.txt"), true);
        let s = capture(&r).unwrap();
        let calls = r.calls();
        assert!(calls.contains(&key("dumpsys package com.vivo.appfilter")));
        let all = &s.packages.all;
        let listed = vivo_profile().listed_packages();
        let missing: Vec<_> = listed.difference(all).collect();
        assert!(!missing.is_empty());
        for pkg in missing {
            assert!(
                !calls.contains(&key(&format!("dumpsys package {pkg}"))),
                "{pkg}"
            );
        }
        for pkg in listed.intersection(all) {
            let argv = ["dumpsys", "package", pkg.as_str()];
            assert_eq!(
                calls.contains(&key(&format!("dumpsys package {pkg}"))),
                is_read_only_shell(&argv),
                "{pkg}"
            );
        }
        let json = serde_json::to_string(&s).unwrap();
        assert!(
            !json.contains("ceDataInode"),
            "la salida de dumpsys no va en snapshot.json"
        );
    }

    #[test]
    fn dumpsys_package_failure_is_skipped() {
        let r = x500_runner_with(
            &fx("getprop.txt"),
            true,
            &[
                (
                    "dumpsys package com.vivo.appfilter",
                    CommandOutput::fail(1, "Error: boom\n"),
                ),
                ("dumpsys package com.vivo.abe", timeout()),
            ],
        );
        let s = capture(&r).unwrap();
        assert!(s.listed.iter().any(|p| p.package == "com.vivo.appfilter"));
        assert!(!s.packages.all.is_empty());
    }

    #[test]
    fn dumpsys_package_device_lost_aborts() {
        let r = x500_runner_with(
            &fx("getprop.txt"),
            true,
            &[(
                "dumpsys package com.vivo.appfilter",
                CommandOutput::fail(1, "error: device offline\n"),
            )],
        );
        let err = capture(&r).unwrap_err();
        assert!(matches!(err, SnapshotError::DeviceLost(_)), "{err:?}");
    }

    #[test]
    fn deviceidle_and_crash_log_are_best_effort() {
        let r = x500_runner_with(
            &fx("getprop.txt"),
            true,
            &[
                (
                    "dumpsys deviceidle whitelist",
                    CommandOutput::fail(1, "Can't find service: deviceidle\n"),
                ),
                ("logcat -d -b crash", timeout()),
            ],
        );
        let s = capture(&r).unwrap();
        assert!(s.deviceidle_whitelist.is_empty());
        assert_eq!(s.crash_log, "");
    }

    #[test]
    fn best_effort_reads_still_abort_on_device_lost() {
        for args in ["dumpsys deviceidle whitelist", "logcat -d -b crash"] {
            let r = x500_runner_with(
                &fx("getprop.txt"),
                true,
                &[(args, CommandOutput::fail(1, "error: device offline\n"))],
            );
            let err = capture(&r).unwrap_err();
            assert!(
                matches!(err, SnapshotError::DeviceLost(_)),
                "{args}: {err:?}"
            );
        }
    }

    #[test]
    fn snapshot_without_new_fields_still_loads() {
        let r = x500_runner(&fx("getprop.txt"), true);
        let s = capture(&r).unwrap();
        let mut v = serde_json::to_value(&s).unwrap();
        let obj = v.as_object_mut().unwrap();
        obj.remove("settings_all").unwrap();
        obj.remove("package_paths").unwrap();
        let old: Snapshot = serde_json::from_value(v).unwrap();
        assert_eq!(old.schema, 1);
        assert!(old.settings_all.is_empty() && old.package_paths.is_empty());
    }

    #[test]
    fn existing_original_is_kept_and_tmp_removed() {
        let r = x500_runner(&fx("getprop.txt"), true);
        let snap = capture(&r).unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let store = SessionStore::new(tmp.path().to_path_buf());
        let session = store
            .open_session(SERIAL, datetime!(2026-12-13 10:00:00 UTC))
            .unwrap();
        let original = store.original_snapshot_path(SERIAL);
        std::fs::write(&original, "previo").unwrap();
        let saved = save_snapshot(&store, &session, &snap).unwrap();
        assert!(!saved.original_written);
        assert_eq!(std::fs::read_to_string(&original).unwrap(), "previo");
        assert!(!tmp_of(&store).exists());
    }

    #[test]
    fn leftover_tmp_from_a_crash_is_replaced_and_removed() {
        let r = x500_runner(&fx("getprop.txt"), true);
        let snap = capture(&r).unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let store = SessionStore::new(tmp.path().to_path_buf());
        let session = store
            .open_session(SERIAL, datetime!(2026-12-13 10:00:00 UTC))
            .unwrap();
        std::fs::write(tmp_of(&store), "{ a medias").unwrap();
        let saved = save_snapshot(&store, &session, &snap).unwrap();
        assert!(saved.original_written);
        let orig: Snapshot =
            serde_json::from_slice(&std::fs::read(store.original_snapshot_path(SERIAL)).unwrap())
                .unwrap();
        assert_eq!(orig, snap);
        assert!(!tmp_of(&store).exists());
    }

    #[test]
    fn summary_reports_writes_allowed_for_confirmed_models() {
        let a57 = a57_snapshot().summary(&profiles());
        assert!(a57.writes_allowed);
        let x500 = capture(&x500_runner(&fx("getprop.txt"), true)).unwrap();
        assert!(matches!(x500.profile_match, MatchResult::Supported { .. }));
        // Modelo confirmado con la copia real del X500 Pro Max (V2602A).
        assert!(x500.summary(&profiles()).writes_allowed);
        // Sin perfil, o con perfiles que no incluyen el suyo, tampoco.
        assert!(!a57_snapshot().summary(&[]).writes_allowed);
        let mut unsupported = a57_snapshot();
        unsupported.profile_match = MatchResult::UnsupportedVersion {
            profile_id: "samsung-oneui".into(),
            reason: "Android 15".into(),
        };
        assert!(!unsupported.summary(&profiles()).writes_allowed);
    }

    #[test]
    fn testers_edition_summary_never_allows_writes() {
        let all = profiles();
        let principal = a57_snapshot().summary_in(&all, Edition::Principal);
        assert!(principal.writes_allowed);
        let testers = a57_snapshot().summary_in(&all, Edition::Testers);
        assert!(!testers.writes_allowed);
        // El resto de la ficha es igual: el tester ve los mismos datos del móvil.
        assert_eq!(
            SnapshotSummary {
                writes_allowed: true,
                ..testers
            },
            principal
        );
        // `summary` usa la edición con la que se compiló.
        assert_eq!(
            a57_snapshot().summary(&all),
            a57_snapshot().summary_in(&all, Edition::CURRENT)
        );
    }

    #[test]
    fn summary_installer_step_false_for_samsung() {
        assert!(!a57_snapshot().summary(&profiles()).installer_step);
        let x500 = capture(&x500_runner(&fx("getprop.txt"), true)).unwrap();
        assert!(x500.summary(&profiles()).installer_step);
        let mut none = a57_snapshot();
        none.profile_match = MatchResult::NoProfile;
        assert!(!none.summary(&profiles()).installer_step);
    }

    #[test]
    fn profile_of_finds_the_matched_profile() {
        let all = profiles();
        let s = a57_snapshot();
        assert_eq!(
            s.profile_of(&all).map(|p| p.id.as_str()),
            Some("samsung-oneui")
        );
        let mut none = s.clone();
        none.profile_match = MatchResult::NoProfile;
        assert!(none.profile_of(&all).is_none());
    }

    #[test]
    fn load_original_reads_the_saved_original_or_none() {
        let snap = a57_snapshot();
        let tmp = tempfile::tempdir().unwrap();
        let store = SessionStore::new(tmp.path().to_path_buf());
        assert_eq!(load_original(&store, SERIAL).unwrap(), None);
        let session = store
            .open_session(SERIAL, datetime!(2026-12-13 10:00:00 UTC))
            .unwrap();
        save_snapshot(&store, &session, &snap).unwrap();
        assert_eq!(load_original(&store, SERIAL).unwrap(), Some(snap));
        assert_eq!(load_original(&store, "OTRO").unwrap(), None);
        std::fs::write(store.original_snapshot_path(SERIAL), "{ roto").unwrap();
        assert!(load_original(&store, SERIAL).is_err());
    }
}
