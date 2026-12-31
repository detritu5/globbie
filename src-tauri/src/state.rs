//! Estado compartido de la app y el sink que lleva cada orden a disco y a la consola.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

/// Bloquea un `Mutex` recuperándose si otro hilo entró en pánico con él tomado.
pub(crate) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

use globbie_core::device::ConnectionState;
use globbie_core::http::ReqwestHttp;
use globbie_core::install_apps::InstallResult;
use globbie_core::profiles::Profile;
use globbie_core::runner::{LoggingRunner, RealRunner};
use globbie_core::safety::PostCheck;
use globbie_core::safety_labels::Removal;
use globbie_core::session::{CommandRecord, CommandSink, SessionDir, SessionStore};
use globbie_core::snapshot::Snapshot;
use globbie_core::toolchain::SdkIndex;
use tauri::{AppHandle, Emitter};
use time::OffsetDateTime;

/// Sesión abierta y el móvil al que pertenece (`None` = sesión del PC, `sessions/_pc`).
#[derive(Default)]
pub struct SessionSlot {
    /// Nombre con el que se guarda el móvil (`ConnectionState::phone_serial`): el mismo por
    /// cable y por Wi-Fi.
    pub serial: Option<String>,
    /// Serial con el que adb llega ahora a ese móvil: por Wi-Fi es `IP:puerto` y cambia.
    pub adb_serial: Option<String>,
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
    /// Leer, cambiar y guardar `settings.json` sin pisar cambios concurrentes.
    pub settings_lock: Mutex<()>,
    /// Solo una descarga/instalación de `platform-tools` a la vez.
    pub toolchain_lock: Mutex<()>,
    /// Último extremo inalámbrico usado, para reconectar si se pierde la Wi-Fi.
    pub last_wireless: Mutex<Option<LastWireless>>,
    /// Lista de UAD-ng con la que se hizo el último plan de limpieza de un móvil sin perfil.
    pub uad: Mutex<Option<UadList>>,
}

/// Paquete → nivel de UAD-ng.
pub type UadList = Arc<BTreeMap<String, Removal>>;

/// Última dirección inalámbrica, para reconectar sin pedir el código otra vez.
#[derive(Debug, Clone)]
pub struct LastWireless {
    pub pair_address: String,
    pub connect_address: Option<String>,
}

/// Por Wi-Fi no se pudo leer `ro.serialno`: sin él no se sabe de qué móvil es el historial.
const UNKNOWN_PHONE_ERROR: &str =
    "El móvil está conectado sin cable, pero no se ha podido leer cuál es. Conéctalo con el cable.";

impl AppState {
    /// Abre la sesión del móvil conectado si la abierta no es la suya y anota por dónde se llega
    /// a él. Pasar de cable a Wi-Fi (o cambiar de puerto) sigue en la misma sesión.
    pub fn ensure_session(&self, state: &ConnectionState) -> Result<(), String> {
        let ConnectionState::Ready {
            serial: adb_serial, ..
        } = state
        else {
            return Ok(());
        };
        let serial = state.phone_serial().ok_or(UNKNOWN_PHONE_ERROR)?;
        let mut slot = lock(&self.session);
        slot.adb_serial = Some(adb_serial.clone());
        if slot.serial.as_deref() == Some(serial) && slot.dir.is_some() {
            return Ok(());
        }
        let dir = self
            .store
            .open_session(serial, OffsetDateTime::now_utc())
            .map_err(|e| format!("No se pudo crear la carpeta de la sesión: {e}"))?;
        if slot.serial.as_deref() != Some(serial) {
            // Otro móvil: la copia, la comprobación y la dirección Wi-Fi del anterior no valen.
            *lock(&self.snapshot) = None;
            *lock(&self.last_postcheck) = None;
            *lock(&self.phone_baseline) = None;
            *lock(&self.last_wireless) = None;
        }
        *slot = SessionSlot {
            serial: Some(serial.to_string()),
            adb_serial: Some(adb_serial.clone()),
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
            let mut slot = lock(&self.session);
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
    use globbie_core::adb::Transport;
    use globbie_core::journal::Journal;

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
            adb_serial: Some("R5CT123".into()),
            dir: Some(phone),
        };
        let dir = slot.dir_or_pc(&store, OffsetDateTime::now_utc()).unwrap();
        assert_eq!(dir.path, expected);
    }

    struct NoSink;
    impl CommandSink for NoSink {
        fn record(&self, _: &CommandRecord) {}
    }

    fn app_state(root: PathBuf) -> AppState {
        AppState {
            store: Arc::new(SessionStore::new(root.clone())),
            profiles: Vec::new(),
            profiles_dir: root.clone(),
            http: ReqwestHttp::new(),
            runner: Arc::new(LoggingRunner::new(RealRunner, Arc::new(NoSink))),
            adb_exe: Mutex::new(None),
            sdk_index: Mutex::new(None),
            session: Default::default(),
            data_root: root,
            snapshot: Mutex::new(None),
            last_postcheck: Mutex::new(None),
            phone_baseline: Mutex::new(None),
            write_lock: Mutex::new(()),
            last_installs: Mutex::new(Default::default()),
            progress_lock: Mutex::new(()),
            settings_lock: Mutex::new(()),
            toolchain_lock: Mutex::new(()),
            last_wireless: Mutex::new(None),
            uad: Mutex::new(None),
        }
    }

    fn ready(serial: &str, transport: Transport, hw: Option<&str>) -> ConnectionState {
        ConnectionState::Ready {
            serial: serial.into(),
            model: None,
            transport,
            hardware_serial: hw.map(str::to_string),
            also_wireless: false,
        }
    }

    fn slot(st: &AppState) -> (Option<String>, Option<String>, Option<PathBuf>) {
        let s = st.session.lock().unwrap();
        (
            s.serial.clone(),
            s.adb_serial.clone(),
            s.dir.as_ref().map(|d| d.path.clone()),
        )
    }

    #[test]
    fn cable_wifi_and_a_new_port_share_session_and_history() {
        const HW: &str = "R5CT9XK2QA";
        let tmp = tempfile::tempdir().unwrap();
        let st = app_state(tmp.path().to_path_buf());
        st.ensure_session(&ready(HW, Transport::Usb, Some(HW)))
            .unwrap();
        *st.phone_baseline.lock().unwrap() = Some("base".into());
        let (_, _, dir) = slot(&st);
        for address in ["192.168.1.20:41234", "192.168.1.20:39999"] {
            st.ensure_session(&ready(address, Transport::Tcp, Some(HW)))
                .unwrap();
            assert_eq!(
                slot(&st),
                (Some(HW.into()), Some(address.into()), dir.clone())
            );
        }
        // No se ha tratado como otro móvil: sigue lo que se sabía de él.
        assert_eq!(st.phone_baseline.lock().unwrap().as_deref(), Some("base"));

        // Al abrir la app otra vez y entrar solo por Wi-Fi, el historial es el mismo archivo.
        let again = app_state(tmp.path().to_path_buf());
        again
            .ensure_session(&ready("192.168.1.20:40001", Transport::Tcp, Some(HW)))
            .unwrap();
        let phone = slot(&again).0.unwrap();
        assert_eq!(again.store.journal_path(&phone), st.store.journal_path(HW));
        assert!(Journal::open(&again.store, &phone).is_ok());

        // Otro móvil en la misma dirección sí es otro: se olvida lo del anterior.
        *lock(&st.last_wireless) = Some(LastWireless {
            pair_address: "192.168.1.20:37123".into(),
            connect_address: Some("192.168.1.20:41234".into()),
        });
        st.ensure_session(&ready(
            "192.168.1.20:39999",
            Transport::Tcp,
            Some("OTRO1234"),
        ))
        .unwrap();
        assert_eq!(slot(&st).0.as_deref(), Some("OTRO1234"));
        assert!(st.phone_baseline.lock().unwrap().is_none());
        assert!(st.last_wireless.lock().unwrap().is_none());
    }

    #[test]
    fn wifi_phone_that_cannot_be_identified_opens_no_session() {
        let tmp = tempfile::tempdir().unwrap();
        let st = app_state(tmp.path().to_path_buf());
        assert!(st
            .ensure_session(&ready("192.168.1.20:41234", Transport::Tcp, None))
            .is_err());
        assert_eq!(slot(&st), (None, None, None));
    }
}
