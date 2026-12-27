//! Quitar los datos personales de una sesión antes de exportarla.
//!
//! El zip de «Exportar para revisar» (y el de los registros) sale del PC: lo mandan testers con
//! sus móviles. Antes de guardarlo se quitan el serial, los identificadores del aparato (IMEI,
//! MAC, `android_id`...), los ajustes con texto libre (nombre del móvil, redes, cuentas), las
//! rutas con el usuario de Windows y el nombre de las apps que instaló la persona. Se conserva
//! lo que hace falta para revisar las listas: marca, modelo, ROM, apps del sistema y de fábrica,
//! ajustes del instalador y del teclado, y el resultado de cada orden.
//!
//! Solo cambia lo que va al zip: la carpeta de la sesión en el PC queda igual.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::Path;
use std::sync::LazyLock;

use regex::{Captures, Regex};
use serde_json::Value;

use crate::adb::{parse_getprop, parse_package_list, parse_package_paths};

mod trace;

/// Valor que sustituye a un dato oculto.
pub const HIDDEN: &str = "<oculto>";

/// Nombre del archivo del zip que explica qué se quitó.
pub const README_NAME: &str = "ANONIMIZADO.txt";

/// Prefijos de paquetes públicos: Android, Google, fabricantes y las apps chinas que las ROM
/// chinas traen de fábrica (sirven para revisar la limpieza y no dicen nada de la persona).
const PUBLIC_PREFIXES: &[&str] = &[
    "android.",
    "com.android.",
    "com.google.",
    "com.samsung.",
    "com.sec.",
    "com.vivo.",
    "com.bbk.",
    "com.iqoo.",
    "com.oplus.",
    "com.coloros.",
    "com.heytap.",
    "com.oppo.",
    "com.nearme.",
    "com.oneplus.",
    "com.realme.",
    "com.hihonor.",
    "com.honor.",
    "com.huawei.",
    "com.hmct.",
    "com.miui.",
    "com.xiaomi.",
    "com.mi.",
    "com.qti.",
    "com.qualcomm.",
    "com.mediatek.",
    "com.unisoc.",
    "vendor.",
    "com.tencent.",
    "com.ss.android.",
    "com.taobao.",
    "com.tmall.",
    "com.alibaba.",
    "com.eg.android.AlipayGphone",
    "com.baidu.",
    "com.qiyi.",
    "com.youku.",
    "com.sina.",
    "com.xunmeng.",
    "com.jingdong.",
    "com.autonavi.",
    "com.netease.",
    "com.kugou.",
    "com.zhihu.",
    "com.sankuai.",
    "com.dianping.",
    "com.kuaishou.",
    "com.smile.gifmaker",
    "com.ximalaya.",
    "com.wuba.",
    "com.iflytek.",
    "com.sohu.",
    "com.UCMobile",
    "ctrip.android.",
    "com.xingin.",
    "com.dragon.read",
    "cn.wps.",
    "com.moji.",
];

/// Apps sueltas que se pueden nombrar: navegadores y teclados (sirven para las reglas del
/// navegador y del teclado) y el paquete `android`.
const KNOWN_APPS: &[&str] = &[
    "android",
    "org.mozilla.firefox",
    "org.mozilla.fenix",
    "org.mozilla.fennec_fdroid",
    "org.mozilla.focus",
    "io.github.forkmaintainers.iceraven",
    "com.brave.browser",
    "com.opera.browser",
    "com.opera.mini.native",
    "com.microsoft.emmx",
    "com.vivaldi.browser",
    "com.duckduckgo.mobile.android",
    "com.kiwibrowser.browser",
    "app.vanadium.browser",
    "org.bromite.bromite",
    "mark.via.gp",
    "com.touchtype.swiftkey",
    "org.futo.inputmethod.latin",
    "helium314.keyboard",
    "juloo.keyboard2",
    "rkr.simplekeyboard.inputmethod",
    "org.dslul.openboard.inputmethod.latin",
];

/// Ajustes cuyo valor se conserva (con las apps personales renombradas).
const SETTINGS_KEEP: &[&str] = &[
    "default_input_method",
    "enabled_input_methods",
    "selected_input_method_subtype",
    "adb_enabled",
    "adb_wifi_enabled",
    "development_settings_enabled",
    "install_non_market_apps",
    "package_verifier_enable",
    "package_verifier_user_consent",
    "verifier_verify_adb_installs",
    "upload_apk_enable",
    "tts_default_synth",
    "auto_time",
    "auto_time_zone",
    "screen_off_timeout",
    "font_scale",
    "low_power",
    "airplane_mode_on",
    "wifi_on",
    "bluetooth_on",
    "stay_on_while_plugged_in",
];

fn re(s: &str) -> Regex {
    Regex::new(s).expect("expresión válida")
}

/// Propiedades que se conservan: marca, modelo, compilación, ROM, SoC y arranque.
static PROP_KEEP: LazyLock<Regex> = LazyLock::new(|| {
    re(concat!(
        r"^(?:ro\.product\.[a-z0-9_.]+",
        r"|ro\.(?:system|system_ext|vendor|odm|product|bootimage)\.build\.[a-z0-9_.]+",
        r"|ro\.build\.[a-z0-9_.]+",
        r"|ro\.soc\.[a-z_]+|ro\.hardware(?:\.[a-z_]+)?|ro\.board\.platform|ro\.chipname|ro\.arch",
        r"|ro\.boot\.(?:verifiedbootstate|flash\.locked|vbmeta\.device_state|warranty_bit",
        r"|slot_suffix|vb\.vendor\.security_patch|hardware(?:\.[a-z_]+)?)",
        r"|ro\.bootloader|ro\.baseband|gsm\.version\.baseband|ro\.kernel\.version",
        r"|ro\.crypto\.(?:state|type)|ro\.debuggable|ro\.secure|ro\.adb\.secure|ro\.treble\.enabled",
        r"|ro\.com\.google\.[a-z0-9_.]+|ro\.csc\.[a-z0-9_.]+|ro\.config\.[a-z0-9_.]+",
        r"|persist\.sys\.locale|ro\.carrier",
        r"|ro\.(?:vendor\.)?(?:vivo|bbk|iqoo|oplus|oppo|coloros|oneplus|realme|honor|hihonor",
        r"|magic|huawei|hw|miui|mi|xiaomi|samsung|sec)\.[a-z0-9_.]+",
        r")$"
    ))
});

/// Aunque encajen arriba, nunca se guardan identificadores del aparato ni datos de la persona.
static PROP_DROP: LazyLock<Regex> = LazyLock::new(|| {
    re(concat!(
        r"(?i)(eid|imei|meid|iccid|imsi|msisdn|serial|uuid|(^|[._])sn($|[._])",
        r"|mac(addr)?($|[._])|wifi|wlan|bt\.|bluetooth|cpuid|chipid|device_?id|(^|[._])did($|[._])",
        r"|uniqu|phone|ssid|account|owner|location|latitude|longitude)"
    ))
});

/// Claves de ajustes que pueden llevar datos de la persona: su valor nunca sale.
static KEY_SECRET: LazyLock<Regex> = LazyLock::new(|| {
    re(concat!(
        r"(?i)(android_id|name|ssid|account|mail|phone|number|imei|imsi|iccid|meid|serial",
        r"|address|(^|_)mac($|_)|owner|location|latitude|longitude|password|passwd|token|cookie",
        r"|uuid|device_id|user_?info|contact|birthday|accessibility|notification_listener",
        r"|credential|lock_screen)"
    ))
});

/// Claves útiles para revisar el instalador, el verificador, adb y el teclado.
static KEY_USEFUL: LazyLock<Regex> =
    LazyLock::new(|| re(r"(verif|install|adb|development|input_method|package)"));

/// Valores que no dicen nada de la persona: números cortos y palabras de sí/no.
static SAFE_VALUE: LazyLock<Regex> = LazyLock::new(|| {
    re(r"^(-?\d{1,6}(\.\d+)?|true|false|null|on|off|enabled|disabled|auto|default|none|)$")
});

static WIN_USER: LazyLock<Regex> =
    LazyLock::new(|| re(r#"(?i)([a-z]:[\\/]+(?:users|documents and settings)[\\/]+)[^\\/"\r\n]+"#));
/// MAC: también pegada a un nombre (`bluetooth_..._3C:5A:B4:01:02:0F`).
static MAC: LazyLock<Regex> =
    LazyLock::new(|| re(r"(^|[^0-9A-Fa-f:])[0-9A-Fa-f]{2}(?:[:-][0-9A-Fa-f]{2}){5}\b"));
/// Correo: el dominio acaba en letras (`@CP2A.260605.016` de las rutas de APEX no lo es).
static EMAIL: LazyLock<Regex> =
    LazyLock::new(|| re(r"[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)*\.[A-Za-z]{2,24}\b"));
/// IMEI (15), IMSI (15), ICCID (19-20)...
static LONG_NUMBER: LazyLock<Regex> = LazyLock::new(|| re(r"\b\d{14,20}\b"));
static PHONE: LazyLock<Regex> = LazyLock::new(|| re(r"\+\d{8,15}\b"));
/// Dirección de la red de casa: la del emparejamiento y las que anuncia mDNS.
static IP_PORT: LazyLock<Regex> = LazyLock::new(|| re(r"\b\d{1,3}(?:\.\d{1,3}){3}:\d{1,5}\b"));
/// Direcciones IPv6 (con o sin corchetes/puerto) sin tocar marcas de hora ni `a::b`.
static IPV6: LazyLock<Regex> = LazyLock::new(|| {
    re(concat!(
        r"(?i)\[(?:[0-9a-f]{0,4}:){2,7}[0-9a-f]{0,4}(?:%[A-Za-z0-9_.-]+)?\](?::\d{1,5})?",
        r"|\b(?:(?:[0-9a-f]{1,4}:){7}[0-9a-f]{1,4}",
        r"|fe80::[0-9a-f:]{1,35}(?:%[A-Za-z0-9_.-]+)?",
        r"|(?:[0-9a-f]{1,4}:){2,6}:[0-9a-f:]{1,25})\b"
    ))
});
/// IPv4 privadas/locales sin puerto (evita colisionar con números de versión como `14.0.2.1`).
static PRIVATE_IPV4: LazyLock<Regex> = LazyLock::new(|| {
    re(concat!(
        r"\b(?:192\.168\.\d{1,3}\.\d{1,3}",
        r"|10\.\d{1,3}\.\d{1,3}\.\d{1,3}",
        r"|172\.(?:1[6-9]|2\d|3[01])\.\d{1,3}\.\d{1,3}",
        r"|169\.254\.\d{1,3}\.\d{1,3})\b"
    ))
});
static APP_PATH: LazyLock<Regex> =
    LazyLock::new(|| re(r"/data/app/~~[^/\s]+/([A-Za-z0-9_.]+)-[^/\s]+/"));
static RENAMED_COMPONENT: LazyLock<Regex> =
    LazyLock::new(|| re(r"(com\.example\.userapp\d{3})/([A-Za-z0-9_.$]+)"));
/// Serial de la depuración inalámbrica: `adb-<serial>-<código>._adb-tls-connect._tcp`.
static MDNS_SERIAL: LazyLock<Regex> = LazyLock::new(|| re(r"^adb-([A-Za-z0-9]+)-"));
/// Identificador mDNS/emparejamiento en cualquier texto (`adb-<serial>-<sufijo>`).
static MDNS_GUID: LazyLock<Regex> =
    LazyLock::new(|| re(r"\badb-([A-Za-z0-9]{4,})-([A-Za-z0-9]+)\b"));

/// Nombres que se pueden enseñar porque salen en los perfiles (listas de limpieza, catálogo de
/// apps, ajustes del instalador): son de fábrica o públicos.
#[derive(Debug, Clone, Default)]
pub struct PublicNames {
    pub packages: BTreeSet<String>,
    pub setting_keys: BTreeSet<String>,
}

impl PublicNames {
    /// Recorre todos los `.json` de la carpeta de perfiles: cada texto con forma de paquete y
    /// cada campo `key` (ajustes del instalador).
    pub fn from_profiles_dir(dir: &Path) -> io::Result<Self> {
        static PKG: LazyLock<Regex> =
            LazyLock::new(|| re(r"^[A-Za-z][A-Za-z0-9_]*(\.[A-Za-z0-9_]+)+$"));
        fn walk(v: &Value, out: &mut PublicNames) {
            match v {
                Value::String(s) if PKG.is_match(s) => {
                    out.packages.insert(s.clone());
                }
                Value::Array(a) => a.iter().for_each(|x| walk(x, out)),
                Value::Object(o) => {
                    for (k, x) in o {
                        if PKG.is_match(k) {
                            out.packages.insert(k.clone());
                        }
                        if let (true, Value::String(s)) = (k == "key", x) {
                            out.setting_keys.insert(s.clone());
                        }
                        walk(x, out);
                    }
                }
                _ => {}
            }
        }
        fn visit(dir: &Path, out: &mut PublicNames) -> io::Result<()> {
            for e in fs::read_dir(dir)? {
                let p = e?.path();
                if p.is_dir() {
                    visit(&p, out)?;
                } else if p.extension().is_some_and(|x| x == "json") {
                    let v: Value =
                        serde_json::from_slice(&fs::read(&p)?).map_err(io::Error::other)?;
                    walk(&v, out);
                }
            }
            Ok(())
        }
        let mut out = PublicNames::default();
        visit(dir, &mut out)?;
        Ok(out)
    }
}

/// Lo que se sabe del móvil de la sesión para decidir qué ocultar.
#[derive(Debug, Clone, Default)]
pub struct PhoneFacts {
    pub serials: BTreeSet<String>,
    pub third_party: BTreeSet<String>,
    pub system: BTreeSet<String>,
    /// Desinstaladas guardando sus datos (`-u` menos las instaladas).
    pub uninstalled: BTreeSet<String>,
    /// Paquete → ruta de su apk (`pm list packages -f`).
    pub paths: BTreeMap<String, String>,
}

impl PhoneFacts {
    /// Lo junta de `snapshot.json` y `commands.jsonl` de la sesión y de la copia original del
    /// móvil (`../original_snapshot.json`), para que también salgan renombradas las apps de una
    /// sesión en la que no se hizo copia.
    pub fn from_session(session: &Path) -> Self {
        let mut f = PhoneFacts::default();
        let mut snaps = vec![session.join("snapshot.json")];
        if let Some(parent) = session.parent() {
            snaps.push(parent.join("original_snapshot.json"));
        }
        for p in snaps {
            if let Some(v) = fs::read(&p)
                .ok()
                .and_then(|b| serde_json::from_slice(&b).ok())
            {
                f.add_snapshot(&v);
            }
        }
        if let Ok(text) = fs::read_to_string(session.join("commands.jsonl")) {
            let (mut all, mut with_u) = (None, None);
            for v in text
                .lines()
                .filter_map(|l| serde_json::from_str::<Value>(l).ok())
            {
                let args = string_args(&v);
                let stdout = v.get("stdout").and_then(Value::as_str).unwrap_or("");
                let stderr = v.get("stderr").and_then(Value::as_str).unwrap_or("");
                for text in [stdout, stderr] {
                    for c in MDNS_GUID.captures_iter(text) {
                        f.serials.insert(c[0].to_string());
                        f.serials.insert(c[1].to_string());
                    }
                }
                if let Some(i) = args.iter().position(|a| a == "-s") {
                    if let Some(s) = args.get(i + 1) {
                        f.serials.insert(s.clone());
                    }
                }
                if args.first().is_some_and(|a| a == "devices") {
                    for line in stdout
                        .lines()
                        .filter(|l| !l.starts_with("List of") && !l.starts_with('*'))
                    {
                        let mut it = line.split_whitespace();
                        if let (Some(s), Some(_)) = (it.next(), it.next()) {
                            f.serials.insert(s.to_string());
                        }
                    }
                }
                let argv = shell_argv(&args);
                let argv: Vec<&str> = argv.iter().map(String::as_str).collect();
                match argv.as_slice() {
                    // Va también dentro del nombre que anuncia la depuración inalámbrica.
                    ["getprop", "ro.serialno"] => {
                        f.serials.insert(stdout.trim().to_string());
                    }
                    ["getprop"] => {
                        let props = parse_getprop(stdout);
                        for k in ["ro.serialno", "ro.boot.serialno"] {
                            if let Some(s) = props.get(k) {
                                f.serials.insert(s.clone());
                            }
                        }
                    }
                    ["pm", "list", "packages", flags @ ..]
                        if flags.iter().all(|x| x.starts_with('-')) =>
                    {
                        let list = parse_package_list(stdout);
                        match flags {
                            [] => all = Some(list),
                            ["-3"] => f.third_party.extend(list),
                            ["-s"] => f.system.extend(list),
                            ["-u"] => with_u = Some(list),
                            ["-f"] => f.paths.extend(parse_package_paths(stdout)),
                            _ => {}
                        }
                    }
                    _ => {}
                }
            }
            if let (Some(all), Some(with_u)) = (all, with_u) {
                f.uninstalled.extend(with_u.difference(&all).cloned());
            }
        }
        f.serials.retain(|s| s.len() >= 4);
        f
    }

    fn add_snapshot(&mut self, v: &Value) {
        let strings = |x: Option<&Value>| -> Vec<String> {
            x.and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|s| s.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default()
        };
        if let Some(s) = v.get("serial").and_then(Value::as_str) {
            self.serials.insert(s.to_string());
        }
        for k in ["ro.serialno", "ro.boot.serialno"] {
            if let Some(s) = v
                .pointer(&format!("/props/{}", k.replace('/', "~1")))
                .and_then(Value::as_str)
            {
                self.serials.insert(s.to_string());
            }
        }
        let pk = v.get("packages");
        self.third_party
            .extend(strings(pk.and_then(|p| p.get("third_party"))));
        self.system
            .extend(strings(pk.and_then(|p| p.get("system"))));
        self.uninstalled
            .extend(strings(pk.and_then(|p| p.get("uninstalled_user0"))));
        if let Some(o) = v.get("package_paths").and_then(Value::as_object) {
            for (k, p) in o {
                if let Some(p) = p.as_str() {
                    self.paths.insert(k.clone(), p.to_string());
                }
            }
        }
    }
}

fn string_args(v: &Value) -> Vec<String> {
    v.get("args")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|s| s.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// Lo que va detrás de `shell` en `adb [-s <serial>] shell ...`.
fn shell_argv(args: &[String]) -> Vec<String> {
    let start = match args {
        [s, _, sh, ..] if s == "-s" && sh == "shell" => 3,
        [sh, ..] if sh == "shell" => 1,
        _ => return Vec::new(),
    };
    args[start..].to_vec()
}

/// Aplica `f` a cada línea y respeta el salto final.
fn map_lines(text: &str, mut f: impl FnMut(&str) -> Option<String>) -> String {
    let mut out: Vec<String> = text
        .lines()
        .filter_map(|l| f(l.trim_end_matches('\r')))
        .collect();
    if text.ends_with('\n') && !out.is_empty() {
        out.push(String::new());
    }
    out.join("\n")
}

/// `true` si la propiedad se puede enseñar.
pub fn prop_allowed(key: &str) -> bool {
    PROP_KEEP.is_match(key) && !PROP_DROP.is_match(key)
}

pub struct Redactor {
    serials: Vec<(String, String)>,
    rename: BTreeMap<String, String>,
    rename_re: Option<Regex>,
    setting_keys: BTreeSet<String>,
    /// Paquetes del sistema, de fábrica o de los perfiles: sus trazas se conservan.
    public: BTreeSet<String>,
}

/// `true` si el nombre es de una app o de un fabricante que se puede enseñar en cualquier móvil.
fn is_known_name(p: &str) -> bool {
    KNOWN_APPS.contains(&p) || PUBLIC_PREFIXES.iter().any(|x| p.starts_with(x))
}

impl Redactor {
    pub fn new(names: &PublicNames, facts: &PhoneFacts) -> Self {
        // Seriales: también el del aparato que va dentro del nombre de la depuración inalámbrica.
        let mut found: BTreeSet<String> = facts.serials.clone();
        for s in &facts.serials {
            if let Some(c) = MDNS_SERIAL.captures(s) {
                found.insert(c[1].to_string());
            }
        }
        let mut serials: Vec<(String, String)> = found
            .into_iter()
            .filter(|s| s.len() >= 4)
            .enumerate()
            .map(|(i, s)| (s, format!("SERIAL-OCULTO-{}", i + 1)))
            .collect();
        // Primero los largos: el del aparato va dentro del de la depuración inalámbrica.
        serials.sort_by_key(|(s, _)| std::cmp::Reverse(s.len()));

        let mut public: BTreeSet<String> = facts.system.union(&names.packages).cloned().collect();
        public.extend(
            facts
                .paths
                .iter()
                .filter(|(_, path)| !path.starts_with("/data/app/") && !path.starts_with("/mnt/"))
                .map(|(p, _)| p.clone()),
        );
        let mut rename = BTreeMap::new();
        for p in facts.third_party.union(&facts.uninstalled) {
            if !public.contains(p) && !is_known_name(p) {
                let n = rename.len() + 1;
                rename.insert(p.clone(), format!("com.example.userapp{n:03}"));
            }
        }
        let rename_re = (!rename.is_empty()).then(|| {
            let mut keys: Vec<&String> = rename.keys().collect();
            keys.sort_by_key(|k| std::cmp::Reverse(k.len()));
            let alt: Vec<String> = keys.iter().map(|k| regex::escape(k)).collect();
            re(&format!(r"(^|[^A-Za-z0-9_.])({})\b", alt.join("|")))
        });
        let mut setting_keys = names.setting_keys.clone();
        setting_keys.extend(SETTINGS_KEEP.iter().map(|s| s.to_string()));
        Self {
            serials,
            rename,
            rename_re,
            setting_keys,
            public,
        }
    }

    /// Cuántas apps de la persona salen con nombre neutro.
    pub fn renamed_apps(&self) -> usize {
        self.rename.len()
    }

    /// `true` si la traza de este proceso se puede enseñar entera. Los del sistema que no son
    /// apps no llevan punto (`system_server`) o son una ruta (`/vendor/bin/...`).
    fn is_public_process(&self, name: &str) -> bool {
        !name.contains('.')
            || name.starts_with('/')
            || self.public.contains(name)
            || is_known_name(name)
    }

    /// Limpieza para cualquier texto: seriales, identificadores, correos, teléfonos, usuario de
    /// Windows, apps de la persona y lo que las delata en las trazas de cierres.
    pub fn text(&self, s: &str) -> String {
        let mut t = WIN_USER.replace_all(s, "${1}usuario").into_owned();
        for (real, fake) in &self.serials {
            if t.contains(real.as_str()) {
                t = t.replace(real.as_str(), fake);
            }
        }
        t = MDNS_GUID
            .replace_all(&t, "adb-SERIAL-OCULTO-x")
            .into_owned();
        t = IP_PORT.replace_all(&t, "IP-OCULTA").into_owned();
        t = IPV6.replace_all(&t, "IP-OCULTA").into_owned();
        t = PRIVATE_IPV4.replace_all(&t, "IP-OCULTA").into_owned();
        t = MAC.replace_all(&t, "${1}02:00:00:00:00:00").into_owned();
        t = EMAIL.replace_all(&t, "correo@oculto").into_owned();
        t = LONG_NUMBER.replace_all(&t, HIDDEN).into_owned();
        t = PHONE.replace_all(&t, HIDDEN).into_owned();
        t = APP_PATH
            .replace_all(&t, "/data/app/~~x==/${1}-x==/")
            .into_owned();
        if let Some(r) = &self.rename_re {
            t = r
                .replace_all(&t, |c: &Captures| {
                    format!("{}{}", &c[1], self.rename[&c[2]])
                })
                .into_owned();
            // La clase de una app renombrada puede decir cuál es: solo se ve si es pública.
            t = RENAMED_COMPONENT
                .replace_all(&t, |c: &Captures| {
                    let class = &c[2];
                    if ["android.", "com.android.", "com.google.android."]
                        .iter()
                        .any(|p| class.starts_with(p))
                    {
                        c[0].to_string()
                    } else {
                        format!("{}/.x", &c[1])
                    }
                })
                .into_owned();
        }
        trace::hide_private_traces(&t, &|name| self.is_public_process(name))
    }

    /// Salida de `getprop`: solo las líneas de propiedades permitidas.
    pub fn getprop(&self, out: &str) -> String {
        static LINE: LazyLock<Regex> = LazyLock::new(|| re(r"^\[([^\]]+)\]: \["));
        map_lines(out, |l| {
            let key = LINE.captures(l)?.get(1)?.as_str();
            prop_allowed(key).then(|| self.text(l))
        })
    }

    /// Valor de un ajuste: se ve si es útil para revisar o no puede decir nada de la persona.
    pub fn setting(&self, key: &str, value: &str) -> String {
        if KEY_SECRET.is_match(key) {
            HIDDEN.to_string()
        } else if self.setting_keys.contains(key) || KEY_USEFUL.is_match(key) {
            self.text(value)
        } else if SAFE_VALUE.is_match(value) {
            value.to_string()
        } else {
            HIDDEN.to_string()
        }
    }

    /// Salida de `settings list <ns>`.
    pub fn settings_list(&self, out: &str) -> String {
        map_lines(out, |l| {
            Some(match l.split_once('=') {
                Some((k, v)) => format!("{}={}", self.text(k), self.setting(k, v)),
                None => self.text(l),
            })
        })
    }

    /// Todas las cadenas (y claves) de un JSON.
    fn json(&self, v: Value) -> Value {
        match v {
            Value::String(s) => Value::String(self.text(&s)),
            Value::Array(a) => Value::Array(a.into_iter().map(|x| self.json(x)).collect()),
            Value::Object(o) => Value::Object(
                o.into_iter()
                    .map(|(k, x)| (self.text(&k), self.json(x)))
                    .collect(),
            ),
            other => other,
        }
    }

    /// Una línea de `commands.jsonl`.
    fn command(&self, mut v: Value) -> Value {
        let argv = shell_argv(&string_args(&v));
        let argv: Vec<&str> = argv.iter().map(String::as_str).collect();
        let stdout = v
            .get("stdout")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let new_stdout = match argv.as_slice() {
            ["getprop"] => Some(self.getprop(&stdout)),
            ["getprop", key] if !prop_allowed(key) => Some(format!("{HIDDEN}\n")),
            ["settings", "list", ..] => Some(self.settings_list(&stdout)),
            ["settings", "get", _, key] => Some(map_lines(&stdout, |l| Some(self.setting(key, l)))),
            _ => None,
        };
        if let Some(s) = new_stdout {
            v["stdout"] = Value::String(s);
        }
        // `settings put <ns> <clave> <valor>`: el valor también puede ser personal.
        if let ["settings", "put", _, key, value, ..] = argv.as_slice() {
            let hidden = self.setting(key, value);
            if let Some(args) = v.get_mut("args").and_then(Value::as_array_mut) {
                let n = args.len();
                if let Some(i) = (0..n).rev().find(|&i| args[i].as_str() == Some(*value)) {
                    args[i] = Value::String(hidden);
                }
            }
        }
        self.json(v)
    }

    /// `snapshot.json`: propiedades y ajustes con sus reglas, y lo demás como texto.
    fn snapshot(&self, mut v: Value) -> Value {
        if let Some(props) = v.get_mut("props").and_then(Value::as_object_mut) {
            props.retain(|k, _| prop_allowed(k));
        }
        if let Some(all) = v.get_mut("settings_all").and_then(Value::as_object_mut) {
            for ns in all.values_mut() {
                if let Some(o) = ns.as_object_mut() {
                    let cleaned = std::mem::take(o)
                        .into_iter()
                        .map(|(k, x)| {
                            let val = x.as_str().map(|s| self.setting(&k, s));
                            (k, val.map(Value::String).unwrap_or(x))
                        })
                        .collect();
                    *o = cleaned;
                }
            }
        }
        if let Some(list) = v.get_mut("settings").and_then(Value::as_array_mut) {
            for s in list {
                let key = s
                    .get("key")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                if let Some(val) = s.pointer_mut("/value/value") {
                    if let Some(text) = val.as_str() {
                        *val = Value::String(self.setting(&key, text));
                    }
                }
            }
        }
        self.json(v)
    }

    /// Un archivo de la sesión ya limpio, o `None` si no se exporta (no es texto).
    fn file(&self, name: &str, bytes: &[u8]) -> Option<String> {
        let text = std::str::from_utf8(bytes).ok()?;
        let json = |f: &dyn Fn(Value) -> Value| -> String {
            match serde_json::from_str::<Value>(text) {
                Ok(v) => serde_json::to_string_pretty(&f(v)).unwrap_or_default(),
                Err(_) => self.text(text),
            }
        };
        Some(match name {
            "commands.jsonl" => map_lines(text, |l| {
                Some(match serde_json::from_str::<Value>(l) {
                    Ok(v) => serde_json::to_string(&self.command(v)).unwrap_or_default(),
                    Err(_) => self.text(l),
                })
            }),
            "getprop.txt" => self.getprop(text),
            "snapshot.json" => json(&|v| self.snapshot(v)),
            n if n.ends_with(".json") => json(&|v| self.json(v)),
            _ => self.text(text),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RedactStats {
    /// Apps de la persona con nombre neutro.
    pub apps_renamed: usize,
    /// Archivos que no son de texto y se dejaron fuera.
    pub skipped_files: usize,
}

fn readme(stats: &RedactStats) -> String {
    format!(
        "Este zip lo ha preparado Globbie {} sin datos personales.\n\
         \n\
         - El número de serie, el IMEI, las direcciones MAC e IP y otros identificadores del móvil\n  \
           se han quitado o cambiado por SERIAL-OCULTO-N y {HIDDEN}.\n\
         - De getprop solo quedan las propiedades de marca, modelo, compilación, ROM y arranque.\n\
         - De los ajustes del móvil se ven los números, los del instalador y los del teclado;\n  \
           el resto (nombre del móvil, redes, cuentas...) sale como {HIDDEN}.\n\
         - Las {} apps que instaló la persona se llaman com.example.userappNNN. Las del sistema,\n  \
           las de fábrica, los navegadores, los teclados y las del catálogo de Globbie conservan\n  \
           su nombre.\n\
         - En los cierres de esas apps, y en los que no se sabe de quién son, solo se ven las\n  \
           clases de Android, Java y Kotlin.\n\
         - Los correos, los teléfonos y el usuario de Windows de las rutas también se quitan.\n\
         - Archivos que no son de texto y se han dejado fuera: {}.\n",
        crate::VERSION,
        stats.apps_renamed,
        stats.skipped_files
    )
}

/// Comprime la carpeta de la sesión sin datos personales. La carpeta del PC no cambia.
pub fn export_redacted_zip(
    session: &Path,
    names: &PublicNames,
    dest: &Path,
) -> io::Result<RedactStats> {
    let r = Redactor::new(names, &PhoneFacts::from_session(session));
    let mut files = Vec::new();
    collect_files(session, session, &mut files)?;
    let mut stats = RedactStats {
        apps_renamed: r.renamed_apps(),
        skipped_files: 0,
    };
    let mut entries = Vec::new();
    for (rel, path) in files {
        let name = rel.rsplit('/').next().unwrap_or(&rel).to_string();
        match r.file(&name, &fs::read(&path)?) {
            Some(text) => entries.push((r.text(&rel), text)),
            None => stats.skipped_files += 1,
        }
    }
    let mut zip = zip::ZipWriter::new(File::create(dest)?);
    let opts = zip::write::SimpleFileOptions::default();
    zip.start_file(README_NAME, opts)
        .map_err(io::Error::other)?;
    zip.write_all(readme(&stats).as_bytes())?;
    for (rel, text) in entries {
        zip.start_file(rel, opts).map_err(io::Error::other)?;
        zip.write_all(text.as_bytes())?;
    }
    zip.finish().map_err(io::Error::other)?;
    Ok(stats)
}

/// Archivos bajo `dir` como (ruta relativa con `/`, ruta completa), en orden.
fn collect_files(
    base: &Path,
    dir: &Path,
    out: &mut Vec<(String, std::path::PathBuf)>,
) -> io::Result<()> {
    let mut entries: Vec<_> = fs::read_dir(dir)?.collect::<Result<_, _>>()?;
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let p = e.path();
        if p.is_dir() {
            collect_files(base, &p, out)?;
        } else {
            let rel = p
                .strip_prefix(base)
                .expect("bajo base")
                .to_string_lossy()
                .replace('\\', "/");
            out.push((rel, p));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::{CommandRecord, SessionStore, StepId};
    use serde_json::json;
    use std::fs::File;
    use std::io::Read;
    use time::macros::datetime;

    fn names() -> PublicNames {
        PublicNames::from_profiles_dir(Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../profiles"
        )))
        .unwrap()
    }

    fn facts() -> PhoneFacts {
        let mut f = PhoneFacts::default();
        f.serials.insert("R5CT9XK2QA".into());
        f.serials
            .insert("adb-10AC4Z7HLM-AbCdEf._adb-tls-connect._tcp".into());
        for p in [
            "com.bank.app",
            "com.dating.app",
            "com.ss.android.article.news",
            "com.vivo.weather",
            "org.mozilla.firefox",
            "com.rosan.installer.x.revived",
            "com.preload.game",
            "com.updated.system",
        ] {
            f.third_party.insert(p.into());
        }
        f.system.insert("com.updated.system".into());
        f.paths.insert(
            "com.preload.game".into(),
            "/data/preload/Game/Game.apk".into(),
        );
        f.paths.insert(
            "com.bank.app".into(),
            "/data/app/~~a1==/com.bank.app-b2==/base.apk".into(),
        );
        f.uninstalled.insert("com.secret.diary".into());
        f
    }

    fn redactor() -> Redactor {
        Redactor::new(&names(), &facts())
    }

    #[test]
    fn profiles_give_public_packages_and_setting_keys() {
        let n = names();
        assert!(n.packages.contains("com.vivo.abe"));
        assert!(n.packages.contains("com.rosan.installer.x.revived"));
        assert!(n.setting_keys.contains("package_verifier_enable"));
    }

    #[test]
    fn personal_apps_get_a_neutral_name_everywhere() {
        let r = redactor();
        // com.bank.app, com.dating.app y com.secret.diary (desinstalada guardando datos).
        assert_eq!(r.renamed_apps(), 3);
        assert_eq!(
            r.text(
                "package:com.bank.app\npackage:com.bank.application\n\
                 com.dating.app.ui.Main crashed\n/data/app/~~a1==/com.bank.app-b2==/base.apk\n\
                 package:com.secret.diary"
            ),
            "package:com.example.userapp001\npackage:com.bank.application\n\
             com.example.userapp002.ui.Main crashed\n/data/app/~~x==/com.example.userapp001-x==/base.apk\n\
             package:com.example.userapp003"
        );
    }

    #[test]
    fn system_factory_and_known_apps_keep_their_name() {
        let r = redactor();
        for p in [
            "com.ss.android.article.news",
            "com.vivo.weather",
            "org.mozilla.firefox",
            "com.rosan.installer.x.revived",
            "com.preload.game",
            "com.updated.system",
            "com.vivo.abe",
        ] {
            assert_eq!(r.text(&format!("package:{p}")), format!("package:{p}"));
        }
    }

    #[test]
    fn component_of_a_personal_app_hides_its_own_class() {
        let r = redactor();
        assert_eq!(
            r.text("com.bank.app/.SecureKbService"),
            "com.example.userapp001/.x"
        );
        assert_eq!(
            r.text("com.bank.app/com.bank.app.Svc;123"),
            "com.example.userapp001/.x;123"
        );
        // Una clase pública (teclado basado en el de Android) sí se ve.
        assert_eq!(
            r.text("com.bank.app/com.android.inputmethod.latin.LatinIME"),
            "com.example.userapp001/com.android.inputmethod.latin.LatinIME"
        );
    }

    /// Líneas de `logcat -b crash` de un mismo proceso.
    fn logcat(pid: u32, tag: &str, lines: &[&str]) -> String {
        lines
            .iter()
            .map(|l| format!("12-23 20:11:05.123 {pid:5} {pid:5} E {tag}: {l}\n"))
            .collect()
    }

    fn assert_hidden(out: &str, secrets: &[&str]) {
        for s in secrets {
            assert!(!out.contains(s), "{s} sigue en:\n{out}");
        }
    }

    #[test]
    fn java_trace_of_a_personal_app_only_shows_android_classes() {
        let r = redactor();
        let out = r.text(&logcat(
            4321,
            "AndroidRuntime",
            &[
                "FATAL EXCEPTION: BankSyncThread",
                "Process: com.bank.app:remote, PID: 4321",
                "java.lang.IllegalStateException: Bank session of Ana expired",
                "second line of the BankMessage",
                "\tat com.bankcorp.core.Login.start(Login.kt:12)",
                "\tat a.b.c(r8-map-id-0a1b2c:7)",
                "\tat androidx.work.Worker.run(r8-map-id-0a1b2c:9)",
                "\tat android.os.Handler.dispatchMessage(Handler.java:106)",
                "\t... 12 more",
                "Caused by: com.bankcorp.core.BankException: no money",
                "Caused by: java.lang.NullPointerException",
            ],
        ));
        assert_eq!(
            out,
            logcat(
                4321,
                "AndroidRuntime",
                &[
                    "FATAL EXCEPTION: <oculto>",
                    "Process: com.example.userapp001, PID: 4321",
                    "java.lang.IllegalStateException: <oculto>",
                    "<oculto>",
                    "\tat <oculto>",
                    "\tat <oculto>",
                    "\tat androidx.work.Worker.run(<oculto>)",
                    "\tat android.os.Handler.dispatchMessage(Handler.java:106)",
                    "\t... 12 more",
                    "Caused by: <oculto>",
                    "Caused by: java.lang.NullPointerException",
                ]
            )
        );
    }

    #[test]
    fn trace_of_an_app_no_longer_installed_or_cut_is_hidden_too() {
        let r = redactor();
        // Ya no está en ninguna lista de paquetes, así que no tiene nombre neutro.
        let gone = r.text(&logcat(
            50,
            "AndroidRuntime",
            &[
                "FATAL EXCEPTION: main",
                "Process: org.gone.clinic, PID: 50",
                "\tat org.gone.clinic.Main.run(Main.java:1)",
            ],
        ));
        assert_hidden(&gone, &["gone", "clinic"]);
        assert!(gone.contains("Process: <oculto>, PID: 50"));
        // El principio del bloque ya se había borrado del registro: no se sabe de quién es.
        let cut = r.text(&logcat(
            51,
            "AndroidRuntime",
            &["\tat org.gone.clinic.Main.run(Main.java:1)"],
        ));
        assert_hidden(&cut, &["gone", "clinic"]);
    }

    #[test]
    fn traces_mixed_in_the_log_do_not_borrow_each_other() {
        let r = redactor();
        let system = logcat(
            60,
            "AndroidRuntime",
            &[
                "Process: com.android.systemui, PID: 60",
                "java.lang.IllegalStateException: status bar",
                "\tat com.vendorlib.Bar.draw(Bar.java:3)",
            ],
        );
        let app = logcat(
            61,
            "AndroidRuntime",
            &[
                "Process: com.dating.app, PID: 61",
                "java.lang.IllegalStateException: match",
                "\tat com.lovelib.Match.find(Match.java:3)",
            ],
        );
        let mixed: String = system
            .lines()
            .zip(app.lines())
            .map(|(a, b)| format!("{a}\n{b}\n"))
            .collect();
        let out = r.text(&mixed);
        for l in system.lines() {
            assert!(out.contains(l), "falta {l} en:\n{out}");
        }
        assert_hidden(&out, &["dating", "lovelib", "match", "Match"]);
    }

    #[test]
    fn native_trace_of_a_personal_app_hides_names_and_libraries() {
        let r = redactor();
        let log = logcat(
            70,
            "libc",
            &["Fatal signal 11 (SIGSEGV), code 1 (SEGV_MAPERR), fault addr 0x0 in tid 75 (BankSync), pid 70 (om.bank.app)"],
        ) + &logcat(
            80,
            "DEBUG",
            &[
                "*** *** ***",
                "ABI: 'arm64'",
                "Cmdline: com.bank.app --x",
                "pid: 70, tid: 75, name: BankSync  >>> com.bank.app <<<",
                "signal 11 (SIGSEGV), code 1 (SEGV_MAPERR), fault addr 0x0",
                "Abort message: 'bank vault'",
                "backtrace:",
                "      #00 pc 000000000005b2c4  /apex/com.android.runtime/lib64/bionic/libc.so (abort+168)",
                "      #01 pc 0000000000001234  /data/app/~~a1==/com.bank.app-b2==/lib/arm64/libbankvault.so (Java_com_bank_Vault+4)",
            ],
        );
        let out = r.text(&log);
        assert_hidden(&out, &["bank", "Bank"]);
        for kept in [
            "libc: Fatal signal 11 (SIGSEGV), code 1 (SEGV_MAPERR), fault addr 0x0 in tid 75 (<oculto>), pid 70 (<oculto>)",
            "ABI: 'arm64'",
            "pid: 70, tid: 75, name: <oculto>  >>> com.example.userapp001 <<<",
            "bionic/libc.so (abort+168)",
            "#01 pc <oculto>  <oculto>",
        ] {
            assert!(out.contains(kept), "falta {kept} en:\n{out}");
        }
    }

    #[test]
    fn system_crash_logs_do_not_change() {
        let r = redactor();
        for f in [
            "crash/systemui_java.txt",
            "crash/system_server_native.txt",
            "x500/logcat_crash.txt",
        ] {
            let path = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures")
                .join(f);
            let log = fs::read_to_string(path).unwrap().replace("\r\n", "\n");
            assert_eq!(r.text(&log), log, "{f}");
        }
        let server = logcat(
            1500,
            "AndroidRuntime",
            &[
                "*** FATAL EXCEPTION IN SYSTEM PROCESS: main",
                "java.lang.IllegalStateException: boom",
                "\tat com.vendorlib.Server.run(Server.java:3)",
            ],
        );
        assert_eq!(r.text(&server), server);
    }

    #[test]
    fn device_ids_accounts_and_windows_user_are_hidden() {
        let r = redactor();
        let out = r.text(
            "R5CT9XK2QA device usb:1-1\n\
             adb-10AC4Z7HLM-AbCdEf._adb-tls-connect._tcp device\n\
             serial 10AC4Z7HLM imei 356938035643809 mac 3c:5a:b4:01:02:0F\n\
             mail ana.garcia@gmail.com tel +34612345678\n\
             C:\\Users\\david\\AppData\\Local\\Globbie\\platform-tools\\adb.exe",
        );
        for s in [
            "R5CT9XK2QA",
            "10AC4Z7HLM",
            "356938035643809",
            "3c:5a:b4",
            "ana.garcia",
            "612345678",
            "david",
        ] {
            assert!(!out.contains(s), "{s} sigue en:\n{out}");
        }
        assert!(out.contains("usb:1-1"));
        // Las rutas de APEX llevan `@<compilación>` y no son correos.
        let apex =
            "/apex/com.android.permission/priv-app/PermissionController@CP2A.260605.016/x.apk";
        assert_eq!(r.text(apex), apex);
        assert!(
            out.contains("C:\\Users\\usuario\\AppData\\Local\\Globbie\\platform-tools\\adb.exe")
        );
    }

    #[test]
    fn getprop_keeps_build_facts_and_drops_identifiers() {
        let r = redactor();
        let out = r.getprop(
            "[ro.product.model]: [V2602A]\n\
             [ro.vivo.os.version]: [7.0]\n\
             [ro.build.fingerprint]: [vivo/PD2602/PD2602:17/BP2A/x:user/release-keys]\n\
             [gsm.version.baseband]: [MOLY.NR17]\n\
             [ro.serialno]: [R5CT9XK2QA]\n\
             [ro.boot.serialno]: [R5CT9XK2QA]\n\
             [ro.ril.oem.imei]: [356938035643809]\n\
             [persist.sys.device_name]: [Móvil de Ana]\n\
             [ro.vivo.sn]: [ABC123]\n\
             [ro.boot.cpuid]: [0x1234abcd]\n\
             [wifi.interface]: [wlan0]\n\
             [persist.sys.locale]: [es-ES]\n\
             [ro.boot.verifiedbootstate]: [green]\n",
        );
        assert_eq!(
            out,
            "[ro.product.model]: [V2602A]\n\
             [ro.vivo.os.version]: [7.0]\n\
             [ro.build.fingerprint]: [vivo/PD2602/PD2602:17/BP2A/x:user/release-keys]\n\
             [gsm.version.baseband]: [MOLY.NR17]\n\
             [persist.sys.locale]: [es-ES]\n\
             [ro.boot.verifiedbootstate]: [green]\n"
        );
    }

    #[test]
    fn settings_keep_useful_values_and_hide_free_text() {
        let r = redactor();
        let cases = [
            ("adb_enabled", "1", "1"),
            ("font_scale", "1.0", "1.0"),
            ("package_verifier_enable", "0", "0"),
            ("selected_input_method_subtype", "-858650562", "-858650562"),
            (
                "default_input_method",
                "com.bank.app/.Kb",
                "com.example.userapp001/.x",
            ),
            (
                "vivo_install_verify_pkg",
                "com.bank.app",
                "com.example.userapp001",
            ),
            ("some_oem_flag", "true", "true"),
            ("device_name", "Móvil de Ana", HIDDEN),
            ("bluetooth_name", "Ana", HIDDEN),
            ("android_id", "1234567890", HIDDEN),
            ("lock_screen_owner_info", "Ana García 612345678", HIDDEN),
            ("some_oem_counter", "612345678", HIDDEN),
            ("wifi_country_code", "ES", HIDDEN),
            (
                "enabled_accessibility_services",
                "com.bank.app/.A11y",
                HIDDEN,
            ),
        ];
        for (k, v, want) in cases {
            assert_eq!(r.setting(k, v), want, "{k}={v}");
        }
    }

    #[test]
    fn settings_list_keys_lose_device_addresses() {
        let r = redactor();
        assert_eq!(
            r.settings_list(
                "bluetooth_a2dp_sink_priority_3C:5A:B4:01:02:0F=100\ndevice_name=Ana\nadb_enabled=1\n"
            ),
            "bluetooth_a2dp_sink_priority_02:00:00:00:00:00=100\ndevice_name=<oculto>\nadb_enabled=1\n"
        );
    }

    fn rec(args: Vec<String>, stdout: &str) -> CommandRecord {
        CommandRecord {
            ts: "2026-12-19T10:00:00Z".into(),
            step: StepId::Backup,
            program: r"C:\Users\david\AppData\Local\Globbie\platform-tools\adb.exe".into(),
            args,
            exit_code: Some(0),
            stdout: stdout.into(),
            stderr: String::new(),
            duration_ms: 1,
            timed_out: false,
        }
    }

    fn sh(argv: &[&str]) -> Vec<String> {
        ["-s", "R5CT9XK2QA", "shell"]
            .iter()
            .chain(argv)
            .map(|s| s.to_string())
            .collect()
    }

    #[test]
    fn wireless_session_without_a_copy_hides_the_real_serial() {
        let tmp = tempfile::tempdir().unwrap();
        let store = SessionStore::new(tmp.path().to_path_buf());
        let s = store
            .open_session("R5CT9XK2QA", datetime!(2026-12-24 10:00:00 UTC))
            .unwrap();
        for c in [
            rec(
                vec!["mdns".into(), "services".into()],
                "List of discovered mdns services\nadb-R5CT9XK2QA-AbCdEf\t_adb-tls-connect._tcp\t192.168.1.20:41234\n",
            ),
            rec(sh(&["getprop", "ro.serialno"]), "R5CT9XK2QA\n"),
        ] {
            s.append_command(&c).unwrap();
        }
        let facts = PhoneFacts::from_session(&s.path);
        let red = Redactor::new(&names(), &facts);
        assert!(!red.text("adb-R5CT9XK2QA-AbCdEf").contains("R5CT9XK2QA"));
        // El puerto de emparejar no es el de `-s`: su dirección también se quita.
        assert_eq!(
            red.text("Successfully paired to 192.168.1.20:37123 [guid=x]"),
            "Successfully paired to IP-OCULTA [guid=x]"
        );
        assert_eq!(
            red.text("OS4.0.7.0.XEOEUXM 4.0.7.0:user"),
            "OS4.0.7.0.XEOEUXM 4.0.7.0:user"
        );
    }

    #[test]
    fn export_has_no_personal_data_and_keeps_what_review_needs() {
        let tmp = tempfile::tempdir().unwrap();
        let store = SessionStore::new(tmp.path().join("José"));
        let s = store
            .open_session("R5CT9XK2QA", datetime!(2026-12-19 10:00:00 UTC))
            .unwrap();
        let cmds = [
            rec(
                vec!["devices".into(), "-l".into()],
                "List of devices attached\nR5CT9XK2QA device usb:1-1 product:PD2602 model:V2602A device:PD2602 transport_id:1\n",
            ),
            rec(
                sh(&["getprop"]),
                "[ro.product.model]: [V2602A]\n[ro.serialno]: [R5CT9XK2QA]\n[ro.ril.oem.imei]: [356938035643809]\n",
            ),
            rec(sh(&["pm", "list", "packages", "-3"]), "package:com.bank.app\npackage:com.qiyi.video\n"),
            rec(sh(&["pm", "list", "packages", "-s"]), "package:com.vivo.abe\n"),
            rec(
                sh(&["settings", "list", "secure"]),
                "android_id=f00dfeedcafe1234\ndefault_input_method=com.bank.app/.Kb\nbluetooth_name=Móvil de Ana\npackage_verifier_user_consent=1\n",
            ),
            rec(sh(&["settings", "get", "global", "device_name"]), "Móvil de Ana\n"),
            rec(sh(&["getprop", "ro.serialno"]), "R5CT9XK2QA\n"),
            rec(
                sh(&[
                    "content",
                    "query",
                    "--uri",
                    "content://com.vivo.permissionmanager.provider.permission/bg_start_up_apps",
                ]),
                "Row: 0 pkgname=com.bank.app, state=1\n",
            ),
        ];
        for c in &cmds {
            s.append_command(c).unwrap();
        }
        s.write_json(
            "snapshot.json",
            &json!({
                "serial": "R5CT9XK2QA",
                "props": {
                    "ro.product.model": "V2602A",
                    "ro.serialno": "R5CT9XK2QA",
                    "persist.sys.device_name": "Móvil de Ana"
                },
                "packages": {
                    "all": ["com.bank.app", "com.qiyi.video", "com.vivo.abe"],
                    "system": ["com.vivo.abe"],
                    "disabled": [],
                    "third_party": ["com.bank.app", "com.qiyi.video"],
                    "uninstalled_user0": ["com.secret.diary"]
                },
                "settings": [{
                    "namespace": "secure",
                    "key": "default_input_method",
                    "value": {"kind": "value", "value": "com.bank.app/.Kb"}
                }],
                "settings_all": {"global": {"device_name": "Móvil de Ana", "adb_enabled": "1"}},
                "package_paths": {"com.bank.app": "/data/app/~~a1==/com.bank.app-b2==/base.apk"},
                "crash_log": "FATAL EXCEPTION in com.bank.app for ana.garcia@gmail.com"
            }),
        )
        .unwrap();
        std::fs::write(
            s.path.join("getprop.txt"),
            "[ro.product.model]: [V2602A]\n[ro.serialno]: [R5CT9XK2QA]\n",
        )
        .unwrap();
        s.write_json("report.json", &json!({"removed": ["com.bank.app"]}))
            .unwrap();
        std::fs::write(s.path.join("captura.png"), [0x89u8, 0x50, 0xff, 0xfe, 0x00]).unwrap();

        let dest = tmp.path().join("salida ñ.zip");
        let stats = export_redacted_zip(&s.path, &names(), &dest).unwrap();
        assert_eq!(stats.apps_renamed, 2);

        let mut z = zip::ZipArchive::new(File::open(&dest).unwrap()).unwrap();
        let mut files = Vec::new();
        let mut all = String::new();
        for i in 0..z.len() {
            let mut f = z.by_index(i).unwrap();
            files.push(f.name().to_string());
            let mut t = String::new();
            f.read_to_string(&mut t).unwrap();
            if f.name() == "commands.jsonl" {
                for line in t.lines() {
                    serde_json::from_str::<CommandRecord>(line).unwrap();
                }
            }
            all.push_str(&t);
        }
        assert_eq!(
            files,
            [
                "ANONIMIZADO.txt",
                "commands.jsonl",
                "getprop.txt",
                "report.json",
                "snapshot.json"
            ]
        );
        for secret in [
            "R5CT9XK2QA",
            "356938035643809",
            "f00dfeedcafe1234",
            "Móvil de Ana",
            "com.bank.app",
            "com.secret.diary",
            "ana.garcia",
            "david",
        ] {
            assert!(!all.contains(secret), "{secret} sigue en el zip");
        }
        for kept in [
            "V2602A",
            "com.qiyi.video",
            "com.vivo.abe",
            "package_verifier_user_consent=1",
            "\"adb_enabled\": \"1\"",
            "com.example.userapp001",
        ] {
            assert!(all.contains(kept), "falta {kept}");
        }
    }

    /// Copia real (fixtures del Vivo X500 y del A57) con datos personales sembrados: el zip
    /// no los lleva y la app sigue reconociendo el móvil con lo que queda.
    fn real_capture_round_trip(dir: &str, profile_id: &str) {
        use crate::adb::Adb;
        use crate::profiles::match_profile;
        use crate::runner::{CommandOutput, LoggingRunner};
        use crate::snapshot::{capture_snapshot, save_snapshot, Snapshot};
        use crate::test_support::{fixture_runner, fx_in, profiles, SERIAL};
        use std::sync::Arc;

        let getprop = format!(
            "{}[ro.serialno]: [{SERIAL}]\n[ro.ril.oem.imei]: [356938035643809]\n\
             [persist.sys.device_name]: [Móvil de Ana]\n[ro.boot.cpuid]: [0x9f8e7d6c5b4a]\n",
            fx_in(dir, "getprop.txt")
        );
        let secure = format!(
            "{}android_id=f00dfeedcafe1234\nbluetooth_name=Móvil de Ana\n",
            fx_in(dir, "settings_list_secure.txt")
        );
        let global = format!(
            "{}device_name=Móvil de Ana\nbluetooth_a2dp_sink_priority_3C:5A:B4:01:02:0F=100\n",
            fx_in(dir, "settings_list_global.txt")
        );
        let fake = fixture_runner(
            dir,
            profile_id,
            &getprop,
            true,
            &[
                ("getprop", CommandOutput::ok(&getprop)),
                ("settings list secure", CommandOutput::ok(&secure)),
                ("settings list global", CommandOutput::ok(&global)),
            ],
        );
        let tmp = tempfile::tempdir().unwrap();
        let store = SessionStore::new(tmp.path().join("Globbie"));
        let session = Arc::new(
            store
                .open_session(SERIAL, datetime!(2026-12-19 10:00:00 UTC))
                .unwrap(),
        );
        let runner = LoggingRunner::new(fake, session.clone());
        let adb = Adb::new(&runner, "adb".into()).with_serial(SERIAL.to_string());
        let ps = profiles();
        let snap = capture_snapshot(&adb, SERIAL, &ps, datetime!(2026-12-19 10:00:00 UTC)).unwrap();
        save_snapshot(&store, &session, &snap).unwrap();

        let dest = tmp.path().join("export.zip");
        export_redacted_zip(&session.path, &names(), &dest).unwrap();
        let mut z = zip::ZipArchive::new(File::open(&dest).unwrap()).unwrap();
        let mut read = |name: &str| {
            let mut t = String::new();
            z.by_name(name).unwrap().read_to_string(&mut t).unwrap();
            t
        };
        let red: Snapshot = serde_json::from_str(&read("snapshot.json")).unwrap();
        let all = format!(
            "{}{}{}",
            read("commands.jsonl"),
            read("getprop.txt"),
            read("snapshot.json")
        );
        for secret in [
            SERIAL,
            "356938035643809",
            "Móvil de Ana",
            "f00dfeedcafe1234",
            "9f8e7d6c5b4a",
            "3C:5A:B4",
            "david",
        ] {
            assert!(!all.contains(secret), "{dir}: {secret} sigue en el zip");
        }
        // Con lo que queda la app reconoce igual el móvil y su perfil.
        assert_eq!(match_profile(&ps, &red.props), snap.profile_match);
        assert_eq!(red.device, snap.device);
        assert_eq!(red.packages.system, snap.packages.system);
        assert_eq!(red.packages.all.len(), snap.packages.all.len());
        assert_eq!(red.listed, snap.listed);
        assert_eq!(red.ime_enabled, snap.ime_enabled);
        assert_eq!(red.settings, snap.settings);
        assert_eq!(
            read("commands.jsonl").lines().count(),
            fs::read_to_string(session.path.join("commands.jsonl"))
                .unwrap()
                .lines()
                .count()
        );
    }

    #[test]
    fn real_vivo_capture_exports_without_personal_data() {
        real_capture_round_trip("x500", "vivo-originos7");
    }

    #[test]
    fn real_samsung_capture_exports_without_personal_data() {
        real_capture_round_trip("a57", "samsung-oneui");
    }

    #[test]
    fn mdns_and_pair_serials_are_redacted_even_for_other_phones() {
        let tmp = tempfile::tempdir().unwrap();
        let session = tmp.path().join("2026-12-27_090000");
        fs::create_dir_all(&session).unwrap();
        let commands = [
            serde_json::json!({
                "args": ["mdns", "services"],
                "stdout": "adb-OTROSER1234-AbCdEf\t_adb-tls-connect._tcp\t192.168.1.30:41234\n",
                "stderr": "",
                "status": 0
            }),
            serde_json::json!({
                "args": ["pair", "192.168.1.40:37123", "123456"],
                "stdout": "Successfully paired to 192.168.1.40:37123 [guid=adb-PAIRSER9876-XyZ123]\n",
                "stderr": "",
                "status": 0
            }),
        ];
        let body = commands
            .iter()
            .map(|c| c.to_string())
            .collect::<Vec<_>>()
            .join("\n")
            + "\n";
        fs::write(session.join("commands.jsonl"), body).unwrap();

        let facts = PhoneFacts::from_session(&session);
        let redactor = Redactor::new(&PublicNames::default(), &facts);
        let cleaned = redactor.text(
            "mdns: adb-OTROSER1234-AbCdEf bare: OTROSER1234 pair: [guid=adb-PAIRSER9876-XyZ123] extra: adb-UNSEEN5555-QwErTy",
        );
        for secret in ["OTROSER1234", "PAIRSER9876", "UNSEEN5555"] {
            assert!(!cleaned.contains(secret), "{secret} sigue en: {cleaned}");
        }
    }

    #[test]
    fn ipv6_and_private_bare_ipv4_are_redacted_without_breaking_versions() {
        let redactor = Redactor::new(&PublicNames::default(), &PhoneFacts::default());
        let cleaned = redactor.text(
            "lan=192.168.1.45 corp=10.0.0.12 v6=[fe80::1a2b:3c4d%wlan0]:5555 bare6=2001:db8:85a3::8a2e:370:7334 ver=14.0.2.1 sym=std::io",
        );
        for secret in ["192.168.1.45", "10.0.0.12", "fe80::1a2b", "2001:db8"] {
            assert!(!cleaned.contains(secret), "{secret} sigue en: {cleaned}");
        }
        assert!(
            cleaned.contains("ver=14.0.2.1"),
            "no debe tocar versiones: {cleaned}"
        );
        assert!(
            cleaned.contains("sym=std::io"),
            "no debe tocar símbolos: {cleaned}"
        );
    }
}
