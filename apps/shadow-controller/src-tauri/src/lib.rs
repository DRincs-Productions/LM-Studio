#[cfg(any(windows, target_os = "macos", target_os = "linux"))]
mod auth;

#[cfg(any(windows, target_os = "macos", target_os = "linux"))]
mod relay;

mod topic_queue;

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
mod relay {
    use std::sync::{Arc, atomic::AtomicBool};

    pub fn start(_data_dir: std::path::PathBuf, _stop: Arc<AtomicBool>) -> Option<std::thread::JoinHandle<()>> {
        None
    }
}

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
mod auth {
    #[derive(Debug, Clone, serde::Serialize)]
    #[serde(rename_all = "camelCase")]
    pub struct AuthIdentity {
        uid: String,
        email: String,
    }

    pub fn begin_login() -> Result<String, String> {
        Err("Google sign-in is not supported on this platform yet".to_owned())
    }

    pub fn cancel_login() -> Result<(), String> {
        Ok(())
    }

    pub fn server_id() -> Result<String, String> {
        Err("Server identity is not supported on this platform yet".to_owned())
    }

    pub fn pairing_status() -> Result<bool, String> {
        Err("Server pairing is not supported on this platform yet".to_owned())
    }

    pub fn pair_server() -> Result<(), String> {
        Err("Server pairing is not supported on this platform yet".to_owned())
    }

    pub fn unpair_server() -> Result<(), String> {
        Err("Server unpairing is not supported on this platform yet".to_owned())
    }

    pub fn list_authorized_clients() -> Result<Vec<AuthorizedClient>, String> {
        Err("Authorized clients are not supported on this platform yet".to_owned())
    }

    pub fn revoke_authorized_client(_client_id: &str) -> Result<(), String> {
        Err("Authorized clients are not supported on this platform yet".to_owned())
    }

    #[derive(Debug, Clone, serde::Serialize)]
    #[serde(rename_all = "camelCase")]
    pub struct AuthorizedClient {
        id: String,
        display_name: String,
    }

    pub fn identity() -> Result<Option<AuthIdentity>, String> {
        Ok(None)
    }

    pub fn current_uid() -> Result<Option<String>, String> {
        Ok(None)
    }

    pub fn id_token() -> Result<String, String> {
        Err("Google sign-in is not supported on this platform yet".to_owned())
    }

    pub struct RelayCredentials {
        pub uid: String,
        pub server_id: String,
        pub id_token: String,
    }

    pub fn relay_credentials() -> Result<Option<RelayCredentials>, String> {
        Ok(None)
    }

    pub fn sign_out() -> Result<(), String> {
        Ok(())
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build());

    builder
        .manage(CoordinatorState::default())
        .invoke_handler(tauri::generate_handler![
            get_local_status,
            topic_queue::get_topic_queue,
            topic_queue::retry_topic_media,
            get_workload_snapshot,
            submit_local_job,
            get_local_job,
            list_local_jobs,
            list_local_job_events,
            cancel_local_job,
            stop_local_coordinator,
            start_local_coordinator,
            begin_local_auth,
            cancel_local_auth,
            get_local_auth_status,
            sign_out_local_auth,
            get_local_server_id,
            get_local_pairing_status,
            pair_local_server,
            unpair_local_server,
            list_local_authorized_clients,
            revoke_local_authorized_client
        ])
        .setup(|app| {
            let data_dir = app.path().app_data_dir().map_err(std::io::Error::other)?;
            let expected_data_dir = shadow_coordinator::runtime::default_data_dir()?;
            if data_dir != expected_data_dir {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "Tauri and Coordinator data directories do not match",
                )
                .into());
            }
            let state = app.state::<CoordinatorState>();
            store(&state, app.handle()).map_err(std::io::Error::other)?;

            let update_app = app.handle().clone();
            if !cfg!(debug_assertions) {
                tauri::async_runtime::spawn(async move {
                    check_for_updates(update_app).await;
                });
            }

            #[cfg(windows)]
            {
                use tauri_plugin_autostart::ManagerExt;
                app.handle()
                    .plugin(tauri_plugin_autostart::init(
                        tauri_plugin_autostart::MacosLauncher::LaunchAgent,
                        Some(vec!["--background"]),
                    ))?;
                if !cfg!(debug_assertions) {
                    if let Err(error) = app.autolaunch().enable() {
                        append_coordinator_log(&data_dir, &format!("Could not register autostart: {error}"));
                    }
                }
                if let Err(error) = ensure_coordinator_started(&data_dir) {
                    append_coordinator_log(&data_dir, &format!("Could not start Coordinator: {error}"));
                }

                if std::env::args().any(|argument| argument == "--background") {
                    if let Some(window) = app.get_webview_window("main") {
                        let _ = window.hide();
                    }
                }
            }

            let open_item = tauri::menu::MenuItem::with_id(
                app.handle(),
                "open",
                "Open Shadow Controller",
                true,
                None::<&str>,
            )?;
            let exit_item = tauri::menu::MenuItem::with_id(
                app.handle(),
                "exit",
                "Exit Shadow Controller",
                true,
                None::<&str>,
            )?;
            let tray_menu = tauri::menu::Menu::with_items(app.handle(), &[&open_item, &exit_item])?;
            let tray_icon = app.default_window_icon().cloned().ok_or_else(|| {
                std::io::Error::new(std::io::ErrorKind::NotFound, "Default app icon is missing")
            })?;
            tauri::tray::TrayIconBuilder::new()
                .icon(tray_icon)
                .tooltip("Shadow Controller")
                .menu(&tray_menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| {
                    if event.id() == "open" {
                        show_main_window(app);
                    } else if event.id() == "exit" {
                        exit_server_from_tray(app);
                    }
                })
                .on_tray_icon_event(|tray, event| {
                    if matches!(
                        event,
                        tauri::tray::TrayIconEvent::Click {
                            button: tauri::tray::MouseButton::Left,
                            button_state: tauri::tray::MouseButtonState::Up,
                            ..
                        }
                    ) {
                        show_main_window(tray.app_handle());
                    }
                })
                .build(app)?;
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

fn show_main_window(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.set_focus();
    }
}

async fn check_for_updates(app: tauri::AppHandle) {
    append_update_log(&app, "Checking for signed updates");
    let update = match app
        .updater_builder()
        .on_before_exit({
            let app = app.clone();
            move || append_update_log(&app, "Windows updater launched the installer; closing this instance")
        })
        .build()
    {
        Ok(updater) => match updater.check().await {
            Ok(Some(update)) => {
                append_update_log(&app, &format!("Found signed update {}", update.version));
                update
            }
            Ok(None) => {
                append_update_log(&app, "No newer release available");
                return;
            }
            Err(error) => {
                append_update_log(&app, &format!("Update check failed; continuing startup: {error}"));
                return;
            }
        },
        Err(error) => {
            append_update_log(&app, &format!("Updater unavailable; continuing startup: {error}"));
            return;
        }
    };

    if let Err(error) = update.download_and_install(|_, _| {}, || {}).await {
        append_update_log(&app, &format!("Update install failed; continuing startup: {error}"));
        return;
    }

    append_update_log(&app, "Update installed; restarting application");
    app.restart();
}

fn append_update_log(app: &tauri::AppHandle, message: &str) {
    let Ok(data_dir) = app.path().app_data_dir() else {
        return;
    };
    if fs::create_dir_all(&data_dir).is_err() {
        return;
    }
    let Ok(mut log) = OpenOptions::new()
        .create(true)
        .append(true)
        .open(data_dir.join("update.log"))
    else {
        return;
    };
    let _ = writeln!(log, "{:?} {message}", SystemTime::now());
}

fn exit_server_from_tray(app: &tauri::AppHandle) {
    match app.path().app_data_dir() {
        Ok(data_dir) => match shadow_coordinator::runtime::request_stop(&data_dir) {
            Ok(_) => app.exit(0),
            Err(error) => {
                append_coordinator_log(&data_dir, &format!("Could not stop Coordinator from tray: {error}"));
                show_main_window(app);
            }
        },
        Err(error) => show_main_window(app),
    }
}

use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Arc, Mutex},
    time::SystemTime,
};
use tauri_plugin_updater::UpdaterExt;

use serde::{Deserialize, Serialize};
use shadow_coordinator::{
    AcceptedJob, JobEvent, JobRecord, JobState, JobStore, StoreError, SubmitRequest,
};
use tauri::Manager;

pub fn run_coordinator_from_environment() -> Result<(), shadow_coordinator::runtime::RuntimeError> {
    let data_dir = shadow_coordinator::runtime::default_data_dir()?;
    append_coordinator_log(&data_dir, "Background Coordinator starting");
    let relay_stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let mut relay_thread = None;
    let result = shadow_coordinator::runtime::run_service_with_startup(&data_dir, || {
        relay_thread = relay::start(data_dir.clone(), std::sync::Arc::clone(&relay_stop));
    });
    relay_stop.store(true, std::sync::atomic::Ordering::Release);
    if let Some(thread) = relay_thread {
        let _ = thread.join();
    }
    match &result {
        Ok(()) => append_coordinator_log(&data_dir, "Background Coordinator stopped"),
        Err(error) => append_coordinator_log(&data_dir, &format!("Background Coordinator failed: {error}")),
    }
    result
}

fn append_coordinator_log(data_dir: &Path, message: &str) {
    if fs::create_dir_all(data_dir).is_err() {
        return;
    }
    let Ok(mut log) = OpenOptions::new()
        .create(true)
        .append(true)
        .open(data_dir.join("coordinator.log"))
    else {
        return;
    };
    let _ = writeln!(log, "{:?} {message}", SystemTime::now());
}

fn ensure_coordinator_started(data_dir: &Path) -> Result<(), String> {
    if shadow_coordinator::runtime::is_running(data_dir).map_err(|error| error.to_string())? {
        return Ok(());
    }
    let executable = std::env::current_exe().map_err(|error| error.to_string())?;
    let mut command = Command::new(executable);
    command
        .arg("--coordinator")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    command.spawn().map_err(|error| error.to_string())?;
    Ok(())
}

#[derive(Default)]
struct CoordinatorState {
    store: Mutex<Option<Arc<JobStore>>>,
    database_path: Mutex<Option<PathBuf>>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct LocalStatus {
    application_version: String,
    coordinator: &'static str,
    database: &'static str,
    database_path: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct NewJob {
    client_id: String,
    request_id: String,
    operation: String,
    payload_version: u32,
    payload: serde_json::Value,
}

#[tauri::command]
fn get_workload_snapshot(
    state: tauri::State<'_, CoordinatorState>,
    app: tauri::AppHandle,
) -> Result<serde_json::Value, String> {
    store(&state, &app)?.workload_snapshot().map_err(display_store_error)
}

fn store(state: &CoordinatorState, app: &tauri::AppHandle) -> Result<Arc<JobStore>, String> {
    let mut slot = state.store.lock().map_err(|_| "Coordinator state unavailable".to_owned())?;
    if let Some(store) = slot.as_ref() {
        return Ok(Arc::clone(store));
    }

    let data_dir = app.path().app_data_dir().map_err(|error| error.to_string())?;
    fs::create_dir_all(&data_dir).map_err(|error| error.to_string())?;
    let database_path = data_dir.join("coordinator.sqlite3");
    let job_store = Arc::new(JobStore::open(&database_path).map_err(display_store_error)?);
    *state
        .database_path
        .lock()
        .map_err(|_| "Coordinator state unavailable".to_owned())? = Some(database_path);
    *slot = Some(Arc::clone(&job_store));
    Ok(job_store)
}

#[tauri::command]
fn get_local_status(state: tauri::State<'_, CoordinatorState>) -> Result<LocalStatus, String> {
    let database_path = state
        .database_path
        .lock()
        .map_err(|_| "Coordinator state unavailable".to_owned())?
        .as_ref()
        .map(|path| path.display().to_string());
    let coordinator = match state
        .database_path
        .lock()
        .map_err(|_| "Coordinator state unavailable".to_owned())?
        .as_ref()
    {
        Some(path) => {
            let data_dir = path.parent().ok_or("Coordinator data path is invalid")?;
            if shadow_coordinator::runtime::is_running(data_dir).map_err(|error| error.to_string())? {
                "running"
            } else {
                "stopped"
            }
        }
        None => "stopped",
    };
    Ok(LocalStatus {
        application_version: env!("CARGO_PKG_VERSION").to_owned(),
        coordinator,
        database: if database_path.is_some() { "ready" } else { "not_initialized" },
        database_path,
    })
}

#[tauri::command]
fn stop_local_coordinator(app: tauri::AppHandle) -> Result<bool, String> {
    let data_dir = app.path().app_data_dir().map_err(|error| error.to_string())?;
    shadow_coordinator::runtime::request_stop(&data_dir).map_err(|error| error.to_string())
}

#[tauri::command]
fn start_local_coordinator(app: tauri::AppHandle) -> Result<(), String> {
    let data_dir = app.path().app_data_dir().map_err(|error| error.to_string())?;
    ensure_coordinator_started(&data_dir)
}

#[tauri::command]
fn begin_local_auth() -> Result<String, String> {
    auth::begin_login()
}

#[tauri::command]
fn cancel_local_auth() -> Result<(), String> {
    auth::cancel_login()
}

#[tauri::command]
fn get_local_server_id() -> Result<String, String> {
    auth::server_id()
}

#[tauri::command]
fn get_local_pairing_status() -> Result<bool, String> {
    auth::pairing_status()
}

#[tauri::command]
fn pair_local_server() -> Result<(), String> {
    auth::pair_server()
}

#[tauri::command]
fn unpair_local_server() -> Result<(), String> {
    auth::unpair_server()
}

#[tauri::command]
fn list_local_authorized_clients() -> Result<Vec<auth::AuthorizedClient>, String> {
    auth::list_authorized_clients()
}

#[tauri::command]
fn revoke_local_authorized_client(client_id: String) -> Result<(), String> {
    auth::revoke_authorized_client(&client_id)
}

#[tauri::command]
fn get_local_auth_status() -> Result<Option<auth::AuthIdentity>, String> {
    auth::identity()
}

#[tauri::command]
fn sign_out_local_auth() -> Result<(), String> {
    auth::sign_out()
}

#[tauri::command]
fn submit_local_job(
    app: tauri::AppHandle,
    state: tauri::State<'_, CoordinatorState>,
    job: NewJob,
) -> Result<AcceptedJob, String> {
    let store = store(&state, &app)?;
    store
        .submit(SubmitRequest {
            uid: "local-user".to_owned(),
            client_id: job.client_id,
            request_id: job.request_id,
            operation: job.operation,
            payload_version: job.payload_version,
            payload: job.payload,
            retry_of_job_id: None,
        })
        .map_err(display_store_error)
}

#[tauri::command]
fn get_local_job(
    app: tauri::AppHandle,
    state: tauri::State<'_, CoordinatorState>,
    job_id: String,
) -> Result<Option<JobRecord>, String> {
    store(&state, &app)?
        .get(&job_id)
        .map_err(display_store_error)
}

#[tauri::command]
fn list_local_jobs(
    app: tauri::AppHandle,
    state: tauri::State<'_, CoordinatorState>,
    client_id: String,
    limit: u32,
) -> Result<Vec<JobRecord>, String> {
    store(&state, &app)?
        .list("local-user", &client_id, limit)
        .map_err(display_store_error)
}

#[tauri::command]
fn list_local_job_events(
    app: tauri::AppHandle,
    state: tauri::State<'_, CoordinatorState>,
    client_id: String,
    job_id: String,
    limit: u32,
) -> Result<Vec<JobEvent>, String> {
    store(&state, &app)?
        .list_events("local-user", &client_id, &job_id, limit)
        .map_err(display_store_error)
}

#[tauri::command]
fn cancel_local_job(
    app: tauri::AppHandle,
    state: tauri::State<'_, CoordinatorState>,
    job_id: String,
) -> Result<JobRecord, String> {
    let store = store(&state, &app)?;
    let job = store
        .get(&job_id)
        .map_err(display_store_error)?
        .ok_or_else(|| "job_not_found".to_owned())?;
    let (next, message) = match job.state {
        JobState::Queued => (JobState::Cancelled, "Cancelled before start"),
        JobState::Running => (JobState::CancelRequested, "Cancellation requested"),
        JobState::CancelRequested => return Ok(job),
        _ => return Ok(job),
    };
    store
        .transition(&job_id, next, None, message)
        .map_err(display_store_error)
}

fn display_store_error(error: StoreError) -> String {
    error.to_string()
}

