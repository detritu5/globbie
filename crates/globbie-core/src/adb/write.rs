//! Vía de escritura de `adb shell`: órdenes cerradas y tipadas, siempre sobre `user 0`.
//! Solo la alcanzan los módulos del núcleo que pasan por el verificador de seguridad.

use serde::{Deserialize, Serialize};

use super::guard::is_package;
use crate::profiles::Namespace;

/// Operación de AppOps que Globbie puede cambiar o leer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AppOp {
    RunInBackground,
    RunAnyInBackground,
    WakeLock,
}

impl AppOp {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::RunInBackground => "RUN_IN_BACKGROUND",
            Self::RunAnyInBackground => "RUN_ANY_IN_BACKGROUND",
            Self::WakeLock => "WAKE_LOCK",
        }
    }

    pub fn parse(s: &str) -> Option<AppOp> {
        [
            Self::RunInBackground,
            Self::RunAnyInBackground,
            Self::WakeLock,
        ]
        .into_iter()
        .find(|o| o.as_str() == s)
    }
}

/// Modo de una operación de AppOps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AppOpMode {
    Allow,
    Ignore,
    Deny,
    Default,
}

impl AppOpMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Allow => "allow",
            Self::Ignore => "ignore",
            Self::Deny => "deny",
            Self::Default => "default",
        }
    }

    pub fn parse(s: &str) -> Option<AppOpMode> {
        [Self::Allow, Self::Ignore, Self::Deny, Self::Default]
            .into_iter()
            .find(|m| m.as_str() == s)
    }
}

/// Las únicas escrituras permitidas en el móvil.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum WriteCommand {
    Uninstall {
        package: String,
    },
    Disable {
        package: String,
    },
    Enable {
        package: String,
    },
    InstallExisting {
        package: String,
    },
    /// `pm uninstall --user 0` (sin `-k`): la usan las apps de `/data/preload`.
    UninstallApp {
        package: String,
    },
    SettingsPut {
        namespace: Namespace,
        key: String,
        value: String,
    },
    SettingsDelete {
        namespace: Namespace,
        key: String,
    },
    DozeWhitelistAdd {
        package: String,
    },
    DozeWhitelistRemove {
        package: String,
    },
    AppOpsSet {
        package: String,
        op: AppOp,
        mode: AppOpMode,
    },
    ImeEnable {
        id: String,
    },
    ImeDisable {
        id: String,
    },
    ImeSet {
        id: String,
    },
    ForceStop {
        package: String,
    },
    /// Abre la ventana de Android para desinstalar una app (intent `DELETE`); el usuario la
    /// acepta en el móvil. Es el único camino que deja OriginOS 7 para las apps de `/data/preload`.
    UninstallPrompt {
        package: String,
    },
    /// Enciende o apaga el cortafuegos de Android por apps (cadena 3, el que usa ShizuWall).
    /// Android lo apaga al reiniciar.
    FirewallChain3 {
        enabled: bool,
    },
    /// Quita o devuelve internet a una app con la cadena 3. No cambia el paquete.
    PackageNetworking {
        package: String,
        enabled: bool,
    },
    /// Abre la ficha de Play Store; no cambia nada en el móvil.
    OpenMarket {
        package: String,
    },
    /// Abre una pantalla de Ajustes; no cambia nada en el móvil.
    OpenSettings {
        action: String,
        package: Option<String>,
    },
}

fn ns_str(ns: &Namespace) -> &'static str {
    match ns {
        Namespace::Global => "global",
        Namespace::Secure => "secure",
        Namespace::System => "system",
    }
}

/// `^[A-Za-z0-9_.-]+$`
fn is_setting_key(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
}

/// `^[A-Za-z0-9_.:/+-]{0,200}$`
fn is_setting_value(s: &str) -> bool {
    s.chars().count() <= 200
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | ':' | '/' | '+' | '-'))
}

/// `paquete/clase`, con clase `^\.?[A-Za-z0-9_.$]+$`.
fn is_ime_id(s: &str) -> bool {
    let Some((pkg, class)) = s.split_once('/') else {
        return false;
    };
    let body = class.strip_prefix('.').unwrap_or(class);
    is_package(pkg)
        && !body.is_empty()
        && body
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '$'))
}

/// `^(android\.settings|com\.android\.settings)\.[A-Z0-9_]+$`
fn is_settings_action(s: &str) -> bool {
    ["android.settings.", "com.android.settings."]
        .iter()
        .filter_map(|p| s.strip_prefix(p))
        .any(|rest| {
            !rest.is_empty()
                && rest
                    .chars()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
        })
}

impl WriteCommand {
    /// Paquete afectado; en las órdenes de teclado, el de antes de `/`.
    pub fn package(&self) -> Option<&str> {
        match self {
            Self::Uninstall { package }
            | Self::Disable { package }
            | Self::Enable { package }
            | Self::InstallExisting { package }
            | Self::UninstallApp { package }
            | Self::DozeWhitelistAdd { package }
            | Self::DozeWhitelistRemove { package }
            | Self::AppOpsSet { package, .. }
            | Self::ForceStop { package }
            | Self::UninstallPrompt { package }
            | Self::PackageNetworking { package, .. }
            | Self::OpenMarket { package } => Some(package),
            Self::ImeEnable { id } | Self::ImeDisable { id } | Self::ImeSet { id } => {
                Some(id.split_once('/').map_or(id.as_str(), |(p, _)| p))
            }
            Self::OpenSettings { package, .. } => package.as_deref(),
            Self::SettingsPut { .. }
            | Self::SettingsDelete { .. }
            | Self::FirewallChain3 { .. } => None,
        }
    }

    /// Comprueba cada campo contra su forma cerrada antes de que nada llegue a `adb`.
    pub fn validate(&self) -> Result<(), String> {
        let bad = |what: &str| Err(format!("{what} no válido en `{}`", self.display()));
        match self {
            Self::SettingsPut { key, value, .. } => {
                if !is_setting_key(key) {
                    return bad("clave");
                }
                if !is_setting_value(value) {
                    return bad("valor");
                }
            }
            Self::SettingsDelete { key, .. } => {
                if !is_setting_key(key) {
                    return bad("clave");
                }
            }
            Self::ImeEnable { id } | Self::ImeDisable { id } | Self::ImeSet { id } => {
                if !is_ime_id(id) {
                    return bad("teclado");
                }
            }
            Self::FirewallChain3 { .. } => {}
            Self::OpenSettings { action, package } => {
                if !is_settings_action(action) {
                    return bad("acción");
                }
                if package.as_deref().is_some_and(|p| !is_package(p)) {
                    return bad("paquete");
                }
            }
            _ => {
                if !self.package().is_some_and(is_package) {
                    return bad("paquete");
                }
            }
        }
        Ok(())
    }

    /// Argumentos exactos que van tras `adb shell`.
    pub fn argv(&self) -> Vec<String> {
        let words = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let with = |a: &[&str], tail: String| {
            let mut v = words(a);
            v.push(tail);
            v
        };
        match self {
            Self::Uninstall { package } => {
                with(&["pm", "uninstall", "-k", "--user", "0"], package.clone())
            }
            Self::Disable { package } => {
                with(&["pm", "disable-user", "--user", "0"], package.clone())
            }
            Self::Enable { package } => with(&["pm", "enable", "--user", "0"], package.clone()),
            Self::InstallExisting { package } => with(
                &["cmd", "package", "install-existing", "--user", "0"],
                package.clone(),
            ),
            Self::UninstallApp { package } => {
                with(&["pm", "uninstall", "--user", "0"], package.clone())
            }
            Self::SettingsPut {
                namespace,
                key,
                value,
            } => {
                let mut v = words(&["settings", "put", ns_str(namespace)]);
                v.extend([key.clone(), value.clone()]);
                v
            }
            Self::SettingsDelete { namespace, key } => {
                with(&["settings", "delete", ns_str(namespace)], key.clone())
            }
            Self::DozeWhitelistAdd { package } => with(
                &["dumpsys", "deviceidle", "whitelist"],
                format!("+{package}"),
            ),
            Self::DozeWhitelistRemove { package } => with(
                &["dumpsys", "deviceidle", "whitelist"],
                format!("-{package}"),
            ),
            Self::AppOpsSet { package, op, mode } => {
                let mut v = words(&["cmd", "appops", "set", package]);
                v.extend([op.as_str().to_string(), mode.as_str().to_string()]);
                v
            }
            Self::ImeEnable { id } => with(&["ime", "enable"], format!("'{id}'")),
            Self::ImeDisable { id } => with(&["ime", "disable"], format!("'{id}'")),
            Self::ImeSet { id } => with(&["ime", "set"], format!("'{id}'")),
            Self::ForceStop { package } => with(&["am", "force-stop"], package.clone()),
            Self::FirewallChain3 { enabled } => words(&[
                "cmd",
                "connectivity",
                "set-chain3-enabled",
                if *enabled { "true" } else { "false" },
            ]),
            Self::PackageNetworking { package, enabled } => with(
                &[
                    "cmd",
                    "connectivity",
                    "set-package-networking-enabled",
                    if *enabled { "true" } else { "false" },
                ],
                package.clone(),
            ),
            Self::UninstallPrompt { package } => with(
                &["am", "start", "-a", "android.intent.action.DELETE", "-d"],
                format!("package:{package}"),
            ),
            Self::OpenMarket { package } => with(
                &["am", "start", "-a", "android.intent.action.VIEW", "-d"],
                format!("market://details?id={package}"),
            ),
            Self::OpenSettings { action, package } => {
                let mut v = words(&["am", "start", "-a", action]);
                if let Some(p) = package {
                    v.extend(["-d".to_string(), format!("package:{p}")]);
                }
                v
            }
        }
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
    fn firewall_commands_have_exact_argv() {
        assert_eq!(
            WriteCommand::FirewallChain3 { enabled: true }.argv(),
            v(&["cmd", "connectivity", "set-chain3-enabled", "true"])
        );
        let block = WriteCommand::PackageNetworking {
            package: "com.android.packageinstaller".into(),
            enabled: false,
        };
        assert_eq!(
            block.argv(),
            v(&[
                "cmd",
                "connectivity",
                "set-package-networking-enabled",
                "false",
                "com.android.packageinstaller"
            ])
        );
        assert!(block.validate().is_ok());
        assert!(WriteCommand::PackageNetworking {
            package: "x;reboot".into(),
            enabled: true
        }
        .validate()
        .is_err());
        assert!(WriteCommand::FirewallChain3 { enabled: false }
            .validate()
            .is_ok());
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
        use WriteCommand::*;
        assert_eq!(
            SettingsPut {
                namespace: Namespace::Secure,
                key: "package_verifier_user_consent".into(),
                value: "-1".into()
            }
            .argv(),
            v(&[
                "settings",
                "put",
                "secure",
                "package_verifier_user_consent",
                "-1"
            ])
        );
        assert_eq!(
            SettingsDelete {
                namespace: Namespace::Global,
                key: "k_1".into()
            }
            .argv(),
            v(&["settings", "delete", "global", "k_1"])
        );
        assert_eq!(
            DozeWhitelistAdd { package: p() }.argv(),
            v(&["dumpsys", "deviceidle", "whitelist", "+com.a.b"])
        );
        assert_eq!(
            DozeWhitelistRemove { package: p() }.argv(),
            v(&["dumpsys", "deviceidle", "whitelist", "-com.a.b"])
        );
        assert_eq!(
            AppOpsSet {
                package: p(),
                op: AppOp::WakeLock,
                mode: AppOpMode::Allow
            }
            .argv(),
            v(&["cmd", "appops", "set", "com.a.b", "WAKE_LOCK", "allow"])
        );
        assert_eq!(
            ImeSet {
                id: "com.a.b/.Ime".into()
            }
            .argv(),
            v(&["ime", "set", "'com.a.b/.Ime'"])
        );
        assert_eq!(
            ImeEnable {
                id: "com.a.b/com.a.b.LatinIME".into()
            }
            .argv(),
            v(&["ime", "enable", "'com.a.b/com.a.b.LatinIME'"])
        );
        assert_eq!(
            ImeDisable {
                id: "com.a.b/.Ime".into()
            }
            .argv(),
            v(&["ime", "disable", "'com.a.b/.Ime'"])
        );
        // La clase interna lleva `$`: va entre comillas simples para que el shell del móvil no lo expanda.
        assert_eq!(
            ImeSet {
                id: "com.a.b/.Foo$Bar".into()
            }
            .argv(),
            v(&["ime", "set", "'com.a.b/.Foo$Bar'"])
        );
        assert_eq!(
            ForceStop { package: p() }.argv(),
            v(&["am", "force-stop", "com.a.b"])
        );
        assert_eq!(
            OpenMarket { package: p() }.argv(),
            v(&[
                "am",
                "start",
                "-a",
                "android.intent.action.VIEW",
                "-d",
                "market://details?id=com.a.b"
            ])
        );
        assert_eq!(
            OpenSettings {
                action: "android.settings.APPLICATION_DETAILS_SETTINGS".into(),
                package: Some(p())
            }
            .argv(),
            v(&[
                "am",
                "start",
                "-a",
                "android.settings.APPLICATION_DETAILS_SETTINGS",
                "-d",
                "package:com.a.b"
            ])
        );
        assert_eq!(
            UninstallPrompt { package: p() }.argv(),
            v(&[
                "am",
                "start",
                "-a",
                "android.intent.action.DELETE",
                "-d",
                "package:com.a.b"
            ])
        );
        assert_eq!(
            UninstallApp { package: p() }.argv(),
            v(&["pm", "uninstall", "--user", "0", "com.a.b"])
        );
        let c = WriteCommand::Disable { package: p() };
        assert_eq!(c.package(), Some("com.a.b"));
        assert_eq!(c.display(), "adb shell pm disable-user --user 0 com.a.b");
    }

    #[test]
    fn write_command_validate_rejects_bad_fields() {
        use WriteCommand::*;
        let put = |k: &str, val: &str| SettingsPut {
            namespace: Namespace::Global,
            key: k.into(),
            value: val.into(),
        };
        let bad = [
            Uninstall {
                package: "x;reboot".into(),
            },
            UninstallPrompt {
                package: "x;reboot".into(),
            },
            put("a b", "1"),
            put("k", "a;b"),
            put("k", "a$b"),
            put("k", "a b"),
            put("k", &"a".repeat(201)),
            ImeSet {
                id: "com.a.b".into(),
            },
            ImeSet {
                id: "com.a.b/.I me".into(),
            },
            OpenSettings {
                action: "android.settings.X;reboot".into(),
                package: None,
            },
            OpenSettings {
                action: "android.intent.action.X".into(),
                package: None,
            },
        ];
        for c in bad {
            assert!(c.validate().is_err(), "{c:?}");
        }
        let good = [
            put("k", "-1"),
            put("k", "0"),
            put("k", &"a".repeat(200)),
            ImeSet {
                id: "com.a.b/.Ime".into(),
            },
            OpenSettings {
                action: "com.android.settings.TTS_SETTINGS".into(),
                package: None,
            },
            Disable {
                package: "com.a.b".into(),
            },
        ];
        for c in good {
            assert_eq!(c.validate(), Ok(()), "{c:?}");
        }
    }

    #[test]
    fn app_op_and_mode_round_trip() {
        for o in [
            AppOp::RunInBackground,
            AppOp::RunAnyInBackground,
            AppOp::WakeLock,
        ] {
            assert_eq!(AppOp::parse(o.as_str()), Some(o));
        }
        for m in [
            AppOpMode::Allow,
            AppOpMode::Ignore,
            AppOpMode::Deny,
            AppOpMode::Default,
        ] {
            assert_eq!(AppOpMode::parse(m.as_str()), Some(m));
        }
        assert_eq!(AppOp::parse("CAMERA"), None);
        let c = WriteCommand::AppOpsSet {
            package: "com.a.b".into(),
            op: AppOp::WakeLock,
            mode: AppOpMode::Allow,
        };
        let j = serde_json::to_string(&c).unwrap();
        assert_eq!(
            j,
            r#"{"kind":"app_ops_set","package":"com.a.b","op":"WAKE_LOCK","mode":"allow"}"#
        );
        assert_eq!(serde_json::from_str::<WriteCommand>(&j).unwrap(), c);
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
