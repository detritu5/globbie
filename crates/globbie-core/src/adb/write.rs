//! Vía de escritura de `adb shell`: solo cuatro órdenes tipadas, siempre sobre `user 0`.
//! Solo la alcanzan los módulos del núcleo que pasan por el verificador de seguridad.

use serde::{Deserialize, Serialize};

/// Una de las cuatro únicas escrituras permitidas en el móvil.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum WriteCommand {
    Uninstall { package: String },
    Disable { package: String },
    Enable { package: String },
    InstallExisting { package: String },
}

impl WriteCommand {
    pub fn package(&self) -> &str {
        match self {
            Self::Uninstall { package }
            | Self::Disable { package }
            | Self::Enable { package }
            | Self::InstallExisting { package } => package,
        }
    }

    /// Argumentos exactos que van tras `adb shell`.
    pub fn argv(&self) -> Vec<String> {
        let p = self.package().to_string();
        let head: &[&str] = match self {
            Self::Uninstall { .. } => &["pm", "uninstall", "-k", "--user", "0"],
            Self::Disable { .. } => &["pm", "disable-user", "--user", "0"],
            Self::Enable { .. } => &["pm", "enable", "--user", "0"],
            Self::InstallExisting { .. } => &["cmd", "package", "install-existing", "--user", "0"],
        };
        head.iter().map(|s| s.to_string()).chain([p]).collect()
    }

    /// Texto que ven los niveles Intermedio y Avanzado.
    pub fn display(&self) -> String {
        format!("adb shell {}", self.argv().join(" "))
    }
}

/// Estado real de un paquete en el usuario 0.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackageState {
    pub installed: bool,
    pub disabled: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn write_commands_have_exact_argv() {
        let p = || "com.a.b".to_string();
        assert_eq!(
            WriteCommand::Uninstall { package: p() }.argv(),
            v(&["pm", "uninstall", "-k", "--user", "0", "com.a.b"])
        );
        assert_eq!(
            WriteCommand::Disable { package: p() }.argv(),
            v(&["pm", "disable-user", "--user", "0", "com.a.b"])
        );
        assert_eq!(
            WriteCommand::Enable { package: p() }.argv(),
            v(&["pm", "enable", "--user", "0", "com.a.b"])
        );
        assert_eq!(
            WriteCommand::InstallExisting { package: p() }.argv(),
            v(&[
                "cmd",
                "package",
                "install-existing",
                "--user",
                "0",
                "com.a.b"
            ])
        );
        let c = WriteCommand::Disable { package: p() };
        assert_eq!(c.package(), "com.a.b");
        assert_eq!(c.display(), "adb shell pm disable-user --user 0 com.a.b");
    }

    #[test]
    fn write_command_serde_uses_kind_tag() {
        let c = WriteCommand::InstallExisting {
            package: "com.a.b".into(),
        };
        let j = serde_json::to_string(&c).unwrap();
        assert_eq!(j, r#"{"kind":"install_existing","package":"com.a.b"}"#);
        assert_eq!(serde_json::from_str::<WriteCommand>(&j).unwrap(), c);
    }
}
