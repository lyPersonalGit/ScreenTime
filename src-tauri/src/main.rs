#![windows_subsystem = "windows"]

mod advice;
mod api;
mod autostart;
mod cleanup;
mod collector;
mod dash;
mod db;
mod icons;
mod notifier;
mod paths;
mod win;

use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use tauri::webview::PageLoadEvent;
use tauri::{AppHandle, Manager};

pub struct Shared {
    pub db: Mutex<rusqlite::Connection>,
    pub paused: AtomicBool,
    pub today_secs: AtomicU64,
    pub sys: Mutex<api::SysSnapshot>,
    pub icons: Arc<icons::IconCache>,
    pub started_at: i64,
    pub version: &'static str,
    pub collector_beat: AtomicI64,
    pub ui_ready: AtomicBool,
    pub show_requested: AtomicBool,
    pub window_shown: AtomicBool,
}

struct TrayState {
    info_time: MenuItem<tauri::Wry>,
    info_sys: MenuItem<tauri::Wry>,
    pause: MenuItem<tauri::Wry>,
    autostart: MenuItem<tauri::Wry>,
    tray: TrayIcon<tauri::Wry>,
}

fn show_panel_now(w: &tauri::WebviewWindow, initial: bool) {
    let webview: &tauri::Webview = w.as_ref();
    let _ = w.show();
    // Make sure WebView2's controller is visible too. Hiding/showing only the
    // native window leaves the webview in a suspended-ish state on some
    // systems, where IPC/timers can pause until the user clicks the page.
    let _ = webview.show();
    let _ = w.unminimize();
    let _ = w.set_focus();
    if let Ok(hwnd) = w.hwnd() {
        if initial {
            win::force_foreground_initial(hwnd.0 as isize);
        } else {
            win::force_foreground(hwnd.0 as isize);
        }
    }
    // `WebviewWindow::set_focus` only focuses the native window. Move keyboard
    // focus into the WebView2 document so wheel/keyboard work immediately.
    let _ = webview.set_focus();
}

fn show_panel(app: &AppHandle) {
    let Some(w) = app.get_webview_window("main") else {
        return;
    };
    if let Some(state) = app.try_state::<Arc<Shared>>() {
        // Record the request before checking readiness. Otherwise a request that
        // lands just before PageLoadEvent::Finished can be stranded forever.
        state.show_requested.store(true, Ordering::SeqCst);
        if !state.ui_ready.load(Ordering::SeqCst) {
            // The webview is still loading. Showing the native window now leaves
            // WebView2 with an unpainted white surface, so defer until the page
            // reports PageLoadEvent::Finished.
            return;
        }
        if !state.show_requested.swap(false, Ordering::SeqCst) {
            return;
        }
        let initial = !state.window_shown.swap(true, Ordering::SeqCst);
        show_panel_now(&w, initial);
        return;
    }
    show_panel_now(&w, false);
}

fn schedule_initial_show(app: AppHandle) {
    // Do not call ShowWindow from inside WebView2's page-load callback: doing so
    // re-enters the controller while it is still presenting the first frame and
    // can leave the whole client area white. Let the callback return, then ask
    // the event loop to reveal the window.
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(60));
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || {
            if let Some(w) = handle.get_webview_window("main") {
                show_panel_now(&w, true);
            }
        });
    });
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--install-shortcuts") {
        let ok = cleanup::install_shortcuts();
        std::process::exit(if ok { 0 } else { 1 });
    }
    if args.iter().any(|a| a == "--uninstall-cleanup") {
        cleanup::uninstall_cli();
        return;
    }

    paths::ensure();
    let conn = match db::open() {
        Ok(c) => c,
        Err(e) => {
            paths::log(&format!("db open failed: {e}"));
            std::process::exit(1);
        }
    };
    let paused = db::get_setting(&conn, "paused").map(|v| v == "1").unwrap_or(false);
    let is_autostart = args.iter().any(|a| a == "--autostart");

    let shared = Arc::new(Shared {
        db: Mutex::new(conn),
        paused: AtomicBool::new(paused),
        today_secs: AtomicU64::new(0),
        sys: Mutex::new(api::SysSnapshot::new()),
        icons: Arc::new(icons::IconCache::new()),
        started_at: chrono::Local::now().timestamp(),
        version: env!("CARGO_PKG_VERSION"),
        collector_beat: AtomicI64::new(0),
        ui_ready: AtomicBool::new(false),
        // A normal launch asks for the panel; --autostart stays in the tray.
        show_requested: AtomicBool::new(!is_autostart),
        window_shown: AtomicBool::new(false),
    });

    let load_shared = shared.clone();

    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            if argv.iter().any(|a| a == "--uninstall-cleanup") {
                cleanup::uninstall_running(app);
                return;
            }
            if argv.iter().any(|a| a == "--autostart") {
                return;
            }
            show_panel(app);
        }))
        .on_page_load(move |webview, payload| {
            if webview.label() == "main" && matches!(payload.event(), PageLoadEvent::Finished) {
                load_shared.ui_ready.store(true, Ordering::SeqCst);
                if load_shared.show_requested.swap(false, Ordering::SeqCst) {
                    load_shared.window_shown.store(true, Ordering::SeqCst);
                    schedule_initial_show(webview.app_handle().clone());
                }
                paths::log("ui ready");
            }
        })
        .manage(shared.clone())
        .invoke_handler(tauri::generate_handler![
            api::dashboard,
            api::system,
            api::icon,
            api::get_settings,
            api::set_paused,
            api::set_autostart,
            api::open_data_dir,
            api::quit_app,
            api::app_detail
        ])
        .setup(move |app| {
            if is_autostart {
                if let Some(w) = app.get_webview_window("main") {
                    let webview: &tauri::Webview = w.as_ref();
                    let _ = webview.hide();
                }
            }
            init_tray(app)?;
            collector::spawn(shared.clone());
            notifier::spawn(shared.clone());
            spawn_tray_updater(app.handle().clone());
            paths::log(&format!("app started, version {}", env!("CARGO_PKG_VERSION")));
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
                // Also hide the WebView2 controller. This fires visibilitychange
                // so the frontend can stop its 2s/5s polling while in the tray.
                if let Some(w) = window.app_handle().get_webview_window("main") {
                    let webview: &tauri::Webview = w.as_ref();
                    let _ = webview.hide();
                }
            }
        })
        .run(tauri::generate_context!())
        .expect("failed to run ScreenTime");
}

fn init_tray(app: &mut tauri::App) -> tauri::Result<()> {
    let info_time = MenuItem::with_id(app, "info_time", "今日 0 秒", false, None::<&str>)?;
    let info_sys = MenuItem::with_id(app, "info_sys", "CPU — · 内存 —", false, None::<&str>)?;
    let open = MenuItem::with_id(app, "open", "打开面板", true, None::<&str>)?;
    let pause = MenuItem::with_id(app, "pause", "暂停采集", true, None::<&str>)?;
    let autostart = MenuItem::with_id(app, "autostart", "开机自启：关", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "退出", true, None::<&str>)?;
    let sep1 = PredefinedMenuItem::separator(app)?;
    let sep2 = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(
        app,
        &[&info_time, &info_sys, &sep1, &open, &pause, &autostart, &sep2, &quit],
    )?;

    let icon_bytes = include_bytes!("../icons/32x32.png");
    let decoded = image::load_from_memory(icon_bytes).expect("embed 32x32 icon").to_rgba8();
    let tray_icon = tauri::image::Image::new_owned(
        decoded.as_raw().clone(),
        decoded.width(),
        decoded.height(),
    );
    let builder = TrayIconBuilder::with_id("main")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .icon(tray_icon)
        .tooltip("屏幕使用时间");
    let tray = builder
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_panel(tray.app_handle());
            }
        })
        .on_menu_event(|app, event| {
            let id = event.id().0.clone();
            match id.as_str() {
                "open" => show_panel(app),
                "pause" => {
                    let state = app.state::<Arc<Shared>>();
                    let paused = !state.paused.load(Ordering::Relaxed);
                    state.paused.store(paused, Ordering::Relaxed);
                    if let Ok(conn) = state.db.lock() {
                        db::set_setting(&conn, "paused", if paused { "1" } else { "0" });
                    }
                    if let Some(ts) = app.try_state::<TrayState>() {
                        let _ = ts.pause.set_text(if paused { "恢复采集" } else { "暂停采集" });
                    }
                }
                "autostart" => {
                    let cur = autostart::is_enabled();
                    let next = !cur;
                    if next {
                        let _ = autostart::enable();
                    } else {
                        autostart::disable();
                    }
                    let state = app.state::<Arc<Shared>>();
                    if let Ok(conn) = state.db.lock() {
                        db::set_setting(&conn, "autostart", if next { "1" } else { "0" });
                    }
                    if let Some(ts) = app.try_state::<TrayState>() {
                        let _ = ts
                            .autostart
                            .set_text(if next { "开机自启：开" } else { "开机自启：关" });
                    }
                }
                "quit" => {
                    app.exit(0);
                }
                _ => {}
            }
        })
        .build(app)?;

    let pause_state = {
        let state = app.state::<Arc<Shared>>();
        state.paused.load(Ordering::Relaxed)
    };
    if pause_state {
        let _ = pause.set_text("恢复采集");
    }
    let autostart_on = autostart::is_enabled();
    if autostart_on {
        let _ = autostart.set_text("开机自启：开");
    }

    app.manage(TrayState {
        info_time,
        info_sys,
        pause,
        autostart,
        tray,
    });

    Ok(())
}

fn spawn_tray_updater(app: AppHandle) {
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_secs(5));
        let shared = app.state::<Arc<Shared>>();
        let today = chrono::Local::now().format("%Y-%m-%d").to_string();
        let secs = shared
            .db
            .lock()
            .map(|c| db::today_total(&c, &today))
            .unwrap_or_else(|_| shared.today_secs.load(Ordering::Relaxed) as f64);
        let (cpu, mem, fresh) = match shared.sys.lock() {
            Ok(s) => (s.cpu_value(), s.mem_value(), s.is_fresh()),
            Err(_) => (0.0, 0.0, false),
        };
        let time_text = format!("今日 {}", dash::fmt_duration(secs));
        let sys_text = if fresh {
            format!("CPU {:.0}% · 内存 {:.0}%", cpu, mem)
        } else {
            "CPU — · 内存 —".to_string()
        };
        if let Some(ts) = app.try_state::<TrayState>() {
            let _ = ts.info_time.set_text(&time_text);
            let _ = ts.info_sys.set_text(&sys_text);
            let _ = ts
                .tray
                .set_tooltip(Some(format!("屏幕使用时间 · {} · {}", time_text, sys_text)));
        }
    });
}
