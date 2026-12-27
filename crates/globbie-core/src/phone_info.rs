//! Ficha del móvil: todo lo que se puede saber por ADB sin cambiar nada, por apartados.
//!
//! Sale de las propiedades de la copia (`getprop`) y de unas pocas lecturas en directo
//! (batería, DRM, pantalla, memoria, almacenamiento). Lo que Android no da por cable
//! (certificación de Play Protect, veredicto de Play Integrity) se dice tal cual, con una
//! estimación cuando se puede deducir del estado del arranque.

use std::collections::BTreeMap;

use serde::Serialize;

use crate::adb::{Adb, AdbError};
use crate::snapshot::Snapshot;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct InfoRow {
    pub label: String,
    pub value: String,
    /// Aclaración breve (de dónde sale o cómo comprobarlo en el móvil).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct InfoSection {
    pub id: String,
    pub title: String,
    pub rows: Vec<InfoRow>,
}

/// Salidas en bruto de las lecturas en directo; `None` si el móvil no la dio.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LiveReads {
    pub battery: Option<String>,
    pub cycle_count: Option<String>,
    pub charge_full: Option<String>,
    pub charge_full_design: Option<String>,
    pub drm: Option<String>,
    pub meminfo: Option<String>,
    pub df_data: Option<String>,
    pub wm_size: Option<String>,
    pub wm_density: Option<String>,
    pub selinux: Option<String>,
    pub kernel: Option<String>,
}

/// Lee lo que va en directo. Solo da error si se pierde el móvil; lo demás queda en `None`.
pub fn read_live(adb: &Adb) -> Result<LiveReads, AdbError> {
    let read = |argv: &[&str]| -> Result<Option<String>, AdbError> {
        match adb.shell_read(argv) {
            Ok(out) if !out.trim().is_empty() => Ok(Some(out)),
            Ok(_) => Ok(None),
            Err(e @ AdbError::DeviceLost(_)) => Err(e),
            Err(_) => Ok(None),
        }
    };
    Ok(LiveReads {
        battery: read(&["dumpsys", "battery"])?,
        cycle_count: read(&["cat", "/sys/class/power_supply/battery/cycle_count"])?,
        charge_full: read(&["cat", "/sys/class/power_supply/battery/charge_full"])?,
        charge_full_design: read(&["cat", "/sys/class/power_supply/battery/charge_full_design"])?,
        drm: read(&["dumpsys", "media.drm"])?,
        meminfo: read(&["cat", "/proc/meminfo"])?,
        df_data: read(&["df", "/data"])?,
        wm_size: read(&["wm", "size"])?,
        wm_density: read(&["wm", "density"])?,
        selinux: read(&["getenforce"])?,
        kernel: read(&["uname", "-r"])?,
    })
}

const NOT_BY_CABLE: &str = "No se puede leer por cable";

struct Rows(Vec<InfoRow>);

impl Rows {
    fn add(&mut self, label: &str, value: impl Into<String>) {
        let value = value.into();
        if !value.trim().is_empty() {
            self.0.push(InfoRow {
                label: label.into(),
                value,
                hint: None,
            });
        }
    }
    fn hinted(&mut self, label: &str, value: impl Into<String>, hint: &str) {
        let value = value.into();
        if !value.trim().is_empty() {
            self.0.push(InfoRow {
                label: label.into(),
                value,
                hint: Some(hint.into()),
            });
        }
    }
    fn opt(&mut self, label: &str, value: Option<String>) {
        if let Some(v) = value {
            self.add(label, v);
        }
    }
}

fn section(id: &str, title: &str, rows: Rows) -> Option<InfoSection> {
    (!rows.0.is_empty()).then(|| InfoSection {
        id: id.into(),
        title: title.into(),
        rows: rows.0,
    })
}

/// Valor útil de una propiedad: sin espacios y sin los «unknown» que dejan algunas ROM.
fn p(props: &BTreeMap<String, String>, k: &str) -> Option<String> {
    let v = props.get(k)?.trim();
    (!v.is_empty() && !v.eq_ignore_ascii_case("unknown")).then(|| v.to_string())
}

fn first(props: &BTreeMap<String, String>, keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|k| p(props, k))
}

/// Las ficha completa, por apartados. Los apartados sin ningún dato no salen.
pub fn phone_info(snap: &Snapshot, live: &LiveReads) -> Vec<InfoSection> {
    let props = &snap.props;
    let mut out = Vec::new();
    out.extend(identity(snap));
    out.extend(system(props, live));
    out.extend(battery(live));
    out.extend(security(props, live));
    out.extend(google(snap, live));
    out.extend(hardware(props, live));
    out
}

fn identity(snap: &Snapshot) -> Option<InfoSection> {
    let props = &snap.props;
    let mut r = Rows(Vec::new());
    r.opt(
        "Marca",
        first(props, &["ro.product.brand", "ro.product.manufacturer"]).map(|b| capitalize(&b)),
    );
    r.opt(
        "Nombre comercial",
        first(
            props,
            &[
                "ro.vivo.market.name",
                "ro.product.marketname",
                "ro.product.vendor.marketname",
                "ro.config.marketing_name",
                "ro.product.odm.marketname",
            ],
        ),
    );
    r.opt("Modelo", p(props, "ro.product.model"));
    r.opt("Código del dispositivo", p(props, "ro.product.device"));
    r.add("Número de serie", snap.serial.clone());
    r.opt("Versión de la ROM", rom_region(props));
    r.opt(
        "Región de fábrica",
        first(
            props,
            &[
                "ro.product.country.region",
                "ro.csc.country_code",
                "ro.vendor.oplus.regionmark",
                "ro.miui.region",
            ],
        ),
    );
    r.opt(
        "Idioma de fábrica",
        first(props, &["ro.product.locale", "ro.product.locale.language"]),
    );
    r.opt("Idioma actual", p(props, "persist.sys.locale"));
    section("identity", "Identidad", r)
}

/// China o global, según lo que diga la ROM.
fn rom_region(props: &BTreeMap<String, String>) -> Option<String> {
    if let Some(v) = p(props, "ro.vivo.product.overseas") {
        return Some(if v == "yes" { "Global" } else { "China" }.into());
    }
    let region = first(props, &["ro.product.country.region", "ro.product.locale"])?;
    let up = region.to_ascii_uppercase();
    Some(if up.contains("CN") { "China" } else { "Global" }.into())
}

fn os_layer(props: &BTreeMap<String, String>) -> Option<String> {
    if let Some(name) = p(props, "ro.vivo.os.build.display.id") {
        return Some(match p(props, "ro.vivo.os.version") {
            Some(v) if !name.contains(&v) => format!("{name} ({v})"),
            _ => name,
        });
    }
    if let Some(v) = p(props, "ro.build.version.oneui") {
        // 80000 → One UI 8.0
        if let Ok(n) = v.parse::<u32>() {
            return Some(format!("One UI {}.{}", n / 10000, (n / 100) % 100));
        }
    }
    if let Some(v) = p(props, "ro.mi.os.version.name") {
        return Some(format!("HyperOS {v}"));
    }
    if let Some(v) = p(props, "ro.miui.ui.version.name") {
        return Some(format!("MIUI {v}"));
    }
    if let Some(v) = first(
        props,
        &["ro.build.version.oplusrom", "ro.build.version.opporom"],
    ) {
        return Some(format!("ColorOS {v}"));
    }
    p(props, "ro.build.version.magic").map(|v| format!("MagicOS {v}"))
}

fn system(props: &BTreeMap<String, String>, live: &LiveReads) -> Option<InfoSection> {
    let mut r = Rows(Vec::new());
    r.opt("Capa del fabricante", os_layer(props));
    if let Some(rel) = p(props, "ro.build.version.release") {
        match p(props, "ro.build.version.sdk") {
            Some(sdk) => r.add("Android", format!("{rel} (SDK {sdk})")),
            None => r.add("Android", rel),
        }
    }
    r.opt("Número de compilación", p(props, "ro.build.display.id"));
    r.opt("ID de compilación", p(props, "ro.build.id"));
    r.opt(
        "Versión incremental",
        p(props, "ro.build.version.incremental"),
    );
    r.opt("Fecha de compilación", p(props, "ro.build.date"));
    r.opt(
        "Parche de seguridad",
        p(props, "ro.build.version.security_patch"),
    );
    r.opt(
        "Parche del fabricante",
        first(
            props,
            &[
                "ro.vendor.build.security_patch",
                "ro.boot.vb.vendor.security_patch",
            ],
        ),
    );
    r.opt("Banda base", baseband(props));
    r.opt(
        "Núcleo (kernel)",
        live.kernel
            .as_deref()
            .map(|k| k.trim().to_string())
            .or_else(|| p(props, "ro.kernel.version")),
    );
    r.opt(
        "Ranura activa",
        p(props, "ro.boot.slot_suffix").map(|s| s.trim_start_matches('_').to_ascii_uppercase()),
    );
    r.opt(
        "Project Treble",
        p(props, "ro.treble.enabled").map(|v| yes_no(v == "true")),
    );
    r.opt(
        "Salió de fábrica con",
        p(props, "ro.product.first_api_level").map(|v| format!("SDK {v}")),
    );
    r.opt("Tipo de compilación", build_type(props));
    r.opt("Huella (fingerprint)", p(props, "ro.build.fingerprint"));
    section("system", "Sistema y compilación", r)
}

fn baseband(props: &BTreeMap<String, String>) -> Option<String> {
    let v = first(props, &["gsm.version.baseband", "ro.baseband"])?;
    // Con dos SIM suele venir repetida: «MOLY…,MOLY…».
    let mut parts: Vec<&str> = v
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    parts.dedup();
    Some(parts.join(", "))
}

fn build_type(props: &BTreeMap<String, String>) -> Option<String> {
    let ty = p(props, "ro.build.type")?;
    Some(match p(props, "ro.build.tags") {
        Some(tags) => format!("{ty} · {tags}"),
        None => ty,
    })
}

fn yes_no(b: bool) -> String {
    if b { "Sí" } else { "No" }.into()
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

/// Nivel y estado de carga básicos (de `dumpsys battery`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BatteryStatus {
    /// Porcentaje de 0 a 100.
    pub level: u8,
    /// `true` si está cargando (`status: 2`) o llena (`status: 5`).
    pub charging: bool,
}

/// Extrae porcentaje y estado de carga de la salida de `dumpsys battery`.
pub fn parse_battery_status(out: &str) -> Option<BatteryStatus> {
    let f = battery_fields(out);
    let level = f.get("level")?.parse::<u8>().ok().filter(|&v| v <= 100)?;
    let charging = matches!(f.get("status").map(String::as_str), Some("2" | "5"));
    Some(BatteryStatus { level, charging })
}

/// Lee solo `dumpsys battery` (lista blanca de solo lectura). Devuelve `None` si no hay dato.
pub fn read_battery_status(adb: &Adb) -> Result<Option<BatteryStatus>, AdbError> {
    match adb.shell_read(&["dumpsys", "battery"]) {
        Ok(out) => Ok(parse_battery_status(&out)),
        Err(e @ AdbError::DeviceLost(_)) => Err(e),
        Err(_) => Ok(None),
    }
}

/// `clave: valor` de `dumpsys battery`, con la clave en minúsculas.
fn battery_fields(out: &str) -> BTreeMap<String, String> {
    out.lines()
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string()))
        .filter(|(k, v)| !k.is_empty() && !v.is_empty())
        .collect()
}

fn battery(live: &LiveReads) -> Option<InfoSection> {
    let mut r = Rows(Vec::new());
    let f = live
        .battery
        .as_deref()
        .map(battery_fields)
        .unwrap_or_default();
    let get = |k: &str| f.get(k).cloned();
    r.opt("Nivel", get("level").map(|l| format!("{l} %")));
    r.opt(
        "Estado",
        get("status").map(|s| {
            match s.as_str() {
                "2" => "Cargando",
                "3" => "Descargando",
                "4" => "Sin cargar",
                "5" => "Llena",
                _ => "Desconocido",
            }
            .to_string()
        }),
    );
    r.opt(
        "Salud",
        get("health").map(|h| {
            match h.as_str() {
                "2" => "Buena",
                "3" => "Sobrecalentada",
                "4" => "Agotada",
                "5" => "Sobretensión",
                "6" => "Fallo",
                "7" => "Fría",
                _ => "Desconocida",
            }
            .to_string()
        }),
    );
    r.opt(
        "Temperatura",
        get("temperature")
            .and_then(|t| t.parse::<f64>().ok())
            .map(|t| format!("{:.1} °C", t / 10.0)),
    );
    r.opt(
        "Voltaje",
        get("voltage")
            .and_then(|v| v.parse::<f64>().ok())
            .map(|v| format!("{:.2} V", v / 1000.0)),
    );
    r.opt("Tecnología", get("technology"));
    let source = [
        ("ac powered", "cargador"),
        ("usb powered", "USB"),
        ("wireless powered", "inalámbrica"),
    ]
    .iter()
    .filter(|(k, _)| f.get(*k).is_some_and(|v| v == "true"))
    .map(|(_, n)| *n)
    .collect::<Vec<_>>();
    if live.battery.is_some() {
        r.add(
            "Conectada a",
            if source.is_empty() {
                "Nada".to_string()
            } else {
                capitalize(&source.join(", "))
            },
        );
    }
    let cycles = live
        .cycle_count
        .as_deref()
        .map(|c| c.trim().to_string())
        .filter(|c| c.parse::<u32>().is_ok())
        .or_else(|| {
            f.iter()
                .find(|(k, v)| k.contains("cycle") && v.parse::<u32>().is_ok())
                .map(|(_, v)| v.clone())
        });
    match cycles {
        Some(c) => r.add("Ciclos de carga", c),
        None if live.battery.is_some() => r.hinted(
            "Ciclos de carga",
            "Este móvil no lo da por cable",
            "Búscalo en Ajustes › Batería › Salud de la batería",
        ),
        None => {}
    }
    let num = |s: &Option<String>| s.as_deref().and_then(|v| v.trim().parse::<f64>().ok());
    if let (Some(full), Some(design)) = (num(&live.charge_full), num(&live.charge_full_design)) {
        if design > 0.0 {
            r.hinted(
                "Capacidad actual",
                format!(
                    "{:.0} mAh de {:.0} mAh ({:.0} %)",
                    full / 1000.0,
                    design / 1000.0,
                    full * 100.0 / design
                ),
                "Lo que cabe hoy frente a lo que cabía nueva",
            );
        }
    } else if let Some(design) = num(&live.charge_full_design) {
        r.add(
            "Capacidad de fábrica",
            format!("{:.0} mAh", design / 1000.0),
        );
    }
    section("battery", "Batería", r)
}

/// ¿Bootloader bloqueado? `None` si la ROM no lo dice.
fn bootloader_locked(props: &BTreeMap<String, String>) -> Option<bool> {
    if let Some(v) = p(props, "ro.boot.flash.locked") {
        return Some(v == "1");
    }
    if let Some(v) = p(props, "ro.boot.vbmeta.device_state") {
        return Some(v == "locked");
    }
    match p(props, "ro.boot.verifiedbootstate").as_deref() {
        Some("orange") => Some(false),
        Some("green") => Some(true),
        _ => None,
    }
}

fn security(props: &BTreeMap<String, String>, live: &LiveReads) -> Option<InfoSection> {
    let mut r = Rows(Vec::new());
    r.opt(
        "Bootloader",
        bootloader_locked(props).map(|l| if l { "Bloqueado" } else { "Desbloqueado" }.into()),
    );
    r.opt(
        "Arranque verificado",
        p(props, "ro.boot.verifiedbootstate").map(|s| {
            match s.as_str() {
                "green" => "Verde: sistema original verificado",
                "yellow" => "Amarillo: firmado con otra clave",
                "orange" => "Naranja: bootloader abierto",
                "red" => "Rojo: el sistema no pasa la verificación",
                _ => return s,
            }
            .to_string()
        }),
    );
    r.opt(
        "Knox (garantía)",
        p(props, "ro.boot.warranty_bit").map(|v| {
            if v == "0" {
                "Intacto (0x0)"
            } else {
                "Disparado (0x1)"
            }
            .to_string()
        }),
    );
    r.opt(
        "Cifrado",
        p(props, "ro.crypto.state").map(|s| match (s.as_str(), p(props, "ro.crypto.type")) {
            ("encrypted", Some(t)) if t == "file" => "Cifrado (por archivo)".to_string(),
            ("encrypted", _) => "Cifrado".to_string(),
            ("unencrypted", _) => "Sin cifrar".to_string(),
            _ => s,
        }),
    );
    r.opt(
        "SELinux",
        live.selinux.as_deref().map(|s| match s.trim() {
            "Enforcing" => "Activo (Enforcing)".to_string(),
            "Permissive" => "Permisivo (Permissive)".to_string(),
            o => o.to_string(),
        }),
    );
    r.opt(
        "Compilación depurable",
        p(props, "ro.debuggable").map(|v| yes_no(v == "1")),
    );
    section("security", "Seguridad y arranque", r)
}

/// Nivel de Widevine si `dumpsys media.drm` lo dice.
fn widevine_level(drm: &str) -> Option<String> {
    let lower = drm.to_ascii_lowercase();
    if !lower.contains("widevine") {
        return None;
    }
    for line in drm.lines() {
        let l = line.to_ascii_lowercase();
        if l.contains("securitylevel") || l.contains("security level") {
            for lvl in ["L1", "L2", "L3"] {
                if line.contains(lvl) {
                    return Some(lvl.into());
                }
            }
        }
    }
    None
}

fn google(snap: &Snapshot, live: &LiveReads) -> Option<InfoSection> {
    let props = &snap.props;
    let pk = &snap.packages;
    let state = |pkg: &str| {
        if !pk.all.contains(pkg) {
            "No instalado"
        } else if pk.disabled.contains(pkg) {
            "Desactivado"
        } else {
            "Instalado"
        }
        .to_string()
    };
    let mut r = Rows(Vec::new());
    r.add("Servicios de Google Play", state("com.google.android.gms"));
    r.add("Google Play Store", state("com.android.vending"));
    r.opt(
        "Versión de GMS de la ROM",
        p(props, "ro.com.google.gmsversion"),
    );
    match live.drm.as_deref().and_then(widevine_level) {
        Some(l) => r.add("Widevine", l),
        None => r.hinted(
            "Widevine",
            NOT_BY_CABLE,
            "Instala «DRM Info» en el móvil para verlo (L1 = Netflix en HD)",
        ),
    }
    r.hinted(
        "Certificación de Play Protect",
        NOT_BY_CABLE,
        "Play Store › Ajustes › Información › Certificación de Play Protect",
    );
    r.hinted(
        "Play Integrity (BASIC, DEVICE, STRONG)",
        integrity_estimate(props),
        "Es una estimación: solo Google da el veredicto. Compruébalo con «Play Integrity API Checker»",
    );
    section("google", "Google y DRM", r)
}

/// Lo que cabe esperar de Play Integrity según el estado del arranque.
fn integrity_estimate(props: &BTreeMap<String, String>) -> String {
    let release = p(props, "ro.build.tags").is_none_or(|t| t == "release-keys")
        && p(props, "ro.build.type").is_none_or(|t| t == "user");
    match (
        bootloader_locked(props),
        p(props, "ro.boot.verifiedbootstate").as_deref(),
    ) {
        (Some(false), _) | (_, Some("orange")) => {
            "Probable: BASIC sí; DEVICE y STRONG no (bootloader abierto)".into()
        }
        (Some(true), Some("green")) if release => {
            "Probable: BASIC y DEVICE sí; STRONG si la atestación del hardware es válida".into()
        }
        _ => "No se puede estimar con lo que da el móvil".into(),
    }
}

fn hardware(props: &BTreeMap<String, String>, live: &LiveReads) -> Option<InfoSection> {
    let mut r = Rows(Vec::new());
    let maker = p(props, "ro.soc.manufacturer").map(|m| capitalize(&m));
    let model = p(props, "ro.soc.model");
    r.opt(
        "Procesador",
        match (maker, model) {
            (Some(a), Some(b)) => Some(format!("{a} {b}")),
            (a, b) => a.or(b),
        },
    );
    r.opt(
        "Plataforma",
        first(props, &["ro.board.platform", "ro.hardware"]),
    );
    r.opt("Arquitectura", p(props, "ro.product.cpu.abi"));
    r.opt("Memoria RAM", live.meminfo.as_deref().and_then(ram));
    r.opt(
        "Almacenamiento (datos)",
        live.df_data.as_deref().and_then(storage),
    );
    r.opt(
        "Pantalla",
        live.wm_size
            .as_deref()
            .and_then(|s| wm_value(s, "size"))
            .map(|s| {
                match live
                    .wm_density
                    .as_deref()
                    .and_then(|d| wm_value(d, "density"))
                {
                    Some(d) => format!("{} px · {d} ppp", s.replace('x', " × ")),
                    None => format!("{} px", s.replace('x', " × ")),
                }
            }),
    );
    section("hardware", "Hardware", r)
}

/// «Override size» manda sobre «Physical size» si el usuario cambió la resolución.
fn wm_value(out: &str, what: &str) -> Option<String> {
    let pick = |prefix: &str| {
        out.lines()
            .find(|l| l.trim().starts_with(prefix))
            .and_then(|l| l.split_once(':'))
            .map(|(_, v)| v.trim().to_string())
    };
    pick(&format!("Override {what}")).or_else(|| pick(&format!("Physical {what}")))
}

/// RAM en GB redondeada al tamaño comercial (lo que ve el sistema es algo menos).
fn ram(meminfo: &str) -> Option<String> {
    let kb: f64 = meminfo
        .lines()
        .find(|l| l.starts_with("MemTotal:"))?
        .split_whitespace()
        .nth(1)?
        .parse()
        .ok()?;
    let gb = kb / 1024.0 / 1024.0;
    let commercial = [2u32, 3, 4, 6, 8, 12, 16, 18, 20, 24, 32]
        .into_iter()
        .find(|&c| f64::from(c) >= gb)
        .map_or_else(|| format!("{:.0}", gb.ceil()), |c| c.to_string());
    Some(format!("{commercial} GB ({gb:.1} GB visibles)"))
}

/// `df /data` (bloques de 1 KB): usado y total.
fn storage(df: &str) -> Option<String> {
    let line = df.lines().find(|l| l.trim_end().ends_with("/data"))?;
    let cols: Vec<&str> = line.split_whitespace().collect();
    // Si la ruta del bloque es larga, `df` parte la línea en dos (`blocks used avail use% /data`).
    // Leer desde el final funciona tanto en 1 línea (6 columnas) como en 2 líneas (5 columnas).
    let n = cols.len();
    if n < 5 || !cols[n - 2].ends_with('%') {
        return None;
    }
    let total: f64 = cols[n - 5].parse().ok()?;
    let used: f64 = cols[n - 4].parse().ok()?;
    let gb = |kb: f64| kb / 1024.0 / 1024.0;
    Some(format!("{:.0} GB usados de {:.0} GB", gb(used), gb(total)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adb::guard::is_read_only_shell;
    use crate::runner::{CommandOutput, FakeRunner};

    fn props(kv: &[(&str, &str)]) -> BTreeMap<String, String> {
        kv.iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    fn snap_with(kv: &[(&str, &str)]) -> Snapshot {
        let mut s = crate::test_support::a57_snapshot();
        s.props = props(kv);
        s
    }

    fn row<'a>(secs: &'a [InfoSection], id: &str, label: &str) -> Option<&'a InfoRow> {
        secs.iter()
            .find(|s| s.id == id)?
            .rows
            .iter()
            .find(|r| r.label == label)
    }

    fn x500_props() -> Vec<(&'static str, &'static str)> {
        vec![
            ("ro.product.brand", "vivo"),
            ("ro.product.model", "V2602A"),
            ("ro.vivo.market.name", "vivo X500 Pro Max"),
            ("ro.vivo.product.overseas", "no"),
            ("ro.product.country.region", "CN-ZH"),
            ("persist.sys.locale", "es-ES"),
            ("ro.vivo.os.build.display.id", "OriginOS 7"),
            ("ro.vivo.os.version", "17.0"),
            ("ro.build.version.release", "17"),
            ("ro.build.version.sdk", "37"),
            ("ro.build.display.id", "PD2602C_A_17.0.16.5.W10"),
            ("ro.build.version.security_patch", "2026-11-01"),
            ("gsm.version.baseband", "MOLY.NR17.R1,MOLY.NR17.R1"),
            ("ro.baseband", "unknown"),
            ("ro.bootloader", "unknown"),
            ("ro.boot.flash.locked", "1"),
            ("ro.boot.verifiedbootstate", "green"),
            ("ro.crypto.state", "encrypted"),
            ("ro.crypto.type", "file"),
            ("ro.build.type", "user"),
            ("ro.build.tags", "release-keys"),
            ("ro.com.google.gmsversion", "17_202608"),
            ("ro.soc.manufacturer", "Mediatek"),
            ("ro.soc.model", "MT6995"),
            ("ro.board.platform", "mt6995"),
            ("ro.boot.slot_suffix", "_a"),
        ]
    }

    const BATTERY: &str = "Current Battery Service state:\n  AC powered: false\n  USB powered: true\n  Wireless powered: false\n  status: 2\n  health: 2\n  present: true\n  level: 84\n  scale: 100\n  voltage: 4312\n  temperature: 312\n  technology: Li-poly\n";

    #[test]
    fn x500_sheet_has_the_data_detri_asked_for() {
        let live = LiveReads {
            battery: Some(BATTERY.into()),
            cycle_count: Some("57\n".into()),
            charge_full: Some("5890000\n".into()),
            charge_full_design: Some("6000000\n".into()),
            meminfo: Some("MemTotal:       15728640 kB\nMemFree: 1 kB\n".into()),
            df_data: Some(
                "Filesystem 1K-blocks Used Available Use% Mounted on\n/dev/block/dm-50 488000000 122000000 366000000 25% /data\n"
                    .into(),
            ),
            wm_size: Some("Physical size: 1440x3200\n".into()),
            wm_density: Some("Physical density: 560\n".into()),
            selinux: Some("Enforcing\n".into()),
            kernel: Some("6.18.0-android17\n".into()),
            drm: None,
        };
        let s = phone_info(&snap_with(&x500_props()), &live);
        let v = |id, label| row(&s, id, label).map(|r| r.value.as_str());
        assert_eq!(v("identity", "Marca"), Some("Vivo"));
        assert_eq!(v("identity", "Versión de la ROM"), Some("China"));
        assert_eq!(
            v("system", "Capa del fabricante"),
            Some("OriginOS 7 (17.0)")
        );
        assert_eq!(v("system", "Android"), Some("17 (SDK 37)"));
        assert_eq!(v("system", "Banda base"), Some("MOLY.NR17.R1"));
        assert_eq!(v("system", "Núcleo (kernel)"), Some("6.18.0-android17"));
        assert_eq!(v("system", "Ranura activa"), Some("A"));
        assert_eq!(v("battery", "Nivel"), Some("84 %"));
        assert_eq!(v("battery", "Estado"), Some("Cargando"));
        assert_eq!(v("battery", "Temperatura"), Some("31.2 °C"));
        assert_eq!(v("battery", "Ciclos de carga"), Some("57"));
        assert_eq!(
            v("battery", "Capacidad actual"),
            Some("5890 mAh de 6000 mAh (98 %)")
        );
        assert_eq!(v("security", "Bootloader"), Some("Bloqueado"));
        assert_eq!(v("security", "Cifrado"), Some("Cifrado (por archivo)"));
        assert_eq!(v("security", "SELinux"), Some("Activo (Enforcing)"));
        assert_eq!(v("google", "Widevine"), Some(NOT_BY_CABLE));
        assert!(v("google", "Play Integrity (BASIC, DEVICE, STRONG)")
            .unwrap()
            .starts_with("Probable: BASIC y DEVICE sí"));
        assert_eq!(v("hardware", "Procesador"), Some("Mediatek MT6995"));
        assert_eq!(
            v("hardware", "Memoria RAM"),
            Some("16 GB (15.0 GB visibles)")
        );
        assert_eq!(
            v("hardware", "Almacenamiento (datos)"),
            Some("116 GB usados de 465 GB")
        );
        assert_eq!(v("hardware", "Pantalla"), Some("1440 × 3200 px · 560 ppp"));
        // «unknown» no se enseña.
        assert!(s.iter().flat_map(|s| &s.rows).all(|r| r.value != "unknown"));
    }

    #[test]
    fn unlocked_bootloader_and_samsung_details() {
        let s = phone_info(
            &snap_with(&[
                ("ro.product.brand", "samsung"),
                ("ro.build.version.oneui", "80000"),
                ("ro.boot.verifiedbootstate", "orange"),
                ("ro.boot.warranty_bit", "1"),
            ]),
            &LiveReads::default(),
        );
        let v = |id, label| row(&s, id, label).map(|r| r.value.as_str());
        assert_eq!(v("system", "Capa del fabricante"), Some("One UI 8.0"));
        assert_eq!(v("security", "Bootloader"), Some("Desbloqueado"));
        assert_eq!(v("security", "Knox (garantía)"), Some("Disparado (0x1)"));
        assert!(v("google", "Play Integrity (BASIC, DEVICE, STRONG)")
            .unwrap()
            .contains("DEVICE y STRONG no"));
        // Sin lecturas en directo no sale el apartado de batería.
        assert!(s.iter().all(|s| s.id != "battery"));
    }

    #[test]
    fn widevine_is_read_when_the_drm_service_says_it() {
        let out = "Drm plugins:\n  widevine\n    securityLevel: L1\n";
        assert_eq!(widevine_level(out).as_deref(), Some("L1"));
        assert_eq!(widevine_level("clearkey\n"), None);
    }

    #[test]
    fn live_reads_are_read_only_and_tolerate_missing_files() {
        let r = FakeRunner::new();
        r.on_ok("adb -s S shell dumpsys battery", BATTERY);
        r.on(
            "adb -s S shell cat /sys/class/power_supply/battery/cycle_count",
            CommandOutput::fail(1, "Permission denied\n"),
        );
        let adb = Adb::new(&r, "adb".into()).with_serial("S".into());
        let live = read_live(&adb).unwrap();
        assert!(live.battery.is_some());
        assert_eq!(live.cycle_count, None);
        let calls = r.calls();
        assert_eq!(calls.len(), 11);
        for call in calls {
            let argv: Vec<&str> = call.split(' ').skip(4).collect();
            assert!(is_read_only_shell(&argv), "{call}");
        }
    }

    #[test]
    fn live_reads_stop_when_the_phone_is_lost() {
        let r = FakeRunner::new();
        r.on(
            "adb -s S shell dumpsys battery",
            CommandOutput::fail(1, "error: device offline\n"),
        );
        let adb = Adb::new(&r, "adb".into()).with_serial("S".into());
        assert!(matches!(read_live(&adb), Err(AdbError::DeviceLost(_))));
    }

    #[test]
    fn parse_battery_status_extracts_level_and_charging() {
        assert_eq!(
            parse_battery_status("  level: 24\n  status: 3\n"),
            Some(BatteryStatus {
                level: 24,
                charging: false
            })
        );
        assert_eq!(
            parse_battery_status("  level: 85\n  status: 2\n"),
            Some(BatteryStatus {
                level: 85,
                charging: true
            })
        );
        assert_eq!(parse_battery_status("  level: 105\n"), None);
    }

    #[test]
    fn storage_parses_single_line_and_wrapped_df_output() {
        let single = "Filesystem     1K-blocks     Used Available Use% Mounted on\n/dev/block/dm-5 245760000 104857600 140902400  43% /data\n";
        let wrapped = "Filesystem     1K-blocks     Used Available Use% Mounted on\n/dev/block/mapper/super-very-long-userdata-partition\n               245760000 104857600 140902400  43% /data\n";
        assert_eq!(storage(single).as_deref(), Some("100 GB usados de 234 GB"));
        assert_eq!(storage(wrapped).as_deref(), Some("100 GB usados de 234 GB"));
    }
}
