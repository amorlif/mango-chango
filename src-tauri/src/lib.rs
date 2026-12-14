mod drives;
mod extract;
mod hash;
mod iso;
mod partition;
mod types;
#[cfg(target_os = "windows")]
mod win;
mod write;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use tauri::AppHandle;
use tauri_plugin_dialog::DialogExt;

use crate::types::{HashResult, IsoInfo, WriteRequest};

struct AppState {
    cancel: Arc<AtomicBool>,
    busy: Mutex<bool>,
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            cancel: Arc::new(AtomicBool::new(false)),
            busy: Mutex::new(false),
        }
    }
}

fn take_busy(state: &AppState) -> Result<(), String> {
    let mut g = state
        .busy
        .lock()
        .map_err(|_| "Внутренняя блокировка.".to_string())?;
    if *g {
        return Err("Уже идёт операция. Дождись или нажми Стоп.".into());
    }
    *g = true;
    state.cancel.store(false, Ordering::Relaxed);
    Ok(())
}

fn release_busy(state: &AppState) {
    if let Ok(mut g) = state.busy.lock() {
        *g = false;
    }
}

#[tauri::command]
fn pick_iso(app: AppHandle) -> Result<Option<String>, String> {
    let path = app
        .dialog()
        .file()
        .add_filter("Образы дисков", &["iso", "img", "bin"])
        .blocking_pick_file();
    Ok(path.and_then(|p| p.into_path().ok()).map(|p| p.to_string_lossy().into_owned()))
}

#[tauri::command]
fn inspect_iso(path: String) -> Result<IsoInfo, String> {
    iso::inspect_iso(&path)
}

#[tauri::command]
fn list_drives() -> Result<Vec<types::Drive>, String> {
    drives::list_drives()
}

#[tauri::command]
async fn hash_iso(
    app: AppHandle,
    state: tauri::State<'_, AppState>,
    path: String,
) -> Result<HashResult, String> {
    take_busy(&state)?;
    let cancel = state.cancel.clone();
    let app2 = app.clone();
    let joined = tauri::async_runtime::spawn_blocking(move || hash::hash_iso(&app2, &path, &cancel))
        .await
        .map_err(|e| e.to_string());
    release_busy(&state);
    joined?
}

#[tauri::command]
async fn start_write(
    app: AppHandle,
    state: tauri::State<'_, AppState>,
    req: WriteRequest,
) -> Result<(), String> {
    take_busy(&state)?;
    hash::emit_log(&app, "info", "Старт записи.");
    let cancel = state.cancel.clone();
    let app2 = app.clone();
    let joined =
        tauri::async_runtime::spawn_blocking(move || write::write_image(&app2, req, &cancel))
            .await
            .map_err(|e| e.to_string());
    release_busy(&state);
    let result = joined?;
    if let Err(ref e) = result {
        hash::emit_log(&app, "err", e);
    }
    result
}

#[tauri::command]
fn cancel_work(state: tauri::State<AppState>) {
    state.cancel.store(true, Ordering::Relaxed);
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState::default())
        .invoke_handler(tauri::generate_handler![
            pick_iso,
            inspect_iso,
            list_drives,
            hash_iso,
            start_write,
            cancel_work
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
