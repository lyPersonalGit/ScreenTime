use crate::{advice, db, notifier};
use chrono::{Duration, Local};
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use std::collections::HashMap;

pub fn fmt_duration(secs: f64) -> String {
    let total = secs.round() as i64;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    if total <= 0 {
        "0 分钟".to_string()
    } else if h > 0 {
        if m > 0 { format!("{h} 小时 {m} 分") } else { format!("{h} 小时") }
    } else if m > 0 {
        format!("{m} 分钟")
    } else {
        format!("{total} 秒")
    }
}

#[derive(Clone)]
struct Bucket {
    key: String,
    label: String,
    total: f64,
    fg: f64,
    bg: f64,
    opens: i64,
    active: f64,
    notif: i64,
    future: bool,
    current: bool,
}

fn bucket_json(b: &Bucket) -> Value {
    json!({
        "key": b.key, "label": b.label, "total": b.total, "fg": b.fg, "bg": b.bg,
        "opens": b.opens, "active": b.active, "notif": b.notif,
        "future": b.future, "current": b.current,
        "text": fmt_duration(b.total),
    })
}

pub fn build(conn: &Connection, range: &str, sel: Option<&str>) -> Result<Value, String> {
    let now = Local::now();
    let today = now.date_naive();
    let is_hour = range == "today" || range == "day";
    let (start, count) = match range {
        "week" => (today - Duration::days(6), 7usize),
        "month" => (today - Duration::days(29), 30usize),
        _ => (today, 24usize),
    };
    let start_s = start.format("%Y-%m-%d").to_string();
    let today_s = today.format("%Y-%m-%d").to_string();
    let effective_range = if is_hour { "today" } else { range };

    let mut buckets: Vec<Bucket> = Vec::with_capacity(count);
    if is_hour {
        let cur_h = now.format("%H").to_string().parse::<usize>().unwrap_or(0);
        for h in 0..24usize {
            buckets.push(Bucket {
                key: format!("{} {:02}:00", today_s, h),
                label: format!("{h:02}"),
                total: 0.0,
                fg: 0.0,
                bg: 0.0,
                opens: 0,
                active: 0.0,
                notif: 0,
                future: h > cur_h,
                current: h == cur_h,
            });
        }
        let mut stmt = conn
            .prepare("SELECT substr(ts,12,2), SUM(fg), SUM(bg), SUM(opens) FROM usage_minute WHERE day=?1 GROUP BY 1")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![today_s], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, f64>(1)?,
                    r.get::<_, f64>(2)?,
                    r.get::<_, i64>(3)?,
                ))
            })
            .map_err(|e| e.to_string())?;
        for row in rows.flatten() {
            if let Ok(h) = row.0.parse::<usize>() {
                if h < 24 {
                    let b = &mut buckets[h];
                    b.fg = row.1;
                    b.bg = row.2;
                    b.opens = row.3;
                    b.total = row.1;
                }
            }
        }
        let mut stmt = conn
            .prepare("SELECT substr(ts,12,2), SUM(seconds) FROM active_minute WHERE substr(ts,1,10)=?1 GROUP BY 1")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![today_s], |r| Ok((r.get::<_, String>(0)?, r.get::<_, f64>(1)?)))
            .map_err(|e| e.to_string())?;
        for row in rows.flatten() {
            if let Ok(h) = row.0.parse::<usize>() {
                if h < 24 {
                    buckets[h].active = row.1;
                }
            }
        }
        let mut stmt = conn
            .prepare("SELECT substr(ts,12,2), COUNT(*) FROM notifications WHERE substr(ts,1,10)=?1 GROUP BY 1")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![today_s], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))
            .map_err(|e| e.to_string())?;
        for row in rows.flatten() {
            if let Ok(h) = row.0.parse::<usize>() {
                if h < 24 {
                    buckets[h].notif = row.1;
                }
            }
        }
    } else {
        let mut day_usage: HashMap<String, (f64, f64, i64)> = HashMap::new();
        let mut stmt = conn
            .prepare("SELECT day, SUM(fg), SUM(bg), SUM(opens) FROM usage_minute WHERE day>=?1 AND day<=?2 GROUP BY day")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![start_s, today_s], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, f64>(1)?,
                    r.get::<_, f64>(2)?,
                    r.get::<_, i64>(3)?,
                ))
            })
            .map_err(|e| e.to_string())?;
        for row in rows.flatten() {
            day_usage.insert(row.0, (row.1, row.2, row.3));
        }
        let mut day_active: HashMap<String, f64> = HashMap::new();
        let mut stmt = conn
            .prepare("SELECT substr(ts,1,10), SUM(seconds) FROM active_minute WHERE substr(ts,1,10)>=?1 AND substr(ts,1,10)<=?2 GROUP BY 1")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![start_s, today_s], |r| Ok((r.get::<_, String>(0)?, r.get::<_, f64>(1)?)))
            .map_err(|e| e.to_string())?;
        for row in rows.flatten() {
            day_active.insert(row.0, row.1);
        }
        let mut day_notif: HashMap<String, i64> = HashMap::new();
        let mut stmt = conn
            .prepare("SELECT substr(ts,1,10), COUNT(*) FROM notifications WHERE substr(ts,1,10)>=?1 AND substr(ts,1,10)<=?2 GROUP BY 1")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![start_s, today_s], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))
            .map_err(|e| e.to_string())?;
        for row in rows.flatten() {
            day_notif.insert(row.0, row.1);
        }
        for i in 0..count {
            let d = start + Duration::days(i as i64);
            let key = d.format("%Y-%m-%d").to_string();
            let u = day_usage.get(&key).cloned().unwrap_or((0.0, 0.0, 0));
            let is_today = key == today_s;
            buckets.push(Bucket {
                label: d.format("%m/%d").to_string(),
                total: u.0,
                fg: u.0,
                bg: u.1,
                opens: u.2,
                active: day_active.get(&key).cloned().unwrap_or(0.0),
                notif: day_notif.get(&key).cloned().unwrap_or(0),
                future: false,
                current: is_today,
                key,
            });
        }
    }

    let today_bucket = buckets.iter().find(|b| b.current).cloned().map(|b| bucket_json(&b));
    let today_fg = db::today_total(conn, &today_s);
    let total: f64 = buckets.iter().map(|b| b.total).sum();
    let total_active: f64 = buckets.iter().map(|b| b.active).sum();
    let total_bg: f64 = buckets.iter().map(|b| b.bg).sum();
    let total_notif: i64 = buckets.iter().map(|b| b.notif).sum();

    let sel_norm = sel.map(|s| s.to_string()).filter(|s| !s.is_empty() && s != "all");
    let (day_from, day_to, hour_filter) = match &sel_norm {
        Some(k) if is_hour && k.len() >= 13 && k.is_ascii() => {
            let day = k.get(0..10).unwrap_or(k).to_string();
            let hour = k.get(11..13).unwrap_or("").to_string();
            (day.clone(), day, Some(hour))
        }
        Some(k) => (k.clone(), k.clone(), None),
        None => (start_s.clone(), today_s.clone(), None),
    };

    let apps = query_apps(conn, &day_from, &day_to, hour_filter.as_deref())?;
    let metrics = query_metrics(conn, &day_from, &day_to, hour_filter.as_deref())?;
    let sources = query_sources(conn, &day_from, &day_to, hour_filter.as_deref())?;

    let days_valid = db::valid_days(conn);
    let adv = advice::build(conn, &today_s, &day_from, &day_to, days_valid);

    Ok(json!({
        "range": effective_range,
        "is_hour": is_hour,
        "sel": sel_norm,
        "start": start_s,
        "today": today_s,
        "now": now.format("%H:%M").to_string(),
        "total": total,
        "total_active": total_active,
        "total_bg": total_bg,
        "total_notif": total_notif,
        "total_text": fmt_duration(total),
        "active_text": fmt_duration(total_active),
        "total_bg_text": fmt_duration(total_bg),
        "buckets": buckets.iter().map(bucket_json).collect::<Vec<_>>(),
        "today_bucket": today_bucket,
        "today_fg": today_fg,
        "today_fg_text": fmt_duration(today_fg),
        "apps": apps,
        "metrics": metrics,
        "notif_sources": sources,
        "advice": adv,
        "updated_at": now.timestamp(),
    }))
}

fn window_sql(day_from: &str, day_to: &str, hour: Option<&str>, table_filter: &str) -> (String, Vec<String>) {
    let mut sql = format!("{table_filter} WHERE day >= ?1 AND day <= ?2");
    let mut params = vec![day_from.to_string(), day_to.to_string()];
    if let Some(h) = hour {
        sql.push_str(" AND substr(ts,12,2) = ?3");
        params.push(h.to_string());
    }
    (sql, params)
}

fn query_apps(conn: &Connection, day_from: &str, day_to: &str, hour: Option<&str>) -> Result<Vec<Value>, String> {
    let (where_sql, ps) = window_sql(day_from, day_to, hour, "FROM usage_minute");
    let sql = format!(
        "SELECT app, SUM(fg), SUM(bg), SUM(opens) {where_sql} GROUP BY app HAVING SUM(fg)+SUM(bg) > 0 ORDER BY SUM(fg) DESC, SUM(bg) DESC LIMIT 60"
    );
    let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
    let mut out: Vec<Value> = Vec::new();
    let rp: Vec<&dyn rusqlite::ToSql> = ps.iter().map(|s| s as &dyn rusqlite::ToSql).collect();
    let rows = stmt
        .query_map(rp.as_slice(), |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, f64>(1)?,
                r.get::<_, f64>(2)?,
                r.get::<_, i64>(3)?,
            ))
        })
        .map_err(|e| e.to_string())?;
    let mut notif_counts: HashMap<String, i64> = HashMap::new();
    {
        let nsql = notif_window(day_from, day_to, hour);
        let mut nstmt = conn.prepare(&nsql.sql).map_err(|e| e.to_string())?;
        let np: Vec<&dyn rusqlite::ToSql> = nsql.p.iter().map(|s| s as &dyn rusqlite::ToSql).collect();
        let collected_notif: Vec<(String, i64)> = match nstmt.query_map(np.as_slice(), |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
        }) {
            Ok(nrows) => nrows.flatten().collect(),
            Err(_) => Vec::new(),
        };
        for row in collected_notif {
            notif_counts.insert(row.0, row.1);
        }
    }
    let mut max_fg = 0.0f64;
    let collected: Vec<(String, f64, f64, i64)> = rows.flatten().collect();
    for row in &collected {
        max_fg = max_fg.max(row.1);
    }
    for (app, fg, bg, opens) in collected {
        let notif = notif_counts.get(&app).cloned().unwrap_or(0);
        out.push(json!({
            "app": app,
            "name": db::display_name(&app),
            "category": db::category(&app),
            "fg": fg,
            "bg": bg,
            "total": fg,
            "fg_text": fmt_duration(fg),
            "bg_text": fmt_duration(bg),
            "total_text": fmt_duration(fg),
            "opens": opens,
            "notif": notif,
            "background_only": fg <= 0.0 && bg > 0.0,
            "pct": if max_fg > 0.0 { fg / max_fg * 100.0 } else { 0.0 },
        }));
    }
    Ok(out)
}

struct NQuery {
    sql: String,
    p: Vec<String>,
}

fn notif_window(day_from: &str, day_to: &str, hour: Option<&str>) -> NQuery {
    let mut sql = String::from(
        "SELECT app, COUNT(*) FROM notifications WHERE substr(ts,1,10) >= ?1 AND substr(ts,1,10) <= ?2",
    );
    let mut p = vec![day_from.to_string(), day_to.to_string()];
    if let Some(h) = hour {
        sql.push_str(" AND substr(ts,12,2) = ?3");
        p.push(h.to_string());
    }
    sql.push_str(" GROUP BY app");
    NQuery { sql, p }
}

fn query_metrics(conn: &Connection, day_from: &str, day_to: &str, hour: Option<&str>) -> Result<Value, String> {
    let (where_sql, ps) = window_sql(day_from, day_to, hour, "FROM usage_minute");
    let sql = format!("SELECT SUM(fg), SUM(bg), SUM(opens) {where_sql}");
    let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
    let rp: Vec<&dyn rusqlite::ToSql> = ps.iter().map(|s| s as &dyn rusqlite::ToSql).collect();
    let (fg, bg, opens) = stmt
        .query_row(rp.as_slice(), |r| {
            Ok((
                r.get::<_, Option<f64>>(0)?.unwrap_or(0.0),
                r.get::<_, Option<f64>>(1)?.unwrap_or(0.0),
                r.get::<_, Option<i64>>(2)?.unwrap_or(0),
            ))
        })
        .map_err(|e| e.to_string())?;
    let active_sql = format!(
        "SELECT SUM(seconds) FROM active_minute WHERE substr(ts,1,10) >= ?1 AND substr(ts,1,10) <= ?2{}",
        if hour.is_some() { " AND substr(ts,12,2) = ?3" } else { "" }
    );
    let mut astmt = conn.prepare(&active_sql).map_err(|e| e.to_string())?;
    let active: f64 = astmt
        .query_row(rp.as_slice(), |r| Ok(r.get::<_, Option<f64>>(0)?.unwrap_or(0.0)))
        .unwrap_or(0.0);
    let total_sql = format!("SELECT {} FROM notifications WHERE substr(ts,1,10) >= ?1 AND substr(ts,1,10) <= ?2{}",
        "COUNT(*)", if hour.is_some() { " AND substr(ts,12,2) = ?3" } else { "" });
    let mut nstmt = conn.prepare(&total_sql).map_err(|e| e.to_string())?;
    let ntotal: i64 = nstmt
        .query_row(rp.as_slice(), |r| Ok(r.get::<_, Option<i64>>(0)?.unwrap_or(0)))
        .unwrap_or(0);
    Ok(json!({
        "fg": fg, "bg": bg, "opens": opens, "active": active, "notif": ntotal,
        "fg_text": fmt_duration(fg), "bg_text": fmt_duration(bg), "active_text": fmt_duration(active),
    }))
}

fn query_sources(conn: &Connection, day_from: &str, day_to: &str, hour: Option<&str>) -> Result<Vec<Value>, String> {
    let nq = notif_window(day_from, day_to, hour);
    let sql = format!("{} ORDER BY 2 DESC LIMIT 8", nq.sql);
    let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
    let rp: Vec<&dyn rusqlite::ToSql> = nq.p.iter().map(|s| s as &dyn rusqlite::ToSql).collect();
    let rows = stmt
        .query_map(rp.as_slice(), |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))
        .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for (app, count) in rows.flatten() {
        let mut cond = String::from("app = ?1 AND title != '' AND substr(ts,1,10) >= ?2 AND substr(ts,1,10) <= ?3");
        if hour.is_some() {
            cond.push_str(" AND substr(ts,12,2) = ?4");
        }
        let sql = format!("SELECT title FROM notifications WHERE {cond} ORDER BY ts DESC LIMIT 2");
        let mut tstmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
        let titles: Vec<String> = if let Some(h) = hour {
            tstmt
                .query_map(params![app, day_from, day_to, h], |r| r.get::<_, String>(0))
                .map(|rows| rows.flatten().collect())
                .unwrap_or_default()
        } else {
            tstmt
                .query_map(params![app, day_from, day_to], |r| r.get::<_, String>(0))
                .map(|rows| rows.flatten().collect())
                .unwrap_or_default()
        };
        out.push(json!({
            "app": app,
            "name": notifier::notif_name(&app),
            "count": count,
            "titles": titles,
        }));
    }
    Ok(out)
}

pub fn app_detail(conn: &Connection, app: &str, range: &str) -> Result<Value, String> {
    let today = Local::now().date_naive();
    if range == "week" || range == "month" {
        let days = if range == "week" { 7 } else { 30 };
        let start = (today - Duration::days(days - 1)).format("%Y-%m-%d").to_string();
        let mut stmt = conn
            .prepare("SELECT day, SUM(fg), SUM(bg) FROM usage_minute WHERE app=?1 AND day>=?2 GROUP BY day ORDER BY day")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![app, start], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, f64>(1)?, r.get::<_, f64>(2)?))
            })
            .map_err(|e| e.to_string())?;
        let points: Vec<Value> = rows
            .flatten()
            .map(|(d, fg, _bg)| json!({"key": d, "label": d[5..].to_string(), "value": fg}))
            .collect();
        Ok(json!({"mode": "day", "points": points}))
    } else {
        let day = today.format("%Y-%m-%d").to_string();
        let mut stmt = conn
            .prepare("SELECT substr(ts,12,2), SUM(fg), SUM(bg) FROM usage_minute WHERE app=?1 AND day=?2 GROUP BY 1")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![app, day], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, f64>(1)?, r.get::<_, f64>(2)?))
            })
            .map_err(|e| e.to_string())?;
        let mut points: Vec<Value> = (0..24).map(|h| json!({"key": format!("{h:02}"), "label": format!("{h:02}"), "value": 0.0})).collect();
        for (hr, fg, _bg) in rows.flatten() {
            if let Ok(h) = hr.parse::<usize>() {
                if h < 24 {
                    points[h] = json!({"key": hr, "label": hr, "value": fg});
                }
            }
        }
        Ok(json!({"mode": "hour", "points": points}))
    }
}
