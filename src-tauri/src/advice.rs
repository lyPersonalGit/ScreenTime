use crate::{dash, db, notifier};
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use std::collections::HashMap;

fn item(level: &str, title: String, text: String) -> Value {
    json!({"level": level, "title": title, "text": text})
}

pub fn build(
    conn: &Connection,
    today: &str,
    day_from: &str,
    day_to: &str,
    days_valid: i64,
) -> Value {
    if days_valid < 3 {
        return json!({
            "days": days_valid,
            "locked": true,
            "items": [],
            "message": format!("再用 {} 天才能给建议（已记录 {} / 3 天）", (3 - days_valid).max(1), days_valid),
        });
    }

    let mut items: Vec<Value> = Vec::new();

    // Per-app totals inside the selected window.
    let mut apps: Vec<(String, f64)> = Vec::new();
    if let Ok(mut stmt) = conn.prepare(
        "SELECT app, SUM(fg) FROM usage_minute WHERE day>=?1 AND day<=?2 GROUP BY app ORDER BY SUM(fg) DESC",
    ) {
        if let Ok(rows) = stmt.query_map(params![day_from, day_to], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, f64>(1)?))
        }) {
            apps = rows.flatten().collect();
        }
    }
    let window_total: f64 = apps.iter().map(|a| a.1).sum();

    // Baseline: mean per app over the 7 days before the window.
    let base_start = match chrono::NaiveDate::parse_from_str(day_from, "%Y-%m-%d") {
        Ok(d) => (d - chrono::Duration::days(7)).format("%Y-%m-%d").to_string(),
        Err(_) => String::new(),
    };
    let mut base_days: i64 = 0;
    let mut base_app: HashMap<String, f64> = HashMap::new();
    if !base_start.is_empty() {
        let mut stmt = conn
            .prepare("SELECT app, SUM(fg) FROM usage_minute WHERE day>=?1 AND day<?2 GROUP BY app")
            .ok();
        if let Some(s) = stmt.as_mut() {
            if let Ok(rows) = s.query_map(params![base_start, day_from], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, f64>(1)?))
            }) {
                for (app, total) in rows.flatten() {
                    base_app.insert(app, total);
                }
            }
        }
        base_days = conn
            .query_row(
                "SELECT COUNT(DISTINCT substr(ts,1,10)) FROM active_minute WHERE substr(ts,1,10)>=?1 AND substr(ts,1,10)<?2 AND seconds>0",
                params![base_start, day_from],
                |r| r.get::<_, i64>(0),
            )
            .unwrap_or(0);
    }
    let base_div = base_days.max(1) as f64;

    // Rule: a single app above 2x its own baseline.
    let mut spikes: Vec<(String, f64, f64)> = Vec::new();
    for (app, total) in &apps {
        let base = base_app.get(app).cloned().unwrap_or(0.0) / base_div;
        if *total >= 1200.0 && base >= 300.0 && *total >= base * 2.0 {
            spikes.push((app.clone(), *total, base));
        }
    }
    if let Some((app, total, base)) = spikes.first() {
        items.push(item(
            "warn",
            format!("{} 用量明显偏高", db::display_name(app)),
            format!(
                "本次统计 {}，是过去 7 天日均 {} 的 {:.1} 倍。",
                dash::fmt_duration(*total),
                dash::fmt_duration(*base),
                total / base
            ),
        ));
    }

    // Rule: late night usage.
    let late_total: f64 = conn
        .query_row(
            "SELECT SUM(fg) FROM usage_minute WHERE day>=?1 AND day<=?2 AND substr(ts,12,2) >= '22'",
            params![day_from, day_to],
            |r| Ok(r.get::<_, Option<f64>>(0)?.unwrap_or(0.0)),
        )
        .unwrap_or(0.0);
    let late_fun: f64 = apps
        .iter()
        .filter(|(a, _)| db::is_entertainment(a))
        .map(|(a, _)| {
            conn.query_row(
                "SELECT SUM(fg) FROM usage_minute WHERE day>=?1 AND day<=?2 AND app=?3 AND substr(ts,12,2) >= '22'",
                params![day_from, day_to, a],
                |r| Ok(r.get::<_, Option<f64>>(0)?.unwrap_or(0.0)),
            )
            .unwrap_or(0.0)
        })
        .sum();
    if late_total >= 3600.0 || late_fun >= 2700.0 {
        items.push(item(
            "warn",
            "夜间使用偏多".to_string(),
            format!(
                "22 点后共 {}，其中娱乐类 {}。晚睡往往比多用一个小时更影响第二天的状态。",
                dash::fmt_duration(late_total),
                dash::fmt_duration(late_fun)
            ),
        ));
    }

    // Rule: notification pressure.
    let notif_total: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM notifications WHERE substr(ts,1,10)>=?1 AND substr(ts,1,10)<=?2",
            params![day_from, day_to],
            |r| r.get::<_, i64>(0),
        )
        .unwrap_or(0);
    if notif_total >= 25 {
        let mut top_app = String::new();
        let mut top_count: i64 = 0;
        if let Ok(mut stmt) = conn.prepare(
            "SELECT app, COUNT(*) FROM notifications WHERE substr(ts,1,10)>=?1 AND substr(ts,1,10)<=?2 GROUP BY app ORDER BY 2 DESC LIMIT 1",
        ) {
            if let Ok(rows) = stmt.query_map(params![day_from, day_to], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
            }) {
                if let Some((a, c)) = rows.flatten().next() {
                    top_app = a;
                    top_count = c;
                }
            }
        }
        if top_count as f64 / notif_total as f64 >= 0.4 {
            items.push(item(
                "info",
                "通知集中在单一来源".to_string(),
                format!(
                    "本次统计共 {} 条通知，其中「{}」占 {} 条（{:.0}%）。可以只静音这一个来源。",
                    notif_total,
                    notifier::notif_name(&top_app),
                    top_count,
                    top_count as f64 / notif_total as f64 * 100.0
                ),
            ));
        } else {
            items.push(item(
                "info",
                "通知较多".to_string(),
                format!("本次统计共 {notif_total} 条通知，没有集中在单一来源，可整体收敛通知权限。"),
            ));
        }
    }

    // Rule: background hog.
    if let Ok(mut stmt) = conn.prepare(
        "SELECT app, SUM(bg), SUM(fg) FROM usage_minute WHERE day>=?1 AND day<=?2 GROUP BY app HAVING SUM(bg)>=7200 AND SUM(fg)<600",
    ) {
        if let Ok(rows) = stmt.query_map(params![day_from, day_to], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, f64>(1)?, r.get::<_, f64>(2)?))
        }) {
            if let Some((app, bg, fg)) = rows.flatten().next() {
                items.push(item(
                    "info",
                    "有软件长期在后台".to_string(),
                    format!(
                        "「{}」后台 {}，前台仅 {}。如果不用，退出它更省电。",
                        db::display_name(&app),
                        dash::fmt_duration(bg),
                        dash::fmt_duration(fg)
                    ),
                ));
            }
        }
    }

    // Rule: total shift vs baseline.
    if !base_start.is_empty() && base_days > 0 && window_total > 0.0 {
        let base_total: f64 = base_app.values().sum::<f64>() / base_div;
        if base_total >= 1800.0 {
            let ratio = window_total / base_total;
            if ratio >= 1.25 || ratio <= 0.75 {
                items.push(item(
                    "info",
                    "总时长与平时不同".to_string(),
                    format!(
                        "本次统计 {}，过去 7 天日均 {}（{}）。",
                        dash::fmt_duration(window_total),
                        dash::fmt_duration(base_total),
                        if ratio >= 1.25 { "偏多" } else { "偏少" }
                    ),
                ));
            }
        }
    }

    // Rule: one app above four hours.
    if let Some((app, total)) = apps.iter().find(|a| a.1 >= 14400.0) {
        items.push(item(
            "warn",
            format!("{} 单次用量很长", db::display_name(app)),
            format!("本次统计 {} 集中在「{}」。建议每小时起身活动一下。", dash::fmt_duration(*total), db::display_name(app)),
        ));
    }

    if items.is_empty() {
        items.push(item(
            "good",
            "整体平稳".to_string(),
            if window_total > 0.0 {
                format!(
                    "本次统计{}，没有明显异常。坚持当前的节奏就好。",
                    dash::fmt_duration(window_total)
                )
            } else {
                "这段区间还没有记录到使用数据。".to_string()
            },
        ));
    }
    items.truncate(4);

    json!({
        "days": days_valid,
        "locked": false,
        "items": items,
        "message": format!("基于近 {} 天真实记录", days_valid),
        "today": today,
    })
}
