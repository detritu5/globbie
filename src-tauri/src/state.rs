//! Estado compartido de la app y el sink que lleva cada orden a disco y a la consola.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use globbie_core::http::ReqwestHttp;
use globbie_core::profiles::Profile;
use globbie_core::runner::{LoggingRunner, RealRunner};
use globbie_core::session::{CommandRecord, CommandSink, SessionDir, SessionStore};
use tauri::{AppHandle, Emitter};
use time::OffsetDateTime;

/// Sesión abierta y el serial al que pertenece (`None` = sesión del PC, `sessions/_pc`).
#[derive(Default)]
pub struct SessionSlot {
    pub serial: Option<String>,
    pub dir: Option<SessionDir>,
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
    pub session: SharedSession,
    /// Raíz de datos (`%LOCALAPPDATA%\Globbie`), para `DiscoverEnv`.
    pub data_root: PathBuf,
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
            if slot.dir.is_none() {
                slot.dir = self.store.open_pc_session(OffsetDateTime::now_utc()).ok();
            }
            if let Some(dir) = &slot.dir {
                let _ = dir.append_command(rec);
            }
        }
        let _ = self.app.emit("console-line", rec);
    }
}
