//! Estado compartido de la app y el sink que lleva cada orden a disco y a la consola.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use globbie_core::http::ReqwestHttp;
use globbie_core::install_apps::InstallResult;
use globbie_core::profiles::Profile;
use globbie_core::runner::{LoggingRunner, RealRunner};
use globbie_core::safety::PostCheck;
use globbie_core::session::{CommandRecord, CommandSink, SessionDir, SessionStore};
use globbie_core::snapshot::Snapshot;
use globbie_core::toolchain::SdkIndex;
use tauri::{AppHandle, Emitter};
use time::OffsetDateTime;

/// Sesión abierta y el serial al que pertenece (`None` = sesión del PC, `sessions/_pc`).
#[derive(Default)]
pub struct SessionSlot {
    pub serial: Option<String>,
    pub dir: Option<SessionDir>,
}

impl SessionSlot {
    /// La sesión abierta o, si todavía no hay ninguna (ni móvil ni órdenes), la del PC
    /// (`sessions/_pc`), que se abre en ese momento.
    pub fn dir_or_pc(
        &mut self,
        store: &SessionStore,
        now: OffsetDateTime,
    ) -> std::io::Result<&SessionDir> {
        if self.dir.is_none() {
            self.dir = Some(store.open_pc_session(now)?);
        }
        Ok(self.dir.as_ref().expect("recién abierta"))
    }
}

pub type SharedSession = Arc<Mutex<SessionSlot>>;

pub struct AppState {
    pub store: Arc<SessionStore>,
    pub profiles: Vec<Profile>,
    /// Carpeta de perfiles de la que se cargaron `profiles`; de aquí salen también las guías.
    pub profiles_dir: PathBuf,
    pub http: ReqwestHttp,
    pub runner: Arc<LoggingRunner<RealRunner>>,
    pub adb_exe: Mutex<Option<PathBuf>>,
    /// Índice del SDK de la última comprobación, para no volver a pedirlo al instalar.
    pub sdk_index: Mutex<Option<SdkIndex>>,
    pub session: SharedSession,
    /// Raíz de datos (`%LOCALAPPDATA%\Globbie`), para `DiscoverEnv`.
    pub data_root: PathBuf,
    /// Copia de esta ejecución (la pone `capture_backup`), siempre del móvil de la sesión.
    pub snapshot: Mutex<Option<Snapshot>>,
    /// Última comprobación del móvil de la sesión, tras limpiar o restaurar.
    pub last_postcheck: Mutex<Option<PostCheck>>,
    /// Registro de crashes tomado al empezar la tanda de desinstalaciones en el móvil: con él
    /// se compara su post-check (no con el de la copia, que puede ser muy anterior).
    pub phone_baseline: Mutex<Option<String>>,
    /// Solo una limpieza o restauración a la vez.
    pub write_lock: Mutex<()>,
    /// Último resultado de instalar cada app (por número de serie y luego por id del catálogo).
    /// No se guarda en el historial: la puerta del paso 4 lo usa para no dejar pasar un fallo
    /// de una app de prioridad 1 sin que el usuario lo haya visto y resuelto.
    pub last_installs: Mutex<BTreeMap<String, BTreeMap<String, InstallResult>>>,
    /// Leer, cambiar y guardar `progress.json` de una vez (marcar paso, confirmar guía).
    pub progress_lock: Mutex<()>,
    /// Último extremo inalámbrico usado, para reconectar si se pierde la Wi-Fi.
    pub last_wireless: Mutex<Option<LastWireless>>,
}

/// Última dirección inalámbrica, para reconectar sin pedir el código otra vez.
#[derive(Debug, Clone)]
pub struct LastWireless {
    pub pair_address: String,
    pub connect_address: Option<String>,
}

impl AppState {
    /// Abre la sesión del móvil `serial` si la abierta no es la suya.
    pub fn ensure_session(&self, serial: &str) -> Result<(), String> {
        let mut slot = self.session.lock().unwrap();
        if slot.serial.as_deref() == Some(serial) && slot.dir.is_some() {
            return Ok(());
        }
        let dir = self
            .store
            .open_session(serial, OffsetDateTime::now_utc())
            .map_err(|e| format!("No se pudo crear la carpeta de la sesión: {e}"))?;
        if slot.serial.as_deref() != Some(serial) {
            // Otro móvil: la copia y la comprobación del anterior no valen para este.
            *self.snapshot.lock().unwrap() = None;
            *self.last_postcheck.lock().unwrap() = None;
            *self.phone_baseline.lock().unwrap() = None;
        }
        *slot = SessionSlot {
            serial: Some(serial.to_string()),
            dir: Some(dir),
        };
        Ok(())
    }
}

/// Escribe cada orden en `commands.jsonl` de la sesión abierta (o de `_pc` si aún no hay
/// móvil) y la emite como `console-line`.
pub struct TauriSink {
    pub app: AppHandle,
    pub store: Arc<SessionStore>,
    pub session: SharedSession,
}

impl CommandSink for TauriSink {
    fn record(&self, rec: &CommandRecord) {
        {
            let mut slot = self.session.lock().unwrap();
            if let Ok(dir) = slot.dir_or_pc(&self.store, OffsetDateTime::now_utc()) {
                let _ = dir.append_command(rec);
            }
        }
        let _ = self.app.emit("console-line", rec);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn without_any_session_the_pc_session_is_opened() {
        let tmp = tempfile::tempdir().unwrap();
        let store = SessionStore::new(tmp.path().to_path_buf());
        let mut slot = SessionSlot::default();
        let path = slot
            .dir_or_pc(&store, OffsetDateTime::UNIX_EPOCH)
            .unwrap()
            .path
            .clone();
        assert!(
            path.starts_with(tmp.path().join("sessions").join("_pc")),
            "{path:?}"
        );
        assert!(path.is_dir());
        assert!(slot.serial.is_none());
        assert_eq!(slot.dir.as_ref().map(|d| &d.path), Some(&path));
        // La segunda vez devuelve la misma.
        let again = slot.dir_or_pc(&store, OffsetDateTime::now_utc()).unwrap();
        assert_eq!(again.path, path);
    }

    #[test]
    fn an_open_phone_session_is_kept() {
        let tmp = tempfile::tempdir().unwrap();
        let store = SessionStore::new(tmp.path().to_path_buf());
        let phone = store
            .open_session("R5CT123", OffsetDateTime::UNIX_EPOCH)
            .unwrap();
        let expected = phone.path.clone();
        let mut slot = SessionSlot {
            serial: Some("R5CT123".into()),
            dir: Some(phone),
        };
        let dir = slot.dir_or_pc(&store, OffsetDateTime::now_utc()).unwrap();
        assert_eq!(dir.path, expected);
    }
}
