//! Windows OS helpers: DWM accent color, autostart registry, single-instance guard, clipboard, shell URI launch.

use std::{
    collections::HashSet,
    env, io, mem,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    ptr,
    sync::Arc,
};

use tokio::net::windows::named_pipe::{ClientOptions, ServerOptions};
use windows_sys::Win32::{
    Foundation::{
        CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, GlobalFree, HANDLE, HWND,
        INVALID_HANDLE_VALUE, LPARAM, POINT, RPC_E_CHANGED_MODE, S_FALSE, S_OK,
    },
    Graphics::Dwm::DwmSetWindowAttribute,
    Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint},
    Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation},
    System::{
        Com::{COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize},
        DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData},
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
            TH32CS_SNAPPROCESS,
        },
        Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock},
        Registry::{
            HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WRITE, REG_DWORD,
            REG_EXPAND_SZ, REG_SZ, RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW,
            RegSetValueExW,
        },
        Threading::{
            CreateMutexW, GetCurrentProcess, GetExitCodeProcess, OpenProcess, OpenProcessToken,
            PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW, WaitForSingleObject,
        },
    },
    UI::{
        Controls::Dialogs::{GetOpenFileNameW, OPENFILENAMEW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST},
        Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW, ShellExecuteW},
        WindowsAndMessaging::{
            ASFW_ANY, AllowSetForegroundWindow, GWL_EXSTYLE, GetCursorPos, GetWindowLongPtrW,
            SW_HIDE, SW_SHOWNORMAL, SetForegroundWindow, SetWindowLongPtrW, ShowWindow,
            WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
        },
    },
};

const SINGLE_INSTANCE_MUTEX: &str = r"Local\MirrlyTgProxySingleInstanceMutexV1";
pub const WAKE_PIPE_NAME: &str = r"\\.\pipe\mirrly-tg-proxy-ui-wake-v1";
const RUN_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE_NAME: &str = "MirrlyTgProxy";
const AUTOSTART_TASK_NAME: &str = "MirrlyTgProxyAutostart";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const DWM_SUBKEY: &str = r"Software\Microsoft\Windows\DWM";

struct ComAptGuard {
    should_uninit: bool,
}

impl ComAptGuard {
    fn enter() -> Self {
        // SAFETY: STA COM init on current OS thread is paired cleanly with CoUninitialize on drop.
        let hr = unsafe {
            CoInitializeEx(
                ptr::null(),
                (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32,
            )
        };
        Self {
            should_uninit: hr == S_OK || hr == S_FALSE || (hr != RPC_E_CHANGED_MODE && hr >= 0),
        }
    }
}

impl Drop for ComAptGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            // SAFETY: matches successful CoInitializeEx in ComAptGuard::enter.
            unsafe {
                CoUninitialize();
            }
        }
    }
}

pub struct SingleInstanceGuard(HANDLE);

// SAFETY: mutex HANDLE is process-owned and closed on exit.
unsafe impl Send for SingleInstanceGuard {}
unsafe impl Sync for SingleInstanceGuard {}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: mutex created in acquire_single_instance.
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

pub enum InstanceCheck {
    Primary(SingleInstanceGuard),
    AlreadyRunning,
}

pub fn acquire_single_instance() -> InstanceCheck {
    let name: Vec<u16> = SINGLE_INSTANCE_MUTEX.encode_utf16().chain([0]).collect();
    // SAFETY: name is NUL-terminated.
    let handle = unsafe { CreateMutexW(ptr::null(), 1, name.as_ptr()) };
    if handle.is_null() {
        return InstanceCheck::Primary(SingleInstanceGuard(ptr::null_mut()));
    }
    // SAFETY: checks last error immediately after CreateMutexW.
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        unsafe {
            CloseHandle(handle);
        }
        return InstanceCheck::AlreadyRunning;
    }
    InstanceCheck::Primary(SingleInstanceGuard(handle))
}

pub async fn signal_existing_instance_to_wake() {
    if let Ok(mut client) = ClientOptions::new().open(WAKE_PIPE_NAME) {
        use tokio::io::AsyncWriteExt;
        let _ = client.write_all(b"WAKE").await;
        let _ = client.flush().await;
    }
}

pub fn spawn_wake_listener(on_wake: Arc<dyn Fn() + Send + Sync>) {
    tauri::async_runtime::spawn(async move {
        let mut opts = ServerOptions::new();
        opts.first_pipe_instance(true).reject_remote_clients(true);
        let Ok(mut server) = opts.create(WAKE_PIPE_NAME) else {
            return;
        };
        loop {
            if server.connect().await.is_ok() {
                on_wake();
                let mut next_opts = ServerOptions::new();
                next_opts.reject_remote_clients(true);
                match next_opts.create(WAKE_PIPE_NAME) {
                    Ok(next) => server = next,
                    Err(_) => break,
                }
            }
        }
    });
}

pub fn apply_win11_rounded_corners(hwnd_raw: isize) {
    if hwnd_raw == 0 {
        return;
    }
    const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
    const DWMWCP_ROUND: u32 = 2;
    let pref = DWMWCP_ROUND;
    // SAFETY: hwnd is a live top-level HWND provided by Tauri Window.
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd_raw as HWND,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&raw const pref).cast(),
            mem::size_of_val(&pref) as u32,
        );
    }
}

pub fn apply_tray_popup_window_style(hwnd_raw: isize) {
    if hwnd_raw == 0 {
        return;
    }
    let hwnd = hwnd_raw as HWND;
    // SAFETY: live HWND created by Tauri for tray_popup; strip taskbar flag and enable toolwindow + rounded corners.
    unsafe {
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let next = (ex | (WS_EX_TOOLWINDOW as isize)) & !(WS_EX_APPWINDOW as isize);
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next);
    }
    apply_win11_rounded_corners(hwnd_raw);
}

pub fn clamp_tray_popup_to_work_area(
    cursor_x: i32,
    cursor_y: i32,
    popup_w: i32,
    popup_h: i32,
    work_left: i32,
    work_top: i32,
    work_right: i32,
    work_bottom: i32,
) -> (i32, i32) {
    let margin = 8_i32;
    let min_x = work_left + margin;
    let max_x = (work_right - popup_w - margin).max(min_x);
    let min_y = work_top + margin;
    let max_y = (work_bottom - popup_h - margin).max(min_y);

    let x = (cursor_x - popup_w / 2).clamp(min_x, max_x);
    let y = if cursor_y >= work_bottom - 64 {
        max_y
    } else if cursor_y <= work_top + 64 {
        min_y
    } else {
        (cursor_y - popup_h - 10).clamp(min_y, max_y)
    };
    (x, y)
}

pub fn current_cursor_pos() -> Option<(i32, i32)> {
    let mut pt = POINT { x: 0, y: 0 };
    // SAFETY: zero-initialized POINT out-parameter.
    if unsafe { GetCursorPos(&raw mut pt) } != 0 {
        Some((pt.x, pt.y))
    } else {
        None
    }
}

pub fn compute_tray_popup_position_for_anchor(
    anchor: Option<(i32, i32)>,
    popup_w: i32,
    popup_h: i32,
) -> (i32, i32) {
    let pt = match anchor {
        Some((x, y)) => POINT { x, y },
        None => POINT { x: 0, y: 0 },
    };
    let mut mi: MONITORINFO = unsafe { mem::zeroed() };
    mi.cbSize = mem::size_of::<MONITORINFO>() as u32;
    // SAFETY: valid MONITORINFO struct with cbSize set.
    let mon = unsafe { MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST) };
    let got_mon = unsafe { GetMonitorInfoW(mon, &raw mut mi) } != 0;

    if !got_mon {
        return (
            (pt.x - popup_w / 2).max(16),
            (pt.y - popup_h - 12).max(16),
        );
    }

    let w = mi.rcWork;
    let (cx, cy) = match anchor {
        Some((x, y)) => (x, y),
        None => (w.right - popup_w / 2 - 16, w.bottom),
    };
    clamp_tray_popup_to_work_area(cx, cy, popup_w, popup_h, w.left, w.top, w.right, w.bottom)
}

#[allow(dead_code)]
pub fn bring_hwnd_to_front(hwnd_raw: isize) {
    if hwnd_raw == 0 {
        return;
    }
    let hwnd = hwnd_raw as HWND;
    // SAFETY: valid HWND.
    unsafe {
        ShowWindow(hwnd, SW_SHOWNORMAL);
        SetForegroundWindow(hwnd);
    }
}

/// Reads Windows accent color from `HKCU\Software\Microsoft\Windows\DWM\AccentColor` (ABGR)
/// or `ColorizationColor` (ARGB) -> `#RRGGBB`.
pub fn read_windows_dwm_accent_hex() -> String {
    let subkey: Vec<u16> = DWM_SUBKEY.encode_utf16().chain([0]).collect();
    let mut hkey: HKEY = ptr::null_mut();
    // SAFETY: subkey is NUL-terminated.
    if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut hkey) } != 0 {
        return "#00E676".to_owned();
    }
    let accent = query_reg_dword(hkey, "AccentColor").map(|abgr| {
        let r = (abgr & 0xff) as u8;
        let g = ((abgr >> 8) & 0xff) as u8;
        let b = ((abgr >> 16) & 0xff) as u8;
        format!("#{r:02X}{g:02X}{b:02X}")
    });
    let fallback = query_reg_dword(hkey, "ColorizationColor").map(|argb| {
        let r = ((argb >> 16) & 0xff) as u8;
        let g = ((argb >> 8) & 0xff) as u8;
        let b = (argb & 0xff) as u8;
        format!("#{r:02X}{g:02X}{b:02X}")
    });
    // SAFETY: opened HKEY.
    unsafe {
        RegCloseKey(hkey);
    }
    accent.or(fallback).unwrap_or_else(|| "#00E676".to_owned())
}

fn query_reg_dword(hkey: HKEY, name: &str) -> Option<u32> {
    let wide_name: Vec<u16> = name.encode_utf16().chain([0]).collect();
    let mut val = 0_u32;
    let mut reg_type = 0_u32;
    let mut size = mem::size_of::<u32>() as u32;
    // SAFETY: pointers are valid stack storage.
    let rc = unsafe {
        RegQueryValueExW(
            hkey,
            wide_name.as_ptr(),
            ptr::null(),
            &mut reg_type,
            (&raw mut val).cast(),
            &mut size,
        )
    };
    if rc == 0 && reg_type == REG_DWORD {
        Some(val)
    } else {
        None
    }
}

pub fn build_autostart_command_line(exe: &Path) -> String {
    format!("\"{}\" --minimized", exe.display())
}

fn remove_legacy_run_autostart() -> Result<(), String> {
    let subkey: Vec<u16> = RUN_SUBKEY.encode_utf16().chain([0]).collect();
    let val_name: Vec<u16> = RUN_VALUE_NAME.encode_utf16().chain([0]).collect();
    let mut hkey: HKEY = ptr::null_mut();
    // SAFETY: valid HKCU path.
    let rc = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_WRITE, &mut hkey) };
    if rc != 0 {
        return Err(format!("RegOpenKeyExW failed ({rc})"));
    }
    // SAFETY: val_name is NUL-terminated.
    let status = unsafe { RegDeleteValueW(hkey, val_name.as_ptr()) };
    // SAFETY: valid hkey.
    unsafe {
        RegCloseKey(hkey);
    }
    if status == 0 || status == 2 {
        Ok(())
    } else {
        Err(format!("RegDeleteValueW failed ({status})"))
    }
}

fn decode_task_xml_bytes(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xFF, 0xFE]) {
        let u16s: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        return String::from_utf16_lossy(&u16s);
    }
    if bytes.len() >= 4 && bytes[1] == 0 && bytes[3] == 0 {
        let u16s: Vec<u16> = bytes
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        return String::from_utf16_lossy(&u16s);
    }
    String::from_utf8_lossy(bytes).into_owned()
}

pub fn task_xml_matches_autostart(xml: &str, expected_exe: &Path) -> bool {
    let low_xml = xml.to_ascii_lowercase();
    let low_exe = expected_exe.to_string_lossy().to_ascii_lowercase();
    low_xml.contains("<runlevel>highestavailable</runlevel>")
        && low_xml.contains(&low_exe)
        && low_xml.contains("--minimized")
}

fn is_scheduled_autostart_up_to_date(expected_exe: &Path) -> bool {
    let Ok(out) = Command::new("schtasks.exe")
        .args(["/Query", "/TN", AUTOSTART_TASK_NAME, "/XML"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .output()
    else {
        return false;
    };
    if !out.status.success() {
        return false;
    }
    let xml = decode_task_xml_bytes(&out.stdout);
    task_xml_matches_autostart(&xml, expected_exe)
}

fn set_scheduled_autostart(enabled: bool) -> Result<(), String> {
    if enabled {
        let exe = env::current_exe().map_err(|e| e.to_string())?;
        if is_scheduled_autostart_up_to_date(&exe) {
            return Ok(());
        }
        let tr = build_autostart_command_line(&exe);
        let out = Command::new("schtasks.exe")
            .args([
                "/Create",
                "/F",
                "/TN",
                AUTOSTART_TASK_NAME,
                "/SC",
                "ONLOGON",
                "/RL",
                "HIGHEST",
                "/TR",
                &tr,
            ])
            .stdin(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| format!("Failed to invoke schtasks: {e}"))?;
        if !out.status.success() {
            let err = decode_task_xml_bytes(&out.stderr);
            let msg = err.trim();
            return Err(if msg.is_empty() {
                format!("schtasks /Create failed ({})", out.status)
            } else {
                format!("schtasks /Create failed: {msg}")
            });
        }
        Ok(())
    } else {
        let _ = Command::new("schtasks.exe")
            .args(["/Delete", "/TN", AUTOSTART_TASK_NAME, "/F"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .status();
        Ok(())
    }
}

pub fn set_autostart(enabled: bool) -> Result<(), String> {
    if is_current_process_elevated() {
        // Elevated apps (requireAdministrator) are skipped by HKCU\...\Run on Windows logon;
        // use Task Scheduler /RL HIGHEST and migrate away any stale Run key entry.
        let _ = remove_legacy_run_autostart();
        return set_scheduled_autostart(enabled);
    }

    if !enabled {
        return remove_legacy_run_autostart();
    }

    let subkey: Vec<u16> = RUN_SUBKEY.encode_utf16().chain([0]).collect();
    let val_name: Vec<u16> = RUN_VALUE_NAME.encode_utf16().chain([0]).collect();
    let mut hkey: HKEY = ptr::null_mut();
    // SAFETY: valid HKCU path.
    let rc = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_WRITE, &mut hkey) };
    if rc != 0 {
        return Err(format!("RegOpenKeyExW failed ({rc})"));
    }

    let result = {
        let exe = env::current_exe().map_err(|e| e.to_string())?;
        let cmd = build_autostart_command_line(&exe);
        let wide_val: Vec<u16> = cmd.encode_utf16().chain([0]).collect();
        let byte_len = (wide_val.len() * 2) as u32;
        // SAFETY: wide_val is NUL-terminated UTF-16 buffer matching byte_len.
        let status = unsafe {
            RegSetValueExW(
                hkey,
                val_name.as_ptr(),
                0,
                REG_SZ,
                wide_val.as_ptr().cast(),
                byte_len,
            )
        };
        if status == 0 {
            Ok(())
        } else {
            Err(format!("RegSetValueExW failed ({status})"))
        }
    };

    // SAFETY: valid hkey.
    unsafe {
        RegCloseKey(hkey);
    }
    result
}

/// Strictly validates URL scheme (`tg://`, `https://`, `http://`) before delegating to ShellExecuteW.
pub fn open_validated_uri(uri: &str) -> Result<(), String> {
    let trimmed = uri.trim();
    let lower = trimmed.to_ascii_lowercase();
    if !(lower.starts_with("https://")
        || lower.starts_with("http://")
        || lower.starts_with("tg://"))
    {
        return Err(format!("Blocked unsupported URI scheme: {trimmed}"));
    }
    if trimmed.contains('\0') {
        return Err("Invalid NUL byte in URI".to_owned());
    }
    let _com = ComAptGuard::enter();
    // SAFETY: permit launched shell handler / Telegram window to take foreground cleanly.
    unsafe {
        AllowSetForegroundWindow(ASFW_ANY);
    }
    let verb: Vec<u16> = "open\0".encode_utf16().collect();
    let target: Vec<u16> = trimmed.encode_utf16().chain([0]).collect();
    // SAFETY: verb and target are NUL-terminated UTF-16 strings.
    let res = unsafe {
        ShellExecuteW(
            ptr::null_mut(),
            verb.as_ptr(),
            target.as_ptr(),
            ptr::null(),
            ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    if (res as usize) <= 32 {
        return Err(format!(
            "Failed to open link (ShellExecuteW={}): {}",
            res as usize,
            io::Error::last_os_error()
        ));
    }
    Ok(())
}

const KNOWN_TG_PROCESS_EXES: &[&str] = &[
    "telegram.exe",
    "ayugram.exe",
    "velogram.exe",
    "kotatogram.exe",
    "64gram.exe",
    "materialgram.exe",
    "exteragram.exe",
    "unigram.exe",
];

const KNOWN_TG_PROGIDS: &[&str] = &[
    "tdesktop.tg",
    "ayugram.tg",
    "velogram.tg",
    "kotatogram.tg",
    "64gram.tg",
    "materialgram.tg",
    "exteragram.tg",
    "unigram.tg",
    "Telegram.Desktop.tg",
];

fn expand_windows_env_vars(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        if let Some(end) = after.find('%') {
            let var_name = &after[..end];
            if !var_name.is_empty() {
                if let Some((_, val)) =
                    env::vars().find(|(k, _)| k.eq_ignore_ascii_case(var_name))
                {
                    out.push_str(&val);
                    rest = &after[end + 1..];
                    continue;
                }
            }
            out.push('%');
            out.push_str(var_name);
            out.push('%');
            rest = &after[end + 1..];
        } else {
            out.push_str(&rest[start..]);
            return out;
        }
    }
    out.push_str(rest);
    out
}

pub fn extract_executable_path_from_command(command_line: &str) -> Option<String> {
    let expanded = expand_windows_env_vars(command_line.trim());
    let trimmed = expanded.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(after_quote) = trimmed.strip_prefix('"') {
        if let Some(end_quote) = after_quote.find('"') {
            let candidate = after_quote[..end_quote].trim();
            if !candidate.is_empty() {
                return Some(candidate.to_owned());
            }
        }
    }
    let lower = trimmed.to_ascii_lowercase();
    if let Some(idx) = lower.find(".exe") {
        let slice = trimmed[..idx + 4].trim();
        if !slice.is_empty() {
            return Some(slice.to_owned());
        }
    }
    let first = trimmed.split_whitespace().next().unwrap_or("");
    if first.is_empty() {
        None
    } else {
        Some(first.to_owned())
    }
}

pub fn convert_tg_to_web_fallback(tg_url: &str) -> Option<String> {
    let trimmed = tg_url.trim();
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("tg://proxy?") {
        Some(format!("https://t.me/proxy?{}", &trimmed["tg://proxy?".len()..]))
    } else if lower.starts_with("tg://socks?") {
        Some(format!("https://t.me/socks?{}", &trimmed["tg://socks?".len()..]))
    } else {
        None
    }
}

struct RunningTgClient {
    path: PathBuf,
    elevated: bool,
}

fn is_handle_elevated(hproc: HANDLE) -> Option<bool> {
    if hproc.is_null() {
        return None;
    }
    let mut tok: HANDLE = ptr::null_mut();
    // SAFETY: valid process handle passed to OpenProcessToken; tok closed before returning.
    if unsafe { OpenProcessToken(hproc, TOKEN_QUERY, &raw mut tok) } == 0 || tok.is_null() {
        return None;
    }
    let mut elev = TOKEN_ELEVATION { TokenIsElevated: 0 };
    let mut ret_len = 0_u32;
    let ok = unsafe {
        GetTokenInformation(
            tok,
            TokenElevation,
            (&raw mut elev).cast(),
            mem::size_of::<TOKEN_ELEVATION>() as u32,
            &raw mut ret_len,
        )
    };
    unsafe {
        CloseHandle(tok);
    }
    if ok == 0 {
        None
    } else {
        Some(elev.TokenIsElevated != 0)
    }
}

fn is_current_process_elevated() -> bool {
    // SAFETY: GetCurrentProcess returns a pseudo-handle that requires no closing.
    is_handle_elevated(unsafe { GetCurrentProcess() }).unwrap_or(false)
}

pub fn should_elevate_tg_launch(target_elevated: bool, self_elevated: bool) -> bool {
    target_elevated && !self_elevated
}

pub fn validate_tg_deep_link(raw: &str) -> Result<&str, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.chars().any(|c| c.is_control() || c.is_whitespace() || c == '"' || c == '\'')
        || !trimmed.to_ascii_lowercase().starts_with("tg://")
    {
        return Err("Invalid tg:// deep link".to_owned());
    }
    Ok(trimmed)
}

fn query_process_image_and_elevation(pid: u32) -> Option<(PathBuf, bool)> {
    if pid == 0 {
        return None;
    }
    // SAFETY: valid PID passed to OpenProcess with limited query flag; handle always closed.
    let hproc = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if hproc.is_null() {
        return None;
    }
    let mut buf = vec![0_u16; 1024];
    let mut len = buf.len() as u32;
    let ok = unsafe { QueryFullProcessImageNameW(hproc, 0, buf.as_mut_ptr(), &raw mut len) };
    let elevated = is_handle_elevated(hproc).unwrap_or(false);
    unsafe {
        CloseHandle(hproc);
    }
    if ok == 0 || len == 0 {
        return None;
    }
    Some((
        PathBuf::from(String::from_utf16_lossy(&buf[..len as usize])),
        elevated,
    ))
}

fn enumerate_running_tg_executables() -> (Vec<RunningTgClient>, HashSet<String>) {
    let mut out = Vec::new();
    let mut fallback_names = HashSet::new();
    let mut seen = HashSet::new();
    // SAFETY: CreateToolhelp32Snapshot process snapshot closed before returning.
    let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snap == INVALID_HANDLE_VALUE || snap.is_null() {
        return (out, fallback_names);
    }
    let mut pe: PROCESSENTRY32W = unsafe { mem::zeroed() };
    pe.dwSize = mem::size_of::<PROCESSENTRY32W>() as u32;

    if unsafe { Process32FirstW(snap, &raw mut pe) } != 0 {
        loop {
            let end = pe.szExeFile.iter().position(|&c| c == 0).unwrap_or(pe.szExeFile.len());
            let exe_name = String::from_utf16_lossy(&pe.szExeFile[..end]).to_ascii_lowercase();
            if KNOWN_TG_PROCESS_EXES.iter().any(|k| *k == exe_name) {
                if let Some((full, elevated)) = query_process_image_and_elevation(pe.th32ProcessID) {
                    let low = full.to_string_lossy().to_ascii_lowercase();
                    if full.is_file() && !low.contains(r"\windowsapps\") {
                        if seen.insert(low) {
                            out.push(RunningTgClient { path: full, elevated });
                        }
                    }
                } else {
                    // Elevated or protected process path could not be queried from unelevated helper.
                    fallback_names.insert(exe_name);
                }
            }
            if unsafe { Process32NextW(snap, &raw mut pe) } == 0 {
                break;
            }
        }
    }

    unsafe {
        CloseHandle(snap);
    }
    (out, fallback_names)
}

fn read_registry_string(root: HKEY, subkey: &str, value_name: Option<&str>) -> Option<String> {
    let sub_w: Vec<u16> = subkey.encode_utf16().chain([0]).collect();
    let val_w: Option<Vec<u16>> = value_name.map(|v| v.encode_utf16().chain([0]).collect());
    let val_ptr = val_w.as_ref().map_or(ptr::null(), |v| v.as_ptr());
    let mut hkey: HKEY = ptr::null_mut();
    // SAFETY: NUL-terminated subkey passed to RegOpenKeyExW; closed before return.
    if unsafe { RegOpenKeyExW(root, sub_w.as_ptr(), 0, KEY_READ, &mut hkey) } != 0 {
        return None;
    }
    let mut reg_type = 0_u32;
    let mut byte_len = 0_u32;
    let rc_size = unsafe {
        RegQueryValueExW(
            hkey,
            val_ptr,
            ptr::null(),
            &raw mut reg_type,
            ptr::null_mut(),
            &raw mut byte_len,
        )
    };
    if rc_size != 0 || byte_len == 0 || (reg_type != REG_SZ && reg_type != REG_EXPAND_SZ) {
        unsafe { RegCloseKey(hkey) };
        return None;
    }
    let mut buf = vec![0_u16; (byte_len as usize / 2) + 2];
    let mut read_len = (buf.len() * 2) as u32;
    let rc_data = unsafe {
        RegQueryValueExW(
            hkey,
            val_ptr,
            ptr::null(),
            &raw mut reg_type,
            buf.as_mut_ptr().cast(),
            &raw mut read_len,
        )
    };
    unsafe { RegCloseKey(hkey) };
    if rc_data != 0 {
        return None;
    }
    let u16_len = (read_len as usize / 2).min(buf.len());
    let end = buf[..u16_len].iter().position(|&c| c == 0).unwrap_or(u16_len);
    Some(String::from_utf16_lossy(&buf[..end]))
}

fn read_registry_default_string(root: HKEY, subkey: &str) -> Option<String> {
    read_registry_string(root, subkey, None)
}

pub fn resolve_tg_handler_health(
    user_choice_prog_id: Option<&str>,
    prog_id_cmd: Option<&str>,
    default_tg_cmd: Option<&str>,
    file_exists: impl Fn(&Path) -> bool,
) -> bool {
    if let Some(pid) = user_choice_prog_id.map(str::trim).filter(|s| !s.is_empty()) {
        if pid.to_ascii_lowercase().starts_with("appx") {
            return true;
        }
        return prog_id_cmd
            .and_then(extract_executable_path_from_command)
            .is_some_and(|p| file_exists(Path::new(&p)));
    }
    default_tg_cmd
        .and_then(extract_executable_path_from_command)
        .is_some_and(|p| file_exists(Path::new(&p)))
}

fn is_os_tg_protocol_handler_healthy() -> bool {
    let user_choice = read_registry_string(
        HKEY_CURRENT_USER,
        r"Software\Microsoft\Windows\Shell\Associations\UrlAssociations\tg\UserChoice",
        Some("ProgId"),
    );
    let prog_id_cmd = user_choice.as_deref().and_then(|pid| {
        let sub = format!(r"Software\Classes\{}\shell\open\command", pid.trim());
        read_registry_default_string(HKEY_CURRENT_USER, &sub)
            .or_else(|| read_registry_default_string(HKEY_LOCAL_MACHINE, &sub))
    });
    let default_cmd = read_registry_default_string(
        HKEY_CURRENT_USER,
        r"Software\Classes\tg\shell\open\command",
    )
    .or_else(|| {
        read_registry_default_string(HKEY_LOCAL_MACHINE, r"Software\Classes\tg\shell\open\command")
    });
    resolve_tg_handler_health(
        user_choice.as_deref(),
        prog_id_cmd.as_deref(),
        default_cmd.as_deref(),
        |p| p.is_file(),
    )
}

fn enumerate_registry_tg_executables() -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut keys = vec![r"Software\Classes\tg\shell\open\command".to_owned()];
    for prog_id in KNOWN_TG_PROGIDS {
        keys.push(format!(r"Software\Classes\{prog_id}\shell\open\command"));
    }
    for sub in &keys {
        for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
            if let Some(cmd) = read_registry_default_string(root, sub) {
                if let Some(exe_str) = extract_executable_path_from_command(&cmd) {
                    let p = PathBuf::from(&exe_str);
                    let low = exe_str.to_ascii_lowercase();
                    if p.is_file() && !low.contains(r"\windowsapps\") && seen.insert(low) {
                        out.push(p);
                    }
                }
            }
        }
    }
    out
}

fn enumerate_standard_tg_executables() -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let env_roots = [
        env::var_os("APPDATA").map(PathBuf::from),
        env::var_os("LOCALAPPDATA").map(PathBuf::from),
        env::var_os("ProgramFiles").map(PathBuf::from),
        env::var_os("ProgramFiles(x86)").map(PathBuf::from),
    ];
    let rels = [
        ("Telegram Desktop", "Telegram.exe"),
        ("AyuGram Desktop", "AyuGram.exe"),
        ("Velogram Desktop", "Velogram.exe"),
        ("Kotatogram Desktop", "Kotatogram.exe"),
        ("64Gram Desktop", "Telegram.exe"),
        ("MaterialGram Desktop", "MaterialGram.exe"),
        ("exteraGram Desktop", "exteraGram.exe"),
    ];
    for root in env_roots.into_iter().flatten() {
        for (dir, exe) in rels {
            let p = root.join(dir).join(exe);
            let low = p.to_string_lossy().to_ascii_lowercase();
            if p.is_file() && seen.insert(low) {
                out.push(p);
            }
        }
    }
    out
}

fn try_launch_client_exe(exe: &Path, tg_url: &str) -> bool {
    // SAFETY: allow the launched Telegram instance to raise its confirmation dialog cleanly.
    unsafe {
        AllowSetForegroundWindow(ASFW_ANY);
    }
    let mut cmd = Command::new(exe);
    if let Some(dir) = exe.parent() {
        cmd.current_dir(dir);
    }
    cmd.args(["--", tg_url]).spawn().is_ok()
}

fn try_launch_client_exe_elevated(exe: &Path, tg_url: &str) -> Result<(), String> {
    let _com = ComAptGuard::enter();
    unsafe {
        AllowSetForegroundWindow(ASFW_ANY);
    }
    let verb_w: Vec<u16> = "runas\0".encode_utf16().collect();
    let file_w: Vec<u16> = exe.to_string_lossy().encode_utf16().chain([0]).collect();
    let params = format!("-- \"{tg_url}\"");
    let params_w: Vec<u16> = params.encode_utf16().chain([0]).collect();
    let dir_w: Option<Vec<u16>> = exe
        .parent()
        .map(|d| d.to_string_lossy().encode_utf16().chain([0]).collect());

    let mut sei: SHELLEXECUTEINFOW = unsafe { mem::zeroed() };
    sei.cbSize = mem::size_of::<SHELLEXECUTEINFOW>() as u32;
    sei.lpVerb = verb_w.as_ptr();
    sei.lpFile = file_w.as_ptr();
    sei.lpParameters = params_w.as_ptr();
    sei.lpDirectory = dir_w.as_ref().map_or(ptr::null(), |d| d.as_ptr());
    sei.nShow = SW_SHOWNORMAL;

    // SAFETY: wide buffers live through ShellExecuteExW synchronous handoff.
    let ok = unsafe { ShellExecuteExW(&raw mut sei) };
    if ok == 0 {
        let err = unsafe { GetLastError() };
        if err == 1223 {
            return Err("TG_ELEVATED_UAC_CANCELLED".to_owned());
        }
        return Err(format!(
            "Elevated Telegram launch failed ({err}): {}",
            io::Error::from_raw_os_error(err as i32)
        ));
    }
    Ok(())
}

/// 5-stage Telegram deep-link launcher matching ZapretMirrlyGUI:
/// 1) running desktop client (-- tg://, zero-UAC when elevated via manifest; `runas` fallback when Medium IL),
/// 2) verified OS tg:// protocol handler (UWP/AppX or existing UserChoice target),
/// 3) registry classes/ProgIds, 4) standard desktop folders, 5) https://t.me web fallback.
pub fn open_telegram_deep_link(tg_url: &str) -> Result<String, String> {
    let trimmed = validate_tg_deep_link(tg_url)?;
    let _com = ComAptGuard::enter();
    let self_elevated = is_current_process_elevated();
    let mut uac_cancelled = false;

    let (running_direct, running_basenames) = enumerate_running_tg_executables();
    for client in running_direct {
        let name = client
            .path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("client");
        if should_elevate_tg_launch(client.elevated, self_elevated) {
            match try_launch_client_exe_elevated(&client.path, trimmed) {
                Ok(()) => return Ok(format!("running-elevated:{name}")),
                Err(err) if err == "TG_ELEVATED_UAC_CANCELLED" => {
                    uac_cancelled = true;
                    continue;
                }
                Err(_) => continue,
            }
        }
        if try_launch_client_exe(&client.path, trimmed) {
            return Ok(format!("running:{name}"));
        }
    }

    let reg_exes = enumerate_registry_tg_executables();
    let std_exes = enumerate_standard_tg_executables();
    if !running_basenames.is_empty() {
        for exe in reg_exes.iter().chain(std_exes.iter()) {
            let fname = exe
                .file_name()
                .and_then(|s| s.to_str())
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_default();
            if running_basenames.contains(&fname) {
                if !self_elevated {
                    match try_launch_client_exe_elevated(exe, trimmed) {
                        Ok(()) => return Ok(format!("running-matched-elevated:{fname}")),
                        Err(err) if err == "TG_ELEVATED_UAC_CANCELLED" => {
                            uac_cancelled = true;
                            continue;
                        }
                        Err(_) => {}
                    }
                }
                if try_launch_client_exe(exe, trimmed) {
                    return Ok(format!("running-matched:{fname}"));
                }
            }
        }
    }

    if uac_cancelled {
        return Err("TG_ELEVATED_UAC_CANCELLED".to_owned());
    }

    if is_os_tg_protocol_handler_healthy() && open_validated_uri(trimmed).is_ok() {
        return Ok("protocol:tg".to_owned());
    }

    for exe in &reg_exes {
        if try_launch_client_exe(exe, trimmed) {
            return Ok(format!(
                "registry:{}",
                exe.file_name().and_then(|s| s.to_str()).unwrap_or("client")
            ));
        }
    }

    for exe in &std_exes {
        if try_launch_client_exe(exe, trimmed) {
            return Ok(format!(
                "standard:{}",
                exe.file_name().and_then(|s| s.to_str()).unwrap_or("client")
            ));
        }
    }

    if let Some(web_url) = convert_tg_to_web_fallback(trimmed) {
        if open_validated_uri(&web_url).is_ok() {
            return Ok("web:t.me".to_owned());
        }
    }

    Err("Telegram client not found and tg:// handler unavailable".to_owned())
}

pub fn open_folder(path: &Path) -> Result<(), String> {
    let canonical = path.to_string_lossy();
    let verb: Vec<u16> = "open\0".encode_utf16().collect();
    let target: Vec<u16> = canonical.encode_utf16().chain([0]).collect();
    // SAFETY: strings live for ShellExecuteW.
    let res = unsafe {
        ShellExecuteW(
            ptr::null_mut(),
            verb.as_ptr(),
            target.as_ptr(),
            ptr::null(),
            ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    if (res as usize) <= 32 {
        return Err(io::Error::last_os_error().to_string());
    }
    Ok(())
}

pub fn copy_to_clipboard(text: &str) -> Result<(), String> {
    const CF_UNICODETEXT: u32 = 13;
    let wide: Vec<u16> = text.encode_utf16().chain([0]).collect();
    let byte_len = wide.len() * 2;
    // SAFETY: Win32 clipboard sequence allocates GMEM_MOVEABLE global block handed to OS on success.
    unsafe {
        if OpenClipboard(ptr::null_mut()) == 0 {
            return Err(io::Error::last_os_error().to_string());
        }
        EmptyClipboard();
        let hmem = GlobalAlloc(GMEM_MOVEABLE, byte_len);
        if hmem.is_null() {
            CloseClipboard();
            return Err("GlobalAlloc failed".to_owned());
        }
        let ptr_lock = GlobalLock(hmem).cast::<u16>();
        if ptr_lock.is_null() {
            GlobalFree(hmem);
            CloseClipboard();
            return Err("GlobalLock failed".to_owned());
        }
        ptr::copy_nonoverlapping(wide.as_ptr(), ptr_lock, wide.len());
        GlobalUnlock(hmem);
        if SetClipboardData(CF_UNICODETEXT, hmem).is_null() {
            GlobalFree(hmem);
            CloseClipboard();
            return Err(io::Error::last_os_error().to_string());
        }
        CloseClipboard();
    }
    Ok(())
}

pub fn pick_file_dialog(title: &str, filter_pairs: &str) -> Option<PathBuf> {
    // filter_pairs e.g. "Media\0*.png;*.jpg;*.jpeg;*.webp;*.mp4;*.webm\0\0"
    let mut filter_w: Vec<u16> = filter_pairs.encode_utf16().collect();
    if !filter_w.ends_with(&[0, 0]) {
        filter_w.push(0);
        filter_w.push(0);
    }
    let title_w: Vec<u16> = title.encode_utf16().chain([0]).collect();
    let mut file_buf = vec![0_u16; 1024];
    let mut ofn = OPENFILENAMEW {
        lStructSize: mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: ptr::null_mut(),
        hInstance: ptr::null_mut(),
        lpstrFilter: filter_w.as_ptr(),
        lpstrCustomFilter: ptr::null_mut(),
        nMaxCustFilter: 0,
        nFilterIndex: 1,
        lpstrFile: file_buf.as_mut_ptr(),
        nMaxFile: file_buf.len() as u32,
        lpstrFileTitle: ptr::null_mut(),
        nMaxFileTitle: 0,
        lpstrInitialDir: ptr::null(),
        lpstrTitle: title_w.as_ptr(),
        Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
        nFileOffset: 0,
        nFileExtension: 0,
        lpstrDefExt: ptr::null(),
        lCustData: 0,
        lpfnHook: None,
        lpTemplateName: ptr::null(),
        pvReserved: ptr::null_mut(),
        dwReserved: 0,
        FlagsEx: 0,
    };
    // SAFETY: buffers remain live during GetOpenFileNameW.
    let ok = unsafe { GetOpenFileNameW(&raw mut ofn) };
    if ok == 0 {
        return None;
    }
    let end = file_buf.iter().position(|&c| c == 0).unwrap_or(file_buf.len());
    let s = String::from_utf16_lossy(&file_buf[..end]);
    if s.is_empty() {
        None
    } else {
        Some(PathBuf::from(s))
    }
}

#[allow(dead_code)]
fn _unused_lparam() -> LPARAM {
    0
}

pub fn run_self_elevated_and_wait(args: &str) -> Result<(), String> {
    let exe = env::current_exe().map_err(|e| format!("current_exe failed: {e}"))?;
    let verb_w: Vec<u16> = "runas\0".encode_utf16().collect();
    let file_w: Vec<u16> = exe.to_string_lossy().encode_utf16().chain([0]).collect();
    let args_w: Vec<u16> = args.encode_utf16().chain([0]).collect();
    let mut sei: SHELLEXECUTEINFOW = unsafe { mem::zeroed() };
    sei.cbSize = mem::size_of::<SHELLEXECUTEINFOW>() as u32;
    sei.fMask = SEE_MASK_NOCLOSEPROCESS;
    sei.lpVerb = verb_w.as_ptr();
    sei.lpFile = file_w.as_ptr();
    sei.lpParameters = args_w.as_ptr();
    sei.nShow = SW_HIDE;

    // SAFETY: wide buffers stay pinned until ShellExecuteExW completes.
    let ok = unsafe { ShellExecuteExW(&raw mut sei) };
    if ok == 0 {
        let err = unsafe { GetLastError() };
        if err == 1223 {
            return Err("UAC_CANCELLED".to_owned());
        }
        return Err(format!(
            "ShellExecuteExW runas failed ({err}): {}",
            io::Error::from_raw_os_error(err as i32)
        ));
    }

    if !sei.hProcess.is_null() {
        // SAFETY: wait cleanly up to 30 seconds for the elevated one-shot helper process.
        unsafe {
            WaitForSingleObject(sei.hProcess, 30_000);
            let mut exit_code = 1_u32;
            let got = GetExitCodeProcess(sei.hProcess, &raw mut exit_code);
            CloseHandle(sei.hProcess);
            if got == 0 || exit_code != 0 {
                return Err(format!("Elevated helper exited with code {exit_code}"));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{
        KNOWN_TG_PROCESS_EXES, clamp_tray_popup_to_work_area, convert_tg_to_web_fallback,
        extract_executable_path_from_command, resolve_tg_handler_health, should_elevate_tg_launch,
        task_xml_matches_autostart, validate_tg_deep_link,
    };

    #[test]
    fn clamp_tray_popup_coords_stays_inside_work_area() {
        // Bottom-right taskbar overflow gets clamped cleanly inside work area
        let (x1, y1) = clamp_tray_popup_to_work_area(1905, 1055, 300, 380, 0, 0, 1920, 1032);
        assert_eq!(x1, 1920 - 300 - 8);
        assert_eq!(y1, 1032 - 380 - 8);

        // Top taskbar stays pinned below top work boundary
        let (x2, y2) = clamp_tray_popup_to_work_area(120, 12, 232, 320, 0, 48, 1920, 1080);
        assert_eq!(x2, 8);
        assert_eq!(y2, 56);
    }

    #[test]
    fn extract_executable_path_handles_quoted_and_unquoted_commands() {
        assert_eq!(
            extract_executable_path_from_command(r#""C:\Program Files\AyuGram\AyuGram.exe" -- "%1""#)
                .as_deref(),
            Some(r"C:\Program Files\AyuGram\AyuGram.exe")
        );
        assert_eq!(
            extract_executable_path_from_command(r"D:\Portable\Telegram.exe -workdir D:\Data -- %1")
                .as_deref(),
            Some(r"D:\Portable\Telegram.exe")
        );
        if let Ok(appdata) = std::env::var("APPDATA") {
            let expanded = extract_executable_path_from_command(
                r#""%APPDATA%\Telegram Desktop\Telegram.exe" -- "%1""#,
            );
            assert_eq!(
                expanded.as_deref(),
                Some(format!(r"{appdata}\Telegram Desktop\Telegram.exe").as_str())
            );
        }
    }

    #[test]
    fn convert_tg_to_web_fallback_maps_proxy_and_socks() {
        assert_eq!(
            convert_tg_to_web_fallback("tg://proxy?server=127.0.0.1&port=10443&secret=ee00")
                .as_deref(),
            Some("https://t.me/proxy?server=127.0.0.1&port=10443&secret=ee00")
        );
        assert_eq!(
            convert_tg_to_web_fallback("tg://socks?server=127.0.0.1&port=10888").as_deref(),
            Some("https://t.me/socks?server=127.0.0.1&port=10888")
        );
        assert_eq!(convert_tg_to_web_fallback("https://t.me/WhyOKyHb"), None);
    }

    #[test]
    fn resolve_tg_handler_health_rejects_broken_user_choice_and_allows_appx() {
        use std::path::Path;
        // Broken UserChoice (e.g. velogram.tg -> deleted Velogram.exe) MUST return false even if tg key is healthy
        assert!(!resolve_tg_handler_health(
            Some("velogram.tg"),
            Some(r#""C:\Missing\Velogram.exe" -- "%1""#),
            Some(r#""C:\Existing\Telegram.exe" -- "%1""#),
            |p| p == Path::new(r"C:\Existing\Telegram.exe"),
        ));

        // Healthy UserChoice pointing to existing client returns true
        assert!(resolve_tg_handler_health(
            Some("tdesktop.tg"),
            Some(r#""C:\Existing\Telegram.exe" -- "%1""#),
            None,
            |p| p == Path::new(r"C:\Existing\Telegram.exe"),
        ));

        // Microsoft Store UWP AppX handler delegates cleanly to ShellExecuteW
        assert!(resolve_tg_handler_health(
            Some("AppX12345abcde"),
            None,
            None,
            |_| false,
        ));
    }

    #[test]
    fn should_elevate_tg_launch_only_when_target_high_and_self_medium() {
        assert!(should_elevate_tg_launch(true, false));
        assert!(!should_elevate_tg_launch(false, false));
        assert!(!should_elevate_tg_launch(true, true));
        assert!(!should_elevate_tg_launch(false, true));
    }

    #[test]
    fn validate_tg_deep_link_rejects_quotes_whitespace_and_non_tg() {
        assert_eq!(
            validate_tg_deep_link("tg://socks?server=127.0.0.1&port=10888").unwrap(),
            "tg://socks?server=127.0.0.1&port=10888"
        );
        assert!(validate_tg_deep_link(r#"tg://proxy?a="1""#).is_err());
        assert!(validate_tg_deep_link("tg://proxy?a=1 2").is_err());
        assert!(validate_tg_deep_link("https://t.me/WhyOKyHb").is_err());
    }

    #[test]
    fn known_tg_processes_include_unigram_and_autostart_xml_verifies_highest_runlevel() {
        assert!(KNOWN_TG_PROCESS_EXES.contains(&"unigram.exe"));
        assert!(KNOWN_TG_PROCESS_EXES.contains(&"telegram.exe"));
        let xml = r#"<Task><Principals><Principal><RunLevel>HighestAvailable</RunLevel></Principal></Principals><Actions><Exec><Command>"C:\Program Files\Mirrly Proxy\mirrly-proxy.exe"</Command><Arguments>--minimized</Arguments></Exec></Actions></Task>"#;
        assert!(task_xml_matches_autostart(
            xml,
            Path::new(r"C:\Program Files\Mirrly Proxy\mirrly-proxy.exe")
        ));
        assert!(!task_xml_matches_autostart(
            &xml.replace("HighestAvailable", "LeastPrivilege"),
            Path::new(r"C:\Program Files\Mirrly Proxy\mirrly-proxy.exe")
        ));
    }
}
