use std::collections::{HashMap, HashSet};
use std::mem::zeroed;
use std::sync::Mutex;
use windows_sys::Win32::Foundation::{BOOL, CloseHandle, FILETIME, HANDLE, HWND, LPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO, HBITMAP, HDC,
    HGDIOBJ, BI_RGB, DIB_RGB_COLORS,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows_sys::Win32::System::SystemInformation::{GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentProcessId, GetProcessTimes, GetSystemTimes, OpenProcess,
    QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, SetFocus, LASTINPUTINFO};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, DestroyIcon, EnumChildWindows, GetClassNameW, GetForegroundWindow,
    GetIconInfo, GetWindowThreadProcessId, SetForegroundWindow, ShowWindow, HICON,
    PrivateExtractIconsW, ICONINFO, SW_MINIMIZE, SW_RESTORE,
};

fn wide(s: &str) -> Vec<u16> {
    let mut v: Vec<u16> = s.encode_utf16().collect();
    v.push(0);
    v
}

pub fn foreground_window() -> Option<HWND> {
    unsafe {
        let h = GetForegroundWindow();
        if h == 0 {
            None
        } else {
            Some(h)
        }
    }
}

pub fn window_pid(hwnd: HWND) -> u32 {
    unsafe {
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        pid
    }
}

pub fn idle_ms() -> u64 {
    unsafe {
        let mut li: LASTINPUTINFO = zeroed();
        li.cbSize = std::mem::size_of::<LASTINPUTINFO>() as u32;
        if GetLastInputInfo(&mut li) == 0 {
            return 0;
        }
        let tick = GetTickCount64();
        let now32 = (tick & 0xFFFF_FFFF) as u32;
        now32.wrapping_sub(li.dwTime) as u64
    }
}

pub fn process_exe_name(pid: u32) -> Option<String> {
    process_exe_path(pid).and_then(|path| {
        let name = path.rsplit('\\').next().unwrap_or("").trim().to_string();
        if name.is_empty() {
            None
        } else {
            Some(name.to_lowercase())
        }
    })
}

pub fn process_exe_path(pid: u32) -> Option<String> {
    unsafe {
        let h: HANDLE = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h == 0 {
            return None;
        }
        let mut buf = vec![0u16; 1024];
        let mut size = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut size);
        CloseHandle(h);
        if ok == 0 || size == 0 {
            return None;
        }
        Some(String::from_utf16_lossy(&buf[..size as usize]))
    }
}

pub fn own_pid() -> u32 {
    unsafe { GetCurrentProcessId() }
}

/// Bring a window to the foreground even when Windows' foreground lock is
/// active (e.g. when a second shortcut launch forwards to the running instance).
/// Do not inject synthetic Alt key events: on some systems that leaves WebView2
/// input and IPC stalled until the user clicks the page.
pub fn force_foreground(hwnd: isize) {
    unsafe {
        ShowWindow(hwnd, SW_RESTORE);
        BringWindowToTop(hwnd);
        SetForegroundWindow(hwnd);
        SetFocus(hwnd);
        if GetForegroundWindow() != hwnd {
            // Some shells hold the foreground lock; a minimize/restore cycle is
            // enough and avoids injecting synthetic Alt key events, which can
            // leave WebView2 input/IPC unresponsive until the user clicks.
            ShowWindow(hwnd, SW_MINIMIZE);
            ShowWindow(hwnd, SW_RESTORE);
            SetForegroundWindow(hwnd);
            BringWindowToTop(hwnd);
            SetFocus(hwnd);
        }
    }
}

/// First reveal after the frontend has finished loading. The window has never
/// been visible, so avoid the minimize/restore foreground fallback: doing that
/// while WebView2 is presenting its first frame can leave it white.
pub fn force_foreground_initial(hwnd: isize) {
    unsafe {
        ShowWindow(hwnd, SW_RESTORE);
        BringWindowToTop(hwnd);
        SetForegroundWindow(hwnd);
        SetFocus(hwnd);
    }
}

unsafe extern "system" fn child_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let slot = &mut *(lparam as *mut (u32, u32));
    let pid = window_pid(hwnd);
    if pid != 0 && pid != slot.1 {
        let mut cls = vec![0u16; 128];
        let n = GetClassNameW(hwnd, cls.as_mut_ptr(), 128);
        let class = if n > 0 {
            String::from_utf16_lossy(&cls[..n as usize])
        } else {
            String::new()
        };
        if class != "Windows.UI.Core.CoreWindow" && class != "InputSiteWindowClass" {
            *slot = (pid, slot.1);
            return 0;
        }
    }
    1
}

/// For UWP apps hosted in ApplicationFrameHost, find the real child process id.
pub fn uwp_child_pid(hwnd: HWND) -> Option<u32> {
    let mut slot: (u32, u32) = (0, window_pid(hwnd));
    unsafe {
        EnumChildWindows(hwnd, Some(child_cb), &mut slot as *mut _ as LPARAM);
    }
    if slot.0 != 0 {
        Some(slot.0)
    } else {
        None
    }
}

pub fn running_exe_names() -> HashSet<String> {
    let mut set = HashSet::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == 0 || snap == -1 {
            return set;
        }
        let mut pe: PROCESSENTRY32W = zeroed();
        pe.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        if Process32FirstW(snap, &mut pe) != 0 {
            loop {
                let len = pe
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(pe.szExeFile.len());
                if len > 0 {
                    set.insert(String::from_utf16_lossy(&pe.szExeFile[..len]).to_lowercase());
                }
                if Process32NextW(snap, &mut pe) == 0 {
                    break;
                }
            }
        }
        CloseHandle(snap);
    }
    set
}

/// Process name -> full exe path for the requested processes only.
/// Restricting `OpenProcess` to `needed` keeps the 3-second background scan
/// cheap while still giving background-only apps a real icon.
pub fn running_exe_paths_for(needed: &HashSet<String>) -> HashMap<String, String> {
    let mut map = HashMap::new();
    if needed.is_empty() {
        return map;
    }
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == 0 || snap == -1 {
            return map;
        }
        let mut pe: PROCESSENTRY32W = zeroed();
        pe.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        if Process32FirstW(snap, &mut pe) != 0 {
            loop {
                let len = pe
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(pe.szExeFile.len());
                if len > 0 {
                    let name = String::from_utf16_lossy(&pe.szExeFile[..len]).to_lowercase();
                    if needed.contains(&name) && !map.contains_key(&name) {
                        if let Some(path) = process_exe_path(pe.th32ProcessID) {
                            map.insert(name, path);
                        }
                    }
                }
                if Process32NextW(snap, &mut pe) == 0 {
                    break;
                }
            }
        }
        CloseHandle(snap);
    }
    map
}

static CPU_PREV: Mutex<Option<(u64, u64, u64)>> = Mutex::new(None);

fn ft(v: &FILETIME) -> u64 {
    ((v.dwHighDateTime as u64) << 32) | v.dwLowDateTime as u64
}

pub fn cpu_percent() -> Option<f32> {
    unsafe {
        let mut idle: FILETIME = zeroed();
        let mut kernel: FILETIME = zeroed();
        let mut user: FILETIME = zeroed();
        if GetSystemTimes(&mut idle, &mut kernel, &mut user) == 0 {
            return None;
        }
        let cur = (ft(&idle), ft(&kernel), ft(&user));
        let mut prev = CPU_PREV.lock().ok()?;
        let out = match *prev {
            None => None,
            Some(p) => {
                let d_idle = cur.0.saturating_sub(p.0) as f64;
                let d_kernel = cur.1.saturating_sub(p.1) as f64;
                let d_user = cur.2.saturating_sub(p.2) as f64;
                let busy = (d_kernel - d_idle).max(0.0);
                let total = d_kernel + d_user;
                if total <= 0.0 {
                    None
                } else {
                    Some(((busy / total) * 100.0).clamp(0.0, 100.0) as f32)
                }
            }
        };
        *prev = Some(cur);
        out
    }
}

pub fn memory() -> Option<(u64, u64)> {
    unsafe {
        let mut ms: MEMORYSTATUSEX = zeroed();
        ms.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        if GlobalMemoryStatusEx(&mut ms) == 0 {
            return None;
        }
        Some((ms.ullTotalPhys - ms.ullAvailPhys, ms.ullTotalPhys))
    }
}

static SELF_PREV: Mutex<Option<(u64, std::time::Instant)>> = Mutex::new(None);

pub fn self_usage() -> (f32, u64) {
    unsafe {
        let h: HANDLE = GetCurrentProcess();
        let mut creation: FILETIME = zeroed();
        let mut exit: FILETIME = zeroed();
        let mut kernel: FILETIME = zeroed();
        let mut user: FILETIME = zeroed();
        let mut cpu = 0.0f32;
        if GetProcessTimes(h, &mut creation, &mut exit, &mut kernel, &mut user) != 0 {
            let total = ft(&kernel) + ft(&user);
            if let Ok(mut prev) = SELF_PREV.lock() {
                match *prev {
                    Some((t0, inst)) => {
                        let dt = inst.elapsed().as_secs_f64();
                        if dt > 0.2 {
                            let cores = std::thread::available_parallelism()
                                .map(|n| n.get())
                                .unwrap_or(1) as f64;
                            let delta = total.saturating_sub(t0) as f64;
                            cpu = ((delta / 10_000_000.0) / dt / cores * 100.0) as f32;
                            *prev = Some((total, std::time::Instant::now()));
                        }
                    }
                    None => *prev = Some((total, std::time::Instant::now())),
                }
            }
        }
        let mut pmc: PROCESS_MEMORY_COUNTERS = zeroed();
        pmc.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        let mut mem = 0u64;
        if K32GetProcessMemoryInfo(h, &mut pmc, pmc.cb) != 0 {
            mem = pmc.WorkingSetSize as u64;
        }
        (cpu.clamp(0.0, 100.0), mem)
    }
}

unsafe fn read_dib(hbm: HBITMAP, w: i32, h: i32, bpp: u16) -> Option<Vec<u8>> {
    if hbm == 0 || w <= 0 || h <= 0 {
        return None;
    }
    let hdc: HDC = GetDC(0);
    if hdc == 0 {
        return None;
    }
    let mut bi: BITMAPINFO = zeroed();
    bi.bmiHeader.biSize = std::mem::size_of_val(&bi.bmiHeader) as u32;
    bi.bmiHeader.biWidth = w;
    bi.bmiHeader.biHeight = -h;
    bi.bmiHeader.biPlanes = 1;
    bi.bmiHeader.biBitCount = bpp;
    bi.bmiHeader.biCompression = BI_RGB;
    let stride = (((w as usize * bpp as usize) + 31) / 32) * 4;
    let mut buf = vec![0u8; stride * h as usize];
    let got = GetDIBits(
        hdc,
        hbm,
        0,
        h as u32,
        buf.as_mut_ptr() as *mut _,
        &mut bi,
        DIB_RGB_COLORS,
    );
    ReleaseDC(0, hdc);
    if got == 0 {
        None
    } else {
        Some(buf)
    }
}

unsafe fn icon_to_rgba(hicon: HICON) -> Option<(u32, u32, Vec<u8>)> {
    if hicon == 0 {
        return None;
    }
    let mut info: ICONINFO = zeroed();
    if GetIconInfo(hicon, &mut info) == 0 {
        return None;
    }
    let color = info.hbmColor;
    let mask = info.hbmMask;
    let mut bm: BITMAP = zeroed();
    let mut w = 0i32;
    let mut h = 0i32;
    if color != 0 {
        GetObjectW(
            color as HGDIOBJ,
            std::mem::size_of::<BITMAP>() as i32,
            &mut bm as *mut _ as *mut _,
        );
        w = bm.bmWidth;
        h = bm.bmHeight;
    } else if mask != 0 {
        GetObjectW(
            mask as HGDIOBJ,
            std::mem::size_of::<BITMAP>() as i32,
            &mut bm as *mut _ as *mut _,
        );
        w = bm.bmWidth;
        h = (bm.bmHeight / 2).max(1);
    }
    if w <= 0 || h <= 0 {
        if color != 0 {
            DeleteObject(color as HGDIOBJ);
        }
        if mask != 0 {
            DeleteObject(mask as HGDIOBJ);
        }
        return None;
    }
    let color_bits = if color != 0 { read_dib(color, w, h, 32) } else { None };
    let mask_bits = if mask != 0 { read_dib(mask, w, h, 1) } else { None };
    if color != 0 {
        DeleteObject(color as HGDIOBJ);
    }
    if mask != 0 {
        DeleteObject(mask as HGDIOBJ);
    }

    let mut rgba = vec![0u8; (w * h * 4) as usize];
    let all_zero_alpha = match &color_bits {
        None => true,
        Some(buf) => (0..(w * h) as usize).all(|i| buf[i * 4 + 3] == 0),
    };
    if let Some(buf) = color_bits {
        for i in 0..(w * h) as usize {
            let b = buf[i * 4];
            let g = buf[i * 4 + 1];
            let r = buf[i * 4 + 2];
            let a = buf[i * 4 + 3];
            rgba[i * 4] = r;
            rgba[i * 4 + 1] = g;
            rgba[i * 4 + 2] = b;
            rgba[i * 4 + 3] = if all_zero_alpha { 255 } else { a };
        }
    }
    if let Some(mbuf) = mask_bits {
        let stride = (((w as usize) + 31) / 32) * 4;
        for y in 0..h as usize {
            for x in 0..w as usize {
                let byte = mbuf[y * stride + x / 8];
                let bit = (byte >> (7 - (x % 8))) & 1;
                if bit == 1 {
                    let idx = (y * w as usize + x) * 4;
                    if all_zero_alpha {
                        // Legacy 32bpp icons hide transparency in the AND mask.
                        let lum = (rgba[idx] as u32 + rgba[idx + 1] as u32 + rgba[idx + 2] as u32) / 3;
                        rgba[idx + 3] = 255u8.saturating_sub(lum as u8);
                    } else {
                        rgba[idx + 3] = 0;
                    }
                }
            }
        }
    }
    Some((w as u32, h as u32, rgba))
}

fn rgba_to_png(w: u32, h: u32, rgba: Vec<u8>) -> Option<Vec<u8>> {
    let img = image::RgbaImage::from_raw(w, h, rgba)?;
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(img)
        .write_to(&mut out, image::ImageFormat::Png)
        .ok()?;
    Some(out.into_inner())
}

pub fn extract_icon_png(path: &str) -> Option<Vec<u8>> {
    if path.is_empty() {
        return None;
    }
    let wpath = wide(path);
    for size in [128i32, 256, 64, 48, 32] {
        unsafe {
            let mut hicon: HICON = 0;
            let mut id: u32 = 0;
            let n = PrivateExtractIconsW(
                wpath.as_ptr(),
                0,
                size,
                size,
                &mut hicon,
                &mut id,
                1,
                0,
            );
            if n == 0 || hicon == 0 {
                continue;
            }
            let rgba = icon_to_rgba(hicon);
            DestroyIcon(hicon);
            if let Some((w, h, buf)) = rgba {
                if let Some(png) = rgba_to_png(w, h, buf) {
                    return Some(png);
                }
            }
        }
    }
    None
}
