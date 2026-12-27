//! Ajustes restaurables (no son paquetes): ajustes del sistema, Doze, AppOps y teclado.
//! Cada ajuste se anota en el historial antes de hacerlo, pasa por el verificador, se comprueba
//! leyendo el estado real del móvil y guarda el valor original al que volver.

use std::collections::BTreeSet;
use std::io;

use serde::{Deserialize, Serialize};

use crate::adb::{Adb, AdbError, AppOp, AppOpMode, DataList, WriteCommand, POST_NOTIFICATIONS};
use crate::debloat::{check_batch, check_device, Progress, StopReason, BATCH_SIZE};
use crate::journal::{Journal, TweakEntry, TweakStatus};
use crate::profiles::Namespace;
use crate::safety::{precheck_tweak, PostCheck, Rejection, WriteContext};
use crate::session::{now_rfc3339, StepId};
use crate::snapshot::{SettingValue, Snapshot};

/// Un cambio que no es de paquetes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "detail", rename_all = "snake_case")]
pub enum Tweak {
    Setting {
        namespace: Namespace,
        key: String,
        value: String,
    },
    DozeAllow {
        package: String,
    },
    AppOp {
        package: String,
        op: AppOp,
        mode: AppOpMode,
    },
    EnableIme {
        id: String,
    },
    DefaultIme {
        id: String,
    },
    /// Encender el cortafuegos de Android por app (cadena 3, la que usan ShizuWall y similares).
    /// Android lo apaga al reiniciar.
    Firewall,
    /// Dejar sin internet a una app con el cortafuegos de la cadena 3, sin tocar el paquete.
    NetworkBlock {
        package: String,
    },
    /// Conceder el permiso de mostrar avisos (Android 13 o superior).
    NotificationPermission {
        package: String,
    },
    /// Dejar que la app use datos en segundo plano aunque esté activo el ahorro de datos.
    /// Android lo guarda por UID: si la app se reinstala, cambia y el ajuste desaparece.
    BackgroundData {
        package: String,
        uid: u32,
    },
}

/// Qué dice el ahorro de datos de una app.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DataPolicy {
    Allowed,
    Denied,
    Unset,
}

/// Valor real leído del móvil, o el original guardado.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "detail", rename_all = "snake_case")]
pub enum TweakState {
    Setting(SettingValue),
    Doze { whitelisted: bool },
    AppOp { mode: String },
    Ime { enabled: bool },
    DefaultIme { id: Option<String> },
    Firewall { enabled: bool },
    Network { blocked: bool },
    Permission { granted: bool },
    BackgroundData { policy: DataPolicy },
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", content = "detail", rename_all = "snake_case")]
pub enum TweakResult {
    Applied,
    AlreadyDone,
    Rejected(Rejection),
    Failed(String),
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TweakOutcome {
    pub results: Vec<(Tweak, TweakResult)>,
    pub batches: Vec<u64>,
    pub stopped: Option<StopReason>,
    pub last_postcheck: Option<PostCheck>,
}

fn ns_str(ns: Namespace) -> &'static str {
    match ns {
        Namespace::Global => "global",
        Namespace::Secure => "secure",
        Namespace::System => "system",
    }
}

impl Tweak {
    /// Frase corta para el historial y la lista de cambios.
    pub fn label_es(&self) -> String {
        match self {
            Tweak::Setting {
                namespace,
                key,
                value,
            } => format!("Ajuste {}/{key} = {value}", ns_str(*namespace)),
            Tweak::DozeAllow { package } => {
                format!("{package}: fuera del ahorro de batería (Doze)")
            }
            Tweak::AppOp {
                package,
                op: AppOp::UseFullScreenIntent,
                mode: AppOpMode::Allow,
            } => format!("{package}: avisos a pantalla completa (llamadas y alarmas)"),
            Tweak::AppOp {
                package,
                op: AppOp::ScheduleExactAlarm,
                mode: AppOpMode::Allow,
            } => format!("{package}: alarmas a la hora exacta"),
            Tweak::AppOp {
                package,
                op: AppOp::AutoRevokePermissionsIfUnused,
                mode: AppOpMode::Ignore,
            } => format!("{package}: no perder permisos por falta de uso"),
            Tweak::NotificationPermission { package } => {
                format!("{package}: permiso para mostrar avisos")
            }
            Tweak::BackgroundData { package, .. } => {
                format!("{package}: datos en segundo plano con el ahorro de datos")
            }
            Tweak::AppOp { package, op, mode } => {
                format!("{package}: permiso {} en «{}»", op.as_str(), mode.as_str())
            }
            Tweak::EnableIme { id } => format!("Activar el teclado {id}"),
            Tweak::DefaultIme { id } => format!("Poner {id} como teclado predeterminado"),
            Tweak::Firewall => "Encender el cortafuegos de Android (cadena 3)".to_string(),
            Tweak::NetworkBlock { package } => {
                format!("{package}: sin internet (cortafuegos de Android)")
            }
        }
    }

    /// La orden de escritura que lo hace.
    pub fn command(&self) -> WriteCommand {
        match self {
            Tweak::Setting {
                namespace,
                key,
                value,
            } => WriteCommand::SettingsPut {
                namespace: *namespace,
                key: key.clone(),
                value: value.clone(),
            },
            Tweak::DozeAllow { package } => WriteCommand::DozeWhitelistAdd {
                package: package.clone(),
            },
            Tweak::AppOp { package, op, mode } => WriteCommand::AppOpsSet {
                package: package.clone(),
                op: *op,
                mode: *mode,
            },
            Tweak::EnableIme { id } => WriteCommand::ImeEnable { id: id.clone() },
            Tweak::DefaultIme { id } => WriteCommand::ImeSet { id: id.clone() },
            Tweak::Firewall => WriteCommand::FirewallChain3 { enabled: true },
            Tweak::NetworkBlock { package } => WriteCommand::PackageNetworking {
                package: package.clone(),
                enabled: false,
            },
            Tweak::NotificationPermission { package } => WriteCommand::NotificationPermission {
                package: package.clone(),
                granted: true,
            },
            Tweak::BackgroundData { uid, .. } => WriteCommand::BackgroundData {
                uid: *uid,
                list: DataList::Allowed,
                add: true,
            },
        }
    }

    /// El estado en el que el móvil queda si el ajuste está hecho.
    pub fn target(&self) -> TweakState {
        match self {
            Tweak::Setting { value, .. } => TweakState::Setting(SettingValue::Value(value.clone())),
            Tweak::DozeAllow { .. } => TweakState::Doze { whitelisted: true },
            Tweak::AppOp { mode, .. } => TweakState::AppOp {
                mode: mode.as_str().to_string(),
            },
            Tweak::EnableIme { .. } => TweakState::Ime { enabled: true },
            Tweak::DefaultIme { id } => TweakState::DefaultIme {
                id: Some(id.clone()),
            },
            Tweak::Firewall => TweakState::Firewall { enabled: true },
            Tweak::NetworkBlock { .. } => TweakState::Network { blocked: true },
            Tweak::NotificationPermission { .. } => TweakState::Permission { granted: true },
            Tweak::BackgroundData { .. } => TweakState::BackgroundData {
                policy: DataPolicy::Allowed,
            },
        }
    }
}

/// `true` si alguna línea `user,<pkg>,…` o `system,<pkg>,…` nombra el paquete.
fn whitelisted(out: &str, pkg: &str) -> bool {
    out.lines().any(|l| {
        let mut it = l.trim().split(',');
        matches!((it.next(), it.next()), (Some("user" | "system"), Some(p)) if p == pkg)
    })
}

pub(crate) fn read_setting(adb: &Adb, ns: Namespace, key: &str) -> Result<SettingValue, AdbError> {
    let out = adb.shell_read(&["settings", "get", ns_str(ns), key])?;
    let v = out.trim();
    Ok(if v == "null" {
        SettingValue::Absent
    } else {
        SettingValue::Value(v.to_string())
    })
}

/// Modo de `cmd appops get`: `RUN_IN_BACKGROUND: allow; time=…` → `allow`;
/// `No operations.` → `default`. La línea `Uid mode: …` (lo que se elige en Ajustes) no es el
/// modo del paquete: la mira `parse_uid_mode`.
fn parse_appop(out: &str, op: AppOp) -> Option<String> {
    let text = out.trim();
    if text.lines().any(|l| l.starts_with("No operations")) {
        return Some("default".to_string());
    }
    let rest = text
        .lines()
        .find_map(|l| l.trim().strip_prefix(op.as_str())?.strip_prefix(':'))?;
    let mode = rest.split(';').next()?.trim();
    (!mode.is_empty()).then(|| mode.to_string())
}

/// `Uid mode: SCHEDULE_EXACT_ALARM: allow` → `allow`. Es lo que el usuario eligió en Ajustes y
/// manda sobre el modo del paquete.
fn parse_uid_mode(out: &str, op: AppOp) -> Option<&str> {
    out.lines()
        .find_map(|l| {
            l.trim()
                .strip_prefix("Uid mode:")?
                .trim()
                .strip_prefix(op.as_str())?
                .strip_prefix(':')
        })
        .and_then(|rest| rest.split(';').next())
        .map(str::trim)
        .filter(|m| !m.is_empty() && *m != "default")
}

/// `true` si en Ajustes ya se eligió algo para este permiso especial: esa elección manda y
/// Globbie no la cambia.
pub(crate) fn chosen_in_settings(adb: &Adb, package: &str, op: AppOp) -> Result<bool, AdbError> {
    let out = adb.shell_read(&["cmd", "appops", "get", package, op.as_str()])?;
    Ok(parse_uid_mode(&out, op).is_some())
}

/// Lo que hace falta de `dumpsys package <pkg>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PackageInfo {
    pub uid: u32,
    /// Comparte identidad con otras apps (sus permisos no son solo suyos).
    pub shared: bool,
    /// Permisos que la app pide.
    pub requested: BTreeSet<String>,
    /// Permiso de avisos en el usuario 0: concedido, y si el sistema no deja cambiarlo.
    pub notifications: Option<(bool, bool)>,
}

/// Bloque `Package [pkg]` de `dumpsys package`. `None` si el móvil no conoce el paquete.
pub(crate) fn parse_package_info(out: &str, pkg: &str) -> Option<PackageInfo> {
    let head = format!("Package [{pkg}]");
    let mut uid = None;
    let mut shared = false;
    let mut requested = BTreeSet::new();
    let mut notifications = None;
    let (mut in_requested, mut user) = (false, None);
    for line in out
        .lines()
        .skip_while(|l| !l.trim_start().starts_with(&head))
        .skip(1)
        // El bloque va con 4 espacios o más; menos es otro paquete u otra sección.
        .take_while(|l| l.trim().is_empty() || l.starts_with("    "))
    {
        let text = line.trim();
        let indent = line.len() - line.trim_start().len();
        if indent == 4 {
            in_requested = text == "requested permissions:";
            if let Some(rest) = text.strip_prefix("User ") {
                user = rest.split(':').next().and_then(|n| n.parse::<u32>().ok());
            }
            if let Some(id) = text
                .strip_prefix("appId=")
                .or_else(|| text.strip_prefix("userId="))
            {
                uid = id.split_whitespace().next().and_then(|n| n.parse().ok());
            }
            shared |= text.starts_with("sharedUser=");
        } else if in_requested {
            requested.extend(text.split(':').next().map(str::to_string));
        } else if user == Some(0) {
            if let Some(rest) = text
                .strip_prefix(POST_NOTIFICATIONS)
                .and_then(|r| r.strip_prefix(": granted="))
            {
                let fixed = ["SYSTEM_FIXED", "POLICY_FIXED"]
                    .iter()
                    .any(|f| rest.contains(f));
                notifications = Some((rest.starts_with("true"), fixed));
            }
        }
    }
    Some(PackageInfo {
        uid: uid?,
        shared,
        requested,
        notifications,
    })
}

pub(crate) fn package_info(adb: &Adb, pkg: &str) -> Result<Option<PackageInfo>, AdbError> {
    Ok(parse_package_info(
        &adb.shell_read(&["dumpsys", "package", pkg])?,
        pkg,
    ))
}

/// `Restrict background whitelisted UIDs: 10123 10425` → ¿está el UID?
fn uid_listed(out: &str, uid: u32) -> Option<bool> {
    let (_, uids) = out.trim().rsplit_once(':')?;
    Some(uids.split_whitespace().any(|u| u.parse() == Ok(uid)))
}

fn read_data_policy(adb: &Adb, uid: u32) -> Result<DataPolicy, AdbError> {
    for (list, policy) in [
        (DataList::Allowed, DataPolicy::Allowed),
        (DataList::Denied, DataPolicy::Denied),
    ] {
        let out = adb.shell_read(&["cmd", "netpolicy", "list", list.as_str()])?;
        if uid_listed(&out, uid).ok_or_else(|| unrecognized("ahorro de datos", &out))? {
            return Ok(policy);
        }
    }
    Ok(DataPolicy::Unset)
}

/// `cmd connectivity get-chain3-enabled` → `chain:enabled` / `chain:disabled`.
fn parse_chain3(out: &str) -> Option<bool> {
    let word = out.trim().rsplit([':', ' ']).next()?.to_ascii_lowercase();
    match word.as_str() {
        "enabled" | "true" => Some(true),
        "disabled" | "false" => Some(false),
        _ => None,
    }
}

/// `cmd connectivity get-package-networking-enabled <pkg>` dice si la app TIENE internet
/// (`true`/`false`); se aceptan también `allow`/`deny`. Devuelve si está bloqueada.
fn parse_package_blocked(out: &str) -> Option<bool> {
    let word = out.trim().rsplit([':', ' ']).next()?.to_ascii_lowercase();
    match word.as_str() {
        "true" | "allow" => Some(false),
        "false" | "deny" => Some(true),
        _ => None,
    }
}

fn unrecognized(what: &str, out: &str) -> AdbError {
    AdbError::Failed {
        exit_code: None,
        stderr: format!("respuesta de {what} no reconocida: {}", out.trim()),
    }
}

/// `Default mode: allow` de la salida de `cmd appops get` (Android 16+), si viene.
fn appop_default_mode(out: &str) -> Option<&str> {
    out.lines()
        .find_map(|l| l.trim().strip_prefix("Default mode:"))
        .map(str::trim)
        .filter(|m| !m.is_empty())
}

/// Modo guardado (`default` si no hay ninguno) y modo por defecto de la operación.
fn read_appop(adb: &Adb, package: &str, op: AppOp) -> Result<(String, Option<String>), AdbError> {
    let out = adb.shell_read(&["cmd", "appops", "get", package, op.as_str()])?;
    let mode = if op.per_uid() {
        // Manda el modo de la identidad; el del paquete (si lo hay) no lo toca Globbie.
        let known = parse_appop(&out, op).is_some()
            || out.lines().any(|l| l.trim().starts_with("Uid mode:"));
        known.then(|| parse_uid_mode(&out, op).unwrap_or("default").to_string())
    } else {
        parse_appop(&out, op)
    };
    match mode {
        Some(mode) => Ok((mode, appop_default_mode(&out).map(str::to_string))),
        None => Err(AdbError::Failed {
            exit_code: None,
            stderr: format!("respuesta de appops no reconocida: {}", out.trim()),
        }),
    }
}

/// Como `read_state`, pero un AppOp sin modo guardado sale siempre como `default`: para
/// restaurar hace falta saber si de verdad está en el modo de fábrica.
pub fn read_raw_state(adb: &Adb, t: &Tweak) -> Result<TweakState, AdbError> {
    match t {
        Tweak::AppOp { package, op, .. } => Ok(TweakState::AppOp {
            mode: read_appop(adb, package, *op)?.0,
        }),
        _ => read_state(adb, t),
    }
}

/// Lee del móvil el estado real que corresponde al ajuste.
pub fn read_state(adb: &Adb, t: &Tweak) -> Result<TweakState, AdbError> {
    match t {
        Tweak::Setting { namespace, key, .. } => {
            Ok(TweakState::Setting(read_setting(adb, *namespace, key)?))
        }
        Tweak::DozeAllow { package } => Ok(TweakState::Doze {
            whitelisted: whitelisted(
                &adb.shell_read(&["dumpsys", "deviceidle", "whitelist"])?,
                package,
            ),
        }),
        Tweak::AppOp {
            package, op, mode, ..
        } => {
            let state = read_appop(adb, package, *op)?;
            // Android 17 no guarda un modo igual al de por defecto: `set … allow` deja
            // «No operations. Default mode: allow». Para este ajuste eso ya es lo que se quería.
            Ok(match state {
                (m, Some(default)) if m == "default" && default == mode.as_str() => {
                    TweakState::AppOp {
                        mode: default.to_string(),
                    }
                }
                (m, _) => TweakState::AppOp { mode: m },
            })
        }
        Tweak::EnableIme { id } => Ok(TweakState::Ime {
            enabled: adb
                .shell_read(&["ime", "list", "-s"])?
                .lines()
                .any(|l| l.trim() == id),
        }),
        Tweak::DefaultIme { .. } => Ok(TweakState::DefaultIme {
            id: match read_setting(adb, Namespace::Secure, "default_input_method")? {
                SettingValue::Value(v) => Some(v),
                SettingValue::Absent => None,
            },
        }),
        Tweak::Firewall => {
            let out = adb.shell_read(&["cmd", "connectivity", "get-chain3-enabled"])?;
            parse_chain3(&out)
                .map(|enabled| TweakState::Firewall { enabled })
                .ok_or_else(|| unrecognized("cortafuegos", &out))
        }
        Tweak::NetworkBlock { package } => {
            let out = adb.shell_read(&[
                "cmd",
                "connectivity",
                "get-package-networking-enabled",
                package,
            ])?;
            parse_package_blocked(&out)
                .map(|blocked| TweakState::Network { blocked })
                .ok_or_else(|| unrecognized("cortafuegos", &out))
        }
        Tweak::NotificationPermission { package } => package_info(adb, package)?
            .and_then(|i| i.notifications)
            .map(|(granted, _)| TweakState::Permission { granted })
            .ok_or_else(|| unrecognized("permisos", package)),
        Tweak::BackgroundData { uid, .. } => Ok(TweakState::BackgroundData {
            policy: read_data_policy(adb, *uid)?,
        }),
    }
}

/// El valor al que hay que volver: el de la copia inicial o, para AppOps (que la copia no
/// guarda), el de la primera vez que Globbie lo cambió. `None` si todavía no se anotó.
pub fn original_state(t: &Tweak, original: &Snapshot, journal: &Journal) -> Option<TweakState> {
    match t {
        Tweak::Setting { namespace, key, .. } => Some(TweakState::Setting(
            original
                .settings
                .iter()
                .find(|s| s.namespace == *namespace && s.key == *key)
                .map_or(SettingValue::Absent, |s| s.value.clone()),
        )),
        Tweak::DozeAllow { package } => Some(TweakState::Doze {
            whitelisted: original.deviceidle_whitelist.contains(package),
        }),
        Tweak::EnableIme { id } => Some(TweakState::Ime {
            enabled: original.ime_enabled.contains(id),
        }),
        Tweak::DefaultIme { .. } => Some(TweakState::DefaultIme {
            id: original
                .settings
                .iter()
                .find(|s| s.namespace == Namespace::Secure && s.key == "default_input_method")
                .and_then(|s| match &s.value {
                    SettingValue::Value(v) => Some(v.clone()),
                    SettingValue::Absent => None,
                }),
        }),
        Tweak::AppOp { package, op, .. } => {
            journal.tweaks().into_iter().find_map(|e| match e.tweak {
                Tweak::AppOp {
                    package: p, op: o, ..
                } if p == *package && o == *op => Some(e.original),
                _ => None,
            })
        }
        // La copia no los guarda: vale lo que había la primera vez que Globbie los cambió.
        Tweak::NotificationPermission { .. } | Tweak::BackgroundData { .. } => journal
            .tweaks()
            .into_iter()
            .find_map(|e| (e.tweak == *t).then_some(e.original)),
        // Android quita los bloqueos al reiniciar: antes de Globbie la app tenía internet.
        Tweak::NetworkBlock { .. } => Some(TweakState::Network { blocked: false }),
        // El cortafuegos pudo encenderlo otra app (ShizuWall): vale lo que había la primera vez.
        Tweak::Firewall => journal
            .tweaks()
            .into_iter()
            .find_map(|e| matches!(e.tweak, Tweak::Firewall).then_some(e.original)),
    }
}

fn stopped(reason: StopReason) -> TweakOutcome {
    TweakOutcome {
        results: Vec::new(),
        batches: Vec::new(),
        stopped: Some(reason),
        last_postcheck: None,
    }
}

/// Qué pasó con un ajuste que había que hacer.
enum Step {
    Result(TweakResult),
    /// Se perdió el móvil: el ajuste se queda en `Pending`.
    Lost,
    /// No se pudo escribir el historial. `wrote`: ya se había mandado la orden.
    JournalFailed {
        error: io::Error,
        wrote: bool,
    },
}

/// Detalle de un ajuste que el móvil aceptó sin protestar pero que, al releerlo, no cambió.
pub(crate) const UNCHANGED: &str = "el móvil no ha cambiado el valor";

fn detail_of(out: &str, err: &str) -> String {
    format!("{}\n{}", out.trim(), err.trim())
        .trim()
        .chars()
        .take(300)
        .collect()
}

/// Anota `Pending`, manda la orden y decide el resultado leyendo el estado real.
fn apply_one(adb: &Adb, journal: &mut Journal, entry: &mut TweakEntry) -> Step {
    if let Err(error) = journal.record_tweak(entry) {
        return Step::JournalFailed {
            error,
            wrote: false,
        };
    }
    let t = entry.tweak.clone();
    let output = match adb.shell_write(&t.command()) {
        Ok(out) => detail_of(&out.stdout, &out.stderr),
        Err(AdbError::DeviceLost(_)) => return Step::Lost,
        // Sin respuesta clara (tiempo agotado…): decide el estado que se lee ahora.
        Err(e) => e.to_string(),
    };
    let (status, result) = match read_state(adb, &t) {
        Err(AdbError::DeviceLost(_)) => return Step::Lost,
        Ok(now) if now == t.target() => (TweakStatus::Done, TweakResult::Applied),
        Ok(_) => {
            let detail = if output.is_empty() {
                UNCHANGED.to_string()
            } else {
                output
            };
            (
                TweakStatus::Failed {
                    detail: detail.clone(),
                },
                TweakResult::Failed(detail),
            )
        }
        Err(e) => {
            let detail = e.to_string();
            (
                TweakStatus::Failed {
                    detail: detail.clone(),
                },
                TweakResult::Failed(detail),
            )
        }
    };
    entry.status = status;
    match journal.record_tweak(entry) {
        Ok(()) => Step::Result(result),
        Err(error) => Step::JournalFailed { error, wrote: true },
    }
}

/// Aplica los ajustes en lotes de `BATCH_SIZE`, con el mismo esqueleto que la limpieza:
/// móvil correcto, base de crashes, verificador, historial antes de cada orden, lectura del
/// estado real después y post-check tras cada lote.
pub fn apply_tweaks(
    adb: &Adb,
    ctx: &WriteContext,
    journal: &mut Journal,
    session: &str,
    step: StepId,
    tweaks: &[Tweak],
    progress: &mut dyn FnMut(&Progress),
) -> io::Result<TweakOutcome> {
    let serial = ctx.current.serial.as_str();
    if let Some(reason) = check_device(adb, serial) {
        return Ok(stopped(reason));
    }
    if ctx.original.is_some_and(|o| o.serial != serial) {
        return Ok(stopped(StopReason::WrongDevice));
    }
    let Ok(baseline) = adb.shell_read(&["logcat", "-d", "-b", "crash"]) else {
        return Ok(stopped(StopReason::DeviceLost));
    };
    // El verificador mira el estado real del móvil, no la copia `current`.
    let Ok(fresh) = ctx.current.refreshed(adb) else {
        return Ok(stopped(StopReason::DeviceLost));
    };
    let ctx = &WriteContext {
        profile: ctx.profile,
        current: &fresh,
        original: ctx.original,
    };

    let mut results = Vec::new();
    let mut accepted: Vec<&Tweak> = Vec::new();
    for t in tweaks {
        match precheck_tweak(ctx, t, step) {
            Ok(()) => accepted.push(t),
            Err(r) => results.push((t.clone(), TweakResult::Rejected(r))),
        }
    }
    let mut outcome = TweakOutcome {
        results,
        batches: Vec::new(),
        stopped: None,
        last_postcheck: None,
    };
    // Sin copia original no hay nada aceptado (el verificador lo impide).
    let Some(original) = ctx.original else {
        return Ok(outcome);
    };

    let total = accepted.len();
    let n_batches = total.div_ceil(BATCH_SIZE);
    let first_batch = journal.next_batch();
    for (b, chunk) in accepted.chunks(BATCH_SIZE).enumerate() {
        let batch = first_batch + b as u64;
        // `recorded`: hay líneas de este lote en el historial; `wrote`: se mandó alguna orden.
        let (mut recorded, mut wrote) = (false, false);
        for (i, t) in chunk.iter().enumerate() {
            progress(&Progress {
                batch: b + 1,
                batches: n_batches,
                done: b * BATCH_SIZE + i,
                total,
                package: t.label_es(),
            });
            if let Tweak::BackgroundData { package, uid } = t {
                match package_info(adb, package) {
                    Ok(Some(info)) if info.uid == *uid => {}
                    Ok(Some(_)) => {
                        outcome.results.push((
                            (*t).clone(),
                            TweakResult::Failed(
                                "La app se ha reinstalado y tiene otro UID.".into(),
                            ),
                        ));
                        continue;
                    }
                    Ok(None) => {
                        outcome
                            .results
                            .push(((*t).clone(), TweakResult::Rejected(Rejection::NotInstalled)));
                        continue;
                    }
                    Err(AdbError::DeviceLost(_)) => {
                        if recorded {
                            outcome.batches.push(batch);
                        }
                        outcome.stopped = Some(StopReason::DeviceLost);
                        return Ok(outcome);
                    }
                    Err(e) => {
                        outcome
                            .results
                            .push(((*t).clone(), TweakResult::Failed(e.to_string())));
                        continue;
                    }
                }
            }
            let now = match read_state(adb, t) {
                Ok(s) => s,
                Err(AdbError::DeviceLost(_)) => {
                    if recorded {
                        outcome.batches.push(batch);
                    }
                    outcome.stopped = Some(StopReason::DeviceLost);
                    return Ok(outcome);
                }
                Err(e) => {
                    outcome
                        .results
                        .push(((*t).clone(), TweakResult::Failed(e.to_string())));
                    continue;
                }
            };
            if now == t.target() {
                outcome
                    .results
                    .push(((*t).clone(), TweakResult::AlreadyDone));
                continue;
            }
            // Un AppOp sin anotación previa: el valor de ahora es el original.
            let orig = original_state(t, original, journal).unwrap_or(now);
            let mut entry = TweakEntry {
                id: journal.next_id(),
                batch,
                ts: now_rfc3339(),
                session: session.to_string(),
                step,
                tweak: (*t).clone(),
                original: orig,
                status: TweakStatus::Pending,
            };
            match apply_one(adb, journal, &mut entry) {
                Step::Result(r) => {
                    recorded = true;
                    wrote = true;
                    outcome.results.push(((*t).clone(), r));
                }
                Step::Lost => {
                    outcome.batches.push(batch);
                    outcome.stopped = Some(StopReason::DeviceLost);
                    return Ok(outcome);
                }
                Step::JournalFailed { error, wrote: w } => {
                    if recorded || w {
                        outcome.batches.push(batch);
                    }
                    // Lo ya mandado en este lote se comprueba antes de parar.
                    if wrote || w {
                        let (pc, stop) =
                            check_batch(adb, ctx.profile, original, &baseline, journal, batch);
                        outcome.last_postcheck = Some(pc);
                        if stop.is_some() {
                            outcome.stopped = stop;
                            return Ok(outcome);
                        }
                    }
                    outcome.stopped = Some(StopReason::JournalFailed(error.to_string()));
                    return Ok(outcome);
                }
            }
        }
        if recorded {
            outcome.batches.push(batch);
        }
        let (pc, stop) = check_batch(adb, ctx.profile, original, &baseline, journal, batch);
        outcome.last_postcheck = Some(pc);
        if stop.is_some() {
            outcome.stopped = stop;
            return Ok(outcome);
        }
    }
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runner::FakeRunner;
    use crate::session::SessionStore;
    use crate::test_support::{
        devices_ready, fixture_runner, fx, key, vivo_profile, x500_snapshot, PhoneSim, SERIAL,
    };
    use std::path::PathBuf;

    /// Recorte del `dumpsys package` real del Vivo X500 (21 dic).
    const DUMP: &str = "\
Packages:
  Package [com.hamondev.shevery] (68b2d40):
    appId=10425
    pkg=Package{1 com.hamondev.shevery}
    requested permissions:
      android.permission.POST_NOTIFICATIONS
      android.permission.SCHEDULE_EXACT_ALARM: restricted=true
    install permissions:
      android.permission.WRITE_SECURE_SETTINGS: granted=true, userId=0
    User 0: ceDataInode=25400 installed=true hidden=false
      runtime permissions:
        android.permission.POST_NOTIFICATIONS: granted=true, flags=[ USER_SET|USER_SENSITIVE_WHEN_GRANTED]
    User 999: ceDataInode=0 installed=false
      runtime permissions:
        android.permission.POST_NOTIFICATIONS: granted=false, flags=[ USER_SENSITIVE_WHEN_DENIED]

Queries:
    User 0:
";

    #[test]
    fn package_dump_is_parsed_only_for_user_0() {
        let i = parse_package_info(DUMP, "com.hamondev.shevery").unwrap();
        assert_eq!(i.uid, 10425);
        assert!(!i.shared);
        assert_eq!(
            i.requested.iter().map(String::as_str).collect::<Vec<_>>(),
            [
                "android.permission.POST_NOTIFICATIONS",
                "android.permission.SCHEDULE_EXACT_ALARM"
            ]
        );
        assert_eq!(i.notifications, Some((true, false)));
        assert_eq!(parse_package_info(DUMP, "com.hamondev"), None);
        assert_eq!(
            parse_package_info("Unable to find package: a.b", "a.b"),
            None
        );
        let fixed = DUMP.replace("USER_SET|", "SYSTEM_FIXED|");
        assert_eq!(
            parse_package_info(&fixed, "com.hamondev.shevery")
                .unwrap()
                .notifications,
            Some((true, true))
        );
    }

    #[test]
    fn data_saver_lists_are_parsed() {
        let out = "Restrict background whitelisted UIDs: 10123 10425 \n";
        assert_eq!(uid_listed(out, 10425), Some(true));
        assert_eq!(uid_listed(out, 1042), Some(false));
        assert_eq!(
            uid_listed("Restrict background whitelisted UIDs: none\n", 10425),
            Some(false)
        );
        assert_eq!(uid_listed("Unknown command", 10425), None);
    }

    #[test]
    fn uid_mode_is_not_the_package_mode() {
        let op = AppOp::ScheduleExactAlarm;
        let out = "Uid mode: SCHEDULE_EXACT_ALARM: ignore\nNo operations.\nDefault mode: default\n";
        assert_eq!(parse_appop(out, op), Some("default".into()));
        assert_eq!(parse_uid_mode(out, op), Some("ignore"));
        assert_eq!(parse_uid_mode("SCHEDULE_EXACT_ALARM: allow\n", op), None);
        assert_eq!(
            parse_uid_mode("Uid mode: SCHEDULE_EXACT_ALARM: default\n", op),
            None
        );
    }

    #[test]
    fn firewall_answers_are_parsed() {
        assert_eq!(parse_chain3("chain:enabled\n"), Some(true));
        assert_eq!(parse_chain3("chain:disabled"), Some(false));
        assert_eq!(parse_chain3("Unknown command"), None);
        assert_eq!(parse_package_blocked("true\n"), Some(false));
        assert_eq!(parse_package_blocked("false"), Some(true));
        assert_eq!(
            parse_package_blocked("com.android.packageinstaller: deny"),
            Some(true)
        );
        assert_eq!(
            parse_package_blocked("com.android.packageinstaller: allow"),
            Some(false)
        );
        assert_eq!(parse_package_blocked(""), None);
        assert_eq!(parse_package_blocked("Error: unknown"), None);
    }

    #[test]
    fn network_tweaks_have_labels_commands_and_targets() {
        let block = Tweak::NetworkBlock {
            package: "com.android.packageinstaller".into(),
        };
        assert_eq!(
            block.command().argv(),
            [
                "cmd",
                "connectivity",
                "set-package-networking-enabled",
                "false",
                "com.android.packageinstaller"
            ]
        );
        assert_eq!(block.target(), TweakState::Network { blocked: true });
        assert!(block.label_es().contains("sin internet"));
        assert_eq!(
            Tweak::Firewall.command().argv(),
            ["cmd", "connectivity", "set-chain3-enabled", "true"]
        );
        assert_eq!(
            serde_json::to_value(&Tweak::Firewall).unwrap(),
            serde_json::json!({"kind": "firewall"})
        );
    }

    struct Env {
        profile: crate::profiles::Profile,
        snap: Snapshot,
        sim: PhoneSim,
        store: SessionStore,
        _dir: tempfile::TempDir,
    }

    impl Env {
        fn x500() -> Env {
            let base: FakeRunner =
                fixture_runner("x500", "vivo-originos7", &fx("getprop.txt"), true, &[]);
            base.on_ok(&key("pidof com.android.systemui"), "1234\n");
            base.on_ok(
                &format!("adb -s {SERIAL} devices -l"),
                &devices_ready(SERIAL),
            );
            let snap = x500_snapshot();
            let sim = PhoneSim::new(base, SERIAL, &snap.packages);
            let dir = tempfile::tempdir().unwrap();
            Env {
                profile: vivo_profile(),
                snap,
                sim,
                store: SessionStore::new(dir.path().to_path_buf()),
                _dir: dir,
            }
        }

        fn journal(&self) -> Journal {
            Journal::open(&self.store, SERIAL).unwrap()
        }

        fn apply(&self, step: StepId, tweaks: &[Tweak]) -> TweakOutcome {
            let adb = Adb::new(&self.sim, PathBuf::from("adb")).with_serial(SERIAL.to_string());
            let ctx = WriteContext {
                profile: &self.profile,
                current: &self.snap,
                original: Some(&self.snap),
            };
            let mut journal = self.journal();
            apply_tweaks(
                &adb,
                &ctx,
                &mut journal,
                "20261214-160000",
                step,
                tweaks,
                &mut |_| {},
            )
            .unwrap()
        }

        /// Comprobaciones hechas: cada una lee `logcat`, y la primera lectura es la base.
        fn postchecks(&self) -> usize {
            let n = self
                .sim
                .calls()
                .iter()
                .filter(|c| c.ends_with("shell logcat -d -b crash"))
                .count();
            n.saturating_sub(1)
        }
    }

    fn flags(env: &Env) -> Vec<Tweak> {
        env.profile
            .settings
            .installer_bypass_flags
            .iter()
            .map(|f| Tweak::Setting {
                namespace: f.namespace,
                key: f.key.clone(),
                value: f.target_value.clone(),
            })
            .collect()
    }

    fn appop(pkg: &str, mode: AppOpMode) -> Tweak {
        Tweak::AppOp {
            package: pkg.into(),
            op: AppOp::RunInBackground,
            mode,
        }
    }

    #[test]
    fn applies_setting_and_journals_original() {
        let env = Env::x500();
        let tweaks = flags(&env);
        assert_eq!(tweaks.len(), 3);
        let out = env.apply(StepId::InstallerBypass, &tweaks);
        assert_eq!(out.stopped, None);
        assert!(out.results.iter().all(|(_, r)| *r == TweakResult::Applied));
        assert_eq!(out.results.len(), 3);
        assert_eq!(
            env.sim.writes(),
            vec![
                "settings put global package_verifier_enable 0",
                "settings put global verifier_verify_adb_installs 0",
                "settings put secure package_verifier_user_consent -1",
            ]
        );
        let entries = env.journal().tweaks();
        assert_eq!(entries.len(), 3);
        for (e, t) in entries.iter().zip(&tweaks) {
            // La copia real dice `null` para los tres.
            assert_eq!(e.original, TweakState::Setting(SettingValue::Absent));
            assert_eq!(&e.tweak, t);
            assert_eq!(e.status, TweakStatus::Done);
            assert_eq!(e.step, StepId::InstallerBypass);
        }
        assert_eq!(out.batches, vec![entries[0].batch]);
        assert_eq!(env.postchecks(), 1);
        assert!(out.last_postcheck.is_some_and(|p| p.ok()));
    }

    #[test]
    fn already_done_writes_nothing() {
        let env = Env::x500();
        env.sim
            .set_setting("global", "package_verifier_enable", Some("0"));
        let t = Tweak::Setting {
            namespace: Namespace::Global,
            key: "package_verifier_enable".into(),
            value: "0".into(),
        };
        let out = env.apply(StepId::InstallerBypass, std::slice::from_ref(&t));
        assert_eq!(out.results, vec![(t, TweakResult::AlreadyDone)]);
        assert!(env.sim.writes().is_empty());
        assert!(env.journal().tweaks().is_empty());
    }

    #[test]
    fn rejected_tweak_is_never_written() {
        let env = Env::x500();
        let bad = Tweak::Setting {
            namespace: Namespace::Global,
            key: "package_verifier_enable".into(),
            value: "2".into(),
        };
        let out = env.apply(StepId::InstallerBypass, std::slice::from_ref(&bad));
        assert_eq!(
            out.results,
            vec![(bad, TweakResult::Rejected(Rejection::SettingNotInProfile))]
        );
        assert!(env.sim.writes().is_empty());
        assert!(env.journal().tweaks().is_empty());
    }

    #[test]
    fn appop_original_is_read_once() {
        let env = Env::x500();
        let t = appop("com.vivo.epm", AppOpMode::Ignore);
        let out = env.apply(StepId::Debloat, std::slice::from_ref(&t));
        assert_eq!(out.results[0].1, TweakResult::Applied);
        let first = env.journal().tweaks();
        assert_eq!(
            first[0].original,
            TweakState::AppOp {
                mode: "default".into()
            }
        );
        // Se cambia a mano en el móvil y se repite el paso.
        env.sim
            .set_appop("com.vivo.epm", "RUN_IN_BACKGROUND", "allow");
        let out = env.apply(StepId::Debloat, std::slice::from_ref(&t));
        assert_eq!(out.results[0].1, TweakResult::Applied);
        let all = env.journal().tweaks();
        assert_eq!(all.len(), 2);
        assert_eq!(
            all[1].original,
            TweakState::AppOp {
                mode: "default".into()
            }
        );
    }

    #[test]
    fn appop_original_without_history_is_the_live_value() {
        let env = Env::x500();
        env.sim
            .set_appop("com.vivo.epm", "RUN_IN_BACKGROUND", "allow");
        let t = appop("com.vivo.epm", AppOpMode::Ignore);
        env.apply(StepId::Debloat, std::slice::from_ref(&t));
        assert_eq!(
            env.journal().tweaks()[0].original,
            TweakState::AppOp {
                mode: "allow".into()
            }
        );
    }

    #[test]
    fn lost_mid_batch_leaves_pending() {
        let env = Env::x500();
        // La segunda orden llega, pero la lectura de después ya no.
        env.sim.lose_after_writes(2);
        let out = env.apply(StepId::InstallerBypass, &flags(&env));
        assert_eq!(out.stopped, Some(StopReason::DeviceLost));
        let entries = env.journal().tweaks();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].status, TweakStatus::Done);
        assert_eq!(entries[1].status, TweakStatus::Pending);
        assert_eq!(out.batches, vec![entries[1].batch]);
        // El tercero ni se intenta.
        assert_eq!(env.sim.writes().len(), 2);
    }

    #[test]
    fn lost_right_after_the_first_write_leaves_it_pending() {
        let env = Env::x500();
        env.sim.lose_after_writes(1);
        let out = env.apply(StepId::InstallerBypass, &flags(&env));
        assert_eq!(out.stopped, Some(StopReason::DeviceLost));
        let entries = env.journal().tweaks();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].status, TweakStatus::Pending);
        assert!(out.results.is_empty());
    }

    #[test]
    fn unverified_change_is_failed() {
        let env = Env::x500();
        env.sim
            .swallow_write("settings put global package_verifier_enable 0");
        let t = flags(&env).remove(0);
        let out = env.apply(StepId::InstallerBypass, std::slice::from_ref(&t));
        assert!(matches!(out.results[0].1, TweakResult::Failed(_)));
        assert!(matches!(
            env.journal().tweaks()[0].status,
            TweakStatus::Failed { .. }
        ));
    }

    #[test]
    fn doze_and_ime_are_applied_and_restorable() {
        let env = Env::x500();
        // Doze: el original sale de la copia (la lista de Doze del Vivo no trae el paquete).
        let doze = Tweak::DozeAllow {
            package: "com.rosan.installer.x.revived".into(),
        };
        let out = env.apply(StepId::Notifications, std::slice::from_ref(&doze));
        assert_eq!(out.results[0].1, TweakResult::Applied);
        assert_eq!(
            env.sim.writes(),
            vec!["dumpsys deviceidle whitelist +com.rosan.installer.x.revived"]
        );
        assert_eq!(
            env.journal().tweaks()[0].original,
            TweakState::Doze { whitelisted: false }
        );
    }

    #[test]
    fn gboard_is_enabled_then_set_as_default() {
        let mut env = Env::x500();
        // Gboard ya instalado (en el paso 4 se acaba de instalar).
        let pkg = "com.google.android.inputmethod.latin";
        env.snap.packages.all.insert(pkg.into());
        env.sim.set_state(
            pkg,
            crate::adb::PackageState {
                installed: true,
                disabled: false,
            },
        );
        let id = format!("{pkg}/com.android.inputmethod.latin.LatinIME");
        let tweaks = [
            Tweak::EnableIme { id: id.clone() },
            Tweak::DefaultIme { id: id.clone() },
        ];
        let out = env.apply(StepId::InstallApps, &tweaks);
        assert_eq!(out.stopped, None);
        assert!(out.results.iter().all(|(_, r)| *r == TweakResult::Applied));
        assert_eq!(
            env.sim.writes(),
            vec![format!("ime enable '{id}'"), format!("ime set '{id}'")]
        );
        let entries = env.journal().tweaks();
        assert_eq!(entries[0].original, TweakState::Ime { enabled: false });
        assert_eq!(
            entries[1].original,
            TweakState::DefaultIme {
                id: Some("com.vivo.ai.ime.nex/com.vivo.ai.ime.main.IMEService".into())
            }
        );
    }

    #[test]
    fn original_state_from_snapshot() {
        let env = Env::x500();
        let j = env.journal();
        let ime = "com.vivo.ai.ime.nex/com.vivo.ai.ime.main.IMEService";
        assert_eq!(
            original_state(&Tweak::EnableIme { id: ime.into() }, &env.snap, &j),
            Some(TweakState::Ime { enabled: true })
        );
        assert_eq!(
            original_state(
                &Tweak::DefaultIme {
                    id: "x.y/.Z".into()
                },
                &env.snap,
                &j
            ),
            Some(TweakState::DefaultIme {
                id: Some(ime.into())
            })
        );
        assert_eq!(
            original_state(
                &Tweak::DozeAllow {
                    package: "com.google.android.gms".into()
                },
                &env.snap,
                &j
            ),
            Some(TweakState::Doze { whitelisted: true })
        );
        assert_eq!(
            original_state(&appop("com.vivo.epm", AppOpMode::Ignore), &env.snap, &j),
            None
        );
    }

    #[test]
    fn parses_appops_output() {
        let op = AppOp::RunInBackground;
        assert_eq!(
            parse_appop("RUN_IN_BACKGROUND: allow; time=+3d1h ago\n", op),
            Some("allow".into())
        );
        assert_eq!(
            parse_appop("RUN_IN_BACKGROUND: ignore; rejectTime=+1m\n", op),
            Some("ignore".into())
        );
        assert_eq!(parse_appop("No operations.\n", op), Some("default".into()));
        assert_eq!(parse_appop("Error: unknown\n", op), None);
        // Android 17 (Vivo X500, 18 dic): sin modo guardado dice también el de por defecto.
        let out = "No operations.\r\nDefault mode: allow\r\n";
        assert_eq!(parse_appop(out, op), Some("default".into()));
        assert_eq!(appop_default_mode(out), Some("allow"));
        assert_eq!(appop_default_mode("No operations.\n"), None);
    }

    #[cfg(not(feature = "testers"))]
    #[test]
    fn apply_tweaks_rejects_background_data_with_stale_uid() {
        let env = Env::x500();
        let pkg = "com.whatsapp";
        env.sim.set_state(
            pkg,
            crate::adb::PackageState {
                installed: true,
                disabled: false,
            },
        );
        env.sim.set_info(pkg, 10999, &[], false);
        let stale = Tweak::BackgroundData {
            package: pkg.into(),
            uid: 10111,
        };
        let out = env.apply(StepId::Notifications, std::slice::from_ref(&stale));
        assert_eq!(out.results.len(), 1);
        assert!(
            matches!(&out.results[0].1, TweakResult::Failed(m) if m.contains("UID")),
            "{:?}",
            out.results
        );
        assert!(
            env.sim.writes().is_empty(),
            "no debe ejecutar netpolicy con un UID obsoleto: {:?}",
            env.sim.writes()
        );
    }
}
