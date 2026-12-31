//! Comandos de Tauri que exponen el núcleo a la interfaz.
//!
//! Cada comando es `async`, devuelve `Result<T, String>` (mensajes en español) y ejecuta su
//! cuerpo bloqueante en `spawn_blocking`. Las funciones de conversión a DTO son puras y
//! están probadas abajo.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, TryLockError};

use globbie_core::adb::{Adb, AdbError, AdbVersion};
use globbie_core::autostart::{read_autostart, AutostartState};
use globbie_core::bypass::{
    self as byp, bypass_gate, plan_bypass, BypassOutcome, BypassPlan, Gate,
};
use globbie_core::catalog::{parse_catalog, Catalog};
use globbie_core::debloat::{
    self, plan_debloat, ApplyOutcome, DebloatError, DebloatPlan, ItemResult, ItemStatus, Progress,
    PromptState, StopReason,
};
use globbie_core::device::{connection_state_identified, ConnectionState};
use globbie_core::edition::Edition;
use globbie_core::install_apps::{
    self as inst, plan_install, AppSource, DroppedOutcome, InstallCheck, InstallOutcome,
    InstallPlan, InstallProgress as AppInstallProgress, InstallResult, KeyboardChoice,
};
use globbie_core::journal::{ChangeEntry, Journal, TweakEntry};
use globbie_core::notifications::{
    self as notif, notifications_gate, plan_notifications, ManualRules, NotifPlan,
};
use globbie_core::ota::{apply_ota, ota_recheck, OtaApplyOutcome, OtaRecheck, OtaSelection};
use globbie_core::phone_info::{
    phone_info as core_phone_info, read_battery_status, read_live, BatteryStatus, InfoSection,
};
use globbie_core::profiles::{
    load_guide, profile_for, GuideDto, MatchResult, OpenOnPhone, Profile, ProfileError,
};
use globbie_core::progress::{
    load_progress, open_on_phone, run_check, save_progress, DeviceProgress, StepMark,
};
use globbie_core::redact::{export_redacted_zip, PublicNames};
use globbie_core::report::{self, FinalReport};
use globbie_core::restore::{self, restorable, restorable_tweaks, RestoreOutcome, RestoreTarget};
use globbie_core::safety::{Action, PostCheck, WriteContext};
use globbie_core::safety_labels::{self, SafetyLabels};
use globbie_core::session::SessionStore;
use globbie_core::session::StepId;
use globbie_core::settings::{AppSettings, Level, Preferences};
use globbie_core::snapshot::{
    capture_snapshot_with_progress, diff_snapshots, latest_snapshot, load_original,
    previous_snapshot, quick_snapshot_with_progress, save_snapshot, BackupProgress, Snapshot,
    SnapshotDiff, SnapshotError, SnapshotSummary,
};
use globbie_core::toolchain::{
    discover, evaluate, fetch_index, index_for_install, install_platform_tools as core_install,
    license_sha256, stop_foreign_servers, update_target, AdbCandidate, AdbSource, DiscoverEnv,
    ToolchainState,
};
use globbie_core::tweaks::TweakOutcome;
use globbie_core::wireless::{
    connect_wireless, hardware_map, pair_and_connect, read_serialno, reconnect, ConnectRequest,
    PairRequest, WirelessError,
};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use time::OffsetDateTime;

use crate::state::{AppState, LastWireless, SessionSlot, UadList};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CandidateDto {
    pub path: String,
    pub source: &'static str,
    pub version: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ToolchainStatusDto {
    pub state: &'static str,
    pub current: Option<CandidateDto>,
    pub latest: Option<String>,
    pub candidates: Vec<CandidateDto>,
    pub license_text: Option<String>,
    pub license_sha256: Option<String>,
    pub license_accepted: bool,
}

#[derive(Serialize, Clone)]
struct InstallProgress {
    downloaded: u64,
    total: Option<u64>,
}

#[derive(Serialize, Clone)]
struct ReportProgress {
    done: usize,
    total: usize,
    stage: &'static str,
}

pub fn source_str(s: AdbSource) -> &'static str {
    match s {
        AdbSource::Globbie => "globbie",
        AdbSource::LooseFolder => "loose_folder",
        AdbSource::AndroidStudio => "android_studio",
        AdbSource::Path => "path",
    }
}

pub fn candidate_dto(c: &AdbCandidate) -> CandidateDto {
    CandidateDto {
        path: c.exe.display().to_string(),
        source: source_str(c.source),
        version: c.version.map(|v| v.to_string()),
    }
}

/// El candidato que `evaluate` considera el mejor, si hay alguno utilizable.
fn best_of(state: &ToolchainState) -> Option<&AdbCandidate> {
    match state {
        ToolchainState::Missing => None,
        ToolchainState::Outdated { current, .. } => Some(current),
        ToolchainState::UpToDate(c) | ToolchainState::LatestUnknown(c) => Some(c),
    }
}

/// `latest` es `None` cuando la última versión es desconocida (índice caído).
pub fn toolchain_dto(
    state: &ToolchainState,
    candidates: &[AdbCandidate],
    latest: Option<AdbVersion>,
    license_text: Option<String>,
    accepted_sha: Option<&str>,
) -> ToolchainStatusDto {
    let name = match state {
        ToolchainState::Missing => "missing",
        ToolchainState::Outdated { .. } => "outdated",
        ToolchainState::UpToDate(_) => "up_to_date",
        ToolchainState::LatestUnknown(_) => "latest_unknown",
    };
    let sha = license_text.as_deref().map(license_sha256);
    let license_accepted = matches!((&sha, accepted_sha), (Some(a), Some(b)) if a == b);
    ToolchainStatusDto {
        state: name,
        current: best_of(state).map(candidate_dto),
        latest: latest.map(|v| v.to_string()),
        candidates: candidates.iter().map(candidate_dto).collect(),
        license_text,
        license_sha256: sha,
        license_accepted,
    }
}

/// Qué hace `install_platform_tools` según el estado del adb del PC.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolchainPlan {
    /// El adb que hay ya sirve: no se pide la licencia ni se descarga nada.
    UseExisting(AdbCandidate),
    /// Falta adb o está anticuado, y la licencia vigente está aceptada.
    Download,
    /// No se puede seguir; el texto es para el usuario.
    Refuse(String),
}

/// Decide sin efectos: la licencia solo se exige en la rama que descarga, y con la última
/// versión desconocida (índice caído, sin suma de comprobación) nunca se descarga.
pub fn toolchain_plan(
    state: &ToolchainState,
    license_text: Option<&str>,
    accepted_sha: Option<&str>,
) -> ToolchainPlan {
    match state {
        ToolchainState::UpToDate(c) => ToolchainPlan::UseExisting(c.clone()),
        ToolchainState::LatestUnknown(c) if c.version.is_some() => {
            ToolchainPlan::UseExisting(c.clone())
        }
        ToolchainState::LatestUnknown(_) => ToolchainPlan::Refuse(
            "No se pudo saber cuál es la última versión y no hay ningún adb que usar; inténtalo más tarde.".into(),
        ),
        ToolchainState::Missing | ToolchainState::Outdated { .. } => {
            let Some(text) = license_text else {
                return ToolchainPlan::Refuse(
                    "No se pudo obtener la licencia del SDK; inténtalo más tarde".into(),
                );
            };
            if accepted_sha != Some(license_sha256(text).as_str()) {
                return ToolchainPlan::Refuse(
                    "Antes de descargar hay que aceptar la licencia del SDK de Android.".into(),
                );
            }
            ToolchainPlan::Download
        }
    }
}

// Los textos de DeviceLost y `NOT_READY_ERROR` los reconoce la interfaz (DEVICE_LOST_PREFIX y
// NOT_READY_ERROR en ui/src/api.ts): deben mantenerse sincronizados. Lo comprueba
// `backup_errors_match_the_ui_contract`.
const NOT_READY_ERROR: &str = "Conecta el móvil antes de hacer la copia";
const DEVICE_LOST_PREFIX: &str = "Se perdió la conexión con el móvil";

fn snapshot_error_es(e: SnapshotError) -> String {
    match e {
        SnapshotError::DeviceLost(_) => format!("{DEVICE_LOST_PREFIX} durante la copia; no se guardó nada. Vuelve a conectarlo y repite la copia."),
        SnapshotError::Adb(e) => format!("No se pudo leer el móvil: {e}. No se guardó nada."),
        SnapshotError::Empty(_) => "El móvil no devolvió datos; no se guardó nada. Repite la copia.".into(),
    }
}

// ---- Utilidades -------------------------------------------------------------------

async fn blocking<T, F>(app: &AppHandle, f: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce(&AppHandle) -> Result<T, String> + Send + 'static,
{
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || f(&app))
        .await
        .map_err(|e| format!("Error interno: {e}"))?
}

fn discover_env(st: &AppState) -> DiscoverEnv {
    let mut env = DiscoverEnv::from_system();
    env.globbie_root = st.data_root.clone();
    env
}

fn has_usable_adb(candidates: &[AdbCandidate]) -> bool {
    candidates.iter().any(|c| c.version.is_some())
}

fn latest_known(v: AdbVersion) -> Option<AdbVersion> {
    (v != AdbVersion {
        major: 0,
        minor: 0,
        micro: 0,
    })
    .then_some(v)
}

fn current_state(st: &AppState) -> Result<ConnectionState, String> {
    let Some(exe) = st.adb_exe.lock().unwrap().clone() else {
        return Ok(ConnectionState::NoDevice);
    };
    let adb = Adb::new(&*st.runner, exe);
    let entries = adb
        .devices()
        .map_err(|e| format!("No se pudo consultar adb: {e}"))?;
    let hardware = hardware_map(&adb, &entries);
    Ok(connection_state_identified(&entries, &hardware))
}

fn adb_or_wireless(st: &AppState) -> Result<Adb<'_>, WirelessError> {
    let Some(exe) = st.adb_exe.lock().unwrap().clone() else {
        return Err(WirelessError::NoAdb);
    };
    Ok(Adb::new(&*st.runner, exe))
}

fn remember_wireless(st: &AppState, pair_address: &str, connect_address: Option<String>) {
    *st.last_wireless.lock().unwrap() = Some(LastWireless {
        pair_address: pair_address.trim().to_string(),
        connect_address,
    });
}

// ---- Comandos ---------------------------------------------------------------------

/// Edición de este programa. En la de testers la interfaz solo enseña los pasos 1 a 3; el núcleo
/// ya rechaza por su cuenta toda orden que cambie el móvil.
#[tauri::command]
pub fn app_edition() -> Edition {
    Edition::CURRENT
}

#[tauri::command]
pub async fn get_settings(app: AppHandle) -> Result<AppSettings, String> {
    blocking(&app, |app| {
        let st = app.state::<AppState>();
        Ok(AppSettings::load(&st.store.settings_path()))
    })
    .await
}

#[tauri::command]
pub async fn set_level(app: AppHandle, level: Level) -> Result<(), String> {
    blocking(&app, move |app| {
        let st = app.state::<AppState>();
        let _guard = st.settings_lock.lock().unwrap_or_else(|p| p.into_inner());
        let path = st.store.settings_path();
        let mut s = AppSettings::load(&path);
        s.level = level;
        s.save(&path)
            .map_err(|e| format!("No se pudieron guardar los ajustes: {e}"))
    })
    .await
}

/// Tema, idioma, tipo y tamaño de letra de «Ajustes». No toca el nivel ni la licencia.
#[tauri::command]
pub async fn set_preferences(app: AppHandle, preferences: Preferences) -> Result<(), String> {
    blocking(&app, move |app| {
        let st = app.state::<AppState>();
        let _guard = st.settings_lock.lock().unwrap_or_else(|p| p.into_inner());
        let path = st.store.settings_path();
        let mut s = AppSettings::load(&path);
        s.set_preferences(preferences);
        s.save(&path)
            .map_err(|e| format!("No se pudieron guardar los ajustes: {e}"))
    })
    .await
}

#[tauri::command]
pub async fn toolchain_status(app: AppHandle) -> Result<ToolchainStatusDto, String> {
    blocking(&app, |app| {
        let st = app.state::<AppState>();
        st.runner.set_step(StepId::PreparePc);
        let candidates = discover(&discover_env(&st), &*st.runner);
        let index = fetch_index(&st.http, has_usable_adb(&candidates));
        *st.sdk_index.lock().unwrap() = Some(index.clone());
        let latest = latest_known(index.release.version);
        let state = evaluate(&candidates, latest.as_ref());
        if let Some(c) = best_of(&state) {
            *st.adb_exe.lock().unwrap() = Some(c.exe.clone());
        }
        let settings = AppSettings::load(&st.store.settings_path());
        Ok(toolchain_dto(
            &state,
            &candidates,
            latest,
            index.license_text,
            settings.sdk_license_sha256.as_deref(),
        ))
    })
    .await
}

#[tauri::command]
pub async fn accept_sdk_license(app: AppHandle, sha256: String) -> Result<(), String> {
    blocking(&app, move |app| {
        let st = app.state::<AppState>();
        let _guard = st.settings_lock.lock().unwrap_or_else(|p| p.into_inner());
        let path = st.store.settings_path();
        let mut s = AppSettings::load(&path);
        s.sdk_license_sha256 = Some(sha256);
        s.save(&path)
            .map_err(|e| format!("No se pudieron guardar los ajustes: {e}"))
    })
    .await
}

#[tauri::command]
pub async fn install_platform_tools(app: AppHandle) -> Result<CandidateDto, String> {
    blocking(&app, install_blocking).await
}

fn install_blocking(app: &AppHandle) -> Result<CandidateDto, String> {
    let st = app.state::<AppState>();
    let _toolchain = match st.toolchain_lock.try_lock() {
        Ok(g) => g,
        Err(std::sync::TryLockError::Poisoned(p)) => p.into_inner(),
        Err(std::sync::TryLockError::WouldBlock) => {
            return Err(
                "Ya se están instalando las herramientas de Android. Espera a que termine.".into(),
            );
        }
    };
    st.runner.set_step(StepId::PreparePc);
    let env = discover_env(&st);
    let candidates = discover(&env, &*st.runner);
    let checked = st.sdk_index.lock().unwrap().clone();
    let index = index_for_install(&st.http, checked, has_usable_adb(&candidates));
    let latest = latest_known(index.release.version);
    let state = evaluate(&candidates, latest.as_ref());
    let settings = AppSettings::load(&st.store.settings_path());

    let chosen = match toolchain_plan(
        &state,
        index.license_text.as_deref(),
        settings.sdk_license_sha256.as_deref(),
    ) {
        ToolchainPlan::Refuse(msg) => return Err(msg),
        ToolchainPlan::UseExisting(c) => {
            stop_foreign_servers(&*st.runner, &c, &candidates);
            c
        }
        ToolchainPlan::Download => {
            // Los servidores en marcha bloquean los archivos del adb que se va a sustituir.
            for c in &candidates {
                let _ = Adb::new(&*st.runner, c.exe.clone()).kill_server();
            }
            let target = match best_of(&state) {
                Some(best) => update_target(best, &st.store.platform_tools_dir()),
                None => st.store.platform_tools_dir(),
            };
            let mut progress = |downloaded: u64, total: Option<u64>| {
                let _ = app.emit("install-progress", InstallProgress { downloaded, total });
            };
            let installed = core_install(
                &st.http,
                &*st.runner,
                &index.release,
                &target,
                &st.store.work_dir(),
                &mut progress,
            )
            .map_err(|e| format!("No se pudo instalar platform-tools: {e}"))?;
            let all = discover(&env, &*st.runner);
            let chosen = all
                .iter()
                .find(|c| c.exe == installed.exe)
                .cloned()
                .unwrap_or(installed);
            stop_foreign_servers(&*st.runner, &chosen, &all);
            chosen
        }
    };
    *st.adb_exe.lock().unwrap() = Some(chosen.exe.clone());
    Ok(candidate_dto(&chosen))
}

#[tauri::command]
pub async fn device_state(app: AppHandle) -> Result<ConnectionState, String> {
    blocking(&app, |app| {
        let st = app.state::<AppState>();
        // Si ya hay un móvil en sesión, el sondeo en segundo plano no pisa el paso activo.
        if crate::state::lock(&st.session).serial.is_none() {
            st.runner.set_step(StepId::Connect);
        }
        let state = current_state(&st)?;
        if let ConnectionState::Ready { transport, .. } = &state {
            st.ensure_session(&state)?;
            // La especificación pide guardar en la sesión que la conexión es inalámbrica.
            // Queda en `sessions/<serial>/<sesión>/connection.json`.
            save_connection_kind(&st, *transport);
        }
        Ok(state)
    })
    .await
}

fn save_connection_kind(st: &AppState, transport: globbie_core::adb::Transport) {
    let slot = crate::state::lock(&st.session);
    if let Some(dir) = slot.dir.as_ref() {
        let wireless = matches!(transport, globbie_core::adb::Transport::Tcp);
        #[derive(serde::Serialize)]
        struct ConnectionKind {
            wireless: bool,
            transport: &'static str,
        }
        let _ = dir.write_json(
            "connection.json",
            &ConnectionKind {
                wireless,
                transport: if wireless { "tcp" } else { "usb" },
            },
        );
    }
}

/// Abre la sesión del móvil recién conectado. Sin saber cuál es no se abre: se pide el cable.
fn open_wireless_session(st: &AppState, state: &ConnectionState) -> Result<(), WirelessError> {
    if state.phone_serial().is_none() {
        return Err(WirelessError::UnknownPhone);
    }
    st.ensure_session(state)
        .map_err(|_| WirelessError::Unreachable)
}

/// Empareja por código de Depuración inalámbrica y conecta. No usa código QR.
/// Vale también en Testers: no escribe apps ni ajustes.
#[tauri::command]
pub async fn wireless_pair(
    app: AppHandle,
    address: String,
    code: String,
) -> Result<ConnectionState, WirelessError> {
    blocking_wireless(&app, move |app| {
        let st = app.state::<AppState>();
        st.runner.set_step(StepId::Connect);
        let adb = adb_or_wireless(&st)?;
        let req = PairRequest {
            address: address.clone(),
            code,
        };
        match pair_and_connect(&adb, &req) {
            Ok(state) => {
                remember_wireless(&st, &address, None);
                if let ConnectionState::Ready { transport, .. } = &state {
                    open_wireless_session(&st, &state)?;
                    save_connection_kind(&st, *transport);
                }
                Ok(state)
            }
            Err(WirelessError::PairedNotConnected) => {
                remember_wireless(&st, &address, None);
                Err(WirelessError::PairedNotConnected)
            }
            Err(e) => Err(e),
        }
    })
    .await
}

/// Conecta con la dirección de la pantalla principal de Depuración inalámbrica.
#[tauri::command]
pub async fn wireless_connect(
    app: AppHandle,
    address: String,
) -> Result<ConnectionState, WirelessError> {
    blocking_wireless(&app, move |app| {
        let st = app.state::<AppState>();
        st.runner.set_step(StepId::Connect);
        let adb = adb_or_wireless(&st)?;
        let state = connect_wireless(
            &adb,
            &ConnectRequest {
                address: address.clone(),
            },
        )?;
        let pair = st
            .last_wireless
            .lock()
            .unwrap()
            .as_ref()
            .map(|s| s.pair_address.clone())
            .unwrap_or_else(|| address.clone());
        remember_wireless(&st, &pair, Some(address));
        if let ConnectionState::Ready { transport, .. } = &state {
            open_wireless_session(&st, &state)?;
            save_connection_kind(&st, *transport);
        }
        Ok(state)
    })
    .await
}

/// Vuelve a conectar un móvil ya emparejado, sin pedir el código.
#[tauri::command]
pub async fn wireless_reconnect(
    app: AppHandle,
    address: Option<String>,
) -> Result<ConnectionState, WirelessError> {
    blocking_wireless(&app, move |app| {
        let st = app.state::<AppState>();
        st.runner.set_step(StepId::Connect);
        let adb = adb_or_wireless(&st)?;
        let saved = st.last_wireless.lock().unwrap().clone();
        let address = address.filter(|h| !h.trim().is_empty()).or_else(|| {
            saved.as_ref().and_then(|s| {
                s.connect_address
                    .clone()
                    .or_else(|| Some(s.pair_address.clone()))
            })
        });
        let state = reconnect(&adb, address.as_deref())?;
        if let ConnectionState::Ready { transport, .. } = &state {
            open_wireless_session(&st, &state)?;
            save_connection_kind(&st, *transport);
        }
        Ok(state)
    })
    .await
}

async fn blocking_wireless<T, F>(app: &AppHandle, f: F) -> Result<T, WirelessError>
where
    T: Send + 'static,
    F: FnOnce(&AppHandle) -> Result<T, WirelessError> + Send + 'static,
{
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || f(&app))
        .await
        .map_err(|_| WirelessError::Unreachable)?
}

/// Lee el porcentaje y estado de carga de la batería del móvil conectado (solo lectura).
#[tauri::command]
pub async fn battery_status(app: AppHandle) -> Result<Option<BatteryStatus>, String> {
    blocking(&app, |app| {
        let st = app.state::<AppState>();
        let ConnectionState::Ready { serial, .. } = current_state(&st)? else {
            return Ok(None);
        };
        let Some(exe) = st.adb_exe.lock().unwrap().clone() else {
            return Ok(None);
        };
        let adb = Adb::new(&*st.runner, exe).with_serial(serial);
        read_battery_status(&adb).map_err(|e| format!("No se pudo leer la batería: {e}"))
    })
    .await
}

#[tauri::command]
pub async fn capture_backup(app: AppHandle) -> Result<SnapshotSummary, String> {
    blocking(&app, |app| {
        backup_blocking(app, false).map(|(summary, _)| summary)
    })
    .await
}

/// Copia anterior de este móvil en el PC: fecha de la más reciente, o `None` si nunca se copió.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PreviousBackup {
    pub captured_at: String,
}

#[tauri::command]
pub async fn previous_backup(app: AppHandle) -> Result<Option<PreviousBackup>, String> {
    blocking(&app, |app| {
        let st = app.state::<AppState>();
        let Some((serial, _)) = session_info(&st) else {
            return Ok(None);
        };
        Ok(latest_snapshot(&st.store, &serial)
            .map_err(|e| format!("No se pudo leer la copia anterior: {e}"))?
            .map(|s| PreviousBackup {
                captured_at: s.captured_at,
            }))
    })
    .await
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct QuickBackup {
    pub summary: SnapshotSummary,
    pub diff: SnapshotDiff,
}

/// Lectura rápida en lugar de la copia completa: compara con la copia anterior y guarda solo
/// lo que se vuelve a leer. La copia original sigue siendo la referencia para restaurar.
#[tauri::command]
pub async fn quick_backup(app: AppHandle) -> Result<QuickBackup, String> {
    blocking(&app, |app| {
        let (summary, diff) = backup_blocking(app, true)?;
        Ok(QuickBackup {
            summary,
            diff: diff.ok_or(NO_PREVIOUS_BACKUP_ERROR)?,
        })
    })
    .await
}

const NO_PREVIOUS_BACKUP_ERROR: &str = "No hay copia anterior de este móvil: haz la copia completa";

fn backup_blocking(
    app: &AppHandle,
    quick: bool,
) -> Result<(SnapshotSummary, Option<SnapshotDiff>), String> {
    let st = app.state::<AppState>();
    st.runner.set_step(StepId::Backup);
    let state = current_state(&st)?;
    if !state.gate_open() {
        return Err(NOT_READY_ERROR.into());
    }
    st.ensure_session(&state)?;
    let serial = phone_serial(&st)?;
    let adb = adb_for(&st, &serial)?;
    let now = OffsetDateTime::now_utc();
    let emit_progress = |p: BackupProgress| {
        let _ = app.emit("backup-progress", p);
    };
    let (snap, diff) = if quick {
        let base = latest_snapshot(&st.store, &serial)
            .map_err(|e| format!("No se pudo leer la copia anterior: {e}"))?
            .ok_or(NO_PREVIOUS_BACKUP_ERROR)?;
        let snap = quick_snapshot_with_progress(&adb, &base, &st.profiles, now, emit_progress)
            .map_err(snapshot_error_es)?;
        let diff = diff_snapshots(&base, &snap);
        (snap, Some(diff))
    } else {
        let snap = capture_snapshot_with_progress(&adb, &serial, &st.profiles, now, emit_progress)
            .map_err(snapshot_error_es)?;
        (snap, None)
    };
    let total = if quick { 5 } else { 6 };
    let _ = app.emit(
        "backup-progress",
        BackupProgress {
            done: total,
            total,
            stage: "saving",
        },
    );
    // El bloqueo se toma después de capturar: el sink también lo usa al registrar órdenes.
    {
        let slot = st.session.lock().unwrap();
        let dir = slot.dir.as_ref().ok_or("No hay sesión abierta")?;
        save_snapshot(&st.store, dir, &snap)
            .map_err(|e| format!("No se pudo guardar la copia: {e}"))?;
    }
    let summary = snap.summary(&st.profiles);
    *st.snapshot.lock().unwrap() = Some(snap);
    Ok((summary, diff))
}

/// Solo lectura: cruza el historial de este móvil con el estado actual (apps y ajustes).
#[tauri::command]
pub async fn ota_recheck_cmd(app: AppHandle) -> Result<OtaRecheck, String> {
    blocking(&app, |app| {
        let st = app.state::<AppState>();
        st.runner.set_step(StepId::Backup);
        let d = debloat_inputs(&st)?;
        let current = refresh_current(&st, &d.current)?;
        let profile = &*profile_of(&st, &current)?;
        let journal = open_journal(&st, &current.serial)?;
        let previous = previous_snapshot(&st.store, &current.serial)
            .map_err(|e| format!("No se pudo leer la copia anterior: {e}"))?;
        let adb = adb_for(&st, &current.serial)?;
        ota_recheck(&adb, profile, &current, previous.as_ref(), &journal).map_err(|e| match e {
            globbie_core::adb::AdbError::DeviceLost(_) => {
                format!("{DEVICE_LOST_PREFIX}. Vuelve a conectarlo y repite.")
            }
            other => format!("No se pudo comprobar el móvil: {other}"),
        })
    })
    .await
}

/// Vuelve a aplicar lo seleccionado tras una actualización. Pasa por el verificador.
#[tauri::command]
pub async fn apply_ota_cmd(
    app: AppHandle,
    packages: Vec<String>,
    tweak_ids: Vec<u64>,
) -> Result<OtaApplyOutcome, String> {
    blocking(&app, move |app| {
        apply_ota_blocking(app, packages, tweak_ids)
    })
    .await
}

fn apply_ota_blocking(
    app: &AppHandle,
    packages: Vec<String>,
    tweak_ids: Vec<u64>,
) -> Result<OtaApplyOutcome, String> {
    let st = app.state::<AppState>();
    st.runner.set_step(StepId::Debloat);
    let _turn = take_write_lock(&st.write_lock)?;
    let d = debloat_inputs(&st)?;
    let current = refresh_current(&st, &d.current)?;
    let ctx = WriteContext {
        profile: &*profile_of(&st, &current)?,
        current: &current,
        original: Some(&d.original),
    };
    let mut journal = journal_for_writing(&st.store, &current.serial)?;
    let adb = adb_for(&st, &current.serial)?;
    let mut progress = |p: &Progress| {
        let _ = app.emit("debloat-progress", p);
    };
    let outcome = apply_ota(
        &adb,
        &ctx,
        &mut journal,
        &d.session,
        &OtaSelection {
            packages,
            tweak_ids,
        },
        &mut progress,
    )
    .map_err(|e| format!("No se pudo volver a aplicar: {e}"))?;
    remember_postcheck(
        &st,
        outcome.stopped.as_ref(),
        outcome.last_postcheck.as_ref(),
    );
    let _ = refresh_current(&st, &current);
    Ok(outcome)
}

/// Ficha completa del móvil por apartados: lo de la copia más unas lecturas en directo.
#[tauri::command]
pub async fn phone_info(app: AppHandle) -> Result<Vec<InfoSection>, String> {
    blocking(&app, |app| {
        let st = app.state::<AppState>();
        let snap = st.snapshot.lock().unwrap().clone().ok_or(NO_BACKUP_ERROR)?;
        // Sin adb o sin móvil se enseña lo que hay en la copia.
        let live = adb_for(&st, &snap.serial)
            .ok()
            .and_then(|adb| read_live(&adb).ok())
            .unwrap_or_default();
        Ok(core_phone_info(&snap, &live))
    })
    .await
}

/// Exporta la sesión en un zip sin datos personales (serial, IMEI, cuentas, redes, apps de la
/// persona...): el zip sale del PC, p. ej. lo mandan los testers.
#[tauri::command]
pub async fn export_session(app: AppHandle, dest: String) -> Result<(), String> {
    blocking(&app, move |app| {
        let st = app.state::<AppState>();
        // Sin perfiles legibles se exporta igual: solo salen más apps con nombre neutro.
        let names = PublicNames::from_profiles_dir(&st.profiles_dir).unwrap_or_default();
        // Sin móvil (p. ej. falló el paso 1) se exporta la sesión del PC: todos pueden
        // exportar los registros para pedir ayuda.
        let mut slot = st.session.lock().unwrap();
        let dir = slot
            .dir_or_pc(&st.store, OffsetDateTime::now_utc())
            .map_err(|e| format!("No se pudo crear la carpeta de la sesión: {e}"))?;
        export_redacted_zip(&dir.path, &names, Path::new(&dest))
            .map(|_| ())
            .map_err(|e| format!("No se pudo exportar la sesión: {e}"))
    })
    .await
}

/// Guía en diapositivas de un perfil, con el SVG de cada ilustración incluido.
#[tauri::command]
pub async fn get_guide(
    app: AppHandle,
    profile_id: String,
    guide_id: String,
) -> Result<GuideDto, String> {
    blocking(&app, move |app| {
        let st = app.state::<AppState>();
        load_guide(&st.profiles_dir, &profile_id, &guide_id).map_err(guide_error_es)
    })
    .await
}

fn guide_error_es(e: ProfileError) -> String {
    format!("No se pudo cargar la guía: {e}")
}

// ---- Limpieza, historial, restaurar e informe ---------------------------------------

// Textos que la interfaz reconoce (las constantes del mismo nombre en ui/src/api.ts): deben
// mantenerse sincronizados. Lo comprueba `errors_match_the_ui_contract`.
pub const NO_BACKUP_ERROR: &str = "Haz primero la copia de seguridad";
pub const BUSY_ERROR: &str = "Ya hay cambios en marcha; espera a que terminen";
pub const NOT_IN_PLAN_ERROR: &str = "Hay paquetes que no están en la lista de este nivel";
pub const NOTHING_TO_RESTORE_ERROR: &str = "No hay cambios que restaurar";

const NO_PHONE_ERROR: &str = "Conecta el móvil para ver y deshacer sus cambios";
const NO_PROFILE_ERROR: &str =
    "Globbie no tiene perfil para este móvil: solo se puede mirar, no cambiar.";
const NO_ADB_ERROR: &str = "No se encontró adb; vuelve al paso «Preparar el PC».";

/// Un cambio del historial y si ya se deshizo.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct HistoryItem {
    pub entry: ChangeEntry,
    pub restored: bool,
}

/// Un ajuste (no de paquetes) del historial, con su frase en español y si ya se deshizo.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TweakItem {
    pub entry: TweakEntry,
    pub label: String,
    pub restored: bool,
}

/// Historial del móvil. `skipped_lines`: líneas dañadas que no se pudieron leer (la
/// interfaz avisa si no es 0).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct HistoryView {
    pub items: Vec<HistoryItem>,
    pub tweaks: Vec<TweakItem>,
    pub skipped_lines: usize,
    /// Lote de una alerta roja sin resolver: la interfaz vuelve a mostrar la parada al reanudar.
    pub alert: Option<u64>,
}

pub fn history_view(journal: &Journal) -> HistoryView {
    HistoryView {
        items: journal
            .changes()
            .into_iter()
            .map(|entry| HistoryItem {
                restored: journal.restored(entry.id),
                entry,
            })
            .collect(),
        tweaks: journal
            .tweaks()
            .into_iter()
            .map(|entry| TweakItem {
                label: entry.tweak.label_es(),
                restored: journal.restored(entry.id),
                entry,
            })
            .collect(),
        skipped_lines: journal.skipped_lines(),
        alert: report::unresolved_alert(journal),
    }
}

/// Solo se aplican paquetes que el plan del nivel guardado ofrece para elegir: el nivel lo
/// decide el PC, no la petición de la interfaz (un Tier 3 en Novato se rechaza entero).
pub fn check_selection(plan: &DebloatPlan, packages: &[String]) -> Result<(), String> {
    let selectable = |pkg: &String| {
        plan.items
            .iter()
            .any(|i| i.package == *pkg && matches!(i.status, ItemStatus::Proposed { .. }))
    };
    if packages.iter().all(selectable) {
        Ok(())
    } else {
        Err(NOT_IN_PLAN_ERROR.into())
    }
}

/// Restaurar sin nada que restaurar (cambios o ajustes: id desconocido, solo protegidos o ya
/// restaurados) es un error, no un resultado vacío. `installs` son las apps instaladas por
/// Globbie que esta restauración desinstalaría (0 si no se pidió o el objetivo no es «todo»).
pub fn check_restore_target(
    journal: &Journal,
    target: RestoreTarget,
    installs: usize,
) -> Result<(), String> {
    if installs == 0
        && restorable(journal, target).is_empty()
        && restorable_tweaks(journal, target).is_empty()
    {
        Err(NOTHING_TO_RESTORE_ERROR.into())
    } else {
        Ok(())
    }
}

/// Toma el turno de escritura o devuelve `BUSY_ERROR` si otra limpieza o restauración está en
/// marcha. Un turno envenenado (pánico en la anterior) no bloquea para siempre.
fn take_write_lock(lock: &Mutex<()>) -> Result<MutexGuard<'_, ()>, String> {
    match lock.try_lock() {
        Ok(guard) => Ok(guard),
        Err(TryLockError::Poisoned(p)) => Ok(p.into_inner()),
        Err(TryLockError::WouldBlock) => Err(BUSY_ERROR.into()),
    }
}

/// Serial y nombre de la carpeta de la sesión abierta.
fn session_info(st: &AppState) -> Option<(String, String)> {
    let slot = st.session.lock().unwrap();
    let serial = slot.serial.clone()?;
    let name = slot
        .dir
        .as_ref()?
        .path
        .file_name()?
        .to_string_lossy()
        .into_owned();
    Some((serial, name))
}

/// Copia original del móvil `serial`: sin ella no se escribe nada.
fn original_of(st: &AppState, serial: &str) -> Result<Snapshot, String> {
    let mut original = load_original(&st.store, serial)
        .map_err(|e| format!("No se pudo leer la copia original del móvil: {e}"))?
        .ok_or(NO_BACKUP_ERROR)?;
    if original.serial != serial {
        return Err(NO_BACKUP_ERROR.into());
    }
    original.rematch(&st.profiles);
    Ok(original)
}

/// Perfil con el que se trabaja en el móvil de `snap`: el suyo o, si no tiene uno que permita
/// cambios, el que se hace a su medida con la lista de UAD-ng.
fn profile_of<'a>(st: &'a AppState, snap: &Snapshot) -> Result<Cow<'a, Profile>, String> {
    if matches!(snap.profile_match, MatchResult::Generic { .. }) {
        let uad = uad_in_use(st);
        return profile_for(&st.profiles, snap, uad.as_deref())
            .map(Cow::Owned)
            .ok_or_else(|| NO_PROFILE_ERROR.to_string());
    }
    snap.profile_of(&st.profiles)
        .map(Cow::Borrowed)
        .ok_or_else(|| NO_PROFILE_ERROR.to_string())
}

/// Como `profile_of`, para lo que parte de la copia original: vale el perfil del móvil de ahora
/// (una actualización pudo cambiarlo) si ya se ha leído en esta ejecución.
fn step_profile<'a>(st: &'a AppState, original: &Snapshot) -> Result<Cow<'a, Profile>, String> {
    let now = st
        .snapshot
        .lock()
        .unwrap()
        .clone()
        .filter(|s| s.serial == original.serial);
    profile_of(st, now.as_ref().unwrap_or(original))
}

fn uad_cache(st: &AppState) -> PathBuf {
    st.data_root.join("uad_labels.json")
}

/// La lista de UAD-ng de esta ejecución o, si aún no hay, la guardada en el PC. Sin internet: la
/// limpieza se valida con la misma lista que vio el usuario.
fn uad_in_use(st: &AppState) -> Option<UadList> {
    let mut slot = st.uad.lock().unwrap();
    if slot.is_none() {
        *slot = safety_labels::saved_list(&uad_cache(st)).map(Arc::new);
    }
    slot.clone()
}

/// Pone al día la lista de UAD-ng si el móvil la necesita. `true` si hace falta y no hay ninguna.
fn refresh_uad(st: &AppState, snap: &Snapshot) -> bool {
    if !matches!(snap.profile_match, MatchResult::Generic { .. }) {
        return false;
    }
    let list = safety_labels::uad_list(&st.http, &uad_cache(st), OffsetDateTime::now_utc());
    let missing = list.is_none();
    *st.uad.lock().unwrap() = list.map(Arc::new);
    missing
}

fn open_journal(st: &AppState, serial: &str) -> Result<Journal, String> {
    open_journal_in(&st.store, serial)
}

fn open_journal_in(store: &SessionStore, serial: &str) -> Result<Journal, String> {
    Journal::open(store, serial)
        .map_err(|e| format!("No se pudo abrir el historial de cambios: {e}"))
}

/// El historial para una orden que escribe en el móvil (o que da un paso por hecho). Con una
/// alerta roja sin resolver se niega: lo único que se puede hacer es restaurar. Lo dice el
/// historial en disco, así que vale también tras cerrar y abrir la app.
pub fn journal_for_writing(store: &SessionStore, serial: &str) -> Result<Journal, String> {
    let journal = open_journal_in(store, serial)?;
    if report::unresolved_alert(&journal).is_some() {
        return Err(ALERT_UNRESOLVED_ERROR.into());
    }
    Ok(journal)
}

/// adb apuntando al móvil guardado como `serial`, por la conexión que tenga ahora.
fn adb_for<'a>(st: &'a AppState, serial: &str) -> Result<Adb<'a>, String> {
    let exe = st.adb_exe.lock().unwrap().clone().ok_or(NO_ADB_ERROR)?;
    let target = {
        let slot = st.session.lock().unwrap();
        adb_target(&slot, serial)
    };
    let adb = Adb::new(&*st.runner, exe).with_serial(target.clone());
    confirm_phone(&adb, &target, serial)?;
    Ok(adb)
}

/// Serial de adb del móvil `serial`: el de la conexión de la sesión si es suya.
fn adb_target(slot: &SessionSlot, serial: &str) -> String {
    match &slot.adb_serial {
        Some(adb) if slot.serial.as_deref() == Some(serial) => adb.clone(),
        _ => serial.to_string(),
    }
}

/// Una dirección Wi-Fi no dice qué móvil hay detrás: antes de usarla se confirma con
/// `ro.serialno`. Por cable el serial de adb ya es el del móvil y no se pregunta nada.
fn confirm_phone(adb: &Adb, target: &str, serial: &str) -> Result<(), String> {
    if target == serial || read_serialno(adb, target).as_deref() == Some(serial) {
        return Ok(());
    }
    Err(format!(
        "{DEVICE_LOST_PREFIX}. Vuelve a conectarlo y repite."
    ))
}

/// Lo que hace falta para limpiar: la copia de esta ejecución y la original, las dos del
/// móvil de la sesión, y el nombre de la sesión.
struct Debloat {
    current: Snapshot,
    original: Snapshot,
    session: String,
}

fn debloat_inputs(st: &AppState) -> Result<Debloat, String> {
    let current = st.snapshot.lock().unwrap().clone().ok_or(NO_BACKUP_ERROR)?;
    let (serial, session) = session_info(st).ok_or(NO_BACKUP_ERROR)?;
    if current.serial != serial {
        return Err(NO_BACKUP_ERROR.into());
    }
    let original = original_of(st, &serial)?;
    Ok(Debloat {
        current,
        original,
        session,
    })
}

/// `snap` con los paquetes y el teclado leídos otra vez del móvil (solo lecturas): el plan
/// no propone lo que ya se quitó o desactivó. Sin móvil, el error empieza por
/// `DEVICE_LOST_PREFIX`, como en la copia.
fn refresh(adb: &Adb, snap: &Snapshot) -> Result<Snapshot, String> {
    snap.refreshed(adb).map_err(|e| match e {
        AdbError::DeviceLost(_) => {
            format!("{DEVICE_LOST_PREFIX}. Vuelve a conectarlo y repite.")
        }
        other => format!("No se pudo leer el móvil: {other}"),
    })
}

/// Refresca la copia de esta ejecución desde el móvil y la guarda en su lugar.
fn refresh_current(st: &AppState, current: &Snapshot) -> Result<Snapshot, String> {
    let fresh = refresh(&adb_for(st, &current.serial)?, current)?;
    let mut slot = st.snapshot.lock().unwrap();
    // Si mientras tanto se cambió de móvil, no se pisa nada.
    if slot.as_ref().is_some_and(|s| s.serial == fresh.serial) {
        *slot = Some(fresh.clone());
    }
    Ok(fresh)
}

fn level(st: &AppState) -> Level {
    AppSettings::load(&st.store.settings_path()).level
}

/// Comprobación que vale para el informe tras una limpieza o restauración:
/// - móvil perdido u otro móvil: ninguna. Pudo escribir sin comprobar después, así que ni la
///   anterior ni la de un lote previo de esta pasada valen (el informe dirá que falta);
/// - si la pasada se comprobó, la suya;
/// - si no se comprobó (no escribió nada), la anterior.
fn next_postcheck(
    previous: Option<PostCheck>,
    stopped: Option<&StopReason>,
    checked: Option<&PostCheck>,
) -> Option<PostCheck> {
    match (stopped, checked) {
        (Some(StopReason::DeviceLost | StopReason::WrongDevice), _) => None,
        (_, Some(pc)) => Some(pc.clone()),
        (_, None) => previous,
    }
}

fn remember_postcheck(st: &AppState, stopped: Option<&StopReason>, checked: Option<&PostCheck>) {
    let mut last = st.last_postcheck.lock().unwrap();
    *last = next_postcheck(last.take(), stopped, checked);
}

/// Plan de limpieza del paso 6 para el nivel guardado en los ajustes, con el estado real del
/// móvil: tras aplicar, lo ya quitado sale como «Ya estaba quitado». Solo lee, salvo una cosa:
/// antes cierra las desinstalaciones en el móvil que quedaron a medias (ver
/// `close_stale_phone_uninstalls`).
#[tauri::command]
pub async fn debloat_plan(app: AppHandle) -> Result<DebloatPlan, String> {
    blocking(&app, |app| {
        let st = app.state::<AppState>();
        st.runner.set_step(StepId::Debloat);
        let d = debloat_inputs(&st)?;
        close_stale_phone_uninstalls(&st, &d);
        let current = refresh_current(&st, &d.current)?;
        let uad_missing = refresh_uad(&st, &current);
        let ctx = WriteContext {
            profile: &*profile_of(&st, &current)?,
            current: &current,
            original: Some(&d.original),
        };
        Ok(DebloatPlan {
            uad_missing,
            ..plan_debloat(&ctx, level(&st))
        })
    })
    .await
}

/// Etiquetas de seguridad de UAD-ng para los paquetes de la lista del paso 6. No toca el móvil.
#[tauri::command]
pub async fn safety_labels(app: AppHandle, packages: Vec<String>) -> Result<SafetyLabels, String> {
    blocking(&app, move |app| {
        let st = app.state::<AppState>();
        Ok(safety_labels::safety_labels(
            &st.http,
            &uad_cache(&st),
            OffsetDateTime::now_utc(),
            &packages,
        ))
    })
    .await
}

/// Una desinstalación en el móvil que quedó en `Pending` (se perdió el móvil con la ventana
/// abierta) frena la puerta del paso 6 y el informe: al preparar el plan se cierra con el estado
/// real del móvil, y si cambió algo se comprueba el móvil después (una alerta roja queda en el
/// historial). Solo si no hay ninguna tanda en marcha ni otra escritura, y nunca con una alerta
/// roja sin resolver (entonces solo se restaura). Lo que falle se queda para la próxima vez (o
/// para restaurar desde el historial).
fn close_stale_phone_uninstalls(st: &AppState, d: &Debloat) {
    if st.phone_baseline.lock().unwrap().is_some() {
        return;
    }
    let Ok(_turn) = take_write_lock(&st.write_lock) else {
        return;
    };
    let Ok(mut journal) = journal_for_writing(&st.store, &d.current.serial) else {
        return;
    };
    let (Ok(profile), Ok(adb)) = (profile_of(st, &d.current), adb_for(st, &d.current.serial))
    else {
        return;
    };
    let ctx = WriteContext {
        profile: &profile,
        current: &d.current,
        original: Some(&d.original),
    };
    // Volver a desactivar es escribir: después se comprueba el móvil, como tras una tanda.
    let Ok(baseline) = debloat::crash_baseline_now(&adb) else {
        return;
    };
    match debloat::reconcile_phone_uninstalls(&adb, &ctx, &mut journal) {
        Ok(closed) if closed.is_empty() => {}
        Ok(_) => {
            let (pc, stopped) = debloat::postcheck_phone_uninstalls(
                &adb,
                &profile,
                &d.original,
                &mut journal,
                &baseline,
            );
            remember_postcheck(st, stopped.as_ref(), Some(&pc));
        }
        Err(e) => eprintln!("{}", phone_error_es(e)),
    }
}

/// Aplica la selección (solo paquetes del plan del nivel guardado). Emite `debloat-progress`.
#[tauri::command]
pub async fn apply_debloat(app: AppHandle, packages: Vec<String>) -> Result<ApplyOutcome, String> {
    blocking(&app, move |app| apply_blocking(app, &packages)).await
}

fn apply_blocking(app: &AppHandle, packages: &[String]) -> Result<ApplyOutcome, String> {
    let st = app.state::<AppState>();
    st.runner.set_step(StepId::Debloat);
    let _turn = take_write_lock(&st.write_lock)?;
    let d = debloat_inputs(&st)?;
    // Se valida contra el mismo plan que vería la interfaz ahora: el del móvil real.
    let current = refresh_current(&st, &d.current)?;
    let ctx = WriteContext {
        profile: &*profile_of(&st, &current)?,
        current: &current,
        original: Some(&d.original),
    };
    check_selection(&plan_debloat(&ctx, level(&st)), packages)?;
    let mut journal = journal_for_writing(&st.store, &current.serial)?;
    let adb = adb_for(&st, &current.serial)?;
    let mut progress = |p: &Progress| {
        let _ = app.emit("debloat-progress", p);
    };
    let outcome = debloat::apply_debloat(
        &adb,
        &ctx,
        &mut journal,
        &d.session,
        packages,
        &mut progress,
    )
    .map_err(|e| format!("No se pudo aplicar la limpieza: {e}"))?;
    remember_postcheck(
        &st,
        outcome.stopped.as_ref(),
        outcome.last_postcheck.as_ref(),
    );
    Ok(outcome)
}

/// Con este texto empieza el error cuando no se pudo escribir el historial: la interfaz para la
/// tanda como lo hace la limpieza (ver `JOURNAL_FAILED_PREFIX` en ui/src/api.ts).
const JOURNAL_FAILED_PREFIX: &str = "No se pudo escribir el historial en el PC";

/// Base de crashes de la tanda: la que ya hay, o la que se toma ahora (al empezar la tanda).
/// Devuelve `true` si se acaba de capturar en esta llamada (para poder limpiarla si falla el
/// arranque de la primera app). Nunca mantiene `slot` bloqueado mientras ejecuta `capture`
/// (que corre `adb` y puede bloquear `st.session` en `TauriSink::record`), evitando el deadlock
/// AB-BA con `ensure_session`.
fn ensure_phone_baseline(
    slot: &Mutex<Option<String>>,
    capture: impl FnOnce() -> Result<String, DebloatError>,
) -> Result<bool, DebloatError> {
    if slot.lock().unwrap().is_some() {
        return Ok(false);
    }
    let baseline = capture()?;
    let mut guard = slot.lock().unwrap();
    if guard.is_none() {
        *guard = Some(baseline);
        Ok(true)
    } else {
        Ok(false)
    }
}

/// La base de la tanda (y se acaba la tanda); sin ella, la de la copia.
fn take_phone_baseline(slot: &Mutex<Option<String>>, fallback: &str) -> String {
    slot.lock()
        .unwrap()
        .take()
        .unwrap_or_else(|| fallback.to_string())
}

/// Error de las desinstalaciones en el móvil, con los textos que reconoce la interfaz.
fn phone_error_es(e: DebloatError) -> String {
    match e {
        DebloatError::DeviceLost => {
            format!("{DEVICE_LOST_PREFIX}. Vuelve a conectarlo y repite.")
        }
        DebloatError::WrongDevice => format!(
            "{DEVICE_LOST_PREFIX} de la copia: el conectado es otro. Conecta el de la copia y repite."
        ),
        DebloatError::JournalFailed(e) => format!("{JOURNAL_FAILED_PREFIX}: {e}"),
        other => other.message_es(),
    }
}

/// Solo se desinstala en el móvil lo que el plan del nivel guardado ofrece con esa acción.
pub fn check_phone_selection(plan: &DebloatPlan, package: &str) -> Result<(), String> {
    let offered = plan.items.iter().any(|i| {
        i.package == package
            && i.action == Action::UninstallOnPhone
            && matches!(i.status, ItemStatus::Proposed { .. })
    });
    if offered {
        Ok(())
    } else {
        Err(NOT_IN_PLAN_ERROR.into())
    }
}

/// Abre en el móvil la ventana de Android para desinstalar `package` (app de `/data/preload`).
/// Si estaba desactivada, la activa antes. El usuario la acepta en el móvil.
#[tauri::command]
pub async fn phone_uninstall_start(app: AppHandle, package: String) -> Result<(), String> {
    blocking(&app, move |app| {
        let st = app.state::<AppState>();
        st.runner.set_step(StepId::Debloat);
        let _turn = take_write_lock(&st.write_lock)?;
        let d = debloat_inputs(&st)?;
        let current = refresh_current(&st, &d.current)?;
        let ctx = WriteContext {
            profile: &*profile_of(&st, &current)?,
            current: &current,
            original: Some(&d.original),
        };
        check_phone_selection(&plan_debloat(&ctx, level(&st)), &package)?;
        let mut journal = journal_for_writing(&st.store, &current.serial)?;
        let adb = adb_for(&st, &current.serial)?;
        // Al empezar la tanda se anotan los crashes de ahora: los anteriores no cuentan.
        let captured =
            ensure_phone_baseline(&st.phone_baseline, || debloat::crash_baseline_now(&adb))
                .map_err(phone_error_es)?;
        let res = debloat::start_phone_uninstall(&adb, &ctx, &mut journal, &d.session, &package)
            .map_err(phone_error_es);
        if res.is_err() && captured {
            *st.phone_baseline.lock().unwrap() = None;
        }
        res
    })
    .await
}

/// Solo lectura: ¿sigue instalada la app cuya ventana de desinstalar está abierta?
#[tauri::command]
pub async fn phone_uninstall_poll(app: AppHandle, package: String) -> Result<PromptState, String> {
    blocking(&app, move |app| {
        let st = app.state::<AppState>();
        st.runner.set_step(StepId::Debloat);
        let (serial, _) = session_info(&st).ok_or(NO_PHONE_ERROR)?;
        let adb = adb_for(&st, &serial)?;
        debloat::poll_phone_uninstall(&adb, &package).map_err(|e| match e {
            AdbError::DeviceLost(_) => {
                format!("{DEVICE_LOST_PREFIX}. Vuelve a conectarlo y repite.")
            }
            other => format!("No se pudo leer el móvil: {other}"),
        })
    })
    .await
}

/// Cierra la desinstalación de `package`: si la app se fue, hecha; si el usuario desiste
/// (`gave_up`), se vuelve a desactivar. El resultado sale de leer el móvil.
#[tauri::command]
pub async fn phone_uninstall_finish(
    app: AppHandle,
    package: String,
    gave_up: bool,
) -> Result<ItemResult, String> {
    blocking(&app, move |app| {
        let st = app.state::<AppState>();
        st.runner.set_step(StepId::Debloat);
        let _turn = take_write_lock(&st.write_lock)?;
        let d = debloat_inputs(&st)?;
        let ctx = WriteContext {
            profile: &*profile_of(&st, &d.current)?,
            current: &d.current,
            original: Some(&d.original),
        };
        let mut journal = open_journal(&st, &d.current.serial)?;
        let adb = adb_for(&st, &d.current.serial)?;
        debloat::finish_phone_uninstall(&adb, &ctx, &mut journal, &package, gave_up)
            .map_err(phone_error_es)
    })
    .await
}

/// Resultado del post-check tras la tanda de desinstalaciones en el móvil.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PhoneCheck {
    pub postcheck: PostCheck,
    pub stopped: Option<StopReason>,
    /// Lote de la tanda, para ofrecer restaurar hasta él si hay alerta roja.
    pub batch: Option<u64>,
}

/// Post-check al terminar la tanda (lo pide la interfaz tras la última app, haya salido como
/// haya salido). Con alerta roja la anota en el historial y se para todo.
#[tauri::command]
pub async fn phone_uninstall_postcheck(app: AppHandle) -> Result<PhoneCheck, String> {
    blocking(&app, |app| {
        let st = app.state::<AppState>();
        st.runner.set_step(StepId::Debloat);
        let _turn = take_write_lock(&st.write_lock)?;
        let d = debloat_inputs(&st)?;
        let profile = &*profile_of(&st, &d.current)?;
        let mut journal = open_journal(&st, &d.current.serial)?;
        let adb = adb_for(&st, &d.current.serial)?;
        let baseline = take_phone_baseline(
            &st.phone_baseline,
            crash_baseline(Some(&d.current), &d.original),
        );
        let (postcheck, stopped) = debloat::postcheck_phone_uninstalls(
            &adb,
            profile,
            &d.original,
            &mut journal,
            &baseline,
        );
        remember_postcheck(&st, stopped.as_ref(), Some(&postcheck));
        Ok(PhoneCheck {
            postcheck,
            stopped,
            batch: debloat::last_phone_batch(&journal),
        })
    })
    .await
}

/// Historial de cambios del móvil de la sesión, con los deshechos marcados.
#[tauri::command]
pub async fn history(app: AppHandle) -> Result<HistoryView, String> {
    blocking(&app, |app| {
        let st = app.state::<AppState>();
        st.runner.set_step(StepId::Debloat);
        let (serial, _) = session_info(&st).ok_or(NO_PHONE_ERROR)?;
        Ok(history_view(&open_journal(&st, &serial)?))
    })
    .await
}

/// Restaura `target` (ver `restore_changes`). Si `uninstall_installed` y el objetivo es «todo»,
/// también cuentan y se desinstalan las apps que instaló Globbie.
pub fn restore_with(
    adb: &Adb,
    profile: &Profile,
    original: &Snapshot,
    journal: &mut Journal,
    target: RestoreTarget,
    uninstall_installed: bool,
) -> Result<RestoreOutcome, String> {
    let opts = restore::RestoreOptions {
        uninstall_installed,
    };
    let installs = restore::installs_to_restore(journal, profile, original, target, opts).len();
    check_restore_target(journal, target, installs)?;
    restore::restore(adb, profile, original, journal, target, opts)
        .map_err(|e| format!("No se pudo restaurar: {e}"))
}

/// ¿Dejó la restauración el móvil como estaba? Terminó sin pararse, todo volvió y la comprobación
/// posterior salió limpia (lo mismo que `restoreClean` en la interfaz).
fn restore_clean(o: &RestoreOutcome) -> bool {
    o.stopped.is_none() && o.failed.is_empty() && o.postcheck.as_ref().is_some_and(|pc| pc.ok())
}

/// Tras un «Restaurar todo» limpio se empieza de nuevo por el paso 4: se olvidan los pasos
/// marcados, el teclado elegido y las guías confirmadas. Si no se puede guardar, el resultado de
/// la restauración no se pierde: el error va a la consola.
pub fn forget_steps_after_restore(
    store: &SessionStore,
    lock: &Mutex<()>,
    serial: &str,
    target: RestoreTarget,
    outcome: &RestoreOutcome,
) {
    if target != RestoreTarget::All || !restore_clean(outcome) {
        return;
    }
    let forget = |p: &mut DeviceProgress| {
        p.steps.clear();
        p.keyboard_chosen = false;
        p.guides_done.clear();
        p.manual_installed.clear();
        p.forced_steps.clear();
    };
    if let Err(e) = update_progress_in(store, lock, serial, forget) {
        eprintln!("{e}");
    }
}

/// Devuelve al estado de la copia original un cambio, un lote o todo. Con
/// `uninstall_installed`, «todo» también desinstala las apps que instaló Globbie (si no, se
/// quedan).
#[tauri::command]
pub async fn restore_changes(
    app: AppHandle,
    target: RestoreTarget,
    uninstall_installed: bool,
) -> Result<RestoreOutcome, String> {
    blocking(&app, move |app| {
        let st = app.state::<AppState>();
        st.runner.set_step(StepId::Debloat);
        let _turn = take_write_lock(&st.write_lock)?;
        let (serial, _) = session_info(&st).ok_or(NO_PHONE_ERROR)?;
        let mut journal = open_journal(&st, &serial)?;
        // Restaurar no pasa por el verificador: sin copia original no se sigue.
        let original = original_of(&st, &serial)?;
        let profile = &*step_profile(&st, &original)?;
        let adb = adb_for(&st, &serial)?;
        let outcome = restore_with(
            &adb,
            profile,
            &original,
            &mut journal,
            target,
            uninstall_installed,
        )?;
        remember_postcheck(&st, outcome.stopped.as_ref(), outcome.postcheck.as_ref());
        forget_steps_after_restore(&st.store, &st.progress_lock, &serial, target, &outcome);
        Ok(outcome)
    })
    .await
}

/// Registro de crashes con el que se compara la comprobación del informe: el de la copia de
/// esta ejecución si es de este móvil; si no, el de la copia original.
pub fn crash_baseline<'a>(this_run: Option<&'a Snapshot>, original: &'a Snapshot) -> &'a str {
    match this_run {
        Some(s) if s.serial == original.serial => &s.crash_log,
        _ => &original.crash_log,
    }
}

/// Sin el móvil de la copia no hay informe: la interfaz lo reconoce por `DEVICE_LOST_PREFIX`
/// y ofrece volver a conectar.
fn recheck_error_es(reason: StopReason) -> String {
    match reason {
        StopReason::WrongDevice => format!(
            "{DEVICE_LOST_PREFIX} de la copia: el conectado es otro. Conecta el de la copia y abre otra vez el informe."
        ),
        _ => format!("{DEVICE_LOST_PREFIX}. Vuelve a conectarlo y abre otra vez el informe."),
    }
}

/// Informe final (paso 9). Antes del veredicto vuelve a comprobar el móvil (solo lecturas) y
/// guarda esa comprobación. También se guarda como `report.json` en la sesión.
#[tauri::command]
pub async fn final_report(app: AppHandle) -> Result<FinalReport, String> {
    blocking(&app, |app| {
        let st = app.state::<AppState>();
        st.runner.set_step(StepId::Report);
        // Con cambios en marcha el veredicto aún no vale.
        let _turn = take_write_lock(&st.write_lock)?;
        let (serial, _) = session_info(&st).ok_or(NO_PHONE_ERROR)?;
        let original = original_of(&st, &serial)?;
        let this_run = st
            .snapshot
            .lock()
            .unwrap()
            .clone()
            .filter(|s| s.serial == serial);
        let journal = open_journal(&st, &serial)?;
        let profile = &*step_profile(&st, &original)?;
        let adb = adb_for(&st, &serial)?;
        let baseline = crash_baseline(this_run.as_ref(), &original);
        let emit_report = |done: usize, stage: &'static str| {
            let _ = app.emit(
                "report-progress",
                ReportProgress {
                    done,
                    total: 4,
                    stage,
                },
            );
        };
        emit_report(1, "recheck");
        let pc = match report::recheck(&adb, profile, &original, baseline) {
            Ok(pc) => pc,
            Err(reason) => {
                *st.last_postcheck.lock().unwrap() = None;
                return Err(recheck_error_es(reason));
            }
        };
        emit_report(2, "tweaks");
        let verified = match report::verified_tweaks(&adb, profile, &journal) {
            Ok(v) => v,
            Err(reason) => {
                *st.last_postcheck.lock().unwrap() = None;
                return Err(recheck_error_es(reason));
            }
        };
        *st.last_postcheck.lock().unwrap() = Some(pc.clone());
        emit_report(3, "build");
        // Las cifras del informe son las de ahora, no las de la copia ni las del historial.
        let current = match this_run.unwrap_or(original).refreshed(&adb) {
            Ok(c) => c,
            Err(e) => {
                *st.last_postcheck.lock().unwrap() = None;
                return Err(adb_error_es(e));
            }
        };
        let steps = load_progress(&st.store, &serial).steps;
        let report =
            report::final_report(&current, profile, &journal, Some(&pc), &verified, &steps);
        emit_report(4, "saving");
        let slot = st.session.lock().unwrap();
        let dir = slot.dir.as_ref().ok_or("No hay sesión abierta")?;
        dir.write_json("report.json", &report)
            .map_err(|e| format!("No se pudo guardar el informe: {e}"))?;
        Ok(report)
    })
    .await
}

// ---- Pasos 4, 5, 7 y 8: instalar apps, instalador, notificaciones y ajustes del móvil ----

// Textos que la interfaz reconoce (las constantes del mismo nombre en ui/src/api.ts): deben
// mantenerse sincronizados. Lo comprueba `the_ui_wraps_every_step_command_and_error`.
pub const EXCLUSIVE_ERROR: &str =
    "Solo se puede instalar una de las apps que se excluyen entre sí (por ejemplo, una sola grabadora de llamadas)";
pub const STEP_NOT_READY_ERROR: &str =
    "Todavía no se puede dar este paso por hecho: queda algo por resolver";
pub const SKIP_NOT_ALLOWED_ERROR: &str = "Este paso hace falta en este móvil: no se puede omitir";
pub const FORCE_NOT_ALLOWED_ERROR: &str =
    "Este paso no se puede dar por hecho sin cumplir lo que pide";
pub const ALERT_UNRESOLVED_ERROR: &str =
    "Hubo una alerta roja sin resolver: no reinicies el móvil y restaura los cambios en «Restaurar e historial» antes de seguir";

const NO_GATE_ERROR: &str = "Este paso no tiene puerta";
const APP_DETAILS_ACTION: &str = "android.settings.APPLICATION_DETAILS_SETTINGS";
const PACKAGE_SLIDE_GUIDE: &str = "reglas-notificaciones";

/// Lo que dice la puerta de un paso y si el paso hace falta en este móvil.
#[derive(Debug, Clone, PartialEq)]
pub struct StepState {
    pub gate: Gate,
    /// No hay nada que hacer en este paso con este perfil (p. ej. el paso 5 en Samsung).
    pub not_needed: bool,
}

/// Los pasos con puerta: del 4 al 8.
pub fn has_gate(step: StepId) -> bool {
    matches!(
        step,
        StepId::InstallApps
            | StepId::InstallerBypass
            | StepId::Debloat
            | StepId::Notifications
            | StepId::PhoneSettings
    )
}

/// «Hecho» solo con la puerta abierta; «Omitido» solo si el paso no hace falta (puerta abierta y
/// nada que hacer).
pub fn check_mark(mark: StepMark, state: &StepState) -> Result<(), String> {
    match mark {
        StepMark::Done if state.gate.open => Ok(()),
        StepMark::Done => Err(STEP_NOT_READY_ERROR.into()),
        StepMark::Skipped if state.gate.open && state.not_needed => Ok(()),
        StepMark::Skipped => Err(SKIP_NOT_ALLOWED_ERROR.into()),
    }
}

/// Solo apps instalables por Globbie (de GitHub u opcionales) del plan del nivel guardado y, de
/// las que se excluyen entre sí (`exclusive_group`), una sola. El núcleo no lo comprueba.
pub fn check_install_ids(
    catalog: &Catalog,
    plan: &InstallPlan,
    ids: &[String],
) -> Result<(), String> {
    let installable = |id: &String| {
        plan.rows
            .iter()
            .any(|r| r.id == *id && matches!(r.source, AppSource::Github | AppSource::Optional))
    };
    if !ids.iter().all(installable) {
        return Err(NOT_IN_PLAN_ERROR.into());
    }
    let mut chosen: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for id in ids {
        let group = catalog
            .optional
            .iter()
            .find(|a| a.id == *id)
            .and_then(|a| a.exclusive_group.as_deref());
        if let Some(group) = group {
            chosen.entry(group).or_default().insert(id.as_str());
        }
    }
    if chosen.values().any(|apps| apps.len() > 1) {
        return Err(EXCLUSIVE_ERROR.into());
    }
    Ok(())
}

/// Paso 7: solo las apps que el plan propone o deja añadir en este nivel.
pub fn check_notif_packages(plan: &NotifPlan, packages: &[String]) -> Result<(), String> {
    let allowed: BTreeSet<&str> = plan
        .rows
        .iter()
        .chain(&plan.user_apps)
        .chain(&plan.system_apps)
        .map(|r| r.package.as_str())
        .collect();
    if packages.iter().all(|p| allowed.contains(p.as_str())) {
        Ok(())
    } else {
        Err(NOT_IN_PLAN_ERROR.into())
    }
}

/// Solo teclados que `keyboard_choices` ofrece.
pub fn check_keyboard(choices: &[KeyboardChoice], id: &str) -> Result<(), String> {
    if choices.iter().any(|c| c.id == id) {
        Ok(())
    } else {
        Err(NOT_IN_PLAN_ERROR.into())
    }
}

/// Parada y comprobación del paso 5 que valen para el informe. Si se paró el congelado, la suya
/// (la de los ajustes es anterior); si no, la de la última fase que escribió.
pub fn bypass_check(out: &BypassOutcome) -> (Option<&StopReason>, Option<&PostCheck>) {
    if let Some(freeze) = &out.freeze {
        if freeze.stopped.is_some() {
            return (freeze.stopped.as_ref(), freeze.last_postcheck.as_ref());
        }
    }
    let checked = out
        .tweaks
        .last_postcheck
        .as_ref()
        .or(out.freeze.as_ref().and_then(|f| f.last_postcheck.as_ref()));
    (out.tweaks.stopped.as_ref(), checked)
}

/// Apps de prioridad 1 de GitHub cuya última instalación falló y que siguen sin estar en el
/// móvil: cada una frena la puerta del paso 4 con su motivo en español.
pub fn unexplained_failures(
    catalog: &Catalog,
    last: &BTreeMap<String, InstallResult>,
    installed: &BTreeSet<String>,
    marked: &BTreeSet<String>,
) -> Vec<String> {
    catalog
        .github
        .iter()
        .filter(|a| a.priority == 1 && !marked.contains(&a.id))
        .filter_map(|a| {
            let result = last.get(&a.id).filter(|r| !r.is_ok())?;
            let present = std::iter::once(&a.package)
                .chain(a.secondary_package.as_ref())
                .all(|p| installed.contains(p));
            (!present).then(|| format!("No se pudo instalar {}: {}", a.name, result.message_es()))
        })
        .collect()
}

/// Puerta del paso 8: abierta cuando todas las guías del perfil están confirmadas. `guides` son
/// (id, título).
pub fn phone_settings_gate(guides: &[(String, String)], done: &BTreeSet<String>) -> Gate {
    let reasons: Vec<String> = guides
        .iter()
        .filter(|(id, _)| !done.contains(id))
        .map(|(_, title)| format!("Falta confirmar la guía «{title}»."))
        .collect();
    Gate {
        open: reasons.is_empty(),
        reasons,
    }
}

/// Qué abre `open_slide`. Un paquete solo se admite en la guía de las 4 reglas y en una
/// diapositiva que abre la ficha de una app; y debe ser uno de `allowed`.
pub fn resolve_open(
    guide_id: &str,
    open: &OpenOnPhone,
    package: Option<String>,
    allowed: &BTreeSet<String>,
) -> Result<OpenOnPhone, String> {
    let per_app = guide_id == PACKAGE_SLIDE_GUIDE
        && open.action == APP_DETAILS_ACTION
        && open.package.is_none();
    match package {
        Some(p) if per_app && allowed.contains(&p) => Ok(OpenOnPhone {
            action: open.action.clone(),
            package: Some(p),
        }),
        Some(_) if per_app => Err(NOT_IN_PLAN_ERROR.into()),
        Some(_) => Err("Esta diapositiva no abre la ficha de una app concreta.".into()),
        None if per_app => Err("Elige primero la app que quieres abrir.".into()),
        None => Ok(open.clone()),
    }
}

/// Pone nombre a cada app de las reglas manuales: el del catálogo o, si no hay, el paquete.
pub fn name_rules(rules: Vec<ManualRules>, catalog: &Catalog) -> Vec<ManualRules> {
    let names: BTreeMap<&str, &str> = catalog
        .github
        .iter()
        .map(|a| (a.package.as_str(), a.name.as_str()))
        .chain(
            catalog
                .google
                .iter()
                .map(|a| (a.package.as_str(), a.name.as_str())),
        )
        .chain(
            catalog
                .optional
                .iter()
                .map(|a| (a.package.as_str(), a.name.as_str())),
        )
        .collect();
    rules
        .into_iter()
        .map(|mut r| {
            if r.name.is_none() {
                r.name = Some(
                    names
                        .get(r.package.as_str())
                        .map_or_else(|| r.package.clone(), |n| n.to_string()),
                );
            }
            r
        })
        .collect()
}

fn adb_error_es(e: AdbError) -> String {
    match e {
        AdbError::DeviceLost(_) => {
            format!("{DEVICE_LOST_PREFIX}. Vuelve a conectarlo y repite.")
        }
        other => format!("No se pudo leer el móvil: {other}"),
    }
}

fn catalog_of(profile: &Profile) -> Result<Catalog, String> {
    parse_catalog(&profile.apps)
}

/// Lo que necesitan las órdenes de escritura de los pasos 4, 5 y 7: la copia original, la de
/// esta ejecución releída del móvil y el nombre de la sesión.
struct StepWrite {
    current: Snapshot,
    original: Snapshot,
    session: String,
}

fn step_write_inputs(st: &AppState) -> Result<StepWrite, String> {
    let d = debloat_inputs(st)?;
    let current = refresh_current(st, &d.current)?;
    Ok(StepWrite {
        current,
        original: d.original,
        session: d.session,
    })
}

/// Copia para solo leer (puertas y comprobaciones): la de esta ejecución si es de este móvil y,
/// si no, la original, releída del móvil. No pisa la copia de la ejecución.
fn read_snapshot(st: &AppState, serial: &str, original: &Snapshot) -> Result<Snapshot, String> {
    let base = st
        .snapshot
        .lock()
        .unwrap()
        .clone()
        .filter(|s| s.serial == serial)
        .unwrap_or_else(|| original.clone());
    refresh(&adb_for(st, serial)?, &base)
}

fn emit_tweak_progress(app: &AppHandle) -> impl FnMut(&Progress) + '_ {
    move |p| {
        let _ = app.emit("tweak-progress", p);
    }
}

/// Lee, cambia y guarda `progress.json` del móvil `serial`.
fn update_progress_in(
    store: &SessionStore,
    lock: &Mutex<()>,
    serial: &str,
    change: impl FnOnce(&mut DeviceProgress),
) -> Result<DeviceProgress, String> {
    let _guard = lock.lock().unwrap_or_else(|p| p.into_inner());
    let mut progress = load_progress(store, serial);
    change(&mut progress);
    save_progress(store, serial, &progress)
        .map_err(|e| format!("No se pudo guardar el progreso: {e}"))?;
    Ok(load_progress(store, serial))
}

fn update_progress(
    st: &AppState,
    serial: &str,
    change: impl FnOnce(&mut DeviceProgress),
) -> Result<DeviceProgress, String> {
    update_progress_in(&st.store, &st.progress_lock, serial, change)
}

/// Tras intentar poner el teclado: se anota que el usuario lo ELIGIÓ, salga como salga (la puerta
/// del paso 4 exige entonces que sea el predeterminado). Si no se puede guardar el progreso, el
/// resultado del móvil no se pierde: el error va a la consola.
pub fn finish_set_keyboard(
    store: &SessionStore,
    lock: &Mutex<()>,
    serial: &str,
    outcome: TweakOutcome,
) -> TweakOutcome {
    if let Err(e) = update_progress_in(store, lock, serial, |p| p.keyboard_chosen = true) {
        eprintln!("{e}");
    }
    outcome
}

fn phone_serial(st: &AppState) -> Result<String, String> {
    session_info(st)
        .map(|(serial, _)| serial)
        .ok_or_else(|| NO_PHONE_ERROR.to_string())
}

/// Paso 4: apps que se pueden instalar, con su estado en el móvil.
#[tauri::command]
pub async fn install_plan(app: AppHandle) -> Result<InstallPlan, String> {
    blocking(&app, |app| {
        let st = app.state::<AppState>();
        st.runner.set_step(StepId::InstallApps);
        let d = debloat_inputs(&st)?;
        let current = refresh_current(&st, &d.current)?;
        let catalog = catalog_of(&*profile_of(&st, &current)?)?;
        let mut plan = plan_install(&catalog, &current, level(&st));
        let progress = load_progress(&st.store, &current.serial);
        mark_rows(&mut plan, &progress.manual_installed);
        Ok(plan)
    })
    .await
}

/// Las filas del plan que el usuario marcó a mano (y que el móvil aún no da por instaladas).
pub fn mark_rows(plan: &mut InstallPlan, manual: &BTreeSet<String>) {
    for r in &mut plan.rows {
        r.marked = manual.contains(&r.id) && r.status != inst::AppStatus::Installed;
    }
}

/// Paquetes de las apps del plan marcadas a mano.
pub fn marked_packages(plan: &InstallPlan, manual: &BTreeSet<String>) -> BTreeSet<String> {
    plan.rows
        .iter()
        .filter(|r| manual.contains(&r.id))
        .flat_map(|r| r.packages.iter().cloned())
        .collect()
}

/// Paso 4: el usuario dice que una app del plan está bien instalada aunque Globbie no lo vea
/// (`marked` = true), o quita esa marca. Solo cambia el progreso guardado en el PC.
#[tauri::command]
pub async fn mark_app_installed(
    app: AppHandle,
    id: String,
    marked: bool,
) -> Result<DeviceProgress, String> {
    blocking(&app, move |app| {
        let st = app.state::<AppState>();
        st.runner.set_step(StepId::InstallApps);
        let serial = phone_serial(&st)?;
        let original = original_of(&st, &serial)?;
        let catalog = catalog_of(&*step_profile(&st, &original)?)?;
        let plan = plan_install(&catalog, &original, level(&st));
        if !plan.rows.iter().any(|r| r.id == id) {
            return Err(NOT_IN_PLAN_ERROR.into());
        }
        update_progress(&st, &serial, |p| {
            if marked {
                p.manual_installed.insert(id);
            } else {
                p.manual_installed.remove(&id);
            }
        })
    })
    .await
}

/// Pasos 4 a 8: el usuario sigue aunque la puerta esté cerrada («Continuar igualmente»). Queda
/// anotado como forzado. No toca el móvil: los pasos siguientes siguen comprobando lo suyo
/// (verificador, intocables, copia original) antes de cada cambio. Nunca con una alerta roja
/// sin resolver.
#[tauri::command]
pub async fn force_step(app: AppHandle, step: StepId) -> Result<DeviceProgress, String> {
    blocking(&app, move |app| {
        let st = app.state::<AppState>();
        st.runner.set_step(step);
        if !has_gate(step) {
            return Err(FORCE_NOT_ALLOWED_ERROR.into());
        }
        let _turn = take_write_lock(&st.write_lock)?;
        let serial = phone_serial(&st)?;
        journal_for_writing(&st.store, &serial)?;
        update_progress(&st, &serial, |p| {
            p.steps.insert(step, StepMark::Done);
            p.forced_steps.insert(step);
        })
    })
    .await
}

/// Descarga e instala las apps elegidas (solo del plan del nivel guardado, como mucho una por
/// grupo excluyente). Emite `app-install-progress` y se queda con el último resultado de cada app.
#[tauri::command]
pub async fn install_apps(app: AppHandle, ids: Vec<String>) -> Result<InstallOutcome, String> {
    blocking(&app, move |app| {
        let st = app.state::<AppState>();
        st.runner.set_step(StepId::InstallApps);
        let _turn = take_write_lock(&st.write_lock)?;
        let w = step_write_inputs(&st)?;
        let profile = &*profile_of(&st, &w.current)?;
        let catalog = catalog_of(profile)?;
        check_install_ids(
            &catalog,
            &plan_install(&catalog, &w.current, level(&st)),
            &ids,
        )?;
        let mut journal = journal_for_writing(&st.store, &w.current.serial)?;
        let adb = adb_for(&st, &w.current.serial)?;
        let cache = st.store.work_dir().join("apks");
        let mut progress = |p: &AppInstallProgress| {
            let _ = app.emit("app-install-progress", p);
        };
        let check = InstallCheck {
            profile,
            original: &w.original,
        };
        let outcome = inst::install_github(
            &adb,
            &st.http,
            &cache,
            &mut journal,
            &w.session,
            &catalog,
            &check,
            &ids,
            &mut progress,
        )
        .map_err(|e| format!("No se pudo guardar el historial de instalaciones: {e}"))?;
        remember_postcheck(
            &st,
            outcome.stopped.as_ref(),
            outcome.last_postcheck.as_ref(),
        );
        {
            let mut last = st.last_installs.lock().unwrap();
            let mine = last.entry(w.current.serial.clone()).or_default();
            for (id, result) in &outcome.results {
                mine.insert(id.clone(), result.clone());
            }
        }
        // La copia de la ejecución al día: lo recién instalado ya no sale como «falta».
        let _ = refresh_current(&st, &w.current);
        Ok(outcome)
    })
    .await
}

/// Instala un `.apk`, `.apkm` o `.apks` que arrastra el usuario. Devuelve el paquete nuevo, si
/// se detecta, y la comprobación del móvil de después (con alerta roja viene `stopped`).
#[tauri::command]
pub async fn install_dropped(app: AppHandle, path: String) -> Result<DroppedOutcome, String> {
    blocking(&app, move |app| {
        let st = app.state::<AppState>();
        st.runner.set_step(StepId::InstallApps);
        let _turn = take_write_lock(&st.write_lock)?;
        let d = debloat_inputs(&st)?;
        let mut journal = journal_for_writing(&st.store, &d.current.serial)?;
        let adb = adb_for(&st, &d.current.serial)?;
        let check = InstallCheck {
            profile: &*profile_of(&st, &d.current)?,
            original: &d.original,
        };
        let out = inst::install_dropped(
            &adb,
            &mut journal,
            &d.session,
            &check,
            Path::new(&path),
            &st.store.work_dir(),
        )
        .map_err(|e| format!("No se pudo guardar el historial de instalaciones: {e}"))?;
        remember_postcheck(&st, out.stopped.as_ref(), out.last_postcheck.as_ref());
        let _ = refresh_current(&st, &d.current);
        Ok(out)
    })
    .await
}

/// Abre la ficha de una app de Google en Play Store del móvil (no cambia nada en él).
#[tauri::command]
pub async fn open_play_store(app: AppHandle, package: String) -> Result<(), String> {
    blocking(&app, move |app| {
        let st = app.state::<AppState>();
        st.runner.set_step(StepId::InstallApps);
        let d = debloat_inputs(&st)?;
        let current = refresh_current(&st, &d.current)?;
        let catalog = catalog_of(&*profile_of(&st, &current)?)?;
        inst::open_in_play_store(
            &adb_for(&st, &current.serial)?,
            &catalog,
            &current,
            &package,
        )
    })
    .await
}

/// ¿Está ese paquete instalado ahora? (sondeo mientras el usuario instala desde Play Store)
#[tauri::command]
pub async fn package_installed(app: AppHandle, package: String) -> Result<bool, String> {
    blocking(&app, move |app| {
        let st = app.state::<AppState>();
        st.runner.set_step(StepId::InstallApps);
        let valid = !package.is_empty()
            && package
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_'));
        if !valid {
            return Err(NOT_IN_PLAN_ERROR.into());
        }
        let serial = phone_serial(&st)?;
        inst::installed_now(&adb_for(&st, &serial)?, &package).map_err(adb_error_es)
    })
    .await
}

/// Los Gboard que se pueden poner como teclado predeterminado.
#[tauri::command]
pub async fn keyboard_choices(app: AppHandle) -> Result<Vec<KeyboardChoice>, String> {
    blocking(&app, |app| {
        let st = app.state::<AppState>();
        st.runner.set_step(StepId::InstallApps);
        let serial = phone_serial(&st)?;
        inst::keyboard_choices(&adb_for(&st, &serial)?).map_err(adb_error_es)
    })
    .await
}

/// Activa un Gboard y lo pone como predeterminado (solo uno de `keyboard_choices`). Emite
/// `tweak-progress`.
#[tauri::command]
pub async fn set_keyboard(app: AppHandle, id: String) -> Result<TweakOutcome, String> {
    blocking(&app, move |app| {
        let st = app.state::<AppState>();
        st.runner.set_step(StepId::InstallApps);
        let _turn = take_write_lock(&st.write_lock)?;
        let w = step_write_inputs(&st)?;
        let adb = adb_for(&st, &w.current.serial)?;
        check_keyboard(&inst::keyboard_choices(&adb).map_err(adb_error_es)?, &id)?;
        let ctx = WriteContext {
            profile: &*profile_of(&st, &w.current)?,
            current: &w.current,
            original: Some(&w.original),
        };
        let mut journal = journal_for_writing(&st.store, &w.current.serial)?;
        let mut progress = emit_tweak_progress(app);
        let outcome = inst::set_keyboard(&adb, &ctx, &mut journal, &w.session, &id, &mut progress)
            .map_err(|e| format!("No se pudo guardar el historial de ajustes: {e}"))?;
        remember_postcheck(
            &st,
            outcome.stopped.as_ref(),
            outcome.last_postcheck.as_ref(),
        );
        Ok(finish_set_keyboard(
            &st.store,
            &st.progress_lock,
            &w.current.serial,
            outcome,
        ))
    })
    .await
}

/// Paso 5: qué haría con el móvil de ahora (solo lecturas).
#[tauri::command]
pub async fn bypass_plan(app: AppHandle) -> Result<BypassPlan, String> {
    blocking(&app, |app| {
        let st = app.state::<AppState>();
        st.runner.set_step(StepId::InstallerBypass);
        let w = step_write_inputs(&st)?;
        let ctx = WriteContext {
            profile: &*profile_of(&st, &w.current)?,
            current: &w.current,
            original: Some(&w.original),
        };
        Ok(plan_bypass(&ctx))
    })
    .await
}

/// Hace el paso 5. Emite `tweak-progress` (el congelado del filtro de Vivo
/// es una limpieza de un solo paquete).
#[tauri::command]
pub async fn apply_bypass(app: AppHandle) -> Result<BypassOutcome, String> {
    blocking(&app, |app| {
        let st = app.state::<AppState>();
        st.runner.set_step(StepId::InstallerBypass);
        let _turn = take_write_lock(&st.write_lock)?;
        let w = step_write_inputs(&st)?;
        let ctx = WriteContext {
            profile: &*profile_of(&st, &w.current)?,
            current: &w.current,
            original: Some(&w.original),
        };
        let mut journal = journal_for_writing(&st.store, &w.current.serial)?;
        let adb = adb_for(&st, &w.current.serial)?;
        let mut progress = emit_tweak_progress(app);
        let outcome = byp::apply_bypass(&adb, &ctx, &mut journal, &w.session, &mut progress)
            .map_err(|e| format!("No se pudo aplicar el paso: {e}"))?;
        let (stopped, checked) = bypass_check(&outcome);
        remember_postcheck(&st, stopped, checked);
        let _ = refresh_current(&st, &w.current);
        Ok(outcome)
    })
    .await
}

/// Paso 7: apps que conviene blindar y si ya lo están.
#[tauri::command]
pub async fn notifications_plan(app: AppHandle) -> Result<NotifPlan, String> {
    blocking(&app, |app| {
        let st = app.state::<AppState>();
        st.runner.set_step(StepId::Notifications);
        let w = step_write_inputs(&st)?;
        let profile = &*profile_of(&st, &w.current)?;
        let catalog = catalog_of(profile)?;
        Ok(plan_notifications(
            profile,
            &catalog,
            &w.current,
            level(&st),
        ))
    })
    .await
}

/// Aplica los cuatro ajustes a cada app (las que el plan propone o deja añadir en
/// este nivel). Emite `tweak-progress`.
#[tauri::command]
pub async fn apply_notifications(
    app: AppHandle,
    packages: Vec<String>,
) -> Result<TweakOutcome, String> {
    blocking(&app, move |app| {
        let st = app.state::<AppState>();
        st.runner.set_step(StepId::Notifications);
        let _turn = take_write_lock(&st.write_lock)?;
        let w = step_write_inputs(&st)?;
        let profile = &*profile_of(&st, &w.current)?;
        let catalog = catalog_of(profile)?;
        let adb = adb_for(&st, &w.current.serial)?;
        let plan = plan_notifications(profile, &catalog, &w.current, level(&st));
        check_notif_packages(&plan, &packages)?;
        let ctx = WriteContext {
            profile,
            current: &w.current,
            original: Some(&w.original),
        };
        let mut journal = journal_for_writing(&st.store, &w.current.serial)?;
        let mut progress = emit_tweak_progress(app);
        let outcome = notif::apply_notifications(
            &adb,
            &ctx,
            &mut journal,
            &w.session,
            &packages,
            &mut progress,
        )
        .map_err(|e| format!("No se pudo guardar el historial de ajustes: {e}"))?;
        remember_postcheck(
            &st,
            outcome.stopped.as_ref(),
            outcome.last_postcheck.as_ref(),
        );
        Ok(outcome)
    })
    .await
}

/// Inicio automático e inicio asociado de cada app, leídos del móvil. `None` si el perfil no
/// sabe leerlos (solo Vivo por ahora). No cambia nada en el móvil.
#[tauri::command]
pub async fn autostart_states(
    app: AppHandle,
    packages: Vec<String>,
) -> Result<Option<Vec<AutostartState>>, String> {
    blocking(&app, move |app| {
        let st = app.state::<AppState>();
        let serial = phone_serial(&st)?;
        let original = original_of(&st, &serial)?;
        let profile = &*step_profile(&st, &original)?;
        let Some(providers) = profile.settings.autostart.as_ref() else {
            return Ok(None);
        };
        if let Some(bad) = packages
            .iter()
            .find(|p| !globbie_core::adb::guard::is_package(p))
        {
            return Err(format!("Paquete no válido: {bad}"));
        }
        read_autostart(&adb_for(&st, &serial)?, providers, &packages)
            .map(Some)
            .map_err(adb_error_es)
    })
    .await
}

/// Apps blindadas en el paso 7 para las «4 reglas manuales» del paso 8, con su nombre.
#[tauri::command]
pub async fn manual_rules(app: AppHandle) -> Result<Vec<ManualRules>, String> {
    blocking(&app, |app| {
        let st = app.state::<AppState>();
        st.runner.set_step(StepId::PhoneSettings);
        let serial = phone_serial(&st)?;
        let original = original_of(&st, &serial)?;
        let catalog = catalog_of(&*step_profile(&st, &original)?)?;
        let journal = open_journal(&st, &serial)?;
        Ok(name_rules(notif::manual_rules(&journal), &catalog))
    })
    .await
}

fn guide_titles(
    st: &AppState,
    profile: &Profile,
    ids: &[String],
) -> Vec<(String, String, Option<String>)> {
    ids.iter()
        .map(|id| {
            let loaded = load_guide(&st.profiles_dir, &profile.id, id);
            let title = loaded
                .as_ref()
                .map(|g| g.title.clone())
                .unwrap_or_else(|_| id.clone());
            let title_en = loaded.ok().and_then(|g| g.en.map(|en| en.title));
            (id.clone(), title, title_en)
        })
        .collect()
}

/// Una guía del paso 8: su id y su título. `title_en` solo si hay inglés.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GuideRef {
    pub id: String,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_en: Option<String>,
}

/// Guías del paso 8 «Ajustes en el móvil» del perfil de este móvil, en su orden.
#[tauri::command]
pub async fn phone_settings_guides(app: AppHandle) -> Result<Vec<GuideRef>, String> {
    blocking(&app, |app| {
        let st = app.state::<AppState>();
        st.runner.set_step(StepId::PhoneSettings);
        let serial = phone_serial(&st)?;
        let original = original_of(&st, &serial)?;
        let profile = &*step_profile(&st, &original)?;
        Ok(guide_refs(&st, profile, &profile.phone_settings_guides))
    })
    .await
}

fn guide_refs(st: &AppState, profile: &Profile, ids: &[String]) -> Vec<GuideRef> {
    guide_titles(st, profile, ids)
        .into_iter()
        .map(|(id, title, title_en)| GuideRef {
            id,
            title,
            title_en,
        })
        .collect()
}

/// Pares (id, título) para la puerta del paso: el título en español, como hasta ahora.
fn guide_pairs(st: &AppState, profile: &Profile, ids: &[String]) -> Vec<(String, String)> {
    guide_titles(st, profile, ids)
        .into_iter()
        .map(|(id, title, _)| (id, title))
        .collect()
}

/// Guías del paso 5 (lo que el móvil no deja hacer por ADB se hace a mano con ellas).
#[tauri::command]
pub async fn installer_bypass_guides(app: AppHandle) -> Result<Vec<GuideRef>, String> {
    blocking(&app, |app| {
        let st = app.state::<AppState>();
        st.runner.set_step(StepId::InstallerBypass);
        let serial = phone_serial(&st)?;
        let original = original_of(&st, &serial)?;
        let profile = &*step_profile(&st, &original)?;
        Ok(guide_refs(&st, profile, &profile.installer_bypass_guides))
    })
    .await
}

/// La puerta de un paso (lee el móvil) y si el paso hace falta.
fn step_state(st: &AppState, step: StepId) -> Result<StepState, String> {
    if !has_gate(step) {
        return Err(NO_GATE_ERROR.into());
    }
    let serial = phone_serial(st)?;
    let original = original_of(st, &serial)?;
    let profile = &*step_profile(st, &original)?;
    let progress = load_progress(&st.store, &serial);
    if step == StepId::Debloat {
        // Lo dice el historial: no hace falta leer el móvil.
        return Ok(StepState {
            gate: debloat::debloat_gate(&open_journal(st, &serial)?),
            not_needed: false,
        });
    }
    if step == StepId::PhoneSettings {
        let guides = guide_pairs(st, profile, &profile.phone_settings_guides);
        return Ok(StepState {
            gate: phone_settings_gate(&guides, &progress.guides_done),
            not_needed: guides.is_empty(),
        });
    }
    let adb = adb_for(st, &serial)?;
    let current = read_snapshot(st, &serial, &original)?;
    let catalog = catalog_of(profile)?;
    match step {
        StepId::InstallApps => {
            let plan = plan_install(&catalog, &current, level(st));
            if plan.rows.is_empty() {
                // Un perfil sin catálogo de apps (Samsung) no tiene nada que instalar.
                return Ok(StepState {
                    gate: Gate {
                        open: true,
                        reasons: Vec::new(),
                    },
                    not_needed: true,
                });
            }
            let marked = marked_packages(&plan, &progress.manual_installed);
            let mut gate = inst::install_gate(&adb, &catalog, progress.keyboard_chosen, &marked)
                .map_err(adb_error_es)?;
            let last = st
                .last_installs
                .lock()
                .unwrap()
                .get(&serial)
                .cloned()
                .unwrap_or_default();
            gate.reasons.extend(unexplained_failures(
                &catalog,
                &last,
                &current.packages.all,
                &progress.manual_installed,
            ));
            gate.open = gate.reasons.is_empty();
            Ok(StepState {
                gate,
                not_needed: false,
            })
        }
        StepId::InstallerBypass => {
            let ctx = WriteContext {
                profile,
                current: &current,
                original: Some(&original),
            };
            let mut gate = bypass_gate(&adb, profile, &original).map_err(adb_error_es)?;
            let guides = guide_pairs(st, profile, &profile.installer_bypass_guides);
            gate.reasons
                .extend(phone_settings_gate(&guides, &progress.guides_done).reasons);
            gate.open = gate.reasons.is_empty();
            Ok(StepState {
                gate,
                not_needed: !plan_bypass(&ctx).needed,
            })
        }
        _ => {
            let journal = open_journal(st, &serial)?;
            let plan = plan_notifications(profile, &catalog, &current, level(st));
            Ok(StepState {
                gate: notifications_gate(&adb, &journal).map_err(adb_error_es)?,
                not_needed: plan.rows.is_empty(),
            })
        }
    }
}

/// ¿Se puede pasar al paso siguiente? Para los pasos 4, 5, 7 y 8.
#[tauri::command]
pub async fn step_gate(app: AppHandle, step: StepId) -> Result<Gate, String> {
    blocking(&app, move |app| {
        let st = app.state::<AppState>();
        st.runner.set_step(step);
        step_state(&st, step).map(|s| s.gate)
    })
    .await
}

/// Progreso guardado del móvil de la sesión (pasos marcados y guías confirmadas).
#[tauri::command]
pub async fn get_progress(app: AppHandle) -> Result<DeviceProgress, String> {
    blocking(&app, |app| {
        let st = app.state::<AppState>();
        let serial = phone_serial(&st)?;
        Ok(load_progress(&st.store, &serial))
    })
    .await
}

/// Marca un paso como hecho (puerta abierta) u omitido (el paso no hace falta).
#[tauri::command]
pub async fn mark_step(
    app: AppHandle,
    step: StepId,
    mark: StepMark,
) -> Result<DeviceProgress, String> {
    blocking(&app, move |app| {
        let st = app.state::<AppState>();
        st.runner.set_step(step);
        let _turn = take_write_lock(&st.write_lock)?;
        let serial = phone_serial(&st)?;
        // Con una alerta roja sin resolver ningún paso se da por hecho (ni se omite).
        journal_for_writing(&st.store, &serial)?;
        let state = step_state(&st, step)?;
        check_mark(mark, &state)?;
        update_progress(&st, &serial, |p| {
            p.steps.insert(step, mark);
            p.forced_steps.remove(&step);
        })
    })
    .await
}

/// ¿Es una guía que se confirma en el paso 5 o en el paso 8 de este perfil?
pub fn is_step_guide(profile: &Profile, guide_id: &str) -> bool {
    profile
        .phone_settings_guides
        .iter()
        .chain(&profile.installer_bypass_guides)
        .any(|g| g == guide_id)
}

/// Confirma una guía del paso 5 o del paso 8 (solo las del perfil).
#[tauri::command]
pub async fn confirm_guide(app: AppHandle, guide_id: String) -> Result<DeviceProgress, String> {
    blocking(&app, move |app| {
        let st = app.state::<AppState>();
        st.runner.set_step(StepId::PhoneSettings);
        let serial = phone_serial(&st)?;
        let original = original_of(&st, &serial)?;
        let profile = &*step_profile(&st, &original)?;
        if !is_step_guide(profile, &guide_id) {
            return Err(NOT_IN_PLAN_ERROR.into());
        }
        update_progress(&st, &serial, |p| {
            p.guides_done.insert(guide_id);
        })
    })
    .await
}

/// La diapositiva de una guía del perfil de este móvil.
fn slide_of(
    st: &AppState,
    profile: &Profile,
    guide_id: &str,
    slide: usize,
) -> Result<globbie_core::profiles::SlideDto, String> {
    let guide = load_guide(&st.profiles_dir, &profile.id, guide_id).map_err(guide_error_es)?;
    guide
        .slides
        .into_iter()
        .nth(slide)
        .ok_or_else(|| "Esa diapositiva no existe.".to_string())
}

/// Lee el móvil y dice si ya se cumple la comprobación de la diapositiva.
#[tauri::command]
pub async fn run_slide_check(
    app: AppHandle,
    guide_id: String,
    slide: usize,
) -> Result<bool, String> {
    blocking(&app, move |app| {
        let st = app.state::<AppState>();
        st.runner.set_step(StepId::PhoneSettings);
        let serial = phone_serial(&st)?;
        let original = original_of(&st, &serial)?;
        let profile = &*step_profile(&st, &original)?;
        let check = slide_of(&st, profile, &guide_id, slide)?
            .check
            .ok_or("Esta diapositiva no tiene comprobación.")?;
        run_check(&adb_for(&st, &serial)?, &check).map_err(adb_error_es)
    })
    .await
}

/// Abre en el móvil la pantalla de Ajustes de la diapositiva (no cambia nada en él). `package`
/// solo para las diapositivas de la guía de las 4 reglas, con una app de `manual_rules` o una del
/// plan del paso 7 que ya está hecha.
#[tauri::command]
pub async fn open_slide(
    app: AppHandle,
    guide_id: String,
    slide: usize,
    package: Option<String>,
) -> Result<(), String> {
    blocking(&app, move |app| {
        let st = app.state::<AppState>();
        st.runner.set_step(StepId::PhoneSettings);
        let serial = phone_serial(&st)?;
        let original = original_of(&st, &serial)?;
        let profile = &*step_profile(&st, &original)?;
        let open = slide_of(&st, profile, &guide_id, slide)?
            .open
            .ok_or("Esta diapositiva no abre ninguna pantalla del móvil.")?;
        let mut allowed = BTreeSet::new();
        if package.is_some() && guide_id == PACKAGE_SLIDE_GUIDE {
            let catalog = catalog_of(profile)?;
            let journal = open_journal(&st, &serial)?;
            allowed.extend(notif::manual_rules(&journal).into_iter().map(|r| r.package));
            // Las apps que ya estaban bien antes de Globbie no dejan línea en el historial.
            let current = read_snapshot(&st, &serial, &original)?;
            allowed.extend(
                plan_notifications(profile, &catalog, &current, level(&st))
                    .rows
                    .into_iter()
                    .filter(|r| r.done)
                    .map(|r| r.package),
            );
        }
        let open = resolve_open(&guide_id, &open, package, &allowed)?;
        open_on_phone(&adb_for(&st, &serial)?, &open)
    })
    .await
}

/// Carpeta de perfiles: la de recursos empaquetados o, en desarrollo, la del repositorio.
pub fn profiles_dir(app: &AppHandle) -> PathBuf {
    app.path()
        .resource_dir()
        .map(|d| d.join("profiles"))
        .ok()
        .filter(|p| p.is_dir())
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../profiles"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use globbie_core::adb::AdbVersion;
    use globbie_core::toolchain::{AdbCandidate, AdbSource, ToolchainState};
    use std::path::PathBuf;

    fn v(major: u32, minor: u32, micro: u32) -> AdbVersion {
        AdbVersion {
            major,
            minor,
            micro,
        }
    }

    fn cand(path: &str, source: AdbSource, version: Option<AdbVersion>) -> AdbCandidate {
        AdbCandidate {
            exe: PathBuf::from(path),
            source,
            version,
        }
    }

    #[test]
    fn wifi_address_only_serves_the_phone_it_belongs_to() {
        let slot = SessionSlot {
            serial: Some("R5CT9XK2QA".into()),
            adb_serial: Some("192.168.1.20:41234".into()),
            dir: None,
        };
        assert_eq!(adb_target(&slot, "R5CT9XK2QA"), "192.168.1.20:41234");
        // Copia de otro móvil: nunca por la conexión de este.
        assert_eq!(adb_target(&slot, "OTRO1234"), "OTRO1234");

        let confirm = |found: Option<&str>| {
            let r = globbie_core::runner::FakeRunner::new();
            if let Some(f) = found {
                r.on_ok(
                    "adb -s 192.168.1.20:41234 shell getprop ro.serialno",
                    &format!("{f}\n"),
                );
            }
            let adb =
                Adb::new(&r, PathBuf::from("adb")).with_serial(adb_target(&slot, "R5CT9XK2QA"));
            confirm_phone(&adb, "192.168.1.20:41234", "R5CT9XK2QA")
        };
        assert_eq!(confirm(Some("R5CT9XK2QA")), Ok(()));
        for bad in [Some("OTRO1234"), None] {
            assert!(confirm(bad).unwrap_err().starts_with(DEVICE_LOST_PREFIX));
        }
    }

    #[test]
    fn toolchain_dto_states() {
        let c = cand("/a/adb", AdbSource::AndroidStudio, Some(v(35, 0, 2)));
        let all = vec![c.clone()];

        let d = toolchain_dto(&ToolchainState::Missing, &[], None, None, None);
        assert_eq!(d.state, "missing");
        assert!(d.current.is_none() && d.latest.is_none() && d.candidates.is_empty());

        let outdated = ToolchainState::Outdated {
            current: c.clone(),
            latest: v(37, 0, 3),
        };
        let d = toolchain_dto(&outdated, &all, Some(v(37, 0, 3)), None, None);
        assert_eq!(d.state, "outdated");
        assert_eq!(d.latest.as_deref(), Some("37.0.3"));
        let cur = d.current.unwrap();
        assert_eq!(cur.source, "android_studio");
        assert_eq!(cur.version.as_deref(), Some("35.0.2"));
        assert_eq!(cur.path, "/a/adb");

        let d = toolchain_dto(
            &ToolchainState::UpToDate(c.clone()),
            &all,
            Some(v(35, 0, 2)),
            None,
            None,
        );
        assert_eq!(d.state, "up_to_date");

        let d = toolchain_dto(&ToolchainState::LatestUnknown(c), &all, None, None, None);
        assert_eq!(d.state, "latest_unknown");
        assert_eq!(d.latest, None);
        assert_eq!(d.candidates.len(), 1);
    }

    #[test]
    fn toolchain_dto_license_and_sources() {
        let text = "Licencia".to_string();
        let sha = license_sha256(&text);
        let d = toolchain_dto(
            &ToolchainState::Missing,
            &[],
            None,
            Some(text.clone()),
            Some(&sha),
        );
        assert_eq!(d.license_sha256.as_deref(), Some(sha.as_str()));
        assert!(d.license_accepted);
        let d = toolchain_dto(
            &ToolchainState::Missing,
            &[],
            None,
            Some(text),
            Some("otro"),
        );
        assert!(!d.license_accepted);
        let d = toolchain_dto(&ToolchainState::Missing, &[], None, None, Some(&sha));
        assert!(!d.license_accepted && d.license_sha256.is_none());
        assert_eq!(source_str(AdbSource::Globbie), "globbie");
        assert_eq!(source_str(AdbSource::LooseFolder), "loose_folder");
        assert_eq!(source_str(AdbSource::Path), "path");
    }

    const NO_LICENSE: &str = "No se pudo obtener la licencia del SDK; inténtalo más tarde";
    const NOT_ACCEPTED: &str = "Antes de descargar hay que aceptar la licencia del SDK de Android.";

    #[test]
    fn up_to_date_uses_existing_without_license() {
        let c = cand("/a/adb", AdbSource::Globbie, Some(v(37, 0, 3)));
        let st = ToolchainState::UpToDate(c.clone());
        // Licencia nunca aceptada, o sin texto (índice caído): no importa, no se descarga.
        assert_eq!(
            toolchain_plan(&st, Some("Licencia"), None),
            ToolchainPlan::UseExisting(c.clone())
        );
        assert_eq!(
            toolchain_plan(&st, None, None),
            ToolchainPlan::UseExisting(c)
        );
    }

    #[test]
    fn latest_unknown_uses_existing_and_never_downloads() {
        let c = cand("/a/adb", AdbSource::AndroidStudio, Some(v(35, 0, 2)));
        let st = ToolchainState::LatestUnknown(c.clone());
        assert_eq!(
            toolchain_plan(&st, None, None),
            ToolchainPlan::UseExisting(c)
        );
        let text = "Licencia";
        let sha = license_sha256(text);
        let unversioned = ToolchainState::LatestUnknown(cand("/b/adb", AdbSource::Path, None));
        assert!(matches!(
            toolchain_plan(&unversioned, Some(text), Some(&sha)),
            ToolchainPlan::Refuse(_)
        ));
    }

    #[test]
    fn download_needs_license_text_and_acceptance() {
        let text = "Licencia";
        let sha = license_sha256(text);
        let outdated = ToolchainState::Outdated {
            current: cand("/a/adb", AdbSource::LooseFolder, Some(v(33, 0, 1))),
            latest: v(37, 0, 3),
        };
        for st in [ToolchainState::Missing, outdated] {
            assert_eq!(
                toolchain_plan(&st, None, Some(&sha)),
                ToolchainPlan::Refuse(NO_LICENSE.into())
            );
            assert_eq!(
                toolchain_plan(&st, Some(text), None),
                ToolchainPlan::Refuse(NOT_ACCEPTED.into())
            );
            assert_eq!(
                toolchain_plan(&st, Some(text), Some("otro")),
                ToolchainPlan::Refuse(NOT_ACCEPTED.into())
            );
            assert_eq!(
                toolchain_plan(&st, Some(text), Some(&sha)),
                ToolchainPlan::Download
            );
        }
    }

    /// Contrato con la interfaz: Backup reconoce estos textos (ui/src/api.ts).
    #[test]
    fn backup_errors_match_the_ui_contract() {
        let lost = snapshot_error_es(SnapshotError::DeviceLost("error: closed".into()));
        assert!(
            lost.starts_with("Se perdió la conexión con el móvil"),
            "{lost}"
        );
        assert_eq!(NOT_READY_ERROR, "Conecta el móvil antes de hacer la copia");
        assert_eq!(DEVICE_LOST_PREFIX, "Se perdió la conexión con el móvil");
        let api_ts = include_str!("../../ui/src/api.ts");
        assert!(api_ts.contains(
            r#"export const DEVICE_LOST_PREFIX = "Se perdió la conexión con el móvil";"#
        ));
        assert!(api_ts.contains(&format!(
            r#"export const NOT_READY_ERROR = "{NOT_READY_ERROR}";"#
        )));
    }

    #[test]
    fn guide_errors_are_in_spanish() {
        let e = ProfileError::Invalid {
            profile_id: "vivo-originos7".into(),
            message: "la guía «..» no es un nombre válido".into(),
        };
        assert_eq!(
            guide_error_es(e),
            "No se pudo cargar la guía: el perfil vivo-originos7 no es válido: la guía «..» no es un nombre válido"
        );
    }

    #[test]
    fn license_sha256_matches_text() {
        // SHA-256 de "abc" (vector estándar).
        assert_eq!(
            license_sha256("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    // ---- Limpieza, historial e informe ----------------------------------------------

    use globbie_core::adb::PackageState;
    use globbie_core::debloat::plan_debloat;
    use globbie_core::journal::{ChangeEntry, ChangeStatus, Journal, RestoreEntry};
    use globbie_core::profiles::load_profiles;
    use globbie_core::restore::RestoreTarget;
    use globbie_core::safety::{Action, WriteContext};
    use globbie_core::session::SessionStore;
    use globbie_core::snapshot::{DeviceFacts, PackageLists, Snapshot, Soc};

    const SERIAL: &str = "R5CT123";
    const TIER1: &str = "android.autoinstalls.config.samsung";
    const TIER3: &str = "com.google.android.apps.maps";

    /// Perfil empaquetado `id`; la ruta se arma tramo a tramo (también vale en Windows).
    fn profile(id: &str) -> Profile {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("profiles");
        load_profiles(&dir)
            .unwrap()
            .into_iter()
            .find(|p| p.id == id)
            .unwrap()
    }

    fn samsung() -> Profile {
        profile("samsung-oneui")
    }

    /// Copia mínima de un Samsung compatible con `installed` instalados.
    fn snapshot(installed: &[&str]) -> Snapshot {
        let set: std::collections::BTreeSet<String> =
            installed.iter().map(|p| p.to_string()).collect();
        Snapshot {
            schema: 1,
            captured_at: "2026-12-13T10:00:00Z".into(),
            serial: SERIAL.into(),
            props: Default::default(),
            device: DeviceFacts {
                brand: "samsung".into(),
                model: "SM-A576B".into(),
                device: "a57".into(),
                market_name: None,
                android_release: "16".into(),
                sdk: 36,
                build_display: String::new(),
                rom_version: Some("90000".into()),
                soc: Soc::Unknown,
                abi: "arm64-v8a".into(),
            },
            packages: PackageLists {
                all: set.clone(),
                system: set,
                disabled: Default::default(),
                third_party: Default::default(),
                uninstalled_user0: Default::default(),
            },
            ime_enabled: Vec::new(),
            settings: Vec::new(),
            listed: Vec::new(),
            deviceidle_whitelist: Vec::new(),
            crash_log: String::new(),
            profile_match: MatchResult::Supported {
                profile_id: "samsung-oneui".into(),
                tested: false,
            },
            untouchable_present: 0,
            settings_all: Default::default(),
            package_paths: Default::default(),
        }
    }

    fn pkgs(list: &[&str]) -> Vec<String> {
        list.iter().map(|p| p.to_string()).collect()
    }

    #[test]
    fn novato_cannot_apply_a_tier_3_package() {
        let profile = samsung();
        let snap = snapshot(&[TIER1, TIER3]);
        let ctx = WriteContext {
            profile: &profile,
            current: &snap,
            original: Some(&snap),
        };
        let novato = plan_debloat(&ctx, Level::Novato);
        assert_eq!(check_selection(&novato, &pkgs(&[TIER1])), Ok(()));
        assert_eq!(
            check_selection(&novato, &pkgs(&[TIER1, TIER3])),
            Err(NOT_IN_PLAN_ERROR.to_string())
        );
        // En Intermedio el Tier 3 sí está en la lista (sin marcar), y se puede pedir.
        let intermedio = plan_debloat(&ctx, Level::Intermedio);
        assert_eq!(check_selection(&intermedio, &pkgs(&[TIER1, TIER3])), Ok(()));
        // Fuera del perfil, intocable o sin instalar: tampoco.
        for pkg in ["com.example.cualquiera", "com.android.systemui"] {
            assert_eq!(
                check_selection(&intermedio, &pkgs(&[pkg])),
                Err(NOT_IN_PLAN_ERROR.to_string()),
                "{pkg}"
            );
        }
        let without_maps = snapshot(&[TIER1]);
        let ctx = WriteContext {
            profile: &profile,
            current: &without_maps,
            original: Some(&without_maps),
        };
        assert_eq!(
            check_selection(&plan_debloat(&ctx, Level::Avanzado), &pkgs(&[TIER3])),
            Err(NOT_IN_PLAN_ERROR.to_string())
        );
    }

    fn phone(all: &[&str], uninstalled: &[&str]) -> globbie_core::runner::FakeRunner {
        let r = globbie_core::runner::FakeRunner::new();
        let key = |args: &str| format!("adb -s {SERIAL} shell {args}");
        let list =
            |pkgs: &[&str]| -> String { pkgs.iter().map(|p| format!("package:{p}\n")).collect() };
        let with_u: Vec<&str> = all.iter().chain(uninstalled).copied().collect();
        r.on_ok(&key("pm list packages"), &list(all));
        r.on_ok(&key("pm list packages -d"), "");
        r.on_ok(&key("pm list packages -u"), &list(&with_u));
        r.on_ok(&key("settings get secure default_input_method"), "null\n");
        r
    }

    #[test]
    fn plan_from_the_refreshed_copy_no_longer_proposes_removed_packages() {
        let profile = samsung();
        // Copia de antes de limpiar: los dos instalados.
        let stale = snapshot(&[TIER1, TIER3]);
        // En el móvil, TIER1 ya está quitado para el usuario 0.
        let r = phone(&[TIER3], &[TIER1]);
        let adb = Adb::new(&r, PathBuf::from("adb")).with_serial(SERIAL.to_string());
        let fresh = refresh(&adb, &stale).unwrap();
        assert_eq!(fresh.serial, stale.serial);
        assert_eq!(fresh.device, stale.device);
        assert_eq!(fresh.profile_match, stale.profile_match);
        let ctx = WriteContext {
            profile: &profile,
            current: &fresh,
            original: Some(&stale),
        };
        let plan = plan_debloat(&ctx, Level::Intermedio);
        let status = |pkg: &str| &plan.items.iter().find(|i| i.package == pkg).unwrap().status;
        assert_eq!(status(TIER1), &ItemStatus::AlreadyDone);
        assert!(matches!(status(TIER3), ItemStatus::Proposed { .. }));
        assert_eq!(
            check_selection(&plan, &pkgs(&[TIER1])),
            Err(NOT_IN_PLAN_ERROR.to_string())
        );
    }

    #[test]
    fn refresh_without_the_phone_is_a_device_lost_error() {
        let r = globbie_core::runner::FakeRunner::new();
        r.on(
            &format!("adb -s {SERIAL} shell pm list packages"),
            globbie_core::runner::CommandOutput::fail(1, "error: device offline\n"),
        );
        let adb = Adb::new(&r, PathBuf::from("adb")).with_serial(SERIAL.to_string());
        let err = refresh(&adb, &snapshot(&[TIER1])).unwrap_err();
        assert!(err.starts_with(DEVICE_LOST_PREFIX), "{err}");
    }

    fn clean() -> PostCheck {
        PostCheck { problems: vec![] }
    }

    fn lost_check() -> PostCheck {
        PostCheck {
            problems: vec![globbie_core::safety::Problem::DeviceLost],
        }
    }

    fn apply_outcome(stopped: Option<StopReason>, pc: Option<PostCheck>) -> ApplyOutcome {
        ApplyOutcome {
            results: Vec::new(),
            batches: vec![1],
            stopped,
            last_postcheck: pc,
            layer3: None,
        }
    }

    fn restore_outcome(stopped: Option<StopReason>, pc: Option<PostCheck>) -> RestoreOutcome {
        RestoreOutcome {
            restored: vec!["com.example.p1".into()],
            failed: Vec::new(),
            postcheck: pc,
            stopped,
        }
    }

    /// (parada, comprobación de la pasada, comprobación anterior) → la que queda guardada.
    fn postcheck_cases() -> Vec<(Option<StopReason>, Option<PostCheck>, Option<PostCheck>)> {
        let red = PostCheck {
            problems: vec![globbie_core::safety::Problem::SystemUiDown],
        };
        vec![
            // Móvil perdido tras escribir sin comprobar: la limpia anterior ya no vale.
            (Some(StopReason::DeviceLost), None, None),
            // …ni la del lote anterior que trae la pasada.
            (Some(StopReason::DeviceLost), Some(clean()), None),
            (Some(StopReason::DeviceLost), Some(lost_check()), None),
            (Some(StopReason::WrongDevice), None, None),
            // Terminó comprobada: se guarda la suya.
            (None, Some(clean()), Some(clean())),
            (
                Some(StopReason::RedAlert(red.clone())),
                Some(red.clone()),
                Some(red),
            ),
            (
                Some(StopReason::JournalFailed("disco lleno".into())),
                Some(clean()),
                Some(clean()),
            ),
            // No escribió nada: se queda la anterior.
            (
                Some(StopReason::JournalFailed("disco lleno".into())),
                None,
                Some(clean()),
            ),
            (None, None, Some(clean())),
        ]
    }

    #[test]
    fn a_run_that_lost_the_phone_forgets_the_old_clean_check() {
        for (stopped, pc, expected) in postcheck_cases() {
            let out = apply_outcome(stopped.clone(), pc.clone());
            assert_eq!(
                next_postcheck(
                    Some(clean()),
                    out.stopped.as_ref(),
                    out.last_postcheck.as_ref()
                ),
                expected,
                "apply: {stopped:?} {pc:?}"
            );
            let out = restore_outcome(stopped.clone(), pc.clone());
            assert_eq!(
                next_postcheck(Some(clean()), out.stopped.as_ref(), out.postcheck.as_ref()),
                expected,
                "restore: {stopped:?} {pc:?}"
            );
        }
        // Sin comprobación anterior ni de la pasada, sigue sin haberla.
        assert_eq!(next_postcheck(None, None, None), None);
    }

    const ON: PackageState = PackageState {
        installed: true,
        disabled: false,
    };

    fn change(id: u64, batch: u64, status: ChangeStatus) -> ChangeEntry {
        ChangeEntry {
            id,
            batch,
            ts: "2026-12-13T10:00:00Z".into(),
            session: "20261213-100000".into(),
            package: format!("com.example.p{id}"),
            name: None,
            action: Action::Uninstall,
            original: ON,
            status,
        }
    }

    fn done() -> ChangeStatus {
        ChangeStatus::Done {
            after: PackageState {
                installed: false,
                disabled: false,
            },
            fallback: false,
        }
    }

    fn restore_ok(journal: &mut Journal, of: u64) {
        journal
            .record_restore(&RestoreEntry {
                of,
                ts: "2026-12-13T11:00:00Z".into(),
                ok: true,
                detail: "Restaurado como en la copia original.".into(),
            })
            .unwrap();
    }

    #[test]
    fn restoring_nothing_is_an_error() {
        let tmp = tempfile::tempdir().unwrap();
        let store = SessionStore::new(tmp.path().to_path_buf());
        let mut j = Journal::open(&store, SERIAL).unwrap();
        let nothing = Err(NOTHING_TO_RESTORE_ERROR.to_string());
        assert_eq!(check_restore_target(&j, RestoreTarget::All, 0), nothing);
        j.record_change(&change(1, 1, done())).unwrap();
        j.record_change(&change(
            2,
            1,
            ChangeStatus::Protected { detail: "x".into() },
        ))
        .unwrap();
        j.record_change(&change(3, 2, done())).unwrap();
        restore_ok(&mut j, 3);
        assert_eq!(
            check_restore_target(&j, RestoreTarget::Change(99), 0),
            nothing
        );
        assert_eq!(
            check_restore_target(&j, RestoreTarget::Change(2), 0),
            nothing
        );
        assert_eq!(
            check_restore_target(&j, RestoreTarget::Change(3), 0),
            nothing
        );
        assert_eq!(
            check_restore_target(&j, RestoreTarget::Batch(2), 0),
            nothing
        );
        assert_eq!(
            check_restore_target(&j, RestoreTarget::Change(1), 0),
            Ok(())
        );
        assert_eq!(check_restore_target(&j, RestoreTarget::Batch(1), 0), Ok(()));
        assert_eq!(check_restore_target(&j, RestoreTarget::All, 0), Ok(()));
        restore_ok(&mut j, 1);
        assert_eq!(check_restore_target(&j, RestoreTarget::All, 0), nothing);
    }

    #[test]
    fn history_marks_restored_changes_and_counts_damaged_lines() {
        let tmp = tempfile::tempdir().unwrap();
        let store = SessionStore::new(tmp.path().to_path_buf());
        let mut j = Journal::open(&store, SERIAL).unwrap();
        j.record_change(&change(1, 1, ChangeStatus::Pending))
            .unwrap();
        j.record_change(&change(1, 1, done())).unwrap();
        j.record_change(&change(2, 1, done())).unwrap();
        restore_ok(&mut j, 2);
        let mut text = std::fs::read_to_string(store.journal_path(SERIAL)).unwrap();
        text.push_str("{ línea dañada\n");
        std::fs::write(store.journal_path(SERIAL), text).unwrap();

        let view = history_view(&Journal::open(&store, SERIAL).unwrap());
        assert_eq!(view.skipped_lines, 1);
        let ids: Vec<(u64, bool)> = view
            .items
            .iter()
            .map(|i| (i.entry.id, i.restored))
            .collect();
        assert_eq!(ids, vec![(1, false), (2, true)]);
        assert_eq!(view.items[0].entry.status, done());
    }

    fn alert(journal: &mut Journal, batch: u64) {
        journal
            .record_alert(&globbie_core::journal::AlertEntry {
                batch,
                ts: "2026-12-13T10:30:00Z".into(),
            })
            .unwrap();
    }

    #[test]
    fn writes_are_refused_while_a_red_alert_is_unresolved() {
        let tmp = tempfile::tempdir().unwrap();
        let store = SessionStore::new(tmp.path().to_path_buf());
        let mut j = Journal::open(&store, SERIAL).unwrap();
        j.record_change(&change(1, 1, done())).unwrap();
        assert!(journal_for_writing(&store, SERIAL).is_ok());
        alert(&mut j, 1);
        // Tras cerrar y volver a abrir la app sigue igual: lo dice el historial, no la memoria.
        assert_eq!(
            journal_for_writing(&store, SERIAL).err(),
            Some(ALERT_UNRESOLVED_ERROR.to_string())
        );
        assert_eq!(history_view(&j).alert, Some(1));
        // Restaurar sigue permitido; con lo del lote restaurado ya se puede escribir.
        restore_ok(&mut j, 1);
        assert!(journal_for_writing(&store, SERIAL).is_ok());
        assert_eq!(history_view(&j).alert, None);
    }

    /// Cada orden que escribe en el móvil (o marca un paso) abre el historial con
    /// `journal_for_writing`, que se niega con una alerta roja sin resolver.
    #[test]
    fn every_write_command_checks_for_an_unresolved_alert() {
        // En Windows el checkout puede traer CRLF.
        let src = include_str!("commands.rs").replace("\r\n", "\n");
        for command in [
            "apply_blocking",
            "phone_uninstall_start",
            "install_apps",
            "install_dropped",
            "set_keyboard",
            "apply_bypass",
            "apply_notifications",
            "apply_ota_blocking",
            "mark_step",
            "force_step",
        ] {
            let start = src
                .find(&format!("fn {command}("))
                .unwrap_or_else(|| panic!("{command}"));
            let body = &src[start..];
            let end = body.find("\n}\n").unwrap();
            assert!(
                body[..end].contains("journal_for_writing("),
                "{command} no mira la alerta roja"
            );
        }
    }

    #[test]
    fn a_clean_restore_all_forgets_the_step_marks() {
        let tmp = tempfile::tempdir().unwrap();
        let store = SessionStore::new(tmp.path().to_path_buf());
        let lock = Mutex::new(());
        let marked = || {
            update_progress_in(&store, &lock, SERIAL, |p| {
                p.steps.insert(StepId::InstallApps, StepMark::Done);
                p.steps.insert(StepId::Debloat, StepMark::Done);
                p.keyboard_chosen = true;
                p.guides_done.insert("tts-voz-google".into());
            })
            .unwrap();
        };
        let clean = RestoreOutcome {
            restored: vec!["a".into()],
            failed: vec![],
            postcheck: Some(PostCheck { problems: vec![] }),
            stopped: None,
        };
        let dirty = RestoreOutcome {
            failed: vec![("b".into(), "no volvió".into())],
            ..clean.clone()
        };
        marked();
        // Solo un lote, o «todo» con algo que no volvió: se queda como estaba.
        forget_steps_after_restore(&store, &lock, SERIAL, RestoreTarget::Batch(1), &clean);
        forget_steps_after_restore(&store, &lock, SERIAL, RestoreTarget::All, &dirty);
        let p = load_progress(&store, SERIAL);
        assert_eq!(p.steps.len(), 2);
        assert!(p.keyboard_chosen);
        // «Todo» limpio: se empieza de nuevo por el paso 4.
        forget_steps_after_restore(&store, &lock, SERIAL, RestoreTarget::All, &clean);
        let p = load_progress(&store, SERIAL);
        assert!(p.steps.is_empty() && p.guides_done.is_empty() && !p.keyboard_chosen);
    }

    /// El progreso que deja `mark_step(debloat, done)` es el que la interfaz usa para reanudar
    /// (ui/src/state/fixtures/progress-debloat-done.json, en store.test.ts).
    #[test]
    fn the_cleanup_step_can_be_marked_done_and_resumed() {
        let tmp = tempfile::tempdir().unwrap();
        let store = SessionStore::new(tmp.path().to_path_buf());
        let lock = Mutex::new(());
        let j = Journal::open(&store, SERIAL).unwrap();
        let state = StepState {
            gate: debloat::debloat_gate(&j),
            not_needed: false,
        };
        assert_eq!(check_mark(StepMark::Done, &state), Ok(()));
        let mut got = update_progress_in(&store, &lock, SERIAL, |p| {
            p.steps.insert(StepId::InstallApps, StepMark::Done);
            p.steps.insert(StepId::InstallerBypass, StepMark::Done);
            p.steps.insert(StepId::Debloat, StepMark::Done);
        })
        .unwrap();
        got.updated = String::new();
        let fixture: DeviceProgress = serde_json::from_str(include_str!(
            "../../ui/src/state/fixtures/progress-debloat-done.json"
        ))
        .unwrap();
        assert_eq!(got, fixture);
    }

    #[test]
    fn a_second_write_is_refused_while_one_runs() {
        let lock = std::sync::Mutex::new(());
        let first = take_write_lock(&lock).unwrap();
        assert_eq!(take_write_lock(&lock).err(), Some(BUSY_ERROR.to_string()));
        drop(first);
        assert!(take_write_lock(&lock).is_ok());
    }

    #[test]
    fn the_report_check_compares_with_this_runs_backup() {
        let mut original = snapshot(&[TIER1]);
        original.crash_log = "crashes de la copia original".into();
        let mut this_run = snapshot(&[TIER1]);
        this_run.crash_log = "crashes de la copia de hoy".into();
        assert_eq!(
            crash_baseline(Some(&this_run), &original),
            "crashes de la copia de hoy"
        );
        // Sin copia en esta ejecución (o de otro móvil), la original.
        assert_eq!(
            crash_baseline(None, &original),
            "crashes de la copia original"
        );
        this_run.serial = "OTRO".into();
        assert_eq!(
            crash_baseline(Some(&this_run), &original),
            "crashes de la copia original"
        );
    }

    #[test]
    fn the_report_without_the_phone_asks_to_reconnect() {
        for reason in [StopReason::DeviceLost, StopReason::WrongDevice] {
            let e = recheck_error_es(reason);
            assert!(e.starts_with(DEVICE_LOST_PREFIX), "{e}");
        }
    }

    /// Contrato con la interfaz: la limpieza, el historial y restaurar (ui/src/api.ts).
    #[test]
    fn errors_match_the_ui_contract() {
        assert_eq!(NO_BACKUP_ERROR, "Haz primero la copia de seguridad");
        assert_eq!(
            BUSY_ERROR,
            "Ya hay cambios en marcha; espera a que terminen"
        );
        assert_eq!(
            NOT_IN_PLAN_ERROR,
            "Hay paquetes que no están en la lista de este nivel"
        );
        assert_eq!(NOTHING_TO_RESTORE_ERROR, "No hay cambios que restaurar");
        let api_ts = include_str!("../../ui/src/api.ts");
        for (name, text) in [
            ("NO_BACKUP_ERROR", NO_BACKUP_ERROR),
            ("BUSY_ERROR", BUSY_ERROR),
            ("NOT_IN_PLAN_ERROR", NOT_IN_PLAN_ERROR),
            ("NOTHING_TO_RESTORE_ERROR", NOTHING_TO_RESTORE_ERROR),
        ] {
            assert!(
                api_ts.contains(&format!(r#"export const {name} = "{text}";"#)),
                "{name}"
            );
        }
    }

    // ---- Desinstalar en el móvil (apps de /data/preload) --------------------------------

    #[test]
    fn only_the_plan_can_start_a_phone_uninstall() {
        let profile = profile("vivo-originos7");
        let mut snap = snapshot(&["com.taobao.taobao", "com.vivo.epm", "com.vivo.pem"]);
        snap.profile_match = MatchResult::Supported {
            profile_id: "vivo-originos7".into(),
            tested: false,
        };
        let ctx = WriteContext {
            profile: &profile,
            current: &snap,
            original: Some(&snap),
        };
        let plan = plan_debloat(&ctx, Level::Novato);
        assert_eq!(check_phone_selection(&plan, "com.taobao.taobao"), Ok(()));
        // Se quita por ADB, es intocable, no está en el perfil o no está instalada.
        for pkg in [
            "com.vivo.epm",
            "com.vivo.pem",
            "com.example.cualquiera",
            "com.vivo.vhome",
        ] {
            assert_eq!(
                check_phone_selection(&plan, pkg),
                Err(NOT_IN_PLAN_ERROR.to_string()),
                "{pkg}"
            );
        }
    }

    #[test]
    fn the_round_baseline_is_taken_once_and_used_by_the_postcheck() {
        let slot = Mutex::new(None);
        let mut captures = 0;
        for log in ["crash viejo", "crash nuevo"] {
            ensure_phone_baseline(&slot, || {
                captures += 1;
                Ok(log.to_string())
            })
            .unwrap();
        }
        // Solo cuenta la de la primera app de la tanda.
        assert_eq!(captures, 1);
        assert_eq!(take_phone_baseline(&slot, "de la copia"), "crash viejo");
        // Acabada la tanda, la siguiente empieza con la suya; sin ella, la de la copia.
        assert_eq!(take_phone_baseline(&slot, "de la copia"), "de la copia");
        // Si no se puede leer el móvil, no se guarda nada.
        let err = ensure_phone_baseline(&slot, || Err(DebloatError::DeviceLost));
        assert_eq!(err, Err(DebloatError::DeviceLost));
        assert!(slot.lock().unwrap().is_none());
    }

    #[test]
    fn the_ui_recognizes_a_journal_failure_inside_the_round() {
        let msg = phone_error_es(DebloatError::JournalFailed("disco lleno".into()));
        assert!(msg.starts_with(JOURNAL_FAILED_PREFIX), "{msg}");
        let api_ts = include_str!("../../ui/src/api.ts");
        assert!(api_ts.contains(&format!(
            r#"export const JOURNAL_FAILED_PREFIX = "{JOURNAL_FAILED_PREFIX}";"#
        )));
    }

    #[test]
    fn phone_errors_use_the_texts_the_ui_knows() {
        assert!(phone_error_es(DebloatError::DeviceLost).starts_with(DEVICE_LOST_PREFIX));
        assert!(phone_error_es(DebloatError::WrongDevice).starts_with(DEVICE_LOST_PREFIX));
        assert_eq!(
            phone_error_es(DebloatError::Failed("sin ventana".into())),
            "sin ventana"
        );
        assert!(phone_error_es(DebloatError::Rejected(
            globbie_core::safety::Rejection::Untouchable
        ))
        .contains("vital"));
    }

    // ---- Pasos 4, 5, 7 y 8 ------------------------------------------------------------

    use globbie_core::bypass::{BypassOutcome, Gate};
    use globbie_core::catalog::parse_catalog;
    use globbie_core::install_apps::{plan_install, InstallResult, KeyboardChoice};
    use globbie_core::journal::{InstallEntry, TweakEntry, TweakStatus};
    use globbie_core::notifications::{plan_notifications, ManualRules, NotifPlan};
    use globbie_core::profiles::OpenOnPhone;
    use globbie_core::progress::StepMark;
    use globbie_core::tweaks::{Tweak, TweakOutcome, TweakResult, TweakState};
    use std::collections::{BTreeMap, BTreeSet};

    fn vivo() -> Profile {
        profile("vivo-originos7")
    }

    fn ids(list: &[&str]) -> Vec<String> {
        pkgs(list)
    }

    #[test]
    fn install_apps_rejects_two_call_recorders() {
        let vivo = vivo();
        let catalog = parse_catalog(&vivo.apps).unwrap();
        let snap = snapshot(&[]);
        let plan = plan_install(&catalog, &snap, Level::Avanzado);
        // Una grabadora sola vale; las dos a la vez, no.
        assert_eq!(
            check_install_ids(&catalog, &plan, &ids(&["shizucallrecorder"])),
            Ok(())
        );
        assert_eq!(
            check_install_ids(&catalog, &plan, &ids(&["callvault"])),
            Ok(())
        );
        assert_eq!(
            check_install_ids(&catalog, &plan, &ids(&["shizucallrecorder", "callvault"])),
            Err(EXCLUSIVE_ERROR.to_string())
        );
        // Con otras apps de por medio también.
        assert_eq!(
            check_install_ids(
                &catalog,
                &plan,
                &ids(&["solcube", "callvault", "pluck", "shizucallrecorder"])
            ),
            Err(EXCLUSIVE_ERROR.to_string())
        );
        // Repetir la misma no es una segunda grabadora.
        assert_eq!(
            check_install_ids(&catalog, &plan, &ids(&["callvault", "callvault"])),
            Ok(())
        );
    }

    #[test]
    fn install_apps_only_accepts_ids_of_the_levels_plan() {
        let vivo = vivo();
        let catalog = parse_catalog(&vivo.apps).unwrap();
        let snap = snapshot(&[]);
        let novato = plan_install(&catalog, &snap, Level::Novato);
        let not_in_plan = Err(NOT_IN_PLAN_ERROR.to_string());
        assert_eq!(
            check_install_ids(&catalog, &novato, &ids(&["solcube", "shevery"])),
            Ok(())
        );
        // CallVault es solo de Avanzado; ShizuCallRecorder, de Intermedio.
        for id in ["callvault", "shizucallrecorder", "no-existe"] {
            assert_eq!(
                check_install_ids(&catalog, &novato, &ids(&[id])),
                not_in_plan,
                "{id}"
            );
        }
        let intermedio = plan_install(&catalog, &snap, Level::Intermedio);
        assert_eq!(
            check_install_ids(&catalog, &intermedio, &ids(&["shizucallrecorder"])),
            Ok(())
        );
        assert_eq!(
            check_install_ids(&catalog, &intermedio, &ids(&["callvault"])),
            not_in_plan
        );
        // Una app de Google está en el plan, pero no se descarga: no se pide a `install_apps`.
        let google = catalog
            .google
            .iter()
            .find(|a| a.package != "com.google.android.gms");
        let google = google.expect("el catálogo de Vivo trae apps de Google");
        assert_eq!(
            check_install_ids(&catalog, &novato, &ids(&[google.id.as_str()])),
            not_in_plan
        );
    }

    #[test]
    fn novato_can_add_user_apps_but_not_system_ones() {
        let vivo = vivo();
        let catalog = parse_catalog(&vivo.apps).unwrap();
        let candidate = vivo.settings.default_pem_whitelist_candidates[0].clone();
        // En esta copia de prueba las tres son del sistema; `com.vivo.abe` es intocable.
        let mut snap = snapshot(&[candidate.as_str(), "com.android.mms", "com.vivo.abe"]);
        snap.packages.all.insert("com.example.extra".into());
        let check = |plan: &NotifPlan, p: &str| check_notif_packages(plan, &[p.to_string()]);
        let rejected = Err(NOT_IN_PLAN_ERROR.to_string());

        let novato = plan_notifications(&vivo, &catalog, &snap, Level::Novato);
        assert!(novato.rows.iter().any(|r| r.package == candidate));
        assert_eq!(check(&novato, &candidate), Ok(()));
        assert_eq!(check(&novato, "com.example.extra"), Ok(()));
        assert_eq!(check(&novato, "com.android.mms"), rejected);
        // Una que no vale tumba toda la petición.
        assert_eq!(
            check_notif_packages(&novato, &[candidate.clone(), "com.android.mms".into()]),
            rejected
        );

        let intermedio = plan_notifications(&vivo, &catalog, &snap, Level::Intermedio);
        assert_eq!(check(&intermedio, "com.example.extra"), Ok(()));
        assert_eq!(check(&intermedio, "com.android.mms"), Ok(()));
        // Fuera de las listas no vale: ni una que no está instalada ni un intocable.
        assert_eq!(check(&intermedio, "com.example.otra"), rejected);
        assert_eq!(check(&intermedio, "com.vivo.abe"), rejected);
    }

    fn state(open: bool, not_needed: bool) -> StepState {
        StepState {
            gate: Gate {
                open,
                reasons: if open {
                    vec![]
                } else {
                    vec!["Falta algo.".into()]
                },
            },
            not_needed,
        }
    }

    #[test]
    fn mark_step_requires_open_gate() {
        // Hecho: solo con la puerta abierta.
        assert_eq!(check_mark(StepMark::Done, &state(true, false)), Ok(()));
        assert_eq!(check_mark(StepMark::Done, &state(true, true)), Ok(()));
        assert_eq!(
            check_mark(StepMark::Done, &state(false, false)),
            Err(STEP_NOT_READY_ERROR.to_string())
        );
        // Omitido: solo si el paso no hace falta (puerta abierta y nada que hacer).
        assert_eq!(check_mark(StepMark::Skipped, &state(true, true)), Ok(()));
        assert_eq!(
            check_mark(StepMark::Skipped, &state(true, false)),
            Err(SKIP_NOT_ALLOWED_ERROR.to_string())
        );
        assert_eq!(
            check_mark(StepMark::Skipped, &state(false, false)),
            Err(SKIP_NOT_ALLOWED_ERROR.to_string())
        );
        // Una puerta cerrada nunca deja marcar, aunque el paso «no haga falta».
        assert_eq!(
            check_mark(StepMark::Skipped, &state(false, true)),
            Err(SKIP_NOT_ALLOWED_ERROR.to_string())
        );
        assert_eq!(
            check_mark(StepMark::Done, &state(false, true)),
            Err(STEP_NOT_READY_ERROR.to_string())
        );
    }

    #[test]
    fn only_steps_4_to_8_have_a_gate() {
        for step in [
            StepId::InstallApps,
            StepId::InstallerBypass,
            StepId::Debloat,
            StepId::Notifications,
            StepId::PhoneSettings,
        ] {
            assert!(has_gate(step), "{step:?}");
        }
        for step in [
            StepId::PreparePc,
            StepId::Connect,
            StepId::Backup,
            StepId::Report,
        ] {
            assert!(!has_gate(step), "{step:?}");
        }
    }

    #[test]
    fn a_failed_priority_1_app_closes_the_install_gate_until_it_is_fixed() {
        let vivo = vivo();
        let catalog = parse_catalog(&vivo.apps).unwrap();
        let mut last: BTreeMap<String, InstallResult> = BTreeMap::new();
        let installed: BTreeSet<String> = BTreeSet::new();
        assert!(unexplained_failures(&catalog, &last, &installed, &BTreeSet::new()).is_empty());

        last.insert("solcube".into(), InstallResult::NotConfirmedOnPhone);
        // `canta` es de prioridad 2 y `callvault` opcional: no cuentan.
        last.insert("canta".into(), InstallResult::Failed("x".into()));
        last.insert("callvault".into(), InstallResult::Failed("x".into()));
        last.insert("hail".into(), InstallResult::UserRestricted);
        let reasons = unexplained_failures(&catalog, &last, &installed, &BTreeSet::new());
        assert_eq!(reasons.len(), 1, "{reasons:?}");
        assert!(
            reasons[0].contains(
                &catalog
                    .github
                    .iter()
                    .find(|a| a.id == "solcube")
                    .unwrap()
                    .name
            ),
            "{reasons:?}"
        );
        assert!(
            reasons[0].contains("Sin confirmar en el móvil"),
            "{reasons:?}"
        );

        // Si la app acabó instalada por otro lado, ya no frena.
        let solcube = catalog.github.iter().find(|a| a.id == "solcube").unwrap();
        let now: BTreeSet<String> = [solcube.package.clone()].into();
        assert!(unexplained_failures(&catalog, &last, &now, &BTreeSet::new()).is_empty());

        // Marcada a mano por el usuario como bien instalada: tampoco frena.
        let marked: BTreeSet<String> = ["solcube".to_string()].into();
        assert!(unexplained_failures(&catalog, &last, &installed, &marked).is_empty());

        // Un reintento que sale bien lo despeja.
        last.insert("solcube".into(), InstallResult::Installed);
        assert!(unexplained_failures(&catalog, &last, &installed, &BTreeSet::new()).is_empty());
        last.insert("solcube".into(), InstallResult::AlreadyInstalled);
        assert!(unexplained_failures(&catalog, &last, &installed, &BTreeSet::new()).is_empty());
    }

    #[test]
    fn step_guides_of_steps_5_and_8_can_be_confirmed() {
        let vivo = vivo();
        assert!(is_step_guide(&vivo, "cortar-red-instalador"));
        assert!(is_step_guide(&vivo, "installerx-shevery"));
        assert!(is_step_guide(&vivo, "launcher"));
        assert!(!is_step_guide(&vivo, "servicios-google"));
        assert!(!is_step_guide(&vivo, "../launcher"));
        // Una guía del paso 5 que falta cierra la puerta igual que en el paso 8.
        let guides = vec![("cortar-red-instalador".to_string(), "Cortar".to_string())];
        let gate = phone_settings_gate(&guides, &BTreeSet::new());
        assert_eq!(gate.reasons, ["Falta confirmar la guía «Cortar»."]);
    }

    #[test]
    fn rows_marked_by_hand_and_their_packages() {
        let vivo = vivo();
        let catalog = parse_catalog(&vivo.apps).unwrap();
        let snap = snapshot(&["com.hamondev.shevery"]);
        let mut plan = plan_install(&catalog, &snap, Level::Avanzado);
        let manual: BTreeSet<String> = ["shevery".to_string(), "solcube".to_string()].into();
        mark_rows(&mut plan, &manual);
        let row = |id: &str| plan.rows.iter().find(|r| r.id == id).unwrap();
        // Shevery ya está instalada: la marca no hace falta y no se enseña.
        assert_eq!(row("shevery").status, inst::AppStatus::Installed);
        assert!(!row("shevery").marked);
        assert!(row("solcube").marked);
        assert!(!row("pluck").marked);
        let pkgs = marked_packages(&plan, &manual);
        assert!(pkgs.contains(&row("solcube").packages[0]));
        assert!(pkgs.contains("com.hamondev.shevery"));
    }

    #[test]
    fn the_phone_settings_gate_opens_when_every_guide_is_confirmed() {
        let guides = vec![
            ("uno".to_string(), "Guía uno".to_string()),
            ("dos".to_string(), "Guía dos".to_string()),
        ];
        let mut done: BTreeSet<String> = BTreeSet::new();
        let g = phone_settings_gate(&guides, &done);
        assert!(!g.open);
        assert_eq!(g.reasons.len(), 2);
        assert!(g.reasons[0].contains("Guía uno"), "{:?}", g.reasons);
        done.insert("uno".into());
        done.insert("otra-que-no-es-de-este-perfil".into());
        let g = phone_settings_gate(&guides, &done);
        assert!(!g.open);
        assert_eq!(g.reasons.len(), 1);
        done.insert("dos".into());
        assert!(phone_settings_gate(&guides, &done).open);
        // Sin guías (Samsung) no hay nada que confirmar.
        assert!(phone_settings_gate(&[], &BTreeSet::new()).open);
    }

    fn open(action: &str, package: Option<&str>) -> OpenOnPhone {
        OpenOnPhone {
            action: action.into(),
            package: package.map(str::to_string),
        }
    }

    const DETAILS: &str = "android.settings.APPLICATION_DETAILS_SETTINGS";

    #[test]
    fn open_slide_takes_a_package_only_for_the_notification_rules_guide() {
        let allowed: BTreeSet<String> = ["com.example.app".to_string()].into();
        let details = open(DETAILS, None);
        // Con una app de la lista, se abre su ficha.
        assert_eq!(
            resolve_open(
                "reglas-notificaciones",
                &details,
                Some("com.example.app".into()),
                &allowed
            ),
            Ok(open(DETAILS, Some("com.example.app")))
        );
        // Una app que no es de la lista, no.
        assert_eq!(
            resolve_open(
                "reglas-notificaciones",
                &details,
                Some("com.example.otra".into()),
                &allowed
            ),
            Err(NOT_IN_PLAN_ERROR.to_string())
        );
        // Sin elegir app, esa pantalla no se puede abrir.
        assert!(resolve_open("reglas-notificaciones", &details, None, &allowed).is_err());
        // En cualquier otra guía, un paquete es un error y la diapositiva se abre tal cual.
        assert!(resolve_open(
            "launcher",
            &details,
            Some("com.example.app".into()),
            &allowed
        )
        .is_err());
        let home = open("android.settings.HOME_SETTINGS", None);
        assert!(resolve_open(
            "reglas-notificaciones",
            &home,
            Some("com.example.app".into()),
            &allowed
        )
        .is_err());
        assert_eq!(resolve_open("launcher", &home, None, &allowed), Ok(home));
        // Una diapositiva con su propio paquete no admite otro.
        let fixed = open(DETAILS, Some("com.android.settings"));
        assert!(resolve_open(
            "reglas-notificaciones",
            &fixed,
            Some("com.example.app".into()),
            &allowed
        )
        .is_err());
    }

    #[test]
    fn manual_rules_get_names_from_the_catalog_or_fall_back_to_the_package() {
        let vivo = vivo();
        let catalog = parse_catalog(&vivo.apps).unwrap();
        let known = catalog.github[0].clone();
        let rules = vec![
            ManualRules {
                package: known.package.clone(),
                name: None,
            },
            ManualRules {
                package: "com.example.desconocida".into(),
                name: None,
            },
            ManualRules {
                package: "com.example.con.nombre".into(),
                name: Some("Ya tenía".into()),
            },
        ];
        let named = name_rules(rules, &catalog);
        assert_eq!(named[0].name.as_deref(), Some(known.name.as_str()));
        assert_eq!(named[1].name.as_deref(), Some("com.example.desconocida"));
        assert_eq!(named[2].name.as_deref(), Some("Ya tenía"));
    }

    fn choice(id: &str) -> KeyboardChoice {
        KeyboardChoice {
            id: id.into(),
            label: id.into(),
            official: false,
            is_default: false,
        }
    }

    #[test]
    fn set_keyboard_only_with_ids_of_the_choices() {
        let choices = vec![choice(
            "com.google.android.inputmethod.latin/com.android.inputmethod.latin.LatinIME",
        )];
        assert_eq!(
            check_keyboard(
                &choices,
                "com.google.android.inputmethod.latin/com.android.inputmethod.latin.LatinIME"
            ),
            Ok(())
        );
        assert_eq!(
            check_keyboard(&choices, "com.malo/.Ime"),
            Err(NOT_IN_PLAN_ERROR.to_string())
        );
        assert_eq!(
            check_keyboard(&[], "x/.y"),
            Err(NOT_IN_PLAN_ERROR.to_string())
        );
    }

    fn outcome_of(results: Vec<(Tweak, TweakResult)>) -> TweakOutcome {
        TweakOutcome {
            results,
            batches: vec![1],
            stopped: None,
            last_postcheck: None,
        }
    }

    #[test]
    fn the_bypass_postcheck_is_the_one_of_the_last_phase_that_ran() {
        let red = PostCheck {
            problems: vec![globbie_core::safety::Problem::SystemUiDown],
        };
        let freeze = |stopped: Option<StopReason>, pc: Option<PostCheck>| ApplyOutcome {
            results: Vec::new(),
            batches: vec![1],
            stopped,
            last_postcheck: pc,
            layer3: None,
        };
        let tweaks = |stopped: Option<StopReason>, pc: Option<PostCheck>| TweakOutcome {
            results: Vec::new(),
            batches: vec![1],
            stopped,
            last_postcheck: pc,
        };
        // Todo salió: manda la comprobación de los ajustes (la última fase).
        let out = BypassOutcome {
            tweaks: tweaks(None, Some(clean())),
            freeze: Some(freeze(None, Some(clean()))),
        };
        assert_eq!(bypass_check(&out), (None, Some(&clean())));
        // Se paró el congelado con alerta roja: manda la suya, no la limpia de antes.
        let out = BypassOutcome {
            tweaks: tweaks(None, Some(clean())),
            freeze: Some(freeze(
                Some(StopReason::RedAlert(red.clone())),
                Some(red.clone()),
            )),
        };
        let (stopped, checked) = bypass_check(&out);
        assert!(matches!(stopped, Some(StopReason::RedAlert(_))));
        assert_eq!(checked, Some(&red));
        // Se paró en los ajustes del verificador: no hubo congelado.
        let out = BypassOutcome {
            tweaks: tweaks(Some(StopReason::DeviceLost), None),
            freeze: None,
        };
        assert_eq!(bypass_check(&out), (Some(&StopReason::DeviceLost), None));
        // Sin nada que escribir no hay comprobación nueva.
        let out = BypassOutcome {
            tweaks: tweaks(None, None),
            freeze: None,
        };
        assert_eq!(bypass_check(&out), (None, None));
    }

    fn tweak_entry(id: u64, status: TweakStatus) -> TweakEntry {
        TweakEntry {
            id,
            batch: 1,
            ts: "2026-12-14T10:00:00Z".into(),
            session: "20261214-100000".into(),
            step: StepId::Notifications,
            tweak: Tweak::DozeAllow {
                package: "com.example.app".into(),
            },
            original: TweakState::Doze { whitelisted: false },
            status,
        }
    }

    #[test]
    fn history_lists_tweaks_with_their_label_and_whether_they_were_restored() {
        let tmp = tempfile::tempdir().unwrap();
        let store = SessionStore::new(tmp.path().to_path_buf());
        let mut j = Journal::open(&store, SERIAL).unwrap();
        j.record_change(&change(1, 1, done())).unwrap();
        j.record_tweak(&tweak_entry(2, TweakStatus::Pending))
            .unwrap();
        j.record_tweak(&tweak_entry(2, TweakStatus::Done)).unwrap();
        j.record_tweak(&tweak_entry(3, TweakStatus::Done)).unwrap();
        restore_ok(&mut j, 3);

        let view = history_view(&Journal::open(&store, SERIAL).unwrap());
        assert_eq!(view.items.len(), 1);
        let rows: Vec<(u64, bool)> = view
            .tweaks
            .iter()
            .map(|t| (t.entry.id, t.restored))
            .collect();
        assert_eq!(rows, vec![(2, false), (3, true)]);
        assert_eq!(view.tweaks[0].entry.status, TweakStatus::Done);
        assert_eq!(view.tweaks[0].label, view.tweaks[0].entry.tweak.label_es());
        assert!(
            view.tweaks[0].label.contains("com.example.app"),
            "{}",
            view.tweaks[0].label
        );
    }

    fn install_entry(id: u64, package: &str) -> InstallEntry {
        InstallEntry {
            id,
            ts: "2026-12-14T10:00:00Z".into(),
            session: "20261214-100000".into(),
            package: package.into(),
            source: "github:herrkaizer/SolCube".into(),
            version: Some("v1".into()),
            batch: None,
        }
    }

    fn uninstall_call(pkg: &str) -> String {
        format!("adb -s {SERIAL} shell pm uninstall --user 0 {pkg}")
    }

    /// Móvil que responde a lo que `restore` lee: el único conectado es `SERIAL` y `pkg` está
    /// instalado hasta que se desinstala.
    fn script_restore_phone(r: &globbie_core::runner::FakeRunner, pkg: &str) {
        let key = |args: &str| format!("adb -s {SERIAL} shell {args}");
        r.on_ok(
            &format!("adb -s {SERIAL} devices -l"),
            &format!("List of devices attached\n{SERIAL}            device usb:1-1 product:p model:M device:d transport_id:1\n"),
        );
        r.on_ok(&key("logcat -d -b crash"), "");
        r.on_ok(
            &key(&format!("pm list packages {pkg}")),
            &format!("package:{pkg}\n"),
        );
        r.on_ok(&key(&format!("pm list packages {pkg}")), "");
        r.on_ok(&key(&format!("pm list packages -d {pkg}")), "");
        r.on_ok(&key(&format!("pm uninstall --user 0 {pkg}")), "Success\n");
    }

    #[test]
    fn an_install_only_red_alert_blocks_writes_until_restored() {
        let tmp = tempfile::tempdir().unwrap();
        let store = SessionStore::new(tmp.path().to_path_buf());
        let mut journal = Journal::open(&store, SERIAL).unwrap();
        let pkg = "com.herrkaizer.solcube";
        journal
            .record_install(&InstallEntry {
                batch: Some(1),
                ..install_entry(1, pkg)
            })
            .unwrap();
        alert(&mut journal, 1);
        // Lo dice el historial en disco: también tras cerrar y abrir la app (y para mark_step,
        // que pasa por aquí).
        assert_eq!(
            journal_for_writing(&store, SERIAL).err(),
            Some(ALERT_UNRESOLVED_ERROR.to_string())
        );
        assert_eq!(
            history_view(&Journal::open(&store, SERIAL).unwrap()).alert,
            Some(1)
        );

        // «Restaurar todo» desde la parada, sin la casilla, quita esa app y resuelve la alerta.
        let profile = vivo();
        let original = snapshot(&[]);
        let runner = globbie_core::runner::FakeRunner::new();
        let adb = Adb::new(&runner, PathBuf::from("adb")).with_serial(SERIAL.to_string());
        script_restore_phone(&runner, pkg);
        let out = restore_with(
            &adb,
            &profile,
            &original,
            &mut journal,
            RestoreTarget::All,
            false,
        )
        .unwrap();
        assert_eq!(out.restored, [pkg]);
        assert!(runner.calls().iter().any(|c| c == &uninstall_call(pkg)));
        assert!(journal_for_writing(&store, SERIAL).is_ok());
        assert_eq!(history_view(&journal).alert, None);
    }

    #[test]
    fn restore_passes_uninstall_installed_flag() {
        let tmp = tempfile::tempdir().unwrap();
        let store = SessionStore::new(tmp.path().to_path_buf());
        let mut journal = Journal::open(&store, SERIAL).unwrap();
        journal
            .record_install(&install_entry(1, "com.herrkaizer.solcube"))
            .unwrap();
        let profile = vivo();
        let original = snapshot(&[]);
        let runner = globbie_core::runner::FakeRunner::new();
        let adb = Adb::new(&runner, PathBuf::from("adb")).with_serial(SERIAL.to_string());

        // Sin la casilla, un historial de solo instalaciones no tiene nada que restaurar.
        let err = restore_with(
            &adb,
            &profile,
            &original,
            &mut journal,
            RestoreTarget::All,
            false,
        )
        .unwrap_err();
        assert_eq!(err, NOTHING_TO_RESTORE_ERROR);
        assert!(runner.calls().is_empty(), "{:?}", runner.calls());

        // Con la casilla sí: se desinstala la app instalada por Globbie.
        script_restore_phone(&runner, "com.herrkaizer.solcube");
        let out = restore_with(
            &adb,
            &profile,
            &original,
            &mut journal,
            RestoreTarget::All,
            true,
        )
        .unwrap();
        assert!(
            runner
                .calls()
                .iter()
                .any(|c| c == &uninstall_call("com.herrkaizer.solcube")),
            "{:?} {:?}",
            runner.calls(),
            out
        );

        // La casilla solo vale para «Restaurar todo».
        let err = restore_with(
            &adb,
            &profile,
            &original,
            &mut journal,
            RestoreTarget::Change(1),
            true,
        )
        .unwrap_err();
        assert_eq!(err, NOTHING_TO_RESTORE_ERROR);
    }

    #[test]
    fn restore_targets_count_installs_only_when_asked_for() {
        let tmp = tempfile::tempdir().unwrap();
        let store = SessionStore::new(tmp.path().to_path_buf());
        let j = Journal::open(&store, SERIAL).unwrap();
        let nothing = Err(NOTHING_TO_RESTORE_ERROR.to_string());
        assert_eq!(check_restore_target(&j, RestoreTarget::All, 0), nothing);
        assert_eq!(check_restore_target(&j, RestoreTarget::All, 2), Ok(()));
    }

    /// Contrato con la interfaz: cada orden nueva tiene su envoltorio tipado en ui/src/api.ts
    /// y los textos de error que reconoce la interfaz coinciden.
    #[test]
    fn the_ui_wraps_every_step_command_and_error() {
        let api_ts = include_str!("../../ui/src/api.ts");
        for command in [
            "install_plan",
            "install_apps",
            "install_dropped",
            "open_play_store",
            "package_installed",
            "keyboard_choices",
            "set_keyboard",
            "bypass_plan",
            "apply_bypass",
            "notifications_plan",
            "apply_notifications",
            "manual_rules",
            "autostart_states",
            "phone_settings_guides",
            "installer_bypass_guides",
            "step_gate",
            "get_progress",
            "mark_step",
            "mark_app_installed",
            "force_step",
            "confirm_guide",
            "run_slide_check",
            "open_slide",
            "restore_changes",
            "phone_uninstall_start",
            "phone_uninstall_poll",
            "phone_uninstall_finish",
            "phone_uninstall_postcheck",
            "ota_recheck_cmd",
            "apply_ota_cmd",
        ] {
            assert!(api_ts.contains(&format!("\"{command}\"")), "{command}");
        }
        for (name, text) in [
            ("EXCLUSIVE_ERROR", EXCLUSIVE_ERROR),
            ("STEP_NOT_READY_ERROR", STEP_NOT_READY_ERROR),
            ("SKIP_NOT_ALLOWED_ERROR", SKIP_NOT_ALLOWED_ERROR),
            ("ALERT_UNRESOLVED_ERROR", ALERT_UNRESOLVED_ERROR),
        ] {
            assert!(
                api_ts.contains(&format!(r#"export const {name} = "{text}";"#)),
                "{name}"
            );
        }
        // El avance de instalar apps (paso 4) tiene su propio evento: el de adb (paso 1) es otro.
        assert!(api_ts.contains(r#"listen<AppInstallProgress>("app-install-progress""#));
        assert!(include_str!("commands.rs").contains(r#"emit("app-install-progress", p)"#));
    }

    #[test]
    fn a_rejected_keyboard_still_records_the_choice_and_keeps_step_4_closed() {
        use globbie_core::safety::Rejection;
        let tmp = tempfile::tempdir().unwrap();
        let store = SessionStore::new(tmp.path().to_path_buf());
        let lock = Mutex::new(());
        let id = "com.google.android.inputmethod.latin/.LatinIME";
        let enable = Tweak::EnableIme { id: id.into() };
        let set = Tweak::DefaultIme { id: id.into() };
        for second in [
            TweakResult::Rejected(Rejection::ReadOnlyDevice),
            TweakResult::Failed("el móvil no lo aceptó".into()),
        ] {
            let outcome = outcome_of(vec![
                (enable.clone(), TweakResult::Applied),
                (set.clone(), second),
            ]);
            let back = finish_set_keyboard(&store, &lock, SERIAL, outcome.clone());
            assert_eq!(back, outcome, "no se pierde el resultado");
            let progress = load_progress(&store, SERIAL);
            assert!(progress.keyboard_chosen);

            // La puerta del paso 4 mira el teclado predeterminado y sigue cerrada.
            let r = globbie_core::runner::FakeRunner::new();
            let key = |a: &str| format!("adb -s {SERIAL} shell {a}");
            for pkg in ["com.rosan.installer.x.revived", "com.hamondev.shevery"] {
                r.on_ok(
                    &key(&format!("pm list packages {pkg}")),
                    &format!("package:{pkg}\n"),
                );
                r.on_ok(&key(&format!("pm list packages -d {pkg}")), "");
            }
            r.on_ok(
                &key("settings get secure default_input_method"),
                "com.otro.teclado/.Ime\n",
            );
            let adb = Adb::new(&r, PathBuf::from("adb")).with_serial(SERIAL.to_string());
            let gate = globbie_core::install_apps::install_gate(
                &adb,
                &catalog_of(&vivo()).unwrap(),
                progress.keyboard_chosen,
                &BTreeSet::new(),
            )
            .unwrap();
            assert!(!gate.open);
            assert!(
                gate.reasons.iter().any(|m| m.contains("Gboard")),
                "{:?}",
                gate.reasons
            );
        }
    }

    #[test]
    fn a_progress_save_error_does_not_lose_the_keyboard_outcome() {
        let tmp = tempfile::tempdir().unwrap();
        // La «carpeta» del móvil es un archivo: guardar progress.json falla.
        let store = SessionStore::new(tmp.path().to_path_buf());
        std::fs::write(tmp.path().join("sessions"), "no soy una carpeta").unwrap();
        let lock = Mutex::new(());
        let outcome = outcome_of(vec![(
            Tweak::DefaultIme { id: "a/.b".into() },
            TweakResult::Applied,
        )]);
        assert_eq!(
            finish_set_keyboard(&store, &lock, SERIAL, outcome.clone()),
            outcome
        );
    }

    #[test]
    fn ensure_phone_baseline_releases_mutex_while_capturing() {
        let slot = Mutex::new(None);
        ensure_phone_baseline(&slot, || {
            // Si el mutex siguiera bloqueado durante la captura ADB, `try_lock` fallaría
            // y se reproduciría el deadlock AB-BA con `ensure_session`.
            assert!(
                slot.try_lock().is_ok(),
                "phone_baseline no debe quedar bloqueado mientras corre ADB"
            );
            Ok("baseline-crashes".to_string())
        })
        .unwrap();
        assert_eq!(slot.lock().unwrap().as_deref(), Some("baseline-crashes"));
    }
}
