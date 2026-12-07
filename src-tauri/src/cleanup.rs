use crate::paths;
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use tauri::AppHandle;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn desktop_dir() -> PathBuf {
    // Resolve the real desktop folder so the log check also works when the
    // Desktop is redirected to OneDrive.
    use windows_sys::Win32::UI::Shell::{SHGetFolderPathW, CSIDL_DESKTOPDIRECTORY};
    unsafe {
        let mut buf = [0u16; 260];
        let hr = SHGetFolderPathW(0, CSIDL_DESKTOPDIRECTORY as i32, 0, 0, buf.as_mut_ptr());
        if hr >= 0 {
            let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            if len > 0 {
                return PathBuf::from(String::from_utf16_lossy(&buf[..len]));
            }
        }
    }
    let mut p = std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    p.push("Desktop");
    p
}

fn main_shortcut() -> PathBuf {
    desktop_dir().join("屏幕使用时间.lnk")
}

fn legacy_panel_shortcut() -> PathBuf {
    desktop_dir().join("屏幕使用时间面板.lnk")
}

fn bundler_shortcut() -> PathBuf {
    desktop_dir().join("ScreenTime.lnk")
}

fn exe_path() -> Option<PathBuf> {
    std::env::current_exe().ok()
}

fn run_powershell(script: &str) -> bool {
    let utf16: Vec<u8> = script
        .encode_utf16()
        .flat_map(|u| u.to_le_bytes())
        .collect();
    let encoded = STANDARD.encode(utf16);
    let mut cmd = std::process::Command::new("powershell.exe");
    cmd.arg("-NoProfile")
        .arg("-NonInteractive")
        .arg("-WindowStyle")
        .arg("Hidden")
        .arg("-EncodedCommand")
        .arg(encoded.as_str());
    cmd.creation_flags(CREATE_NO_WINDOW);
    match cmd.output() {
        Ok(o) => {
            if !o.status.success() {
                paths::log(&format!(
                    "powershell failed: {}",
                    String::from_utf8_lossy(&o.stderr)
                ));
            }
            o.status.success()
        }
        Err(e) => {
            paths::log(&format!("powershell spawn failed: {e}"));
            false
        }
    }
}

fn ps_quote(s: &str) -> String {
    s.replace('\'', "''")
}

pub fn install_shortcuts() -> bool {
    let exe = match exe_path() {
        Some(p) => p.to_string_lossy().to_string(),
        None => return false,
    };
    let exe_q = ps_quote(&exe);
    let script = format!(
        "$ErrorActionPreference='SilentlyContinue'\n\
         $exe='{exe}'\n\
         $desk=[Environment]::GetFolderPath('Desktop')\n\
         $ws=New-Object -ComObject WScript.Shell\n\
         $a=$ws.CreateShortcut((Join-Path $desk '屏幕使用时间.lnk'))\n\
         $a.TargetPath=$exe; $a.WorkingDirectory=(Split-Path $exe); $a.IconLocation=($exe+',0'); $a.Description='屏幕使用时间'; $a.Save()\n\
         Remove-Item -LiteralPath (Join-Path $desk '屏幕使用时间面板.lnk') -Force\n\
         Remove-Item -LiteralPath (Join-Path $desk 'ScreenTime.lnk') -Force\n\
         ie4uinit.exe -show\n",
        exe = exe_q
    );
    let ok = run_powershell(&script);
    let p = main_shortcut();
    paths::log(&format!(
        "shortcut {}: {}",
        p.display(),
        if p.exists() { "ok" } else { "missing" }
    ));
    if legacy_panel_shortcut().exists() {
        paths::log("legacy panel shortcut still present");
    }
    if bundler_shortcut().exists() {
        paths::log("bundler shortcut still present");
    }
    ok
}

fn remove_shortcuts() {
    let script = "$ErrorActionPreference='SilentlyContinue'\n\
        $desk=[Environment]::GetFolderPath('Desktop')\n\
        foreach($n in @('ScreenTime.lnk','屏幕使用时间.lnk','屏幕使用时间面板.lnk')){\n\
          Remove-Item -LiteralPath (Join-Path $desk $n) -Force\n\
        }\n\
        ie4uinit.exe -show\n";
    run_powershell(script);
}

fn remove_autostart_values() {
    let script = "$ErrorActionPreference='SilentlyContinue'\n\
        $keys=@('HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Run','HKLM:\\Software\\Microsoft\\Windows\\CurrentVersion\\Run','HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run')\n\
        foreach($k in $keys){\n\
          $p=Get-ItemProperty -Path $k\n\
          foreach($n in @($p.PSObject.Properties.Name)){\n\
            if($n -notmatch '^PS' -and ($n -match 'ScreenTime' -or \"$($p.$n)\" -match 'ScreenTime')){ Remove-ItemProperty -Path $k -Name $n -Force }\n\
          }\n\
        }\n\
        ie4uinit.exe -show\n";
    run_powershell(script);
}

fn app_data_dirs() -> [PathBuf; 2] {
    let mut local = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    local.push("com.liyi.screentime");
    let mut roaming = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    roaming.push("com.liyi.screentime");
    [local, roaming]
}

fn spawn_finalizer() {
    let ps = std::env::var_os("TEMP")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let script = ps.join(format!("screentime_uninstall_{}.cmd", std::process::id()));
    let body = "@echo off\r\n\
                ping 127.0.0.1 -n 2 >nul\r\n\
                for /l %%i in (1,1,20) do (\r\n\
                  rmdir /s /q \"%LOCALAPPDATA%\\ScreenTimeData\" 2>nul\r\n\
                  rmdir /s /q \"%LOCALAPPDATA%\\com.liyi.screentime\" 2>nul\r\n\
                  rmdir /s /q \"%APPDATA%\\com.liyi.screentime\" 2>nul\r\n\
                  if not exist \"%LOCALAPPDATA%\\ScreenTimeData\" if not exist \"%LOCALAPPDATA%\\com.liyi.screentime\" if not exist \"%APPDATA%\\com.liyi.screentime\" goto done\r\n\
                  ping 127.0.0.1 -n 2 >nul\r\n\
                )\r\n\
                :done\r\n\
                del /f /q \"%~f0\"\r\n";
    if std::fs::write(&script, body).is_ok() {
        let mut cmd = std::process::Command::new("cmd.exe");
        cmd.args(["/c", script.to_string_lossy().as_ref()]);
        cmd.creation_flags(CREATE_NO_WINDOW);
        let _ = cmd.spawn();
    }
}

pub fn uninstall_cli() -> bool {
    remove_shortcuts();
    remove_autostart_values();
    let mut clean = true;
    if std::fs::remove_dir_all(paths::data_dir()).is_err() && paths::data_dir().exists() {
        clean = false;
    }
    for dir in app_data_dirs() {
        if std::fs::remove_dir_all(&dir).is_err() && dir.exists() {
            clean = false;
        }
    }
    if !clean {
        spawn_finalizer();
    }
    clean
}

pub fn uninstall_running(app: &AppHandle) {
    paths::log("uninstall requested by installer");
    remove_shortcuts();
    remove_autostart_values();
    spawn_finalizer();
    let _ = app.exit(0);
}
