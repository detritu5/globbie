//! Estado de la conexión del móvil, calculado a partir de `adb devices`.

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
        },
        DeviceState::Unauthorized => ConnectionState::Unauthorized { serial },
        DeviceState::NoPermissions => ConnectionState::NoPermissions { serial },
        DeviceState::Offline | DeviceState::Other(_) => ConnectionState::Offline { serial },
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
        };
        let json = serde_json::to_string(&state).unwrap();
        assert!(json.contains(r#""kind":"ready""#), "{json}");
        assert!(json.contains(r#""transport":"usb""#), "{json}");
    }
}
