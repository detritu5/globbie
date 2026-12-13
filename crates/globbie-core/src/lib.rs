//! Núcleo de Globbie: lógica sin dependencias de Tauri.

pub mod adb;
pub mod device;
pub mod http;
pub mod profiles;
pub mod runner;
pub mod session;
pub mod settings;
pub mod snapshot;
pub mod toolchain;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    #[test]
    fn version_is_set() {
        assert!(!crate::VERSION.is_empty());
    }
}
