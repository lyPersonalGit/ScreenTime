use crate::{db, paths, win, Shared};
use chrono::Local;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::HWND;

pub fn spawn(shared: Arc<Shared>) {
    std::thread::spawn(move || run(shared));
}

const EXCLUDED: &[&str] = &[
    "explorer.exe",
    "dwm.exe",
    "sihost.exe",
    "runtimebroker.exe",
    "searchhost.exe",
    "searchapp.exe",
    "startmenuexperiencehost.exe",
    "shellexperiencehost.exe",
    "textinputhost.exe",
    "lockapp.exe",
    "logonui.exe",
    "csrss.exe",
    "winlogon.exe",
    "services.exe",
    "svchost.exe",
    "taskhostw.exe",
    "ctfmon.exe",
    "securityhealthsystray.exe",
    "screentime.exe",
    "msedgewebview2.exe",
    "openconsole.exe",
];

const BACKGROUND_WHITELIST: &[&str] = &[
    "wechat.exe",
    "weixin.exe",
    "qq.exe",
    "tim.exe",
    "feishu.exe",
    "lark.exe",
    "dingtalk.exe",
    "telegram.exe",
    "discord.exe",
    "slack.exe",
    "cloudmusic.exe",
    "qqmusic.exe",
    "spotify.exe",
    "thunder.exe",
    "qbittorrent.exe",
    "idman.exe",
    "utorrent.exe",
    "steam.exe",
];

fn is_excluded(app: &str) -> bool {
    EXCLUDED.iter().any(|e| e.eq_ignore_ascii_case(app))
}

fn is_bg_whitelist(app: &str) -> bool {
    BACKGROUND_WHITELIST.iter().any(|e| e.eq_ignore_ascii_case(app))
}

struct Acc {
    day: String,
    usage: HashMap<(String, String), (f64, f64, i64)>,
    active: HashMap<String, f64>,
    paths: HashMap<String, String>,
    today_apps: HashSet<String>,
}

impl Acc {
    fn new(day: String) -> Self {
        Acc {
            day,
            usage: HashMap::new(),
            active: HashMap::new(),
            paths: HashMap::new(),
            today_apps: HashSet::new(),
        }
    }
}

fn add(acc: &mut Acc, ts: &str, app: &str, fg: f64, bg: f64, opens: i64) {
    let e = acc.usage.entry((ts.to_string(), app.to_string())).or_insert((0.0, 0.0, 0));
    e.0 += fg;
    e.1 += bg;
    e.2 += opens;
}

fn flush(shared: &Arc<Shared>, acc: &mut Acc) {
    if acc.usage.is_empty() && acc.active.is_empty() {
        return;
    }
    let usage = std::mem::take(&mut acc.usage);
    let active = std::mem::take(&mut acc.active);
    let app_paths = std::mem::take(&mut acc.paths);
    let mut guard = match shared.db.lock() {
        Ok(g) => g,
        Err(_) => return,
    };
    let conn = &mut *guard;
    let now = Local::now().format("%Y-%m-%d %H:%M").to_string();
    let res = (|| -> rusqlite::Result<()> {
        let tx = conn.transaction()?;
        for ((ts, app), (fg, bg, opens)) in &usage {
            db::upsert_usage(&tx, ts, app, *fg, *bg, *opens)?;
        }
        for (ts, secs) in &active {
            db::upsert_active(&tx, ts, *secs)?;
        }
        for (app, path) in &app_paths {
            db::remember_app(&tx, app, path, &now)?;
        }
        tx.commit()
    })();
    if let Err(e) = res {
        paths::log(&format!("flush error: {e}"));
    }
}

fn resolve_app(
    pid: u32,
    hwnd: HWND,
    cache: &mut HashMap<u32, (String, Option<String>, Instant)>,
) -> Option<String> {
    if let Some((name, _, at)) = cache.get(&pid) {
        if at.elapsed() < Duration::from_secs(15) {
            return Some(name.clone());
        }
    }
    let name = win::process_exe_name(pid)?;
    if name == "applicationframehost.exe" {
        if let Some(child) = win::uwp_child_pid(hwnd) {
            if let Some(child_name) = win::process_exe_name(child) {
                if child_name != name {
                    let path = win::process_exe_path(child);
                    cache.insert(pid, (child_name.clone(), path, Instant::now()));
                    return Some(child_name);
                }
            }
        }
    }
    let path = win::process_exe_path(pid);
    cache.insert(pid, (name.clone(), path, Instant::now()));
    Some(name)
}

fn load_today_apps(shared: &Arc<Shared>, day: &str) -> HashSet<String> {
    let mut set = HashSet::new();
    if let Ok(conn) = shared.db.lock() {
        if let Ok(mut stmt) = conn.prepare("SELECT DISTINCT app FROM usage_minute WHERE day=?1") {
            if let Ok(rows) = stmt.query_map(rusqlite::params![day], |r| r.get::<_, String>(0)) {
                for row in rows.flatten() {
                    set.insert(row);
                }
            }
        }
    }
    set
}

fn run(shared: Arc<Shared>) {
    paths::log("collector started");
    let mut acc = Acc::new(Local::now().format("%Y-%m-%d").to_string());
    let mut cache: HashMap<u32, (String, Option<String>, Instant)> = HashMap::new();
    let mut bg_names: HashSet<String> = HashSet::new();
    let mut bg_paths: HashMap<String, String> = HashMap::new();
    let mut last_fg: Option<String> = None;
    let mut tick: u64 = 0;
    let mut last_flush = Instant::now();
    let mut last_tick = Instant::now();
    let own = win::own_pid();

    for app in load_today_apps(&shared, &acc.day) {
        acc.today_apps.insert(app);
    }

    loop {
        std::thread::sleep(Duration::from_millis(1000));
        let elapsed = last_tick.elapsed().as_secs_f64();
        // After sleep/hibernate or a long stall, do not credit the gap.
        let dt = if elapsed > 10.0 { 1.0 } else { elapsed.clamp(0.0, 3.0) };
        last_tick = Instant::now();
        tick += 1;
        let now = Local::now();
        // Real heartbeat: if this thread ever dies, get_settings reports the
        // collector as not running after 15 seconds.
        shared
            .collector_beat
            .store(now.timestamp(), Ordering::Relaxed);
        let ts = now.format("%Y-%m-%d %H:%M").to_string();
        let day = now.format("%Y-%m-%d").to_string();
        if day != acc.day {
            flush(&shared, &mut acc);
            acc = Acc::new(day.clone());
            cache.clear();
            last_fg = None;
            shared.today_secs.store(0, Ordering::Relaxed);
            for app in load_today_apps(&shared, &acc.day) {
                acc.today_apps.insert(app);
            }
        }

        let paused = shared.paused.load(Ordering::Relaxed);
        let active = !paused && win::idle_ms() < 300_000;

        let mut fg_app: Option<String> = None;
        if active {
            if let Some(hwnd) = win::foreground_window() {
                let pid = win::window_pid(hwnd);
                if pid != 0 && pid != own {
                    if let Some(app) = resolve_app(pid, hwnd, &mut cache) {
                        if !is_excluded(&app) {
                            if let Some((_, Some(p), _)) = cache.get(&pid) {
                                acc.paths.insert(app.clone(), p.clone());
                            }
                            fg_app = Some(app);
                        }
                    }
                }
            }
        }
        if active {
            // "在电脑前" counts every active second, even when the desktop or
            // our own panel owns the foreground window.
            *acc.active.entry(ts.clone()).or_insert(0.0) += dt;
        }
        if let Some(app) = &fg_app {
            // "打开次数" means entering the app from another app, not every
            // transient window handle. This keeps the number stable.
            let opens = if last_fg.as_deref() != Some(app.as_str()) { 1 } else { 0 };
            add(&mut acc, &ts, app, dt, 0.0, opens);
            acc.today_apps.insert(app.clone());
            shared
                .today_secs
                .fetch_add(dt.round() as u64, Ordering::Relaxed);
            last_fg = Some(app.clone());
        } else {
            last_fg = None;
        }

        if tick % 3 == 0 {
            bg_names = win::running_exe_names();
        }
        if active {
            if tick % 3 == 0 {
                // Resolve paths only for processes that will actually be
                // counted. While paused/idle this block never runs.
                let needed: HashSet<String> = bg_names
                    .iter()
                    .filter(|n| {
                        acc.today_apps.contains(n.as_str()) || is_bg_whitelist(n.as_str())
                    })
                    .cloned()
                    .collect();
                if needed.is_empty() {
                    bg_paths.clear();
                } else {
                    bg_paths = win::running_exe_paths_for(&needed);
                }
            }
            let fg = fg_app.as_deref().unwrap_or("");
            for name in &bg_names {
                if name == fg || is_excluded(name) {
                    continue;
                }
                if acc.today_apps.contains(name) || is_bg_whitelist(name) {
                    add(&mut acc, &ts, name, 0.0, dt, 0);
                    acc.today_apps.insert(name.clone());
                    if let Some(p) = bg_paths.get(name) {
                        acc.paths.insert(name.clone(), p.clone());
                    }
                }
            }
        }

        if let Some(cpu) = win::cpu_percent() {
            let (sc, sm) = win::self_usage();
            if let Some((used, total)) = win::memory() {
                if let Ok(mut s) = shared.sys.lock() {
                    s.push(cpu, used, total, sc, sm);
                }
            }
        }

        if last_flush.elapsed() >= Duration::from_secs(2) {
            last_flush = Instant::now();
            flush(&shared, &mut acc);
        }

        if tick % 60 == 0 && cache.len() > 400 {
            cache.clear();
        }
    }
}
