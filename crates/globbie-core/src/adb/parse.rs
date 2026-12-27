//! Analizadores de la salida de adb.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize)]
pub struct AdbVersion {
    pub major: u32,
    pub minor: u32,
    pub micro: u32,
}

impl fmt::Display for AdbVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.micro)
    }
}

/// Lee la línea `Version 37.0.3-14567890`; `None` si no existe (adb antiguo).
pub fn parse_adb_version(stdout: &str) -> Option<AdbVersion> {
    let rest = stdout
        .lines()
        .find_map(|l| l.trim().strip_prefix("Version "))?;
    let numbers = rest.split('-').next()?;
    let mut parts = numbers.trim().split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let micro = parts.next()?.parse().ok()?;
    Some(AdbVersion {
        major,
        minor,
        micro,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeviceState {
    Device,
    Unauthorized,
    Offline,
    NoPermissions,
    Other(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Transport {
    Usb,
    Tcp,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceEntry {
    pub serial: String,
    pub state: DeviceState,
    pub model: Option<String>,
    pub product: Option<String>,
    pub device: Option<String>,
    pub transport: Transport,
}

pub fn parse_devices(stdout: &str) -> Vec<DeviceEntry> {
    let mut out = Vec::new();
    for line in stdout.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with("List of devices") || line.starts_with("* daemon") {
            continue;
        }
        let Some((serial, rest)) = line.split_once(char::is_whitespace) else {
            continue;
        };
        let rest = rest.trim_start();
        let state = if rest.starts_with("no permissions") {
            DeviceState::NoPermissions
        } else {
            match rest.split_whitespace().next().unwrap_or("") {
                "device" => DeviceState::Device,
                "unauthorized" => DeviceState::Unauthorized,
                "offline" => DeviceState::Offline,
                other => DeviceState::Other(other.to_string()),
            }
        };
        let field = |name: &str| {
            let prefix = format!("{name}:");
            rest.split_whitespace()
                .find_map(|t| t.strip_prefix(prefix.as_str()).map(str::to_string))
        };
        let transport = if serial.contains(':') || serial.starts_with("adb-") {
            Transport::Tcp
        } else {
            Transport::Usb
        };
        out.push(DeviceEntry {
            serial: serial.to_string(),
            state,
            model: field("model"),
            product: field("product"),
            device: field("device"),
            transport,
        });
    }
    out
}

/// Líneas `[clave]: [valor]`.
pub fn parse_getprop(stdout: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for line in stdout.lines() {
        let line = line.trim_end();
        let Some(rest) = line.strip_prefix('[') else {
            continue;
        };
        let Some((key, value)) = rest.split_once("]: [") else {
            continue;
        };
        let Some(value) = value.strip_suffix(']') else {
            continue;
        };
        map.insert(key.to_string(), value.to_string());
    }
    map
}

/// Líneas `package:<nombre>`.
pub fn parse_package_list(stdout: &str) -> BTreeSet<String> {
    stdout
        .lines()
        .filter_map(|l| l.trim().strip_prefix("package:"))
        .filter(|n| !n.is_empty())
        .map(str::to_string)
        .collect()
}

/// Líneas `package:<ruta del apk>=<paquete>` de `pm list packages -f`. La ruta puede llevar
/// `=` (`/data/app/~~abc==/...`), así que se parte por el **último** `=`.
pub fn parse_package_paths(stdout: &str) -> BTreeMap<String, String> {
    stdout
        .lines()
        .filter_map(|l| l.trim().strip_prefix("package:")?.rsplit_once('='))
        .filter(|(path, pkg)| !path.is_empty() && !pkg.is_empty())
        .map(|(path, pkg)| (pkg.to_string(), path.to_string()))
        .collect()
}

/// Líneas `clave=valor` de `settings list <ns>`. El valor puede llevar `=` (se parte por el
/// primero) o estar vacío; las líneas sin `=` o sin clave se ignoran.
pub fn parse_settings_list(stdout: &str) -> BTreeMap<String, String> {
    stdout
        .lines()
        .filter_map(|l| l.trim_end_matches('\r').split_once('='))
        .filter(|(key, _)| !key.is_empty())
        .map(|(key, value)| (key.to_string(), value.to_string()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const V37: &str = include_str!("../../tests/fixtures/adb/version_37.txt");
    const VOLD: &str = include_str!("../../tests/fixtures/adb/version_old.txt");
    const MIXED: &str = include_str!("../../tests/fixtures/adb/devices_mixed.txt");
    const EMPTY: &str = include_str!("../../tests/fixtures/adb/devices_empty.txt");
    const GETPROP: &str = include_str!("../../tests/fixtures/adb/getprop_x500.txt");
    const PACKAGES: &str = include_str!("../../tests/fixtures/adb/packages_all.txt");

    #[test]
    fn parses_version_37() {
        let v = parse_adb_version(V37).unwrap();
        assert_eq!(
            v,
            AdbVersion {
                major: 37,
                minor: 0,
                micro: 3
            }
        );
        assert_eq!(v.to_string(), "37.0.3");
        assert!(
            v > AdbVersion {
                major: 36,
                minor: 9,
                micro: 9
            }
        );
    }

    #[test]
    fn old_adb_without_version_line_is_none() {
        assert_eq!(parse_adb_version(VOLD), None);
        assert_eq!(parse_adb_version(""), None);
    }

    #[test]
    fn parses_devices_usb_unauthorized_tcp_and_no_permissions() {
        let d = parse_devices(MIXED);
        assert_eq!(d.len(), 4);
        assert_eq!(d[0].serial, "R5CT1234ABC");
        assert_eq!(d[0].state, DeviceState::Device);
        assert_eq!(d[0].model.as_deref(), Some("V2501A"));
        assert_eq!(d[0].product.as_deref(), Some("PD2501"));
        assert_eq!(d[0].device.as_deref(), Some("PD2501"));
        assert_eq!(d[0].transport, Transport::Usb);
        assert_eq!(d[1].state, DeviceState::Unauthorized);
        assert_eq!(d[1].model, None);
        assert_eq!(d[2].state, DeviceState::NoPermissions);
        assert_eq!(d[3].serial, "adb-XYZ._adb-tls-connect._tcp");
        assert_eq!(d[3].transport, Transport::Tcp);
        assert_eq!(d[3].model.as_deref(), Some("V2501A"));
    }

    #[test]
    fn devices_empty_and_ip_serial() {
        assert!(parse_devices(EMPTY).is_empty());
        let d = parse_devices("List of devices attached\n192.168.1.5:5555\toffline\n");
        assert_eq!(d[0].transport, Transport::Tcp);
        assert_eq!(d[0].state, DeviceState::Offline);
    }

    #[test]
    fn getprop_and_package_list_parse() {
        let p = parse_getprop(GETPROP);
        assert_eq!(p["ro.product.brand"], "vivo");
        assert_eq!(p["ro.empty.prop"], "");
        let pk = parse_package_list(PACKAGES);
        assert!(pk.contains("com.vivo.abe"));
        assert_eq!(pk.len(), 4);
    }

    #[test]
    fn package_paths_split_at_last_equals() {
        let out = "package:/system/app/VivoAbe/VivoAbe.apk=com.vivo.abe\r\n\
                   package:/data/app/~~Qx9_b2Lk3A==/org.mozilla.firefox-Zm9v==/base.apk=org.mozilla.firefox\n\
                   basura sin prefijo\n\
                   package:/sin/paquete.apk=\n\
                   package:sin-igual\n";
        let m = parse_package_paths(out);
        assert_eq!(m.len(), 2, "{m:?}");
        assert_eq!(m["com.vivo.abe"], "/system/app/VivoAbe/VivoAbe.apk");
        assert_eq!(
            m["org.mozilla.firefox"],
            "/data/app/~~Qx9_b2Lk3A==/org.mozilla.firefox-Zm9v==/base.apk"
        );
    }

    #[test]
    fn settings_list_keeps_empty_values_and_equals_in_value() {
        let out = "adb_enabled=1\r\nurl=https://x/y?a=b\nandroid_id=\n=sin_clave\nsin igual\n";
        let m = parse_settings_list(out);
        assert_eq!(m.len(), 3, "{m:?}");
        assert_eq!(m["adb_enabled"], "1");
        assert_eq!(m["url"], "https://x/y?a=b");
        assert_eq!(m["android_id"], "");
    }
}
