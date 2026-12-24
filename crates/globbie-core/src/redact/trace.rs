//! Trazas de `logcat -b crash`: en las de una app de la persona, las clases, los hilos, los
//! mensajes y las bibliotecas delatan qué app es aunque su paquete lleve un nombre neutro.
//!
//! Solo se conserva entera la traza de un proceso que se sabe público. Si no se sabe de quién
//! es (el registro borró el principio del bloque, o la app ya no está instalada), se oculta.

use std::collections::BTreeSet;
use std::sync::LazyLock;

use regex::{Captures, Regex};

use super::{map_lines, re, HIDDEN};

/// Etiquetas de logcat que escriben las trazas.
const TRACE_TAGS: &[&str] = &["AndroidRuntime", "DEBUG", "libc"];

/// Clases de Android, Java y Kotlin: no dicen de qué app es la traza.
const PLATFORM_CLASSES: &[&str] = &[
    "android.",
    "androidx.",
    "com.android.",
    "dalvik.",
    "java.",
    "javax.",
    "jdk.",
    "kotlin.",
    "kotlinx.",
    "libcore.",
    "sun.",
];

/// `12-13 20:11:05.123  1234  1234 E AndroidRuntime: mensaje`: principio, pid, etiqueta, mensaje.
static LINE: LazyLock<Regex> = LazyLock::new(|| {
    re(concat!(
        r"^(\d\d-\d\d \d\d:\d\d:\d\d\.\d+\s+(\d+)\s+\d+ [VDIWEF] )",
        r"([^:]*?)(\s*: ?)(.*)$"
    ))
});
static JAVA_PROCESS: LazyLock<Regex> = LazyLock::new(|| re(r"^Process: ([^,]+)(, PID: \d+)?"));
static NATIVE_PROCESS: LazyLock<Regex> =
    LazyLock::new(|| re(r"^(pid: (\d+), tid: \d+, name: ).*>>> (.*?) <<<"));
static FATAL_SIGNAL: LazyLock<Regex> =
    LazyLock::new(|| re(r"^(Fatal signal .*? in tid \d+ \().*(\), pid (\d+) \().*\)"));
static JAVA_FRAME: LazyLock<Regex> = LazyLock::new(|| re(r"^(\s*at )([^\s(]+)\((.*)\)"));
/// Lo que va entre paréntesis en una clase de Android sin nada propio de la app.
static JAVA_SOURCE: LazyLock<Regex> =
    LazyLock::new(|| re(r"^(?:[A-Za-z0-9_$]+\.(?:java|kt)(?::\d+)?|Native Method)$"));
static MORE_FRAMES: LazyLock<Regex> = LazyLock::new(|| re(r"^\s*\.\.\. \d+ more$"));
static JAVA_ERROR: LazyLock<Regex> =
    LazyLock::new(|| re(r"^(\s*(?:Caused by: |Suppressed: )?)([A-Za-z0-9_$.]+)(:.*)?$"));
/// La dirección puede venir ya oculta: si son todo cifras parece un IMEI.
static NATIVE_FRAME: LazyLock<Regex> =
    LazyLock::new(|| re(r"^(\s*#\d+ pc (?:[0-9a-f]+|<oculto>)\s+)(\S.*)$"));
/// Cabeceras de una traza nativa sin datos de la app.
static NATIVE_HEADER: LazyLock<Regex> = LazyLock::new(|| {
    re(concat!(
        r"^(?:[* ]+|Build fingerprint: '[^']*'|Revision: '[^']*'|ABI: '[^']*'|Timestamp: [0-9 :.+-]+",
        r"|uid: \d+|signal \d+ \([A-Z]+\), code -?\d+ \([A-Z_]+\), fault addr \S+|backtrace:)$"
    ))
});

fn is_platform_class(class: &str) -> bool {
    PLATFORM_CLASSES.iter().any(|p| class.starts_with(p))
}

/// Oculta lo que delata a la app en las trazas que no son de un proceso público. `is_public`
/// recibe el nombre de un proceso sin lo que va detrás de `:`.
pub(super) fn hide_private_traces(text: &str, is_public: &dyn Fn(&str) -> bool) -> String {
    if !TRACE_TAGS.iter().any(|t| text.contains(t)) {
        return text.to_string();
    }
    // El registro mezcla líneas de varios procesos: primero se mira de quién es cada pid.
    let (mut public, mut private) = (BTreeSet::new(), BTreeSet::new());
    for c in text.lines().filter_map(|l| LINE.captures(l)) {
        let (pid, tag, msg) = (&c[2], &c[3], &c[5]);
        if !TRACE_TAGS.contains(&tag) {
            continue;
        }
        let mut pids = vec![pid.to_string()];
        let known = if let Some(p) = JAVA_PROCESS.captures(msg) {
            is_public(base_name(&p[1]))
        } else if let Some(p) = NATIVE_PROCESS.captures(msg) {
            // La traza la escribe otro proceso; el que se cerró es el `pid:` del mensaje.
            pids.push(p[2].to_string());
            is_public(base_name(&p[3]))
        } else if msg.contains("FATAL EXCEPTION IN SYSTEM PROCESS") {
            true
        } else {
            continue;
        };
        if known {
            public.extend(pids);
        } else {
            private.extend(pids);
        }
    }
    map_lines(text, |l| {
        let Some(c) = LINE.captures(l) else {
            return Some(l.to_string());
        };
        let (tag, msg) = (&c[3], &c[5]);
        // El aviso de señal dice qué proceso se cerró.
        let signal = FATAL_SIGNAL.captures(msg);
        let pid = signal
            .as_ref()
            .map_or(&c[2], |s| s.get(3).map_or("", |m| m.as_str()));
        let is_trace = TRACE_TAGS.contains(&tag);
        if !private.contains(pid) && (!is_trace || public.contains(pid)) {
            return Some(l.to_string());
        }
        Some(if is_trace {
            format!("{}{tag}{}{}", &c[1], &c[4], hide_message(msg))
        } else {
            format!("{}{HIDDEN}: {HIDDEN}", &c[1])
        })
    })
}

fn base_name(process: &str) -> &str {
    process.split(':').next().unwrap_or(process).trim()
}

/// El nombre neutro que ya lleva el proceso, o nada.
fn neutral_name(process: &str) -> &str {
    let base = base_name(process);
    if base.starts_with("com.example.userapp") {
        base
    } else {
        HIDDEN
    }
}

fn hide_message(msg: &str) -> String {
    if msg.is_empty() || MORE_FRAMES.is_match(msg) || NATIVE_HEADER.is_match(msg) {
        return msg.to_string();
    }
    if let Some(thread) = msg.strip_prefix("FATAL EXCEPTION: ") {
        let thread = if thread == "main" { thread } else { HIDDEN };
        return format!("FATAL EXCEPTION: {thread}");
    }
    if let Some(c) = JAVA_PROCESS.captures(msg) {
        let pid = c.get(2).map_or("", |m| m.as_str());
        return format!("Process: {}{pid}", neutral_name(&c[1]));
    }
    if let Some(c) = NATIVE_PROCESS.captures(msg) {
        return format!("{}{HIDDEN}  >>> {} <<<", &c[1], neutral_name(&c[3]));
    }
    if FATAL_SIGNAL.is_match(msg) {
        return FATAL_SIGNAL
            .replace(msg, |c: &Captures| {
                format!("{}{HIDDEN}{}{HIDDEN})", &c[1], &c[2])
            })
            .into_owned();
    }
    if let Some(c) = JAVA_FRAME.captures(msg) {
        if !is_platform_class(&c[2]) {
            return format!("{}{HIDDEN}", &c[1]);
        }
        let source = if JAVA_SOURCE.is_match(&c[3]) {
            &c[3]
        } else {
            HIDDEN
        };
        return format!("{}{}({source})", &c[1], &c[2]);
    }
    if let Some(c) = NATIVE_FRAME.captures(msg) {
        let system = [
            "/apex/",
            "/system/",
            "/system_ext/",
            "/vendor/",
            "/product/",
        ]
        .iter()
        .any(|p| c[2].starts_with(p));
        let library = if system { &c[2] } else { HIDDEN };
        return format!("{}{library}", &c[1]);
    }
    if let Some(c) = JAVA_ERROR.captures(msg) {
        let class = if is_platform_class(&c[2]) {
            &c[2]
        } else {
            return format!("{}{HIDDEN}", &c[1]);
        };
        let detail = if c.get(3).is_some() {
            format!(": {HIDDEN}")
        } else {
            String::new()
        };
        return format!("{}{class}{detail}", &c[1]);
    }
    HIDDEN.to_string()
}
