mod commands;
mod state;

use std::sync::{Arc, Mutex};

use globbie_core::edition::Edition;
use globbie_core::http::ReqwestHttp;
use globbie_core::profiles::load_profiles;
use globbie_core::runner::{LoggingRunner, RealRunner};
use globbie_core::session::SessionStore;
use tauri::Manager;

use state::{AppState, SessionSlot, TauriSink};

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            // %LOCALAPPDATA%\Globbie en Windows (no la carpeta con el identificador). La versión
            // para testers usa %LOCALAPPDATA%\Globbie-testers: nunca mezcla datos con la principal.
            let data_root = app
                .path()
                .local_data_dir()?
                .join(Edition::CURRENT.data_dir_name());
            let store = Arc::new(SessionStore::new(data_root.clone()));
            let session = Arc::new(Mutex::new(SessionSlot::default()));
            let sink = Arc::new(TauriSink {
                app: app.handle().clone(),
                store: store.clone(),
                session: session.clone(),
            });
            let profiles_dir = commands::profiles_dir(app.handle());
            let profiles = load_profiles(&profiles_dir)?;
            app.manage(AppState {
                store,
                profiles,
                profiles_dir,
                http: ReqwestHttp::new(),
                runner: Arc::new(LoggingRunner::new(RealRunner, sink)),
                adb_exe: Mutex::new(None),
                sdk_index: Mutex::new(None),
                session,
                data_root,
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
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::app_edition,
            commands::get_settings,
            commands::set_level,
            commands::set_preferences,
            commands::toolchain_status,
            commands::accept_sdk_license,
            commands::install_platform_tools,
            commands::device_state,
            commands::wireless_pair,
            commands::wireless_connect,
            commands::wireless_reconnect,
            commands::battery_status,
            commands::capture_backup,
            commands::previous_backup,
            commands::quick_backup,
            commands::ota_recheck_cmd,
            commands::apply_ota_cmd,
            commands::phone_info,
            commands::export_session,
            commands::get_guide,
            commands::debloat_plan,
            commands::safety_labels,
            commands::apply_debloat,
            commands::phone_uninstall_start,
            commands::phone_uninstall_poll,
            commands::phone_uninstall_finish,
            commands::phone_uninstall_postcheck,
            commands::history,
            commands::restore_changes,
            commands::final_report,
            commands::install_plan,
            commands::install_apps,
            commands::install_dropped,
            commands::open_play_store,
            commands::package_installed,
            commands::keyboard_choices,
            commands::set_keyboard,
            commands::bypass_plan,
            commands::apply_bypass,
            commands::notifications_plan,
            commands::apply_notifications,
            commands::manual_rules,
            commands::autostart_states,
            commands::phone_settings_guides,
            commands::installer_bypass_guides,
            commands::step_gate,
            commands::get_progress,
            commands::mark_step,
            commands::mark_app_installed,
            commands::force_step,
            commands::confirm_guide,
            commands::run_slide_check,
            commands::open_slide,
        ])
        .run(tauri::generate_context!())
        .expect("error al iniciar Globbie");
}
