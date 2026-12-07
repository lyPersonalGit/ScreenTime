use crate::win;
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Instant;

pub struct IconCache {
    map: Mutex<HashMap<String, String>>,
    // Negative cache: last extraction failure. Prevents re-extracting the same
    // icon-less app on every 5-second refresh.
    miss: Mutex<HashMap<String, Instant>>,
}

impl IconCache {
    pub fn new() -> Self {
        IconCache {
            map: Mutex::new(HashMap::new()),
            miss: Mutex::new(HashMap::new()),
        }
    }

    pub fn get_or_load(&self, app: &str, exe: Option<&PathBuf>) -> String {
        if let Ok(map) = self.map.lock() {
            if let Some(v) = map.get(app) {
                return v.clone();
            }
        }
        if let Ok(miss) = self.miss.lock() {
            if let Some(t) = miss.get(app) {
                if t.elapsed().as_secs() < 30 {
                    return String::new();
                }
            }
        }
        let data = exe
            .map(|p| p.to_string_lossy().to_string())
            .and_then(|p| win::extract_icon_png(&p))
            .map(|png| format!("data:image/png;base64,{}", STANDARD.encode(png)))
            .unwrap_or_default();
        if data.is_empty() {
            if let Ok(mut miss) = self.miss.lock() {
                if miss.len() > 300 {
                    miss.clear();
                }
                miss.insert(app.to_string(), Instant::now());
            }
            return String::new();
        }
        if let Ok(mut map) = self.map.lock() {
            if map.len() > 300 {
                map.clear();
            }
            map.insert(app.to_string(), data.clone());
        }
        data
    }
}
