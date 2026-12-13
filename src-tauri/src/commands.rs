//! Comandos de Tauri que exponen el núcleo a la interfaz.
//!
//! Cada comando es `async`, devuelve `Result<T, String>` (mensajes en español) y ejecuta su
//! cuerpo bloqueante en `spawn_blocking`. Las funciones de conversión a DTO son puras y
//! están probadas abajo.

use std::path::{Path, PathBuf};

use globbie_core::adb::{Adb, AdbVersion};
use globbie_core::device::{connection_state, ConnectionState};
use globbie_core::profiles::{load_guide, GuideDto, ProfileError};
use globbie_core::session::StepId;
use globbie_core::settings::{AppSettings, Level};
use globbie_core::snapshot::{capture_snapshot, save_snapshot, SnapshotError, SnapshotSummary};
use globbie_core::toolchain::{
    discover, evaluate, fetch_index, install_platform_tools as core_install, license_sha256,
    stop_foreign_servers, update_target, AdbCandidate, AdbSource, DiscoverEnv, ToolchainState,
};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use time::OffsetDateTime;

use crate::state::AppState;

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
pub enum InstallPlan {
    /// El adb que hay ya sirve: no se pide la licencia ni se descarga nada.
    UseExisting(AdbCandidate),
    /// Falta adb o está anticuado, y la licencia vigente está aceptada.
    Download,
    /// No se puede seguir; el texto es para el usuario.
    Refuse(String),
}

/// Decide sin efectos: la licencia solo se exige en la rama que descarga, y con la última
/// versión desconocida (índice caído, sin suma de comprobación) nunca se descarga.
pub fn install_plan(
    state: &ToolchainState,
    license_text: Option<&str>,
    accepted_sha: Option<&str>,
) -> InstallPlan {
    match state {
        ToolchainState::UpToDate(c) => InstallPlan::UseExisting(c.clone()),
        ToolchainState::LatestUnknown(c) if c.version.is_some() => {
            InstallPlan::UseExisting(c.clone())
        }
        ToolchainState::LatestUnknown(_) => InstallPlan::Refuse(
            "No se pudo saber cuál es la última versión y no hay ningún adb que usar; inténtalo más tarde.".into(),
        ),
        ToolchainState::Missing | ToolchainState::Outdated { .. } => {
            let Some(text) = license_text else {
                return InstallPlan::Refuse(
                    "No se pudo obtener la licencia del SDK; inténtalo más tarde".into(),
                );
            };
            if accepted_sha != Some(license_sha256(text).as_str()) {
                return InstallPlan::Refuse(
                    "Antes de descargar hay que aceptar la licencia del SDK de Android.".into(),
                );
            }
            InstallPlan::Download
        }
    }
}

// Los textos de DeviceLost y `NOT_READY_ERROR` los reconoce la interfaz (DEVICE_LOST_PREFIX y
// NOT_READY_ERROR en ui/src/api.ts): deben mantenerse sincronizados. Lo comprueba
// `backup_errors_match_the_ui_contract`.
const NOT_READY_ERROR: &str = "Conecta el móvil antes de hacer la copia";

fn snapshot_error_es(e: SnapshotError) -> String {
    match e {
        SnapshotError::DeviceLost(_) => "Se perdió la conexión con el móvil durante la copia; no se guardó nada. Vuelve a conectarlo y repite la copia.".into(),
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
    let entries = Adb::new(&*st.runner, exe)
        .devices()
        .map_err(|e| format!("No se pudo consultar adb: {e}"))?;
    Ok(connection_state(&entries))
}

// ---- Comandos ---------------------------------------------------------------------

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
        let path = st.store.settings_path();
        let mut s = AppSettings::load(&path);
        s.level = level;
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
        let index = fetch_index(&st.http);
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
    st.runner.set_step(StepId::PreparePc);
    let index = fetch_index(&st.http);
    let env = discover_env(&st);
    let candidates = discover(&env, &*st.runner);
    let latest = latest_known(index.release.version);
    let state = evaluate(&candidates, latest.as_ref());
    let settings = AppSettings::load(&st.store.settings_path());

    let chosen = match install_plan(
        &state,
        index.license_text.as_deref(),
        settings.sdk_license_sha256.as_deref(),
    ) {
        InstallPlan::Refuse(msg) => return Err(msg),
        InstallPlan::UseExisting(c) => {
            stop_foreign_servers(&*st.runner, &c, &candidates);
            c
        }
        InstallPlan::Download => {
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
        st.runner.set_step(StepId::Connect);
        let state = current_state(&st)?;
        if let ConnectionState::Ready { serial, .. } = &state {
            st.ensure_session(serial)?;
        }
        Ok(state)
    })
    .await
}

#[tauri::command]
pub async fn capture_backup(app: AppHandle) -> Result<SnapshotSummary, String> {
    blocking(&app, |app| {
        let st = app.state::<AppState>();
        st.runner.set_step(StepId::Backup);
        let ConnectionState::Ready { serial, .. } = current_state(&st)? else {
            return Err(NOT_READY_ERROR.into());
        };
        let exe = st.adb_exe.lock().unwrap().clone().ok_or(NOT_READY_ERROR)?;
        st.ensure_session(&serial)?;
        let adb = Adb::new(&*st.runner, exe).with_serial(serial.clone());
        let snap = capture_snapshot(&adb, &serial, &st.profiles, OffsetDateTime::now_utc())
            .map_err(snapshot_error_es)?;
        // El bloqueo se toma después de capturar: el sink también lo usa al registrar órdenes.
        let slot = st.session.lock().unwrap();
        let dir = slot.dir.as_ref().ok_or("No hay sesión abierta")?;
        save_snapshot(&st.store, dir, &snap)
            .map_err(|e| format!("No se pudo guardar la copia: {e}"))?;
        Ok(snap.summary())
    })
    .await
}

#[tauri::command]
pub async fn export_session(app: AppHandle, dest: String) -> Result<(), String> {
    blocking(&app, move |app| {
        let st = app.state::<AppState>();
        // Sin móvil (p. ej. falló el paso 1) se exporta la sesión del PC: todos pueden
        // exportar los registros para pedir ayuda.
        let mut slot = st.session.lock().unwrap();
        let dir = slot
            .dir_or_pc(&st.store, OffsetDateTime::now_utc())
            .map_err(|e| format!("No se pudo crear la carpeta de la sesión: {e}"))?;
        dir.export_zip(Path::new(&dest))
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
            install_plan(&st, Some("Licencia"), None),
            InstallPlan::UseExisting(c.clone())
        );
        assert_eq!(install_plan(&st, None, None), InstallPlan::UseExisting(c));
    }

    #[test]
    fn latest_unknown_uses_existing_and_never_downloads() {
        let c = cand("/a/adb", AdbSource::AndroidStudio, Some(v(35, 0, 2)));
        let st = ToolchainState::LatestUnknown(c.clone());
        assert_eq!(install_plan(&st, None, None), InstallPlan::UseExisting(c));
        let text = "Licencia";
        let sha = license_sha256(text);
        let unversioned = ToolchainState::LatestUnknown(cand("/b/adb", AdbSource::Path, None));
        assert!(matches!(
            install_plan(&unversioned, Some(text), Some(&sha)),
            InstallPlan::Refuse(_)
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
                install_plan(&st, None, Some(&sha)),
                InstallPlan::Refuse(NO_LICENSE.into())
            );
            assert_eq!(
                install_plan(&st, Some(text), None),
                InstallPlan::Refuse(NOT_ACCEPTED.into())
            );
            assert_eq!(
                install_plan(&st, Some(text), Some("otro")),
                InstallPlan::Refuse(NOT_ACCEPTED.into())
            );
            assert_eq!(
                install_plan(&st, Some(text), Some(&sha)),
                InstallPlan::Download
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
}
