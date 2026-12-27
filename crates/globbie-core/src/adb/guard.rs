//! Lista cerrada de órdenes de `adb shell` de solo lectura.
//! Todo lo que no esté exactamente aquí se rechaza.

use super::write::AppOp;

const SHELL_META: &[char] = &[';', '|', '&', '>', '<', '`', '$', '(', ')', '\n', '\r'];
const PM_FLAGS: &[&str] = &["-f", "-s", "-d", "-3", "-u", "-e"];
const NAMESPACES: &[&str] = &["global", "secure", "system"];

/// Proveedores de contenido que se pueden leer con `content query`. Solo URIs exactas: la de
/// inicio automático y la de inicio asociado del gestor de permisos de OriginOS.
pub const READABLE_CONTENT_URIS: &[&str] = &[
    "content://com.vivo.permissionmanager.provider.permission/bg_start_up_apps",
    "content://com.vivo.permissionmanager.provider.permission/start_bg_activity",
];

/// Archivos que se pueden leer con `cat` para la ficha del móvil (batería y memoria).
pub const READABLE_FILES: &[&str] = &[
    "/proc/meminfo",
    "/sys/class/power_supply/battery/cycle_count",
    "/sys/class/power_supply/battery/charge_full",
    "/sys/class/power_supply/battery/charge_full_design",
];

fn is_key(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
}

fn is_pidof_name(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | ':' | '-' | '/'))
}

/// `^[A-Za-z][A-Za-z0-9_]*(\.[A-Za-z0-9_]+)+$`
pub fn is_package(s: &str) -> bool {
    let mut segments = s.split('.');
    let Some(first) = segments.next() else {
        return false;
    };
    let mut chars = first.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() => {}
        _ => return false,
    }
    if !chars.all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return false;
    }
    let mut rest = 0;
    for seg in segments {
        rest += 1;
        if seg.is_empty() || !seg.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            return false;
        }
    }
    rest > 0
}

fn pm_flags_ok(flags: &[&str]) -> bool {
    flags
        .iter()
        .enumerate()
        .all(|(i, f)| PM_FLAGS.contains(f) && !flags[..i].contains(f))
}

pub fn is_read_only_shell(argv: &[&str]) -> bool {
    if argv.is_empty() || argv.iter().any(|a| a.contains(SHELL_META)) {
        return false;
    }
    match argv {
        ["getprop"] => true,
        ["getprop", key] => is_key(key),
        ["pm", "list", "packages", rest @ ..] => match rest.split_last() {
            // Filtro opcional de paquete, siempre al final (`pm` filtra por subcadena).
            Some((pkg, flags)) if is_package(pkg) => pm_flags_ok(flags),
            _ => pm_flags_ok(rest),
        },
        ["pm", "path", pkg] => is_package(pkg),
        ["ime", "list", "-s"] | ["ime", "list", "-a", "-s"] => true,
        ["cmd", "appops", "get", pkg, op] => is_package(pkg) && AppOp::parse(op).is_some(),
        // Ahorro de datos: UID que pueden (o no) usar datos en segundo plano.
        ["cmd", "netpolicy", "list", "restrict-background-whitelist" | "restrict-background-blacklist"] => {
            true
        }
        ["settings", "get", ns, key] => NAMESPACES.contains(ns) && is_key(key),
        ["settings", "list", ns] => NAMESPACES.contains(ns),
        ["dumpsys", "deviceidle", "whitelist"] => true,
        ["dumpsys", "package", pkg] => is_package(pkg),
        ["logcat", "-d", "-b", "crash"] => true,
        ["pidof", name] => is_pidof_name(name),
        ["content", "query", "--uri", uri] => READABLE_CONTENT_URIS.contains(uri),
        // Cortafuegos de Android (cadena 3): si está encendido y si una app tiene internet.
        ["cmd", "connectivity", "get-chain3-enabled"] => true,
        ["cmd", "connectivity", "get-package-networking-enabled", pkg] => is_package(pkg),
        // Ficha del móvil: batería, DRM, pantalla, memoria, almacenamiento y núcleo.
        ["dumpsys", "battery"] | ["dumpsys", "media.drm"] => true,
        ["cat", path] => READABLE_FILES.contains(path),
        ["df", "/data"] | ["wm", "size"] | ["wm", "density"] | ["getenforce"] | ["uname", "-r"] => {
            true
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guard_allows_read_commands() {
        let allowed: &[&[&str]] = &[
            &["getprop"],
            &["getprop", "ro.product.brand"],
            &["pm", "list", "packages"],
            &["pm", "list", "packages", "-s", "-3", "-u"],
            &["pm", "list", "packages", "-f"],
            &["pm", "path", "com.vivo.abe"],
            &["ime", "list", "-s"],
            &["ime", "list", "-a", "-s"],
            &["cmd", "connectivity", "get-chain3-enabled"],
            &[
                "cmd",
                "connectivity",
                "get-package-networking-enabled",
                "com.android.packageinstaller",
            ],
            &["cmd", "appops", "get", "com.a.b", "WAKE_LOCK"],
            &["cmd", "appops", "get", "com.a.b", "USE_FULL_SCREEN_INTENT"],
            &["cmd", "netpolicy", "list", "restrict-background-whitelist"],
            &["cmd", "netpolicy", "list", "restrict-background-blacklist"],
            &["settings", "get", "global", "package_verifier_enable"],
            &["settings", "get", "secure", "default_input_method"],
            &["settings", "list", "system"],
            &["dumpsys", "deviceidle", "whitelist"],
            &["dumpsys", "package", "com.vivo.abe"],
            &["logcat", "-d", "-b", "crash"],
            &["pidof", "com.android.systemui"],
            &["dumpsys", "battery"],
            &["dumpsys", "media.drm"],
            &["cat", "/proc/meminfo"],
            &["cat", "/sys/class/power_supply/battery/cycle_count"],
            &["df", "/data"],
            &["wm", "size"],
            &["wm", "density"],
            &["getenforce"],
            &["uname", "-r"],
            &[
                "content",
                "query",
                "--uri",
                "content://com.vivo.permissionmanager.provider.permission/bg_start_up_apps",
            ],
        ];
        for argv in allowed {
            assert!(is_read_only_shell(argv), "{argv:?}");
        }
    }

    #[test]
    fn guard_allows_only_listed_content_queries() {
        let q = |uri: &str| is_read_only_shell(&["content", "query", "--uri", uri]);
        assert!(q(
            "content://com.vivo.permissionmanager.provider.permission/start_bg_activity"
        ));
        assert!(!q("content://settings/secure"));
        assert!(!q(
            "content://com.vivo.permissionmanager.provider.permission/bg_start_up_apps/1"
        ));
        // Nada de escribir ni de filtros añadidos.
        assert!(!is_read_only_shell(&[
            "content",
            "update",
            "--uri",
            "content://com.vivo.permissionmanager.provider.permission/bg_start_up_apps",
        ]));
        assert!(!is_read_only_shell(&[
            "content",
            "query",
            "--uri",
            "content://com.vivo.permissionmanager.provider.permission/bg_start_up_apps",
            "--where",
            "x",
        ]));
    }

    #[test]
    fn guard_allows_package_filter() {
        assert!(is_read_only_shell(&[
            "pm", "list", "packages", "-d", "com.a.b"
        ]));
        assert!(is_read_only_shell(&["pm", "list", "packages", "com.a.b"]));
        assert!(!is_read_only_shell(&[
            "pm", "list", "packages", "com.a.b", "-d"
        ]));
        assert!(!is_read_only_shell(&["pm", "list", "packages", "x y"]));
        assert!(!is_read_only_shell(&[
            "pm", "list", "packages", "-d", "a.b", "c.d"
        ]));
    }

    #[test]
    fn guard_blocks_writes() {
        let blocked: &[&[&str]] = &[
            &["pm", "uninstall", "-k", "--user", "0", "com.vivo.abe"],
            &["pm", "disable-user", "--user", "0", "x.y"],
            &["settings", "put", "global", "package_verifier_enable", "0"],
            &["cmd", "appops", "set", "x.y", "WAKE_LOCK", "allow"],
            &["cmd", "appops", "get", "com.a.b", "CAMERA"],
            &["cmd", "appops", "get", "com.a.b"],
            &["getprop;reboot"],
            &["dumpsys", "deviceidle", "whitelist", "+x.y"],
            &["logcat", "-c"],
            &["reboot"],
            &["pm", "install", "/x.apk"],
        ];
        for argv in blocked {
            assert!(!is_read_only_shell(argv), "{argv:?}");
        }
    }

    #[test]
    fn guard_rejects_malformed_arguments() {
        let blocked: &[&[&str]] = &[
            &[],
            &["pm", "list", "packages", "-s", "-s"],
            &["cmd", "netpolicy", "list", "wifi-networks"],
            &[
                "cmd",
                "netpolicy",
                "add",
                "restrict-background-whitelist",
                "10425",
            ],
            &[
                "pm",
                "grant",
                "com.a.b",
                "android.permission.POST_NOTIFICATIONS",
            ],
            &["pm", "list", "packages", "--user", "0"],
            &["pm", "list", "packages", "x"],
            &["pm", "list", "packages", "-f", "-f"],
            &["pm", "list", "packages", "-f", "x"],
            &["pm", "list", "packages", "-f", "--user", "0"],
            &["pm", "list", "packages", "-f;reboot"],
            &["pm", "list", "packages", "-f", "-F"],
            &["pm", "list", "packages", "-fx"],
            &["pm", "path", "nodots"],
            &["pm", "path", "1a.b"],
            &["pm", "path", "a..b"],
            &["pm", "path", "a.b."],
            &["settings", "get", "other", "k"],
            &["settings", "get", "global", "k k"],
            &["settings", "list", "global", "extra"],
            &["getprop", "a", "b"],
            &["getprop", "a$(reboot)"],
            &["pidof", "a b"],
            &["pidof", "a\nreboot"],
            &["dumpsys", "package", "com.a|b"],
            &["dumpsys", "battery", "set", "level", "5"],
            &["cat", "/data/system/packages.xml"],
            &["df", "/"],
        ];
        for argv in blocked {
            assert!(!is_read_only_shell(argv), "{argv:?}");
        }
    }
}
