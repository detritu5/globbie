//! Preparación del PC: búsqueda e instalación de platform-tools.

pub mod discover;

pub use discover::{discover, AdbCandidate, AdbSource, DiscoverEnv, ADB_EXE};
