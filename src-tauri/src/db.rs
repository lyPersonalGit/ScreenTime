use crate::paths;
use rusqlite::{params, Connection};
use std::path::PathBuf;

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS usage_minute(
  ts    TEXT NOT NULL,
  day   TEXT NOT NULL,
  app   TEXT NOT NULL,
  fg    REAL NOT NULL DEFAULT 0,
  bg    REAL NOT NULL DEFAULT 0,
  opens INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY(ts, app)
);
CREATE INDEX IF NOT EXISTS idx_usage_day ON usage_minute(day);

CREATE TABLE IF NOT EXISTS active_minute(
  ts      TEXT PRIMARY KEY,
  seconds REAL NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS notifications(
  id    TEXT PRIMARY KEY,
  ts    TEXT NOT NULL,
  aumid TEXT,
  app   TEXT,
  title TEXT,
  kind  TEXT
);
CREATE INDEX IF NOT EXISTS idx_notif_ts ON notifications(ts);

CREATE TABLE IF NOT EXISTS app_meta(
  app        TEXT PRIMARY KEY,
  display    TEXT,
  exe        TEXT,
  category   TEXT,
  first_seen TEXT,
  last_seen  TEXT
);

CREATE TABLE IF NOT EXISTS settings(k TEXT PRIMARY KEY, v TEXT);
CREATE TABLE IF NOT EXISTS state(k TEXT PRIMARY KEY, v TEXT);
CREATE TABLE IF NOT EXISTS heartbeat(id INTEGER PRIMARY KEY CHECK(id=1), ts TEXT, pid INTEGER, epoch INTEGER);
"#;

pub fn open() -> rusqlite::Result<Connection> {
    paths::ensure();
    let conn = Connection::open(paths::db_path())?;
    conn.busy_timeout(std::time::Duration::from_secs(5))?;
    let _ = conn.pragma_update(None, "journal_mode", "WAL");
    let _ = conn.pragma_update(None, "synchronous", "NORMAL");
    conn.execute_batch(SCHEMA)?;
    Ok(conn)
}

pub fn upsert_usage(conn: &Connection, ts: &str, app: &str, fg: f64, bg: f64, opens: i64) -> rusqlite::Result<()> {
    let day = &ts[..ts.len().min(10)];
    conn.execute(
        "INSERT INTO usage_minute(ts, day, app, fg, bg, opens) VALUES(?1,?2,?3,?4,?5,?6)
         ON CONFLICT(ts, app) DO UPDATE SET fg = fg + excluded.fg, bg = bg + excluded.bg, opens = opens + excluded.opens",
        params![ts, day, app, fg, bg, opens],
    )?;
    Ok(())
}

pub fn upsert_active(conn: &Connection, ts: &str, secs: f64) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO active_minute(ts, seconds) VALUES(?1,?2)
         ON CONFLICT(ts) DO UPDATE SET seconds = seconds + excluded.seconds",
        params![ts, secs],
    )?;
    Ok(())
}

pub fn remember_app(conn: &Connection, app: &str, exe: &str, now: &str) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO app_meta(app, display, exe, category, first_seen, last_seen) VALUES(?1,?2,?3,?4,?5,?5)
         ON CONFLICT(app) DO UPDATE SET last_seen = excluded.last_seen, exe = excluded.exe",
        params![app, display_name(app), exe, category(app), now],
    )?;
    Ok(())
}

pub fn get_setting(conn: &Connection, key: &str) -> Option<String> {
    conn.query_row("SELECT v FROM settings WHERE k=?1", params![key], |r| r.get::<_, String>(0))
        .ok()
}

pub fn set_setting(conn: &Connection, key: &str, value: &str) {
    let _ = conn.execute(
        "INSERT INTO settings(k, v) VALUES(?1,?2) ON CONFLICT(k) DO UPDATE SET v = excluded.v",
        params![key, value],
    );
}

pub fn exe_of(conn: &Connection, app: &str) -> Option<PathBuf> {
    conn.query_row("SELECT exe FROM app_meta WHERE app=?1", params![app], |r| r.get::<_, String>(0))
        .ok()
        .map(PathBuf::from)
}

static NAME_MAP: &[(&str, &str, &str)] = &[
    ("chrome.exe", "Chrome", "浏览器"),
    ("msedge.exe", "Edge", "浏览器"),
    ("firefox.exe", "Firefox", "浏览器"),
    ("brave.exe", "Brave", "浏览器"),
    ("opera.exe", "Opera", "浏览器"),
    ("iexplore.exe", "Internet Explorer", "浏览器"),
    ("winword.exe", "Word", "工作"),
    ("excel.exe", "Excel", "工作"),
    ("powerpnt.exe", "PowerPoint", "工作"),
    ("outlook.exe", "Outlook", "工作"),
    ("onenote.exe", "OneNote", "工作"),
    ("ms-teams.exe", "Teams", "工作"),
    ("teams.exe", "Teams", "工作"),
    ("wemeetapp.exe", "腾讯会议", "工作"),
    ("zoom.exe", "Zoom", "工作"),
    ("notepad.exe", "记事本", "工具"),
    ("notepad++.exe", "Notepad++", "工具"),
    ("code.exe", "VS Code", "工具"),
    ("devenv.exe", "Visual Studio", "工具"),
    ("idea64.exe", "IntelliJ IDEA", "工具"),
    ("pycharm64.exe", "PyCharm", "工具"),
    ("clion64.exe", "CLion", "工具"),
    ("webstorm64.exe", "WebStorm", "工具"),
    ("goland64.exe", "GoLand", "工具"),
    ("rider64.exe", "Rider", "工具"),
    ("androidstudio64.exe", "Android Studio", "工具"),
    ("windowsterminal.exe", "Windows Terminal", "工具"),
    ("wt.exe", "Windows Terminal", "工具"),
    ("cmd.exe", "命令提示符", "工具"),
    ("powershell.exe", "PowerShell", "工具"),
    ("pwsh.exe", "PowerShell", "工具"),
    ("mspaint.exe", "画图", "工具"),
    ("snippingtool.exe", "截图工具", "工具"),
    ("windowscamera.exe", "相机", "工具"),
    ("calculatorapp.exe", "计算器", "工具"),
    ("calculator.exe", "计算器", "工具"),
    ("taskmgr.exe", "任务管理器", "系统"),
    ("systemsettings.exe", "设置", "系统"),
    ("winstore.app.exe", "Microsoft Store", "系统"),
    ("explorer.exe", "文件资源管理器", "系统"),
    ("searchhost.exe", "搜索", "系统"),
    ("startmenuexperiencehost.exe", "开始菜单", "系统"),
    ("shellexperiencehost.exe", "系统界面", "系统"),
    ("textinputhost.exe", "输入法", "系统"),
    ("applicationframehost.exe", "UWP 应用", "系统"),
    ("dwm.exe", "桌面窗口管理", "系统"),
    ("wechat.exe", "微信", "社交"),
    ("weixin.exe", "微信", "社交"),
    ("qq.exe", "QQ", "社交"),
    ("tim.exe", "TIM", "社交"),
    ("dingtalk.exe", "钉钉", "工作"),
    ("feishu.exe", "飞书", "工作"),
    ("lark.exe", "飞书", "工作"),
    ("telegram.exe", "Telegram", "社交"),
    ("discord.exe", "Discord", "社交"),
    ("slack.exe", "Slack", "工作"),
    ("whatsapp.exe", "WhatsApp", "社交"),
    ("wps.exe", "WPS 文字", "工作"),
    ("et.exe", "WPS 表格", "工作"),
    ("wpp.exe", "WPS 演示", "工作"),
    ("acrord32.exe", "Acrobat Reader", "工具"),
    ("foxitreader.exe", "Foxit Reader", "工具"),
    ("sumatrapdf.exe", "SumatraPDF", "工具"),
    ("obs64.exe", "OBS", "工具"),
    ("potoplayer.exe", "PotPlayer", "娱乐"),
    ("vlc.exe", "VLC", "娱乐"),
    ("mpc-hc64.exe", "MPC-HC", "娱乐"),
    ("bilibili.exe", "哔哩哔哩", "娱乐"),
    ("cloudmusic.exe", "网易云音乐", "娱乐"),
    ("qqmusic.exe", "QQ 音乐", "娱乐"),
    ("spotify.exe", "Spotify", "娱乐"),
    ("microsoft.media.player.exe", "媒体播放器", "娱乐"),
    ("steam.exe", "Steam", "游戏"),
    ("steamwebhelper.exe", "Steam", "游戏"),
    ("epicgameslauncher.exe", "Epic Games", "游戏"),
    ("photos.exe", "照片", "工具"),
    ("photoshop.exe", "Photoshop", "工具"),
    ("illustrator.exe", "Illustrator", "工具"),
    ("marvis.exe", "Marvis", "工具"),
    ("marvisagent.exe", "Marvis Agent", "工具"),
    ("marvishost.exe", "Marvis Host", "工具"),
    ("marvismcp.exe", "Marvis MCP", "工具"),
    ("marvissvr.exe", "Marvis 服务", "系统"),
    ("marvisdlSvr.exe", "Marvis 下载", "系统"),
];

pub fn display_name(app: &str) -> String {
    for (key, name, _) in NAME_MAP {
        if key.eq_ignore_ascii_case(app) {
            return name.to_string();
        }
    }
    let stem = app.trim_end_matches(".exe").trim_end_matches(".EXE");
    if stem.is_empty() {
        return app.to_string();
    }
    let mut chars = stem.chars();
    match chars.next() {
        Some(c) => format!("{}{}", c.to_uppercase(), chars.as_str()),
        None => app.to_string(),
    }
}

pub fn category(app: &str) -> &'static str {
    for (key, _, cat) in NAME_MAP {
        if key.eq_ignore_ascii_case(app) {
            return cat;
        }
    }
    "其他"
}

pub fn is_entertainment(app: &str) -> bool {
    matches!(category(app), "娱乐" | "游戏")
}

pub fn today_total(conn: &Connection, day: &str) -> f64 {
    conn.query_row(
        "SELECT COALESCE(SUM(fg), 0) FROM usage_minute WHERE day=?1",
        params![day],
        |r| r.get::<_, f64>(0),
    )
    .unwrap_or(0.0)
}

/// Number of days with at least 10 minutes of recorded activity.
pub fn valid_days(conn: &Connection) -> i64 {
    conn.query_row(
        "SELECT COUNT(*) FROM (SELECT substr(ts,1,10) AS day FROM active_minute GROUP BY substr(ts,1,10) HAVING SUM(seconds) >= 600)",
        [],
        |r| r.get::<_, i64>(0),
    )
    .unwrap_or(0)
}
