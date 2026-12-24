//! Estado de la conexión del móvil, calculado a partir de `adb devices`.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;

use crate::adb::parse::{DeviceEntry, DeviceState, Transport};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ConnectionState {
    NoDevice,
    Unauthorized {
        serial: String,
    },
    Offline {
        serial: String,
    },
    NoPermissions {
        serial: String,
    },
    Multiple {
        serials: Vec<String>,
    },
    Ready {
        serial: String,
        model: Option<String>,
        transport: Transport,
        /// `ro.serialno` del aparato. El mismo móvil por USB y por Wi-Fi comparte este valor
        /// aunque el serial de adb sea distinto (`192.168.1.20:41234`).
        hardware_serial: Option<String>,
        /// El mismo móvil también aparece por Wi-Fi; se usa el cable.
        also_wireless: bool,
    },
}

impl ConnectionState {
    /// Solo se puede seguir con el paso 2 cuando hay exactamente un móvil listo.
    pub fn gate_open(&self) -> bool {
        matches!(self, ConnectionState::Ready { .. })
    }
}

pub fn connection_state(entries: &[DeviceEntry]) -> ConnectionState {
    match entries {
        [] => ConnectionState::NoDevice,
        [only] => single_state(only),
        many => ConnectionState::Multiple {
            serials: many.iter().map(|e| e.serial.clone()).collect(),
        },
    }
}

fn single_state(entry: &DeviceEntry) -> ConnectionState {
    let serial = entry.serial.clone();
    match &entry.state {
        DeviceState::Device => ConnectionState::Ready {
            serial,
            model: entry.model.clone(),
            transport: entry.transport,
            hardware_serial: None,
            also_wireless: false,
        },
        DeviceState::Unauthorized => ConnectionState::Unauthorized { serial },
        DeviceState::NoPermissions => ConnectionState::NoPermissions { serial },
        DeviceState::Offline | DeviceState::Other(_) => ConnectionState::Offline { serial },
    }
}

/// Como [`connection_state`], pero si hay varios anuncios de adb se agrupan por `ro.serialno`.
/// El mismo móvil por USB y por Wi-Fi cuenta como uno: se prefiere el cable.
pub fn connection_state_identified(
    entries: &[DeviceEntry],
    hardware: &BTreeMap<String, String>,
) -> ConnectionState {
    if entries.len() <= 1 {
        return attach_hardware(connection_state(entries), hardware);
    }
    let mut identities: BTreeSet<String> = BTreeSet::new();
    for entry in entries {
        identities.insert(identity_of(entry, hardware));
    }
    if identities.len() != 1 {
        return ConnectionState::Multiple {
            serials: entries.iter().map(|e| e.serial.clone()).collect(),
        };
    }
    let preferred = preferred_entry(entries);
    let also_wireless = entries
        .iter()
        .any(|e| e.transport == Transport::Usb && e.state == DeviceState::Device)
        && entries
            .iter()
            .any(|e| e.transport == Transport::Tcp && e.state == DeviceState::Device);
    let mut state = attach_hardware(single_state(preferred), hardware);
    if let ConnectionState::Ready {
        also_wireless: flag,
        ..
    } = &mut state
    {
        *flag = also_wireless;
    }
    state
}

fn identity_of(entry: &DeviceEntry, hardware: &BTreeMap<String, String>) -> String {
    hardware
        .get(&entry.serial)
        .filter(|s| !s.is_empty())
        .cloned()
        .unwrap_or_else(|| format!("adb:{}", entry.serial))
}

fn preferred_entry(entries: &[DeviceEntry]) -> &DeviceEntry {
    entries
        .iter()
        .find(|e| e.transport == Transport::Usb && e.state == DeviceState::Device)
        .or_else(|| entries.iter().find(|e| e.state == DeviceState::Device))
        .unwrap_or(&entries[0])
}

fn attach_hardware(state: ConnectionState, hardware: &BTreeMap<String, String>) -> ConnectionState {
    match state {
        ConnectionState::Ready {
            serial,
            model,
            transport,
            also_wireless,
            ..
        } => ConnectionState::Ready {
            hardware_serial: hardware.get(&serial).cloned().filter(|s| !s.is_empty()),
            serial,
            model,
            transport,
            also_wireless,
        },
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(serial: &str, state: DeviceState, transport: Transport) -> DeviceEntry {
        DeviceEntry {
            serial: serial.to_string(),
            state,
            model: Some("Pixel_7".to_string()),
            product: None,
            device: None,
            transport,
        }
    }

    #[test]
    fn no_entries_is_no_device() {
        assert_eq!(connection_state(&[]), ConnectionState::NoDevice);
        assert!(!connection_state(&[]).gate_open());
    }

    #[test]
    fn single_device_is_ready_and_opens_gate() {
        let state = connection_state(&[entry("ABC123", DeviceState::Device, Transport::Usb)]);
        assert_eq!(
            state,
            ConnectionState::Ready {
                serial: "ABC123".to_string(),
                model: Some("Pixel_7".to_string()),
                transport: Transport::Usb,
                hardware_serial: None,
                also_wireless: false,
            }
        );
        assert!(state.gate_open());
    }

    #[test]
    fn single_unauthorized_keeps_gate_closed() {
        let state = connection_state(&[entry("ABC123", DeviceState::Unauthorized, Transport::Usb)]);
        assert_eq!(
            state,
            ConnectionState::Unauthorized {
                serial: "ABC123".to_string()
            }
        );
        assert!(!state.gate_open());
    }

    #[test]
    fn two_devices_block_gate() {
        // El mismo móvil por USB y por Wi-Fi (Tcp), o dos USB.
        let state = connection_state(&[
            entry("ABC123", DeviceState::Device, Transport::Usb),
            entry("192.168.1.20:5555", DeviceState::Device, Transport::Tcp),
        ]);
        assert_eq!(
            state,
            ConnectionState::Multiple {
                serials: vec!["ABC123".to_string(), "192.168.1.20:5555".to_string()]
            }
        );
        assert!(!state.gate_open());
    }

    #[test]
    fn device_plus_offline_is_multiple() {
        let state = connection_state(&[
            entry("ABC123", DeviceState::Device, Transport::Usb),
            entry("XYZ789", DeviceState::Offline, Transport::Usb),
        ]);
        assert_eq!(
            state,
            ConnectionState::Multiple {
                serials: vec!["ABC123".to_string(), "XYZ789".to_string()]
            }
        );
        assert!(!state.gate_open());
    }

    #[test]
    fn ready_serializes_with_kind_and_transport() {
        let state = ConnectionState::Ready {
            serial: "ABC123".to_string(),
            model: None,
            transport: Transport::Usb,
            hardware_serial: None,
            also_wireless: false,
        };
        let json = serde_json::to_string(&state).unwrap();
        assert!(json.contains(r#""kind":"ready""#), "{json}");
        assert!(json.contains(r#""transport":"usb""#), "{json}");
    }

    #[test]
    fn same_phone_usb_and_wifi_is_one_device() {
        let entries = [
            entry("ABC123", DeviceState::Device, Transport::Usb),
            entry("192.168.1.20:41234", DeviceState::Device, Transport::Tcp),
        ];
        let mut hardware = BTreeMap::new();
        hardware.insert("ABC123".into(), "R5CT9XK2QA".into());
        hardware.insert("192.168.1.20:41234".into(), "R5CT9XK2QA".into());
        let state = connection_state_identified(&entries, &hardware);
        assert_eq!(
            state,
            ConnectionState::Ready {
                serial: "ABC123".to_string(),
                model: Some("Pixel_7".to_string()),
                transport: Transport::Usb,
                hardware_serial: Some("R5CT9XK2QA".to_string()),
                also_wireless: true,
            }
        );
        assert!(state.gate_open());
    }

    #[test]
    fn two_phones_with_different_serialno_stay_multiple() {
        let entries = [
            entry("ABC123", DeviceState::Device, Transport::Usb),
            entry("XYZ789", DeviceState::Device, Transport::Usb),
        ];
        let mut hardware = BTreeMap::new();
        hardware.insert("ABC123".into(), "SERIAL-A".into());
        hardware.insert("XYZ789".into(), "SERIAL-B".into());
        let state = connection_state_identified(&entries, &hardware);
        assert!(matches!(state, ConnectionState::Multiple { .. }));
        assert!(!state.gate_open());
    }

    #[test]
    fn wifi_only_duplicate_mdns_and_ip_collapse() {
        let entries = [
            entry("adb-R5CT9XK2QA-AbCdEf", DeviceState::Device, Transport::Tcp),
            entry("192.168.1.20:41234", DeviceState::Device, Transport::Tcp),
        ];
        let mut hardware = BTreeMap::new();
        hardware.insert("adb-R5CT9XK2QA-AbCdEf".into(), "R5CT9XK2QA".into());
        hardware.insert("192.168.1.20:41234".into(), "R5CT9XK2QA".into());
        let state = connection_state_identified(&entries, &hardware);
        match state {
            ConnectionState::Ready {
                hardware_serial,
                transport,
                ..
            } => {
                assert_eq!(hardware_serial.as_deref(), Some("R5CT9XK2QA"));
                assert_eq!(transport, Transport::Tcp);
            }
            other => panic!("{other:?}"),
        }
    }
}
