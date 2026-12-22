//! Edición de Globbie: la principal (la de Detri, con los nueve pasos) o la de testers, que solo
//! lee el móvil.
//!
//! Se elige al compilar con la feature `testers` (`tauri build --features testers`). En la de
//! testers, `Adb` rechaza toda orden que cambie el móvil (`AdbError::ReadOnlyEdition`) y la copia
//! de seguridad nunca ofrece seguir al paso 4. La interfaz solo enseña los pasos 1 a 3, pero el
//! bloqueo de verdad es este: no depende de la pantalla.

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Edition {
    /// Todos los pasos, del 1 al 9.
    Principal,
    /// Solo los pasos 1 a 3 (preparar el PC, conectar y copiar) y exportar la copia sin datos
    /// personales. Nada que escriba en el móvil.
    Testers,
}

impl Edition {
    /// La edición con la que se compiló este programa.
    pub const CURRENT: Edition = if cfg!(feature = "testers") {
        Edition::Testers
    } else {
        Edition::Principal
    };

    /// ¿Puede esta edición cambiar algo del móvil?
    pub const fn allows_writes(self) -> bool {
        matches!(self, Edition::Principal)
    }

    /// Carpeta de datos dentro de `%LOCALAPPDATA%`. Cada edición tiene la suya: si las dos
    /// están en el mismo PC no se mezclan copias, historial ni ajustes.
    pub const fn data_dir_name(self) -> &'static str {
        match self {
            Edition::Principal => "Globbie",
            Edition::Testers => "Globbie-testers",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn testers_edition_never_writes_and_keeps_its_own_data() {
        assert!(Edition::Principal.allows_writes());
        assert!(!Edition::Testers.allows_writes());
        assert_eq!(Edition::Principal.data_dir_name(), "Globbie");
        assert_eq!(Edition::Testers.data_dir_name(), "Globbie-testers");
        assert_eq!(
            serde_json::to_string(&Edition::Testers).unwrap(),
            "\"testers\""
        );
    }

    #[test]
    fn testers_edition_current_matches_the_build() {
        assert_eq!(
            Edition::CURRENT == Edition::Testers,
            cfg!(feature = "testers")
        );
    }
}
