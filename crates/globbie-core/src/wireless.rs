//! Conexión inalámbrica por código de emparejamiento (sin código QR).
//!
//! Flujo: validar IP, puertos y código de 6 dígitos → `adb pair` → localizar el servicio
//! de conexión por mDNS (`_adb-tls-connect._tcp`) o usar el puerto de conexión escrito →
//! `adb connect`. Emparejar y conectar no escriben apps ni ajustes del móvil: valen también
//! en la edición para testers.

use serde::{Deserialize, Serialize};

use crate::adb::{Adb, AdbError, DeviceEntry, DeviceState};
use crate::device::{connection_state_identified, ConnectionState};

const PAIRING_SERVICE: &str = "_adb-tls-pairing._tcp";
const CONNECT_SERVICE: &str = "_adb-tls-connect._tcp";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairRequest {
    pub host: String,
    pub pair_port: String,
    pub code: String,
    /// Puerto de «Dirección IP y puerto» de Depuración inalámbrica. Si falta, se busca por mDNS.
    pub connect_port: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReconnectRequest {
    pub host: String,
    pub connect_port: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum WirelessError {
    InvalidHost,
    InvalidPairPort,
    InvalidConnectPort,
    InvalidCode,
    PairRejected,
    PairFailed { detail: String },
    ConnectFailed { detail: String },
    MdnsNotFound,
    NeedConnectPort,
    Timeout,
    NoAdb,
    NotReady,
}

impl WirelessError {
    pub fn message_es(&self) -> String {
        match self {
            Self::InvalidHost => {
                "Escribe la dirección IP que sale en Depuración inalámbrica (por ejemplo 192.168.1.20)."
                    .into()
            }
            Self::InvalidPairPort => {
                "El puerto de emparejamiento tiene que ser un número entre 1 y 65535.".into()
            }
            Self::InvalidConnectPort => {
                "El puerto de conexión tiene que ser un número entre 1 y 65535.".into()
            }
            Self::InvalidCode => "El código de emparejamiento son 6 números.".into(),
            Self::PairRejected => {
                "El código no es correcto o el móvil cerró el emparejamiento. Genera un código nuevo y vuelve a intentarlo."
                    .into()
            }
            Self::PairFailed { detail } => {
                format!("No se pudo emparejar el móvil ({detail}). Comprueba que el PC y el móvil están en la misma Wi-Fi.")
            }
            Self::ConnectFailed { detail } => {
                format!("El móvil se emparejó, pero no se pudo conectar ({detail}). Deja Depuración inalámbrica encendida y prueba otra vez.")
            }
            Self::MdnsNotFound => {
                "No he encontrado el móvil en la red. Escribe también el puerto de conexión que sale en Depuración inalámbrica."
                    .into()
            }
            Self::NeedConnectPort => {
                "Hace falta el puerto de conexión: es el que sale junto a la IP en Depuración inalámbrica, no el del código."
                    .into()
            }
            Self::Timeout => "El móvil tardó demasiado en responder. Acerca el PC a la Wi-Fi y prueba otra vez.".into(),
            Self::NoAdb => "No se encontró adb; vuelve al paso «Preparar el PC».".into(),
            Self::NotReady => {
                "adb conectó, pero el móvil aún no está listo. Acepta el aviso en el móvil si aparece y espera un momento."
                    .into()
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MdnsService {
    pub name: String,
    pub service: String,
    pub endpoint: String,
}

pub fn parse_port(raw: &str) -> Option<u16> {
    let t = raw.trim();
    if t.is_empty() || !t.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let n: u32 = t.parse().ok()?;
    if (1..=65535).contains(&n) {
        Some(n as u16)
    } else {
        None
    }
}

pub fn is_pairing_code(raw: &str) -> bool {
    let t = raw.trim();
    t.len() == 6 && t.chars().all(|c| c.is_ascii_digit())
}

/// IPv4 o nombre de anfitrión sencillo. Sin espacios ni metacaracteres de shell.
pub fn is_host(raw: &str) -> bool {
    let t = raw.trim();
    if t.is_empty() || t.len() > 253 {
        return false;
    }
    if t.chars()
        .any(|c| !(c.is_ascii_alphanumeric() || matches!(c, '.' | '-')))
    {
        return false;
    }
    if t.starts_with('.') || t.ends_with('.') || t.contains("..") {
        return false;
    }
    if t.chars().all(|c| c.is_ascii_digit() || c == '.') {
        return is_ipv4(t);
    }
    t.chars().next().is_some_and(|c| c.is_ascii_alphanumeric())
}

fn is_ipv4(s: &str) -> bool {
    let parts: Vec<&str> = s.split('.').collect();
    if parts.len() != 4 {
        return false;
    }
    parts.iter().all(|p| {
        if p.is_empty() || p.len() > 3 || (p.len() > 1 && p.starts_with('0')) {
            return false;
        }
        p.parse::<u8>().is_ok()
    })
}

pub fn endpoint(host: &str, port: u16) -> String {
    format!("{}:{port}", host.trim())
}

pub fn parse_mdns_services(stdout: &str) -> Vec<MdnsService> {
    let mut out = Vec::new();
    for line in stdout.lines() {
        let line = line.trim();
        if line.is_empty()
            || line.starts_with("List of")
            || line.starts_with("* ")
            || line.to_ascii_lowercase().contains("mdns daemon")
        {
            continue;
        }
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 3 {
            continue;
        }
        let endpoint = cols[cols.len() - 1];
        let service = cols[cols.len() - 2];
        if !endpoint.contains(':') {
            continue;
        }
        if service != PAIRING_SERVICE && service != CONNECT_SERVICE {
            continue;
        }
        out.push(MdnsService {
            name: cols[..cols.len() - 2].join(" "),
            service: service.to_string(),
            endpoint: endpoint.to_string(),
        });
    }
    out
}

pub fn connect_endpoint_for_host(services: &[MdnsService], host: &str) -> Option<String> {
    let host = host.trim();
    services.iter().find_map(|s| {
        if s.service != CONNECT_SERVICE {
            return None;
        }
        let (h, _) = s.endpoint.rsplit_once(':')?;
        (h == host).then(|| s.endpoint.clone())
    })
}

fn classify_pair_output(text: &str) -> Result<(), WirelessError> {
    let lower = text.to_ascii_lowercase();
    if lower.contains("successfully paired") {
        return Ok(());
    }
    if lower.contains("wrong password")
        || lower.contains("failed: wrong")
        || lower.contains("pairing code")
        || (lower.contains("failed") && lower.contains("pair"))
    {
        return Err(WirelessError::PairRejected);
    }
    Err(WirelessError::PairFailed {
        detail: text.trim().to_string(),
    })
}

fn classify_connect_output(text: &str) -> Result<(), WirelessError> {
    let lower = text.to_ascii_lowercase();
    if lower.contains("connected to") || lower.contains("already connected") {
        return Ok(());
    }
    Err(WirelessError::ConnectFailed {
        detail: text.trim().to_string(),
    })
}

fn map_adb(err: AdbError) -> WirelessError {
    match err {
        AdbError::Timeout => WirelessError::Timeout,
        AdbError::Failed { stderr, .. } => WirelessError::ConnectFailed { detail: stderr },
        other => WirelessError::ConnectFailed {
            detail: other.to_string(),
        },
    }
}

fn map_pair_adb(err: AdbError) -> WirelessError {
    match err {
        AdbError::Timeout => WirelessError::Timeout,
        AdbError::Failed { stderr, .. } => classify_pair_output(&stderr)
            .err()
            .unwrap_or(WirelessError::PairFailed { detail: stderr }),
        other => WirelessError::PairFailed {
            detail: other.to_string(),
        },
    }
}

pub fn validate_pair(
    req: &PairRequest,
) -> Result<(String, u16, String, Option<u16>), WirelessError> {
    if !is_host(&req.host) {
        return Err(WirelessError::InvalidHost);
    }
    let pair_port = parse_port(&req.pair_port).ok_or(WirelessError::InvalidPairPort)?;
    if !is_pairing_code(&req.code) {
        return Err(WirelessError::InvalidCode);
    }
    let connect_port = match req
        .connect_port
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(p) => Some(parse_port(p).ok_or(WirelessError::InvalidConnectPort)?),
        None => None,
    };
    Ok((
        req.host.trim().to_string(),
        pair_port,
        req.code.trim().to_string(),
        connect_port,
    ))
}

fn resolve_connect_endpoint(
    adb: &Adb<'_>,
    host: &str,
    connect_port: Option<u16>,
) -> Result<String, WirelessError> {
    if let Ok(text) = adb.mdns_services() {
        let services = parse_mdns_services(&text);
        if let Some(ep) = connect_endpoint_for_host(&services, host) {
            return Ok(ep);
        }
    }
    if let Some(port) = connect_port {
        return Ok(endpoint(host, port));
    }
    Err(WirelessError::MdnsNotFound)
}

/// Empareja con el código y conecta. No usa el código QR.
pub fn pair_and_connect(
    adb: &Adb<'_>,
    req: &PairRequest,
) -> Result<ConnectionState, WirelessError> {
    let (host, pair_port, code, connect_port) = validate_pair(req)?;
    let pair_ep = endpoint(&host, pair_port);
    match adb.pair(&pair_ep, &code) {
        Ok(text) => classify_pair_output(&text)?,
        Err(e) => return Err(map_pair_adb(e)),
    }
    let connect_ep = resolve_connect_endpoint(adb, &host, connect_port)?;
    match adb.connect_tcp(&connect_ep) {
        Ok(text) => classify_connect_output(&text)?,
        Err(AdbError::Failed { stderr, .. }) => classify_connect_output(&stderr)?,
        Err(e) => return Err(map_adb(e)),
    }
    wait_ready_with(adb)
}

/// Vuelve a conectar un móvil ya emparejado (se perdió la Wi-Fi o se apagó la depuración).
pub fn reconnect(adb: &Adb<'_>, req: &ReconnectRequest) -> Result<ConnectionState, WirelessError> {
    if !is_host(&req.host) {
        return Err(WirelessError::InvalidHost);
    }
    let host = req.host.trim();
    let connect_port = match req
        .connect_port
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(p) => Some(parse_port(p).ok_or(WirelessError::InvalidConnectPort)?),
        None => None,
    };
    let connect_ep = resolve_connect_endpoint(adb, host, connect_port)?;
    match adb.connect_tcp(&connect_ep) {
        Ok(text) => classify_connect_output(&text)?,
        Err(AdbError::Failed { stderr, .. }) => classify_connect_output(&stderr)?,
        Err(e) => return Err(map_adb(e)),
    }
    wait_ready_with(adb)
}

fn wait_ready_with(adb: &Adb<'_>) -> Result<ConnectionState, WirelessError> {
    let entries = adb.devices().map_err(map_adb)?;
    let hardware = hardware_map(adb, &entries);
    match connection_state_identified(&entries, &hardware) {
        ready @ ConnectionState::Ready { .. } => Ok(ready),
        ConnectionState::Unauthorized { .. } => Err(WirelessError::NotReady),
        _ => Err(WirelessError::NotReady),
    }
}

pub fn hardware_map(
    adb: &Adb<'_>,
    entries: &[DeviceEntry],
) -> std::collections::BTreeMap<String, String> {
    let mut hardware = std::collections::BTreeMap::new();
    for entry in entries {
        if entry.state != DeviceState::Device {
            continue;
        }
        if let Some(hw) = read_serialno(adb, &entry.serial) {
            hardware.insert(entry.serial.clone(), hw);
        }
    }
    hardware
}

pub fn read_serialno(adb: &Adb<'_>, serial: &str) -> Option<String> {
    let scoped = adb.scoped(serial);
    let out = scoped.shell_read(&["getprop", "ro.serialno"]).ok()?;
    let value = out.trim().to_string();
    if value.is_empty() {
        None
    } else {
        Some(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runner::FakeRunner;
    use std::path::PathBuf;

    fn adb(r: &FakeRunner) -> Adb<'_> {
        Adb::new(r, PathBuf::from("adb"))
    }

    fn req() -> PairRequest {
        PairRequest {
            host: "192.168.1.20".into(),
            pair_port: "37123".into(),
            code: "123456".into(),
            connect_port: Some("41234".into()),
        }
    }

    #[test]
    fn rejects_bad_host_port_and_code() {
        assert!(!is_host(""));
        assert!(!is_host("192.168.1"));
        assert!(!is_host("192.168.1.20;reboot"));
        assert!(is_host("192.168.1.20"));
        assert!(is_host("phone.local"));
        assert_eq!(parse_port("0"), None);
        assert_eq!(parse_port("65536"), None);
        assert_eq!(parse_port("41234"), Some(41234));
        assert!(!is_pairing_code("12345"));
        assert!(!is_pairing_code("1234567"));
        assert!(!is_pairing_code("12 456"));
        assert!(is_pairing_code("123456"));
        let mut bad = req();
        bad.code = "12".into();
        assert_eq!(validate_pair(&bad), Err(WirelessError::InvalidCode));
    }

    #[test]
    fn parses_mdns_connect_service() {
        let text = "\
List of discovered mdns services
adb-R5CT9XK2QA-AbCdEf\t_adb-tls-pairing._tcp\t192.168.1.20:37123
adb-R5CT9XK2QA-AbCdEf\t_adb-tls-connect._tcp\t192.168.1.20:41234
";
        let services = parse_mdns_services(text);
        assert_eq!(services.len(), 2);
        assert_eq!(
            connect_endpoint_for_host(&services, "192.168.1.20").as_deref(),
            Some("192.168.1.20:41234")
        );
        assert_eq!(connect_endpoint_for_host(&services, "10.0.0.2"), None);
    }

    #[test]
    fn pair_then_mdns_then_connect() {
        let r = FakeRunner::new();
        r.on_ok(
            "adb pair 192.168.1.20:37123 123456",
            "Successfully paired to 192.168.1.20:37123 [guid=adb-R5CT9XK2QA-AbCdEf]\n",
        );
        r.on_ok(
            "adb mdns services",
            "List of discovered mdns services\nadb-R5CT9XK2QA-AbCdEf\t_adb-tls-connect._tcp\t192.168.1.20:41234\n",
        );
        r.on_ok(
            "adb connect 192.168.1.20:41234",
            "connected to 192.168.1.20:41234\n",
        );
        r.on_ok(
            "adb devices -l",
            "List of devices attached\n192.168.1.20:41234 device product:x model:V2602A device:x transport_id:2\n",
        );
        r.on_ok(
            "adb -s 192.168.1.20:41234 shell getprop ro.serialno",
            "R5CT9XK2QA\n",
        );
        let state = pair_and_connect(&adb(&r), &req()).unwrap();
        match state {
            ConnectionState::Ready {
                serial,
                model,
                hardware_serial,
                transport,
            } => {
                assert_eq!(serial, "192.168.1.20:41234");
                assert_eq!(model.as_deref(), Some("V2602A"));
                assert_eq!(hardware_serial.as_deref(), Some("R5CT9XK2QA"));
                assert_eq!(transport, crate::adb::Transport::Tcp);
            }
            other => panic!("{other:?}"),
        }
        assert!(r.calls().iter().any(|c| c.starts_with("adb pair ")));
        assert!(r.calls().iter().any(|c| c == "adb mdns services"));
        assert!(r.calls().iter().any(|c| c.starts_with("adb connect ")));
    }

    #[test]
    fn wrong_code_is_pair_rejected() {
        let r = FakeRunner::new();
        r.on(
            "adb pair 192.168.1.20:37123 123456",
            crate::runner::CommandOutput::fail(
                1,
                "Failed: Wrong password or connection was dropped.\n",
            ),
        );
        let err = pair_and_connect(&adb(&r), &req()).unwrap_err();
        assert_eq!(err, WirelessError::PairRejected);
        assert!(err.message_es().contains("código"));
    }

    #[test]
    fn falls_back_to_typed_connect_port_when_mdns_is_empty() {
        let r = FakeRunner::new();
        r.on_ok(
            "adb pair 192.168.1.20:37123 123456",
            "Successfully paired to 192.168.1.20:37123\n",
        );
        r.on_ok("adb mdns services", "List of discovered mdns services\n");
        r.on_ok(
            "adb connect 192.168.1.20:41234",
            "connected to 192.168.1.20:41234\n",
        );
        r.on_ok(
            "adb devices -l",
            "List of devices attached\n192.168.1.20:41234 device model:V2602A\n",
        );
        r.on_ok(
            "adb -s 192.168.1.20:41234 shell getprop ro.serialno",
            "R5CT9XK2QA\n",
        );
        assert!(pair_and_connect(&adb(&r), &req()).is_ok());
    }

    #[test]
    fn mdns_missing_and_no_connect_port() {
        let r = FakeRunner::new();
        r.on_ok(
            "adb pair 192.168.1.20:37123 123456",
            "Successfully paired to 192.168.1.20:37123\n",
        );
        r.on_ok("adb mdns services", "List of discovered mdns services\n");
        let mut request = req();
        request.connect_port = None;
        assert_eq!(
            pair_and_connect(&adb(&r), &request).unwrap_err(),
            WirelessError::MdnsNotFound
        );
    }

    #[test]
    fn reconnect_uses_mdns_without_pairing_again() {
        let r = FakeRunner::new();
        r.on_ok(
            "adb mdns services",
            "List of discovered mdns services\nadb-R5CT9XK2QA-AbCdEf\t_adb-tls-connect._tcp\t192.168.1.20:41234\n",
        );
        r.on_ok(
            "adb connect 192.168.1.20:41234",
            "already connected to 192.168.1.20:41234\n",
        );
        r.on_ok(
            "adb devices -l",
            "List of devices attached\n192.168.1.20:41234 device model:V2602A\n",
        );
        r.on_ok(
            "adb -s 192.168.1.20:41234 shell getprop ro.serialno",
            "R5CT9XK2QA\n",
        );
        let state = reconnect(
            &adb(&r),
            &ReconnectRequest {
                host: "192.168.1.20".into(),
                connect_port: None,
            },
        )
        .unwrap();
        assert!(matches!(state, ConnectionState::Ready { .. }));
        assert!(!r.calls().iter().any(|c| c.starts_with("adb pair ")));
    }

    #[test]
    fn testers_read_only_can_still_pair_and_connect() {
        let r = FakeRunner::new();
        r.on_ok(
            "adb pair 192.168.1.20:37123 123456",
            "Successfully paired to 192.168.1.20:37123\n",
        );
        r.on_ok(
            "adb mdns services",
            "List of discovered mdns services\nx\t_adb-tls-connect._tcp\t192.168.1.20:41234\n",
        );
        r.on_ok(
            "adb connect 192.168.1.20:41234",
            "connected to 192.168.1.20:41234\n",
        );
        r.on_ok(
            "adb devices -l",
            "List of devices attached\n192.168.1.20:41234 device model:V2602A\n",
        );
        r.on_ok(
            "adb -s 192.168.1.20:41234 shell getprop ro.serialno",
            "R5CT9XK2QA\n",
        );
        let a = adb(&r).read_only();
        assert!(pair_and_connect(&a, &req()).is_ok());
    }
}
