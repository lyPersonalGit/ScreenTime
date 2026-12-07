use std::env;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;

fn base() -> PathBuf {
    let mut p = env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    p.push("ScreenTimeData");
    p
}

pub fn data_dir() -> PathBuf {
    base()
}

pub fn db_path() -> PathBuf {
    base().join("screentime.db")
}

pub fn icons_dir() -> PathBuf {
    base().join("icons")
}

pub fn logs_dir() -> PathBuf {
    base().join("logs")
}

pub fn tmp_dir() -> PathBuf {
    base().join("tmp")
}

pub fn ensure() {
    let _ = fs::create_dir_all(icons_dir());
    let _ = fs::create_dir_all(logs_dir());
    let _ = fs::create_dir_all(tmp_dir());
}

pub fn log(msg: &str) {
    let _ = fs::create_dir_all(logs_dir());
    let path = logs_dir().join("app.log");
    if let Ok(meta) = fs::metadata(&path) {
        if meta.len() > 1_500_000 {
            let _ = fs::remove_file(&path);
        }
    }
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(path) {
        let ts = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
        let _ = writeln!(f, "[{}] {}", ts, msg);
    }
}
