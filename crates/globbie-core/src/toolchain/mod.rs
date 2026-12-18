//! Preparación del PC: búsqueda e instalación de platform-tools.

pub mod discover;
pub mod index;
pub mod install;
pub mod state;

pub use discover::{discover, AdbCandidate, AdbSource, DiscoverEnv, ADB_EXE};
pub use index::{fetch_index, license_sha256};
pub use install::{install_platform_tools, InstallError};
pub use state::{evaluate, stop_foreign_servers, update_target, ToolchainState};
