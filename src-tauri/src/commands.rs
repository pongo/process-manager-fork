use crate::config_handler::ConfigHandler;
use crate::log_handler::LogHandler;
use crate::monitoring::Monitoring;
use crate::process_manager::ProcessManager;
use crate::types::{ProcessConfig, ProcessMetrics, ProcessState};
use chrono::Local;
use serde_json::json;
use std::io::BufRead;
use std::process::{ChildStderr, ChildStdout};
use std::sync::{Arc, Mutex};
use sysinfo::System;
use tauri::{AppHandle, Emitter, State};

pub struct AppState {
    pub manager: Arc<Mutex<ProcessManager>>,
    pub log_handler: Arc<LogHandler>,
    /// Persistent sysinfo System — keeps prior CPU snapshot so delta is accurate.
    pub system: Arc<Mutex<System>>,
}

// Keep the manager locked during writes so concurrent changes are saved in order.
fn persist_config(manager: &ProcessManager) -> Result<(), String> {
    let configs: Vec<ProcessConfig> = manager
        .processes
        .values()
        .map(|p| p.to_config())
        .collect();
    ConfigHandler::save_configs(&configs).map_err(|e| e.to_string())
}

/// Spawn background threads that read stdout/stderr from a child process,
/// write each line to the log file, and emit a real-time Tauri event.
fn start_log_readers(
    process_id: String,
    stdout: ChildStdout,
    stderr: ChildStderr,
    log_handler: Arc<LogHandler>,
    window: AppHandle,
) {
    // --- stdout ---
    {
        let lh = Arc::clone(&log_handler);
        let id = process_id.clone();
        let win = window.clone();
        std::thread::spawn(move || {
            let reader = std::io::BufReader::new(stdout);
            for line in reader.lines() {
                match line {
                    Ok(msg) => {
                        let ts = Local::now().format("%H:%M:%S%.3f").to_string();
                        let _ = lh.write_log(&id, "stdout", &msg);
                        let _ = win.emit(
                            &format!("process:log:{}", id),
                            json!({ "timestamp": ts, "level": "stdout", "message": msg }),
                        );
                    }
                    Err(_) => break,
                }
            }
        });
    }
    // --- stderr ---
    {
        let lh = Arc::clone(&log_handler);
        let id = process_id.clone();
        let win = window.clone();
        std::thread::spawn(move || {
            let reader = std::io::BufReader::new(stderr);
            for line in reader.lines() {
                match line {
                    Ok(msg) => {
                        let ts = Local::now().format("%H:%M:%S%.3f").to_string();
                        let _ = lh.write_log(&id, "stderr", &msg);
                        let _ = win.emit(
                            &format!("process:log:{}", id),
                            json!({ "timestamp": ts, "level": "stderr", "message": msg }),
                        );
                    }
                    Err(_) => break,
                }
            }
        });
    }
}

#[tauri::command]
pub async fn get_processes(state: State<'_, AppState>) -> Result<Vec<ProcessState>, String> {
    let manager = state.manager.lock().map_err(|e| e.to_string())?;
    Ok(manager.get_all_processes())
}

#[tauri::command]
pub async fn start_process(
    process_id: String,
    state: State<'_, AppState>,
    window: AppHandle,
) -> Result<u32, String> {
    let (pid, stdout, stderr) = {
        let mut manager = state.manager.lock().map_err(|e| e.to_string())?;
        let (pid, stdout, stderr) = manager.spawn_process(&process_id)?;
        let _ = window.emit(
            "process:status_changed",
            json!({ "id": &process_id, "status": "Running", "pid": pid }),
        );
        (pid, stdout, stderr)
    }; // lock released here

    start_log_readers(
        process_id,
        stdout,
        stderr,
        Arc::clone(&state.log_handler),
        window,
    );

    Ok(pid)
}

#[tauri::command]
pub async fn stop_process(
    process_id: String,
    state: State<'_, AppState>,
    window: AppHandle,
) -> Result<(), String> {
    let mut manager = state.manager.lock().map_err(|e| e.to_string())?;

    manager.stop_process(&process_id)?;

    let _ = window.emit(
        "process:status_changed",
        json!({
            "id": process_id,
            "status": "Stopped"
        }),
    );

    Ok(())
}

#[tauri::command]
pub async fn restart_process(
    process_id: String,
    state: State<'_, AppState>,
    window: AppHandle,
) -> Result<u32, String> {
    let (pid, stdout, stderr) = {
        let mut manager = state.manager.lock().map_err(|e| e.to_string())?;
        let (pid, stdout, stderr) = manager.restart_process(&process_id)?;
        let _ = window.emit(
            "process:status_changed",
            json!({ "id": &process_id, "status": "Running", "pid": pid }),
        );
        (pid, stdout, stderr)
    }; // lock released here

    start_log_readers(
        process_id,
        stdout,
        stderr,
        Arc::clone(&state.log_handler),
        window,
    );

    Ok(pid)
}

#[tauri::command]
pub async fn add_process(
    name: String,
    command: String,
    args: Vec<String>,
    working_dir: Option<String>,
    state: State<'_, AppState>,
) -> Result<String, String> {
    let mut manager = state.manager.lock().map_err(|e| e.to_string())?;
    let id = manager.add_process(name, command, args, working_dir, false);
    persist_config(&manager)?;
    Ok(id)
}

#[tauri::command]
pub async fn remove_process(
    process_id: String,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let mut manager = state.manager.lock().map_err(|e| e.to_string())?;

    manager.stop_process(&process_id)?;
    state.log_handler.remove_process_logs(&process_id)
        .map_err(|e| format!("Failed to remove process logs: {}", e))?;
    manager.remove_process(&process_id)?;

    persist_config(&manager)
}

#[tauri::command]
pub async fn update_process(
    process_id: String,
    auto_restart: Option<bool>,
    auto_start: Option<bool>,
    working_dir: Option<String>,
    command: Option<String>,
    args: Option<Vec<String>>,
    state: State<'_, AppState>,
) -> Result<(), String> {
    if command.as_deref().is_some_and(|value| value.trim().is_empty()) {
        return Err("Command is required.".to_string());
    }
    let mut manager = state.manager.lock().map_err(|e| e.to_string())?;

    let process = manager
        .get_process_mut(&process_id)
        .ok_or_else(|| "Process not found".to_string())?;
    let previous = process.to_config();
    if let Some(command) = command {
        process.command = command;
    }
    if let Some(args) = args {
        process.args = args;
    }
    if let Some(auto_restart) = auto_restart {
        process.auto_restart = auto_restart;
    }
    if let Some(auto_start) = auto_start {
        process.auto_start = auto_start;
    }
    if let Some(dir) = working_dir {
        process.working_dir = Some(dir).filter(|dir| !dir.is_empty());
    }

    if let Err(error) = persist_config(&manager) {
        if let Some(process) = manager.get_process_mut(&process_id) {
            process.command = previous.command;
            process.args = previous.args;
            process.auto_restart = previous.auto_restart;
            process.auto_start = previous.auto_start;
            process.working_dir = previous.working_dir;
        }
        return Err(error);
    }
    Ok(())
}

#[tauri::command]
pub async fn get_metrics(
    process_id: String,
    state: State<'_, AppState>,
) -> Result<ProcessMetrics, String> {
    let pid = {
        let manager = state.manager.lock().map_err(|e| e.to_string())?;
        manager.get_process(&process_id).and_then(|p| p.pid)
    };

    if let Some(pid) = pid {
        let mut system = state.system.lock().map_err(|e| e.to_string())?;
        if let Ok(metrics) = Monitoring::get_process_metrics(pid, &mut system) {
            return Ok(metrics);
        }
    }

    Ok(ProcessMetrics::default())
}

#[tauri::command]
pub async fn get_logs(
    process_id: String,
    state: State<'_, AppState>,
) -> Result<Vec<serde_json::Value>, String> {
    let logs = state
        .log_handler
        .read_logs(&process_id, Some(1000))
        .map_err(|e| e.to_string())?;

    let vec = logs
        .iter()
        .map(|log| {
            json!({
                "timestamp": log.timestamp,
                "level": log.level,
                "message": log.message
            })
        })
        .collect();

    Ok(vec)
}

#[tauri::command]
pub async fn clear_logs(
    process_id: String,
    state: State<'_, AppState>,
) -> Result<(), String> {
    state
        .log_handler
        .clear_logs(&process_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn save_config(state: State<'_, AppState>) -> Result<(), String> {
    let manager = state.manager.lock().map_err(|e| e.to_string())?;
    persist_config(&manager)
}

#[tauri::command]
pub async fn load_config(state: State<'_, AppState>) -> Result<Vec<ProcessState>, String> {
    let configs = ConfigHandler::load_configs().map_err(|e| e.to_string())?;
    let mut manager = state.manager.lock().map_err(|e| e.to_string())?;

    for config in configs {
        if !manager.processes.contains_key(&config.id) {
            let instance = crate::process_manager::ProcessInstance::from_config(&config);
            manager.processes.insert(instance.id.clone(), instance);
        }
    }

    Ok(manager.get_all_processes())
}

#[tauri::command]
pub async fn start_all(
    state: State<'_, AppState>,
    window: AppHandle,
) -> Result<(), String> {
    let spawned = {
        let mut manager = state.manager.lock().map_err(|e| e.to_string())?;
        let process_ids: Vec<String> = manager.processes.keys().cloned().collect();
        let mut spawned = Vec::new();
        for process_id in process_ids {
            if let Ok((pid, stdout, stderr)) = manager.spawn_process(&process_id) {
                let _ = window.emit(
                    "process:status_changed",
                    json!({ "id": &process_id, "status": "Running", "pid": pid }),
                );
                spawned.push((process_id, stdout, stderr));
            }
        }
        spawned
    }; // lock released here

    for (process_id, stdout, stderr) in spawned {
        start_log_readers(
            process_id,
            stdout,
            stderr,
            Arc::clone(&state.log_handler),
            window.clone(),
        );
    }

    Ok(())
}

/// Start only processes configured to launch when the app opens.
pub async fn start_auto_start(
    state: State<'_, AppState>,
    window: AppHandle,
) -> Result<(), String> {
    let process_ids: Vec<String> = {
        let manager = state.manager.lock().map_err(|e| e.to_string())?;
        manager
            .processes
            .values()
            .filter(|process| process.auto_start)
            .map(|process| process.id.clone())
            .collect()
    };

    for process_id in process_ids {
        if let Err(error) = start_process(process_id.clone(), state.clone(), window.clone()).await {
            let _ = state.log_handler.write_log(&process_id, "stderr", &error);
            eprintln!("Failed to auto-start process {process_id}: {error}");
        }
    }

    Ok(())
}

#[tauri::command]
pub async fn stop_all(state: State<'_, AppState>, window: AppHandle) -> Result<(), String> {
    let mut manager = state.manager.lock().map_err(|e| e.to_string())?;
    let result = manager.stop_all();
    for process in manager.processes.values().filter(|p| {
        matches!(p.status, crate::types::ProcessStatus::Stopped)
    }) {
        let _ = window.emit(
            "process:status_changed",
            json!({
                "id": process.id,
                "status": "Stopped"
            }),
        );
    }

    result
}
