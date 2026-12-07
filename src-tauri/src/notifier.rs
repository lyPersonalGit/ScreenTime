use crate::{paths, Shared};
use chrono::{Local, TimeZone};
use rusqlite::types::Value as SqlValue;
use rusqlite::Connection;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

pub fn spawn(shared: Arc<Shared>) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(2));
        let mut fp: Option<Fingerprint> = None;
        loop {
            poll(&shared, &mut fp);
            std::thread::sleep(Duration::from_secs(3));
        }
    });
}

fn source_db() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|b| {
        PathBuf::from(b)
            .join("Microsoft")
            .join("Windows")
            .join("Notifications")
            .join("wpndatabase.db")
    })
}

fn column_names(conn: &Connection, table: &str) -> Vec<String> {
    let mut out = Vec::new();
    if let Ok(mut stmt) = conn.prepare(&format!("PRAGMA table_info({table})")) {
        if let Ok(rows) = stmt.query_map([], |r| r.get::<_, String>(1)) {
            for r in rows.flatten() {
                out.push(r);
            }
        }
    }
    out
}

fn as_text(v: &SqlValue) -> String {
    match v {
        SqlValue::Text(s) => s.clone(),
        SqlValue::Integer(i) => i.to_string(),
        SqlValue::Real(f) => format!("{f}"),
        SqlValue::Blob(b) => String::from_utf8_lossy(b).to_string(),
        _ => String::new(),
    }
}

fn as_i64(v: &SqlValue) -> i64 {
    match v {
        SqlValue::Integer(i) => *i,
        SqlValue::Text(s) => s.parse::<i64>().unwrap_or(0),
        SqlValue::Real(f) => *f as i64,
        _ => 0,
    }
}

#[derive(PartialEq, Clone)]
struct FileFp {
    len: u64,
    mtime: Option<std::time::SystemTime>,
}

#[derive(PartialEq, Clone)]
struct Fingerprint {
    db: FileFp,
    wal: Option<FileFp>,
}

fn fingerprint_of(p: &std::path::Path) -> Option<FileFp> {
    let m = std::fs::metadata(p).ok()?;
    Some(FileFp {
        len: m.len(),
        mtime: m.modified().ok(),
    })
}

fn poll(shared: &Arc<Shared>, last: &mut Option<Fingerprint>) {
    let src = match source_db() {
        Some(p) => p,
        None => return,
    };
    if !src.exists() {
        return;
    }
    // Source unchanged: skip the copy/read entirely. The WAL file is part of
    // the fingerprint because new notifications are written there first and
    // the main DB's mtime/size can stay unchanged for a while.
    let src_wal = PathBuf::from(format!("{}-wal", src.display()));
    let fp = Fingerprint {
        db: fingerprint_of(&src).unwrap_or(FileFp {
            len: 0,
            mtime: None,
        }),
        wal: fingerprint_of(&src_wal),
    };
    if last.as_ref() == Some(&fp) {
        return;
    }
    let tmp = paths::tmp_dir();
    let _ = std::fs::create_dir_all(&tmp);
    let dst = tmp.join("wpn_copy.db");
    let dst_wal = tmp.join("wpn_copy.db-wal");
    let _ = std::fs::remove_file(&dst);
    let _ = std::fs::remove_file(&dst_wal);
    if std::fs::copy(&src, &dst).is_err() {
        return;
    }
    if src_wal.exists() {
        let _ = std::fs::copy(&src_wal, &dst_wal);
    }
    let res = read_and_store(shared, &dst);
    let _ = std::fs::remove_file(&dst);
    let _ = std::fs::remove_file(&dst_wal);
    let _ = std::fs::remove_file(tmp.join("wpn_copy.db-shm"));
    match &res {
        Ok(()) => *last = Some(fp),
        Err(e) => {
            // Retry next tick instead of treating a failed read as "unchanged".
            *last = None;
            if !e.contains("locked") && !e.contains("busy") {
                paths::log(&format!("notifier: {e}"));
            }
        }
    }
}

fn read_and_store(shared: &Arc<Shared>, path: &std::path::Path) -> Result<(), String> {
    let conn = Connection::open(path).map_err(|e| e.to_string())?;
    conn.busy_timeout(Duration::from_millis(800)).ok();
    let cols = column_names(&conn, "Notification");
    if cols.is_empty() {
        return Ok(());
    }
    let has = |name: &str| cols.iter().any(|c| c.eq_ignore_ascii_case(name));
    let id_expr = if has("Id") { "n.Id" } else { "'na'" };
    let boot_expr = if has("BootId") { "n.BootId" } else { "0" };
    let arr_expr = if has("ArrivalTime") { "n.ArrivalTime" } else { "0" };
    let type_expr = if has("Type") { "n.Type" } else { "''" };
    let payload_expr = if has("Payload") { "n.Payload" } else { "''" };
    let has_type = has("Type");
    let hcols = column_names(&conn, "NotificationHandler");
    let primary_expr = if hcols.iter().any(|c| c.eq_ignore_ascii_case("PrimaryId")) {
        "h.PrimaryId"
    } else {
        "''"
    };
    let sql = format!(
        "SELECT {id_expr}, {boot_expr}, {arr_expr}, {type_expr}, {payload_expr}, {primary_expr}
         FROM Notification n
         LEFT JOIN NotificationHandler h ON h.RecordId = n.HandlerId
         ORDER BY {arr_expr} DESC LIMIT 1000"
    );
    let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
    let rows: Vec<(SqlValue, SqlValue, SqlValue, SqlValue, SqlValue, SqlValue)> = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, SqlValue>(0)?,
                r.get::<_, SqlValue>(1)?,
                r.get::<_, SqlValue>(2)?,
                r.get::<_, SqlValue>(3)?,
                r.get::<_, SqlValue>(4)?,
                r.get::<_, SqlValue>(5)?,
            ))
        })
        .map_err(|e| e.to_string())?
        .flatten()
        .collect();

    let mut guard = shared.db.lock().map_err(|_| "db busy".to_string())?;
    let tx = guard.transaction().map_err(|e| e.to_string())?;
    for (id, boot, arr, kind, payload, primary) in rows {
        let kind_s = as_text(&kind);
        if has_type && !kind_s.is_empty() && !kind_s.eq_ignore_ascii_case("toast") {
            continue;
        }
        let boot_s = as_text(&boot);
        let id_s = as_text(&id);
        if id_s.is_empty() {
            continue;
        }
        let arr_i = as_i64(&arr);
        if arr_i <= 0 {
            continue;
        }
        let secs = arr_i / 10_000_000 - 11_644_473_600;
        let ts = match Local.timestamp_opt(secs, 0).single() {
            Some(d) => d.format("%Y-%m-%d %H:%M").to_string(),
            None => continue,
        };
        let aumid = as_text(&primary);
        let app = resolve_aumid(&aumid);
        let title = extract_title(&as_text(&payload));
        let dedup = format!("{boot_s}:{id_s}");
        let _ = tx.execute(
            "INSERT OR IGNORE INTO notifications(id, ts, aumid, app, title, kind) VALUES(?1,?2,?3,?4,?5,?6)",
            rusqlite::params![dedup, ts, aumid, app, title, kind_s],
        );
    }
    tx.commit().map_err(|e| e.to_string())?;
    Ok(())
}

// Common UWP family -> collector process name (`process_exe_name` output).
// Values are verified against the AppxManifest `Executable` entries on
// Windows 11; keep only mappings that are known to be correct, because an
// incorrect mapping makes that app's notification count mismatched.
const UWP_FAMILY_TO_EXE: &[(&str, &str)] = &[
    ("microsoft.windowscalculator", "calculatorapp.exe"),
    ("microsoft.windowsnotepad", "notepad.exe"),
    ("microsoft.paint", "mspaint.exe"),
    ("microsoft.windowsterminal", "windowsterminal.exe"),
    ("microsoft.windows.photos", "photos.exe"),
    ("microsoft.windowscamera", "windowscamera.exe"),
    ("microsoft.windowsstore", "winstore.app.exe"),
    ("microsoft.zunemusic", "microsoft.media.player.exe"),
];

pub fn resolve_aumid(aumid: &str) -> String {
    let aumid = aumid.trim();
    if aumid.is_empty() {
        return String::new();
    }
    if aumid.contains('\\') {
        let name = aumid.rsplit('\\').next().unwrap_or("").to_lowercase();
        if name.ends_with(".exe") {
            return name;
        }
    }
    if let Some((fam, _)) = aumid.split_once('!') {
        let fam_l = fam.to_lowercase();
        for (k, exe) in UWP_FAMILY_TO_EXE {
            if fam_l.contains(k) {
                return (*exe).to_string();
            }
        }
        return format!("uwp:{}", fam_l);
    }
    aumid.to_lowercase()
}

const UWP_MAP: &[(&str, &str)] = &[
    ("microsoft.windowscalculator", "计算器"),
    ("microsoft.windows.photos", "照片"),
    ("microsoft.windowsstore", "Microsoft Store"),
    ("microsoft.zunemusic", "媒体播放器"),
    ("microsoft.zunevideo", "电影和电视"),
    ("microsoft.windowsnotepad", "记事本"),
    ("microsoft.paint", "画图"),
    ("microsoft.screensketch", "截图工具"),
    ("microsoft.yourphone", "手机连接"),
    ("microsoft.windows.terminal", "Windows Terminal"),
    ("mstteams", "Teams"),
    ("microsoftteams", "Teams"),
    ("microsoft.outlookforwindows", "Outlook"),
    ("microsoft.windowscommunicationsapps", "邮件"),
    ("microsoft.windowsalarms", "时钟"),
    ("microsoft.windowscamera", "相机"),
    ("microsoft.windowsmaps", "地图"),
    ("microsoft.bingweather", "天气"),
    ("microsoft.gethelp", "获取帮助"),
    ("microsoft.windowsfeedbackhub", "反馈中心"),
    ("microsoft.windows.dev.home", "开发主页"),
    ("microsoft.edge", "Edge"),
    ("microsoft.windowsterminal", "Windows Terminal"),
    ("windows.systemtoast", "系统通知"),
    ("windows.actioncenter.smartoptout", "Windows 通知助手"),
    ("windows.actioncenter", "Windows 通知中心"),
    ("windows.defender", "Windows 安全"),
    ("windows.security", "Windows 安全"),
    ("windows.systemtoast.backgroundaccess", "系统通知"),
];

pub fn notif_name(app: &str) -> String {
    if app.is_empty() {
        return "系统通知".to_string();
    }
    // UWP notifications now resolve to the same exe name that the collector
    // records, so reuse db::display_name to keep the Chinese display name.
    if app.to_lowercase().ends_with(".exe") {
        let n = crate::db::display_name(app);
        if n != app {
            return n;
        }
    }
    let lower = app.to_lowercase();
    for (k, v) in UWP_MAP {
        if lower.contains(k) {
            return (*v).to_string();
        }
    }
    let base = if let Some(fam) = app.strip_prefix("uwp:") {
        fam.split('_').next().unwrap_or(fam)
    } else {
        app.split('_').next().unwrap_or(app)
    };
    let tail = base.rsplit('.').next().unwrap_or(base).trim();
    if tail.is_empty() {
        return base.to_string();
    }
    let mut out = String::new();
    for word in tail.split(|c: char| c == '-' || c == '_' || c.is_whitespace()) {
        if word.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        let has_lower = word.chars().any(|c| c.is_lowercase());
        if !has_lower {
            out.push_str(word);
        } else {
            let mut chars = word.chars();
            if let Some(c) = chars.next() {
                out.extend(c.to_uppercase());
                out.push_str(chars.as_str());
            }
        }
    }
    if out.is_empty() {
        base.to_string()
    } else {
        out
    }
}

fn unescape(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
}

fn extract_title(payload: &str) -> String {
    let mut out = String::new();
    let open = payload
        .find("<text")
        .or_else(|| payload.find("<Text"))
        .or_else(|| payload.find("<TEXT"));
    if let Some(start) = open {
        if let Some(gt) = payload[start..].find('>') {
            let content_start = start + gt + 1;
            let tail = &payload[content_start..];
            let end = tail
                .find("</text>")
                .or_else(|| tail.find("</Text>"))
                .or_else(|| tail.find('<'))
                .unwrap_or(tail.len());
            out = unescape(tail[..end].trim());
        }
    }
    if out.is_empty() {
        return String::new();
    }
    let chars: Vec<char> = out.chars().collect();
    if chars.len() > 80 {
        let s: String = chars[..80].iter().collect();
        format!("{s}…")
    } else {
        out
    }
}
