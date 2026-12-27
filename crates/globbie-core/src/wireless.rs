//! Conexión inalámbrica por código de emparejamiento (sin código QR).
//!
//! Flujo: validar `IP:puerto` y el código de 6 dígitos → `adb pair` → buscar
//! `_adb-tls-connect._tcp` de esa IP con `adb mdns services` → si no aparece,
//! `adb connect` con la misma dirección de emparejamiento. Si sigue sin conectar,
//! la interfaz pide la dirección de la pantalla principal de Depuración inalámbrica.
//! Emparejar y conectar no escriben apps ni ajustes: valen también en Testers.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::adb::{Adb, AdbError, DeviceEntry, DeviceState};
use crate::device::{connection_state_identified, ConnectionState};

const PAIRING_SERVICE: &str = "_adb-tls-pairing._tcp";
const CONNECT_SERVICE: &str = "_adb-tls-connect._tcp";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairRequest {
    /// Dirección de la ventana del código: `IP:puerto`.
    pub address: String,
    pub code: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectRequest {
    /// Dirección de la pantalla principal de Depuración inalámbrica.
    pub address: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum WirelessError {
    InvalidAddress,
    InvalidCode,
    BadCode,
    Unreachable,
    Timeout,
    PairedNotConnected,
    /// Conectado por Wi-Fi, pero sin poder leer `ro.serialno`: no se sabe qué móvil es.
    UnknownPhone,
    NoAdb,
}

impl WirelessError {
    pub fn message_es(&self) -> String {
        match self {
            Self::InvalidAddress => {
                "Escribe la dirección tal como aparece en el móvil, por ejemplo 192.168.1.20:37123."
                    .into()
            }
            Self::InvalidCode => "El código de 6 dígitos solo admite números.".into(),
            Self::BadCode => {
                "El código no es correcto o ha caducado. Abre otra vez «Vincular dispositivo con código» en el móvil y escribe el código nuevo."
                    .into()
            }
            Self::Unreachable => {
                "No llego al móvil. Comprueba que el PC y el móvil están en la misma Wi-Fi y que la Depuración inalámbrica sigue encendida."
                    .into()
            }
            Self::Timeout => "El móvil no ha respondido a tiempo. Vuelve a intentarlo.".into(),
            Self::PairedNotConnected => {
                "El móvil está emparejado, pero no he podido conectarme. Escribe la dirección IP y el puerto de la pantalla principal de Depuración inalámbrica."
                    .into()
            }
            Self::UnknownPhone => {
                "El móvil está conectado sin cable, pero no he podido saber cuál es. Conéctalo con el cable."
                    .into()
            }
            Self::NoAdb => "No se encontró adb; vuelve al paso «Preparar el PC».".into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MdnsService {
    pub name: String,
    pub service: String,
    pub endpoint: String,
}

/// IPv4 `a.b.c.d:puerto`. Espacios al principio y al final se quitan. Nada más.
pub fn parse_address(raw: &str) -> Option<(String, u16)> {
    let t = raw.trim();
    if t.is_empty() || t.contains(';') || t.chars().any(|c| c.is_whitespace()) {
        return None;
    }
    if t.chars()
        .any(|c| !(c.is_ascii_digit() || c == '.' || c == ':'))
    {
        return None;
    }
    let (host, port_s) = t.rsplit_once(':')?;
    if host.contains(':') {
        return None;
    }
    if !is_ipv4(host) {
        return None;
    }
    let port = parse_port(port_s)?;
    Some((host.to_string(), port))
}

pub fn parse_port(raw: &str) -> Option<u16> {
    if raw.is_empty() || !raw.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let n: u32 = raw.parse().ok()?;
    if (1..=65535).contains(&n) {
        Some(n as u16)
    } else {
        None
    }
}

pub fn is_pairing_code(raw: &str) -> bool {
    raw.len() == 6 && raw.chars().all(|c| c.is_ascii_digit())
}

fn is_ipv4(s: &str) -> bool {
    let parts: Vec<&str> = s.split('.').collect();
    if parts.len() != 4 {
        return false;
    }
    parts.iter().all(|p| {
        if p.is_empty() || p.len() > 3 || !p.chars().all(|c| c.is_ascii_digit()) {
            return false;
        }
        p.parse::<u8>().is_ok()
    })
}

pub fn endpoint(host: &str, port: u16) -> String {
    format!("{host}:{port}")
}

/// Servicios que anuncia la red. Los manda cualquiera que esté en ella: solo se aceptan los que
/// llevan un `IPv4:puerto` válido, que es lo único que se pasa a `adb connect`.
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
        if service != PAIRING_SERVICE && service != CONNECT_SERVICE {
            continue;
        }
        let Some((host, port)) = parse_address(endpoint) else {
            continue;
        };
        out.push(MdnsService {
            name: cols[..cols.len() - 2].join(" "),
            service: service.to_string(),
            endpoint: self::endpoint(&host, port),
        });
    }
    out
}

pub fn connect_endpoint_for_host(services: &[MdnsService], host: &str) -> Option<String> {
    services.iter().find_map(|s| {
        if s.service != CONNECT_SERVICE {
            return None;
        }
        let (h, _) = s.endpoint.rsplit_once(':')?;
        (h == host).then(|| s.endpoint.clone())
    })
}

fn looks_unreachable(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    lower.contains("failed to connect")
        || lower.contains("cannot connect")
        || lower.contains("connection refused")
        || lower.contains("unreachable")
        || lower.contains("timed out")
        || lower.contains("no route")
        || lower.contains("network is unreachable")
}

fn classify_pair_output(text: &str) -> Result<(), WirelessError> {
    let lower = text.to_ascii_lowercase();
    if lower.contains("successfully paired") {
        return Ok(());
    }
    if lower.contains("wrong password")
        || lower.contains("failed: wrong")
        || lower.contains("pairing code")
        || (lower.contains("failed") && (lower.contains("pair") || lower.contains("password")))
    {
        return Err(WirelessError::BadCode);
    }
    if looks_unreachable(text) {
        return Err(WirelessError::Unreachable);
    }
    Err(WirelessError::Unreachable)
}

fn classify_connect_output(text: &str) -> Result<(), WirelessError> {
    let lower = text.to_ascii_lowercase();
    if lower.contains("connected to") || lower.contains("already connected") {
        return Ok(());
    }
    Err(WirelessError::Unreachable)
}

fn map_adb(err: AdbError) -> WirelessError {
    match err {
        AdbError::Timeout => WirelessError::Timeout,
        AdbError::Failed { stderr, .. } if looks_unreachable(&stderr) => WirelessError::Unreachable,
        AdbError::Failed { .. } => WirelessError::Unreachable,
        AdbError::Io(_) => WirelessError::Unreachable,
        _ => WirelessError::Unreachable,
    }
}

fn map_pair_adb(err: AdbError) -> WirelessError {
    match err {
        AdbError::Timeout => WirelessError::Timeout,
        AdbError::Failed { stderr, .. } => classify_pair_output(&stderr)
            .err()
            .unwrap_or(WirelessError::BadCode),
        other => map_adb(other),
    }
}

pub fn validate_pair(req: &PairRequest) -> Result<(String, String, String), WirelessError> {
    let (host, _) = parse_address(&req.address).ok_or(WirelessError::InvalidAddress)?;
    if !is_pairing_code(req.code.trim()) {
        return Err(WirelessError::InvalidCode);
    }
    Ok((
        host,
        endpoint_from_parsed(&req.address)?,
        req.code.trim().to_string(),
    ))
}

fn endpoint_from_parsed(raw: &str) -> Result<String, WirelessError> {
    let (host, port) = parse_address(raw).ok_or(WirelessError::InvalidAddress)?;
    Ok(endpoint(&host, port))
}

fn mdns_connect_endpoint(adb: &Adb<'_>, host: &str) -> Option<String> {
    let text = adb.mdns_services().ok()?;
    connect_endpoint_for_host(&parse_mdns_services(&text), host)
}

fn try_connect(adb: &Adb<'_>, address: &str) -> Result<(), WirelessError> {
    match adb.connect_tcp(address) {
        Ok(text) => classify_connect_output(&text),
        Err(AdbError::Failed { stderr, .. }) => classify_connect_output(&stderr),
        Err(e) => Err(map_adb(e)),
    }
}

/// Empareja con el código y conecta. No usa el código QR.
pub fn pair_and_connect(
    adb: &Adb<'_>,
    req: &PairRequest,
) -> Result<ConnectionState, WirelessError> {
    let (host, pair_ep, code) = validate_pair(req)?;
    match adb.pair(&pair_ep, &code) {
        Ok(text) => classify_pair_output(&text)?,
        Err(e) => return Err(map_pair_adb(e)),
    }
    let connect_ep = mdns_connect_endpoint(adb, &host).unwrap_or_else(|| pair_ep.clone());
    let _ = try_connect(adb, &connect_ep);
    if let Ok(ready) = wait_ready_with(adb) {
        return Ok(ready);
    }
    if connect_ep != pair_ep {
        let _ = try_connect(adb, &pair_ep);
        if let Ok(ready) = wait_ready_with(adb) {
            return Ok(ready);
        }
    }
    Err(WirelessError::PairedNotConnected)
}

/// Conecta con la dirección de la pantalla principal, sin volver a pedir el código.
pub fn connect_wireless(
    adb: &Adb<'_>,
    req: &ConnectRequest,
) -> Result<ConnectionState, WirelessError> {
    let address = endpoint_from_parsed(&req.address)?;
    try_connect(adb, &address)?;
    wait_ready_with(adb)
}

/// Vuelve a conectar un móvil ya emparejado.
pub fn reconnect(adb: &Adb<'_>, address: Option<&str>) -> Result<ConnectionState, WirelessError> {
    if let Some(raw) = address.map(str::trim).filter(|s| !s.is_empty()) {
        let (host, _) = parse_address(raw).ok_or(WirelessError::InvalidAddress)?;
        if let Some(ep) = mdns_connect_endpoint(adb, &host) {
            if try_connect(adb, &ep).is_ok() {
                if let Ok(ready) = wait_ready_with(adb) {
                    return Ok(ready);
                }
            }
        }
        try_connect(adb, raw.trim())?;
        return wait_ready_with(adb);
    }
    // Sin dirección: el móvil que anuncie mDNS, si solo hay uno. Con varios no se elige a ciegas:
    // se pide la dirección.
    let text = adb
        .mdns_services()
        .map_err(|_| WirelessError::Unreachable)?;
    let services = parse_mdns_services(&text);
    let hosts: BTreeSet<&str> = services
        .iter()
        .filter(|s| s.service == CONNECT_SERVICE)
        .filter_map(|s| s.endpoint.rsplit_once(':').map(|(host, _)| host))
        .collect();
    if hosts.len() > 1 {
        return Err(WirelessError::PairedNotConnected);
    }
    let ep = hosts
        .first()
        .and_then(|host| connect_endpoint_for_host(&services, host))
        .ok_or(WirelessError::Unreachable)?;
    try_connect(adb, &ep)?;
    wait_ready_with(adb)
}

fn wait_ready_with(adb: &Adb<'_>) -> Result<ConnectionState, WirelessError> {
    let entries = adb.devices().map_err(map_adb)?;
    let hardware = hardware_map(adb, &entries);
    match connection_state_identified(&entries, &hardware) {
        ready @ ConnectionState::Ready { .. } => Ok(ready),
        _ => Err(WirelessError::Unreachable),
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

/// Quita el código de emparejamiento de una orden antes de registrarla.
pub fn redact_pair_args(args: &[String]) -> Vec<String> {
    if args.first().map(String::as_str) == Some("pair") && args.len() >= 3 {
        let mut out = args.to_vec();
        out[2] = "******".into();
        out
    } else {
        args.to_vec()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runner::{CommandOutput, FakeRunner};
    use std::path::PathBuf;

    fn adb(r: &FakeRunner) -> Adb<'_> {
        Adb::new(r, PathBuf::from("adb"))
    }

    fn req() -> PairRequest {
        PairRequest {
            address: "192.168.1.20:37123".into(),
            code: "123456".into(),
        }
    }

    #[test]
    fn address_and_code_validation() {
        assert!(parse_address("192.168.1.20:37123").is_some());
        assert!(parse_address("  192.168.1.20:37123  ").is_some());
        assert!(parse_address("192.168.1.20:37123;reboot").is_none());
        assert!(parse_address("192.168.1.20: 37123").is_none());
        assert!(parse_address("phone.local:37123").is_none());
        assert!(parse_address("192.168.1.20").is_none());
        assert!(parse_address("192.168.1.256:37123").is_none());
        assert!(!is_pairing_code("12345"));
        assert!(!is_pairing_code("1234567"));
        assert!(is_pairing_code("123456"));
        let r = FakeRunner::new();
        let bad = PairRequest {
            address: "192.168.1.20:37123;id".into(),
            code: "123456".into(),
        };
        assert_eq!(
            pair_and_connect(&adb(&r), &bad).unwrap_err(),
            WirelessError::InvalidAddress
        );
        assert!(
            r.calls().is_empty(),
            "una dirección inválida no llega a adb"
        );
    }

    #[test]
    fn parses_mdns_connect_service() {
        let text = "\
List of discovered mdns services
adb-R5CT9XK2QA-AbCdEf\t_adb-tls-pairing._tcp\t192.168.1.20:37123
adb-R5CT9XK2QA-AbCdEf\t_adb-tls-connect._tcp\t192.168.1.20:41234
";
        let services = parse_mdns_services(text);
        assert_eq!(
            connect_endpoint_for_host(&services, "192.168.1.20").as_deref(),
            Some("192.168.1.20:41234")
        );
    }

    #[test]
    fn mdns_only_accepts_ipv4_and_port() {
        for bad in [
            "-L:41234",
            "--help:1",
            "phone.local:41234",
            "192.168.1.20:0",
            "192.168.1.300:41234",
            "[fe80::1]:41234",
        ] {
            let text = format!("x\t_adb-tls-connect._tcp\t{bad}\n");
            assert!(parse_mdns_services(&text).is_empty(), "{bad}");
            let r = FakeRunner::new();
            r.on_ok("adb mdns services", &text);
            assert_eq!(
                reconnect(&adb(&r), None).unwrap_err(),
                WirelessError::Unreachable
            );
            assert!(!r.calls().iter().any(|c| c.starts_with("adb connect")));
        }
    }

    #[test]
    fn reconnect_without_address_only_with_one_phone() {
        let one = "a\t_adb-tls-connect._tcp\t192.168.1.20:41234\n";
        let r = FakeRunner::new();
        r.on_ok("adb mdns services", one);
        r.on_ok(
            "adb connect 192.168.1.20:41234",
            "connected to 192.168.1.20:41234\n",
        );
        ready_after_connect(&r);
        assert!(reconnect(&adb(&r), None).is_ok());

        let r = FakeRunner::new();
        r.on_ok(
            "adb mdns services",
            &format!("{one}b\t_adb-tls-connect._tcp\t192.168.1.30:40000\n"),
        );
        assert_eq!(
            reconnect(&adb(&r), None).unwrap_err(),
            WirelessError::PairedNotConnected
        );
        assert!(!r.calls().iter().any(|c| c.starts_with("adb connect")));
    }

    fn ready_after_connect(r: &FakeRunner) {
        r.on_ok(
            "adb devices -l",
            "List of devices attached\n192.168.1.20:41234 device product:x model:V2602A device:x transport_id:2\n",
        );
        r.on_ok(
            "adb -s 192.168.1.20:41234 shell getprop ro.serialno",
            "R5CT9XK2QA\n",
        );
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
        ready_after_connect(&r);
        let state = pair_and_connect(&adb(&r), &req()).unwrap();
        match state {
            ConnectionState::Ready {
                serial,
                model,
                hardware_serial,
                transport,
                ..
            } => {
                assert_eq!(serial, "192.168.1.20:41234");
                assert_eq!(model.as_deref(), Some("V2602A"));
                assert_eq!(hardware_serial.as_deref(), Some("R5CT9XK2QA"));
                assert_eq!(transport, crate::adb::Transport::Tcp);
            }
            other => panic!("{other:?}"),
        }
        // Se mira una sola vez si ya está listo.
        let looks = r.calls().iter().filter(|c| *c == "adb devices -l").count();
        assert_eq!(looks, 1);
    }

    #[test]
    fn wrong_code_timeout_and_unreachable_have_their_errors() {
        let r = FakeRunner::new();
        r.on(
            "adb pair 192.168.1.20:37123 123456",
            CommandOutput::fail(1, "Failed: Wrong password or connection was dropped.\n"),
        );
        assert_eq!(
            pair_and_connect(&adb(&r), &req()).unwrap_err(),
            WirelessError::BadCode
        );

        let r = FakeRunner::new();
        let mut timed = CommandOutput::ok("");
        timed.timed_out = true;
        timed.exit_code = None;
        r.on("adb pair 192.168.1.20:37123 123456", timed);
        assert_eq!(
            pair_and_connect(&adb(&r), &req()).unwrap_err(),
            WirelessError::Timeout
        );

        let r = FakeRunner::new();
        r.on(
            "adb pair 192.168.1.20:37123 123456",
            CommandOutput::fail(1, "failed to connect to 192.168.1.20:37123\n"),
        );
        assert_eq!(
            pair_and_connect(&adb(&r), &req()).unwrap_err(),
            WirelessError::Unreachable
        );
    }

    #[test]
    fn paired_but_not_connected_asks_for_connect_address() {
        let r = FakeRunner::new();
        r.on_ok(
            "adb pair 192.168.1.20:37123 123456",
            "Successfully paired to 192.168.1.20:37123\n",
        );
        r.on_ok("adb mdns services", "List of discovered mdns services\n");
        r.on(
            "adb connect 192.168.1.20:37123",
            CommandOutput::fail(1, "failed to connect to 192.168.1.20:37123\n"),
        );
        r.on_ok("adb devices -l", "List of devices attached\n");
        assert_eq!(
            pair_and_connect(&adb(&r), &req()).unwrap_err(),
            WirelessError::PairedNotConnected
        );
    }

    #[test]
    fn falls_back_to_pairing_address_when_mdns_is_empty() {
        let r = FakeRunner::new();
        r.on_ok(
            "adb pair 192.168.1.20:37123 123456",
            "Successfully paired to 192.168.1.20:37123\n",
        );
        r.on_ok("adb mdns services", "List of discovered mdns services\n");
        r.on_ok(
            "adb connect 192.168.1.20:37123",
            "connected to 192.168.1.20:37123\n",
        );
        r.on_ok(
            "adb devices -l",
            "List of devices attached\n192.168.1.20:37123 device model:V2602A\n",
        );
        r.on_ok(
            "adb -s 192.168.1.20:37123 shell getprop ro.serialno",
            "R5CT9XK2QA\n",
        );
        assert!(pair_and_connect(&adb(&r), &req()).is_ok());
    }

    #[test]
    fn reconnect_does_not_pair_again() {
        let r = FakeRunner::new();
        r.on_ok(
            "adb mdns services",
            "List of discovered mdns services\nadb-R5CT9XK2QA-AbCdEf\t_adb-tls-connect._tcp\t192.168.1.20:41234\n",
        );
        r.on_ok(
            "adb connect 192.168.1.20:41234",
            "already connected to 192.168.1.20:41234\n",
        );
        ready_after_connect(&r);
        let state = reconnect(&adb(&r), Some("192.168.1.20:37123")).unwrap();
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
        ready_after_connect(&r);
        assert!(pair_and_connect(&adb(&r).read_only(), &req()).is_ok());
    }

    #[test]
    fn pair_code_is_redacted_for_logs() {
        let args = vec!["pair".into(), "192.168.1.20:37123".into(), "123456".into()];
        let redacted = redact_pair_args(&args);
        assert_eq!(redacted[2], "******");
        assert!(!redacted.iter().any(|a| a == "123456"));
    }

    #[test]
    fn reconnect_falls_back_to_explicit_address_when_mdns_endpoint_is_offline() {
        let r = FakeRunner::new();
        r.on_ok(
            "adb mdns services",
            "List of discovered mdns services\nadb-R5CT9XK2QA-AbCdEf\t_adb-tls-connect._tcp\t192.168.1.20:41234\n",
        );
        // El puerto antiguo de mDNS dice "already connected" pero `devices -l` aún lo ve offline.
        r.on_ok(
            "adb connect 192.168.1.20:41234",
            "already connected to 192.168.1.20:41234\n",
        );
        r.on_ok(
            "adb connect 192.168.1.20:37123",
            "connected to 192.168.1.20:37123\n",
        );
        r.on_ok(
            "adb devices -l",
            "List of devices attached\n192.168.1.20:41234 offline\n",
        );
        r.on_ok(
            "adb devices -l",
            "List of devices attached\n192.168.1.20:37123 device model:V2602A\n",
        );
        r.on_ok(
            "adb -s 192.168.1.20:37123 shell getprop ro.serialno",
            "R5CT9XK2QA\n",
        );
        let state = reconnect(&adb(&r), Some("192.168.1.20:37123")).unwrap();
        assert!(matches!(state, ConnectionState::Ready { .. }));
        assert!(r
            .calls()
            .iter()
            .any(|c| c == "adb connect 192.168.1.20:37123"));
    }
}
