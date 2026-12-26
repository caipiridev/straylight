mod browser;
mod continuity;
mod dock;
mod flight_path;
mod ghost_protocol;
mod ghost_session;
mod home;
mod mining;
mod pilot;
mod route_safety;
mod survey;
mod training;
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::Manager;

/// Cancels queued commands. A training leg is also stopped, since nobody is left to watch it.
fn end_flights(app: &tauri::AppHandle) {
    app.state::<std::sync::Arc<mining::Mining>>().cancel();
    let path = std::sync::Arc::clone(&app.state::<std::sync::Arc<flight_path::FlightPath>>());
    path.cancel();
    if app.state::<std::sync::Arc<training::Training>>().running() {
        let (sent, stopped) = std::sync::mpsc::channel();
        std::thread::spawn(move || sent.send(path.stop(&ghost_protocol::call).is_ok()));
        // Wait for the order to reach the game, without letting a silent game hold the app open.
        let _ = stopped.recv_timeout(std::time::Duration::from_secs(3));
    }
}

#[tauri::command]
fn project_fuel(grid: ta_core::Grid) -> Result<ta_core::Estimate, String> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|e| e.to_string())?;
    ta_core::estimate(&grid, now.as_millis() as u64)
}

#[tauri::command]
fn open_wallet(entity: String, tab: u8, power: Option<String>) -> Result<(), String> {
    browser::launch(&entity, tab, power.as_deref()).map_err(|e| e.to_string())
}

#[tauri::command]
fn open_visitor() -> Result<(), String> {
    browser::launch_visitor().map_err(|e| e.to_string())
}

pub fn run() {
    tauri::Builder::default()
        .manage(std::sync::Arc::new(flight_path::FlightPath::default()))
        .manage(std::sync::Arc::new(mining::Mining::default()))
        .manage(std::sync::Arc::new(training::Training::default()))
        .on_window_event(|window, event| {
            if window.label() == "continuity" && matches!(event, tauri::WindowEvent::Destroyed) {
                end_flights(window.app_handle());
            }
        })
        .setup(|app| {
            pilot::load(&app.path().app_data_dir()?.join("pilot.json"));
            if std::env::args_os().any(|arg| arg == "--continuity") {
                let handle = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    if let Err(error) = continuity::open_continuity(handle).await {
                        eprintln!("Could not open Continuity: {error}");
                    }
                });
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            project_fuel,
            open_wallet,
            open_visitor,
            ghost_protocol::ghost_protocol_setup,
            ghost_protocol::open_eve_frontier,
            ghost_protocol::pair_ghost_protocol,
            mining::continuity_mining_status,
            mining::continuity_start_mining,
            mining::continuity_stop_mining,
            continuity::open_continuity,
            continuity::continuity_status,
            continuity::continuity_destinations,
            continuity::continuity_calibration_sample,
            continuity::continuity_cast_targets,
            continuity::continuity_set_home,
            continuity::continuity_switch_modules,
            survey::continuity_survey,
            training::continuity_training_status,
            training::continuity_start_training,
            continuity::continuity_control
        ])
        .build(tauri::generate_context!())
        .expect("could not start Straylight")
        .run(|app, event| {
            if matches!(event, tauri::RunEvent::Exit) {
                end_flights(app);
            }
        });
}
