use crate::{dash, db, paths, Shared};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use tauri::State;

pub struct SysSnapshot {
    cpu: f32,
    mem_percent: f32,
    mem_used: u64,
    mem_total: u64,
    self_cpu: f32,
    self_mem: u64,
    samples: Vec<(f32, f32)>,
    updated: i64,
}

impl SysSnapshot {
    pub fn new() -> Self {
        SysSnapshot {
            cpu: 0.0,
            mem_percent: 0.0,
            mem_used: 0,
            mem_total: 0,
            self_cpu: 0.0,
            self_mem: 0,
            samples: Vec::new(),
            updated: 0,
        }
    }

    pub fn push(&mut self, cpu: f32, used: u64, total: u64, self_cpu: f32, self_mem: u64) {
        let mem_percent = if total > 0 {
            (used as f64 / total as f64 * 100.0) as f32
        } else {
            0.0
        };
        self.cpu = cpu;
        self.mem_percent = mem_percent;
        self.mem_used = used;
        self.mem_total = total;
        self.self_cpu = self_cpu;
        self.self_mem = self_mem;
        self.samples.push((cpu, mem_percent));
        if self.samples.len() > 60 {
            self.samples.remove(0);
        }
        self.updated = chrono::Local::now().timestamp();
    }

    pub fn cpu_value(&self) -> f32 {
        let n = self.samples.len().min(5);
        if n == 0 {
            0.0
        } else {
            self.samples[self.samples.len() - n..].iter().map(|s| s.0).sum::<f32>() / n as f32
        }
    }

    pub fn mem_value(&self) -> f32 {
        let n = self.samples.len().min(5);
        if n == 0 {
            0.0
        } else {
            self.samples[self.samples.len() - n..].iter().map(|s| s.1).sum::<f32>() / n as f32
        }
    }

    pub fn is_fresh(&self) -> bool {
        self.updated > 0 && chrono::Local::now().timestamp() - self.updated < 6
    }

    pub fn to_json(&self) -> Value {
        let n = self.samples.len();
        let take = n.min(5);
        let cpu5 = if take > 0 {
            self.samples[n - take..].iter().map(|s| s.0).sum::<f32>() / take as f32
        } else {
            0.0
        };
        let mem5 = if take > 0 {
            self.samples[n - take..].iter().map(|s| s.1).sum::<f32>() / take as f32
        } else {
            0.0
        };
        let fresh = self.updated > 0
            && chrono::Local::now().timestamp() - self.updated < 6;
        json!({
            "available": fresh,
            "cpu": self.cpu,
            "cpu5": cpu5,
            "mem": self.mem_percent,
            "mem5": mem5,
            "mem_used": self.mem_used,
            "mem_total": self.mem_total,
            "cores": std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1),
            "self_cpu": self.self_cpu,
            "self_mem": self.self_mem,
            "cpu_series": self.samples.iter().map(|s| s.0).collect::<Vec<f32>>(),
            "mem_series": self.samples.iter().map(|s| s.1).collect::<Vec<f32>>(),
            "updated_at": self.updated,
        })
    }
}

#[tauri::command]
pub fn dashboard(
    state: State<'_, Arc<Shared>>,
    range: String,
    sel: Option<String>,
    tz_offset: Option<i32>,
) -> Result<Value, String> {
    let guard = state.db.lock().map_err(|_| "db busy".to_string())?;
    let mut value = dash::build(&guard, &range, sel.as_deref())?;
    let _ = tz_offset;
    if let Some(obj) = value.as_object_mut() {
        obj.insert(
            "paused".to_string(),
            json!(state.paused.load(Ordering::Relaxed)),
        );
        obj.insert(
            "today_secs".to_string(),
            json!(state.today_secs.load(Ordering::Relaxed)),
        );
    }
    Ok(value)
}

#[tauri::command]
pub fn system(state: State<'_, Arc<Shared>>) -> Value {
    match state.sys.lock() {
        Ok(s) => s.to_json(),
        Err(_) => json!({"available": false}),
    }
}

#[tauri::command]
pub async fn icon(state: State<'_, Arc<Shared>>, app: String) -> Result<String, String> {
    let exe: Option<PathBuf> = state
        .db
        .lock()
        .ok()
        .and_then(|c| db::exe_of(&c, &app));
    let icons = state.icons.clone();
    tauri::async_runtime::spawn_blocking(move || icons.get_or_load(&app, exe.as_ref()))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_settings(_app: tauri::AppHandle, state: State<'_, Arc<Shared>>) -> Value {
    let autostart = crate::autostart::is_enabled();
    let days = state.db.lock().map(|c| db::valid_days(&c)).unwrap_or(0);
    json!({
        "version": state.version,
        "paused": state.paused.load(Ordering::Relaxed),
        "autostart": autostart,
        "days": days,
        "data_dir": paths::data_dir().to_string_lossy().to_string(),
        "started_at": state.started_at,
        "collector_alive": chrono::Local::now().timestamp()
            - state.collector_beat.load(Ordering::Relaxed)
            < 15,
    })
}

#[tauri::command]
pub fn set_paused(state: State<'_, Arc<Shared>>, paused: bool) -> Value {
    state.paused.store(paused, Ordering::Relaxed);
    if let Ok(conn) = state.db.lock() {
        db::set_setting(&conn, "paused", if paused { "1" } else { "0" });
    }
    json!({ "paused": paused })
}

#[tauri::command]
pub fn set_autostart(state: State<'_, Arc<Shared>>, enabled: bool) -> Result<Value, String> {
    if enabled {
        crate::autostart::enable()?;
    } else {
        crate::autostart::disable();
    }
    if let Ok(conn) = state.db.lock() {
        db::set_setting(&conn, "autostart", if enabled { "1" } else { "0" });
    }
    Ok(json!({ "autostart": enabled }))
}

#[tauri::command]
pub fn open_data_dir() -> Result<(), String> {
    std::process::Command::new("explorer")
        .arg(paths::data_dir())
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn quit_app(app: tauri::AppHandle, _state: State<'_, Arc<Shared>>) {
    app.exit(0);
}

#[tauri::command]
pub fn app_detail(state: State<'_, Arc<Shared>>, app: String, range: String) -> Result<Value, String> {
    let guard = state.db.lock().map_err(|_| "db busy".to_string())?;
    dash::app_detail(&guard, &app, &range)
}
