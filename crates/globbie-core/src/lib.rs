//! Núcleo de Globbie: lógica sin dependencias de Tauri.

pub mod adb;
pub mod autostart;
pub mod bypass;
pub mod catalog;
pub mod debloat;
pub mod device;
pub mod downloads;
pub mod edition;
pub mod http;
pub mod install_apps;
pub mod journal;
pub mod notifications;
pub mod ota;
pub mod phone_info;
pub mod profiles;
pub mod progress;
pub mod redact;
pub mod report;
pub mod restore;
pub mod runner;
pub mod safety;
pub mod safety_labels;
pub mod session;
pub mod settings;
pub mod snapshot;
pub mod toolchain;
pub mod tweaks;
pub mod wireless;

#[cfg(test)]
mod test_support;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    #[test]
    fn version_is_set() {
        assert!(!crate::VERSION.is_empty());
    }
}
