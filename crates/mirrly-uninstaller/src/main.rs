#![windows_subsystem = "windows"]

mod install_guard;

use std::{
    env, fs, mem,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    ptr,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering},
    },
    thread,
    time::Duration,
};

use windows_sys::Win32::{
    Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM},
    Graphics::{
        Dwm::DwmSetWindowAttribute,
        Gdi::{
            BeginPaint, CreateFontW, CreatePen, CreateSolidBrush, DeleteObject, DrawTextW,
            DT_CENTER, DT_LEFT, DT_SINGLELINE, DT_VCENTER, EndPaint, FillRect, GetStockObject,
            HFONT, HDC, InvalidateRect, LineTo, MoveToEx, NULL_BRUSH, PAINTSTRUCT, PS_SOLID,
            Rectangle, RoundRect, SelectObject, SetBkColor, SetBkMode, SetTextColor, TRANSPARENT,
        },
    },
    Security::{AllocateAndInitializeSid, CheckTokenMembership, FreeSid, SID_IDENTIFIER_AUTHORITY},
    System::{
        LibraryLoader::GetModuleHandleW,
        Registry::{
            HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WRITE, REG_SZ,
            RegCloseKey, RegDeleteKeyW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW,
        },
        Services::{
            CloseServiceHandle, ControlService, DeleteService, OpenSCManagerW, OpenServiceW,
            QueryServiceStatusEx, SC_MANAGER_ALL_ACCESS, SC_STATUS_PROCESS_INFO,
            SERVICE_ALL_ACCESS, SERVICE_CONTROL_STOP, SERVICE_STATUS, SERVICE_STATUS_PROCESS,
            SERVICE_STOPPED,
        },
    },
    UI::{
        Controls::{DRAWITEMSTRUCT, ODS_DISABLED, ODS_FOCUS, ODS_SELECTED},
        HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, SetProcessDpiAwarenessContext},
        Input::KeyboardAndMouse::{EnableWindow, GetFocus, SetFocus, VK_ESCAPE},
        Shell::ShellExecuteW,
        WindowsAndMessaging::{
            BS_AUTOCHECKBOX, BS_OWNERDRAW, CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW,
            DestroyWindow, DispatchMessageW, GetClientRect, GetMessageW, GetSystemMetrics,
            HTCAPTION, HTCLIENT, IDC_ARROW, IsDialogMessageW, LoadCursorW, MSG, PostMessageW,
            PostQuitMessage, RegisterClassExW, SM_CXSCREEN, SM_CYSCREEN, SW_SHOW,
            SW_SHOWNORMAL, SendMessageW, SetWindowTextW, ShowWindow, TranslateMessage, WM_CLOSE,
            WM_COMMAND, WM_CTLCOLORBTN, WM_CTLCOLORSTATIC, WM_DESTROY, WM_DRAWITEM,
            WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_NCHITTEST, WM_PAINT, WM_SETFONT,
            WM_USER, WNDCLASSEXW, WS_CHILD, WS_CLIPCHILDREN, WS_POPUP, WS_TABSTOP, WS_VISIBLE,
        },
    },
};

#[link(name = "user32")]
unsafe extern "system" {
    fn NotifyWinEvent(event: u32, hwnd: HWND, id_object: i32, id_child: i32);
}

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const WM_APP_UPDATE: u32 = WM_USER + 1;
const SERVICE_NAME: &str = "MirrlyVpnService";
const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\MirrlyTgProxy";
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
const DWMWCP_ROUND: u32 = 2;

const IDC_U_DIR: usize = 201;
const IDC_U_CHECK: usize = 202;
const IDC_U_STATUS: usize = 203;
const IDC_U_ACTION: usize = 204;
const IDC_U_CLOSE: usize = 205;

const BM_GETCHECK_MSG: u32 = 0x00F0;
const BM_SETCHECK_MSG: u32 = 0x00F1;
const BM_CLICK_MSG: u32 = 0x00F5;
const BST_CHECKED_VAL: usize = 1;
const BN_CLICKED_CODE: u16 = 0;
const DM_GETDEFID_MSG: u32 = 0x0400;
const DC_HASDEFID_VAL: usize = 0x534B;
const EVENT_OBJECT_NAMECHANGE_VAL: u32 = 0x800C;
const OBJID_CLIENT_VAL: i32 = -4;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn is_elevated() -> bool {
    let mut nt_auth = SID_IDENTIFIER_AUTHORITY {
        Value: [0, 0, 0, 0, 0, 5],
    };
    let mut admins_sid = ptr::null_mut();
    let ok = unsafe {
        AllocateAndInitializeSid(
            &mut nt_auth,
            2,
            0x0000_0020, // SECURITY_BUILTIN_DOMAIN_RID
            0x0000_0220, // DOMAIN_ALIAS_RID_ADMINS
            0,
            0,
            0,
            0,
            0,
            0,
            &mut admins_sid,
        )
    };
    if ok == 0 || admins_sid.is_null() {
        return false;
    }
    let mut member = 0_i32;
    let chk = unsafe { CheckTokenMembership(ptr::null_mut(), admins_sid, &mut member) };
    unsafe { FreeSid(admins_sid) };
    chk != 0 && member != 0
}

fn elevate_self(extra_args: &str) -> bool {
    let Ok(exe) = env::current_exe() else {
        return false;
    };
    let exe_w = wide(&exe.to_string_lossy());
    let verb_w = wide("runas");
    let args_w = wide(extra_args);
    let rc = unsafe {
        ShellExecuteW(
            ptr::null_mut(),
            verb_w.as_ptr(),
            exe_w.as_ptr(),
            args_w.as_ptr(),
            ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    (rc as isize) > 32
}

fn copy_to_temp_and_relaunch(target_dir: &Path, args: &str) -> bool {
    let Ok(exe) = env::current_exe() else {
        return false;
    };
    let temp = env::temp_dir().join("mirrly-proxy-uninstall-tmp.exe");
    if fs::copy(&exe, &temp).is_err() {
        return false;
    }
    let clean_target = target_dir.to_string_lossy().replace('"', "");
    let dir_arg = if args.is_empty() {
        format!("--target-dir \"{clean_target}\"")
    } else {
        format!("--target-dir \"{clean_target}\" {args}")
    };
    let exe_w = wide(&temp.to_string_lossy());
    let verb_w = wide("runas");
    let args_w = wide(&dir_arg);
    let rc = unsafe {
        ShellExecuteW(
            ptr::null_mut(),
            verb_w.as_ptr(),
            exe_w.as_ptr(),
            args_w.as_ptr(),
            ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    (rc as isize) > 32
}

fn quote_cli_arg(s: &str) -> String {
    if s.contains(' ') || s.contains('\t') || s.contains('"') {
        format!("\"{}\"", s.replace('"', ""))
    } else {
        s.to_owned()
    }
}

fn read_registry_install_location(root: HKEY) -> Option<PathBuf> {
    let sk = wide(UNINSTALL_KEY);
    let vn = wide("InstallLocation");
    let mut hkey: HKEY = ptr::null_mut();
    if unsafe { RegOpenKeyExW(root, sk.as_ptr(), 0, KEY_READ, &mut hkey) } != 0 {
        return None;
    }
    let mut reg_type = 0_u32;
    let mut byte_len = 0_u32;
    let rc1 = unsafe {
        RegQueryValueExW(
            hkey,
            vn.as_ptr(),
            ptr::null(),
            &mut reg_type,
            ptr::null_mut(),
            &mut byte_len,
        )
    };
    if rc1 != 0 || reg_type != REG_SZ || byte_len < 2 || byte_len > 4096 {
        unsafe { RegCloseKey(hkey) };
        return None;
    }
    let mut buf = vec![0_u16; (byte_len as usize) / 2 + 1];
    let rc2 = unsafe {
        RegQueryValueExW(
            hkey,
            vn.as_ptr(),
            ptr::null(),
            &mut reg_type,
            buf.as_mut_ptr().cast(),
            &mut byte_len,
        )
    };
    unsafe { RegCloseKey(hkey) };
    if rc2 != 0 {
        return None;
    }
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    let s = String::from_utf16_lossy(&buf[..end]).trim().to_owned();
    if s.is_empty() {
        None
    } else {
        Some(PathBuf::from(s))
    }
}

fn resolve_target_dir(explicit_target: Option<PathBuf>) -> Result<PathBuf, String> {
    if let Some(raw) = explicit_target {
        let valid = install_guard::validate_install_dir(&raw)?;
        if !valid.is_dir() {
            return Err(format!("Install directory does not exist: {}", valid.display()));
        }
        if !install_guard::has_product_marker(&valid) {
            return Err(format!(
                "No Mirrly TG Proxy files found in directory: {}",
                valid.display()
            ));
        }
        return Ok(valid);
    }

    if let Some(exe_dir) = env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf())) {
        if let Ok(valid) = install_guard::validate_install_dir(&exe_dir) {
            if install_guard::has_product_marker(&valid) {
                return Ok(valid);
            }
        }
    }

    for root in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
        if let Some(reg_loc) = read_registry_install_location(root) {
            if let Ok(valid) = install_guard::validate_install_dir(&reg_loc) {
                if valid.is_dir() && install_guard::has_product_marker(&valid) {
                    return Ok(valid);
                }
            }
        }
    }

    let fallback = PathBuf::from(r"C:\Program Files\Mirrly Proxy");
    if let Ok(valid) = install_guard::validate_install_dir(&fallback) {
        if valid.is_dir() && install_guard::has_product_marker(&valid) {
            return Ok(valid);
        }
    }

    Err("Refusing to uninstall: valid Mirrly TG Proxy installation directory was not found.".to_owned())
}

fn run_uninstall_steps(
    install_dir: &Path,
    remove_user_data: bool,
    on_progress: impl Fn(u32, &str),
) -> Result<(), String> {
    let safe_dir = install_guard::validate_install_dir(install_dir)?;
    if !safe_dir.is_dir() || !install_guard::has_product_marker(&safe_dir) {
        return Err(format!(
            "Refusing to uninstall from unverified directory: {}",
            safe_dir.display()
        ));
    }

    on_progress(15, "Stopping Mirrly TG Proxy processes...");
    let _ = Command::new("taskkill")
        .args(["/F", "/IM", "mirrly-proxy.exe"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .status();
    let _ = Command::new("taskkill")
        .args(["/F", "/IM", "mirrly-vpn-service.exe"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .status();
    thread::sleep(Duration::from_millis(250));

    on_progress(35, "Stopping and removing MirrlyVpnService...");
    stop_and_delete_service(SERVICE_NAME);

    let svc_exe = safe_dir.join("mirrly-vpn-service.exe");
    if svc_exe.is_file() {
        let _ = Command::new(&svc_exe)
            .arg("--recover")
            .creation_flags(CREATE_NO_WINDOW)
            .status();
    }

    on_progress(55, "Removing shortcuts and Windows startup keys...");
    delete_registry_value_cu(RUN_KEY, "MirrlyTgProxy");
    let _ = Command::new("schtasks.exe")
        .args(["/Delete", "/TN", "MirrlyTgProxyAutostart", "/F"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .status();
    delete_registry_key_lm(UNINSTALL_KEY);
    delete_registry_key_cu(UNINSTALL_KEY);
    remove_shortcuts();

    on_progress(75, "Removing service state and binaries...");
    let pd = env::var_os("ProgramData")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\ProgramData"));
    let _ = fs::remove_dir_all(pd.join("MirrlyProxy"));

    let current_exe = env::current_exe().ok();
    for rel in install_guard::collect_uninstall_relative_files(&safe_dir) {
        let target_file = safe_dir.join(&rel);
        if current_exe
            .as_ref()
            .is_some_and(|cur| cur.to_string_lossy().eq_ignore_ascii_case(&target_file.to_string_lossy()))
        {
            continue;
        }
        if target_file.is_file() && !install_guard::is_reparse_point(&target_file) {
            let _ = fs::remove_file(&target_file);
        }
    }

    if remove_user_data {
        if let Some(roaming) = env::var_os("APPDATA").filter(|v| !v.is_empty()) {
            let _ = fs::remove_dir_all(PathBuf::from(roaming).join("MirrlyTgProxy"));
        }
    }

    // Remove install_dir ONLY if it is now completely empty (never rmdir /s /q).
    if fs::remove_dir(&safe_dir).is_err() && safe_dir.exists() {
        if let Some(cur) = current_exe {
            if cur.starts_with(&safe_dir) {
                let exe_str = cur.to_string_lossy().replace('"', "");
                let dir_str = safe_dir.to_string_lossy().replace('"', "");
                let _ = Command::new("cmd.exe")
                    .args([
                        "/c",
                        &format!(
                            "ping -n 2 127.0.0.1 >nul & del /f /q \"{exe_str}\" & rmdir \"{dir_str}\""
                        ),
                    ])
                    .creation_flags(CREATE_NO_WINDOW)
                    .spawn();
            }
        }
    }

    on_progress(100, "Mirrly TG Proxy cleanly removed.");
    Ok(())
}

fn stop_and_delete_service(name: &str) {
    let scm = unsafe { OpenSCManagerW(ptr::null(), ptr::null(), SC_MANAGER_ALL_ACCESS) };
    if scm.is_null() {
        return;
    }
    let wname = wide(name);
    let svc = unsafe { OpenServiceW(scm, wname.as_ptr(), SERVICE_ALL_ACCESS) };
    if !svc.is_null() {
        let mut status: SERVICE_STATUS = unsafe { mem::zeroed() };
        let _ = unsafe { ControlService(svc, SERVICE_CONTROL_STOP, &mut status) };

        for _ in 0..30 {
            let mut ssp: SERVICE_STATUS_PROCESS = unsafe { mem::zeroed() };
            let mut bytes = 0_u32;
            let ok = unsafe {
                QueryServiceStatusEx(
                    svc,
                    SC_STATUS_PROCESS_INFO,
                    &mut ssp as *mut _ as *mut u8,
                    mem::size_of::<SERVICE_STATUS_PROCESS>() as u32,
                    &mut bytes,
                )
            };
            if ok == 0 || ssp.dwCurrentState == SERVICE_STOPPED {
                break;
            }
            thread::sleep(Duration::from_millis(200));
        }

        let _ = unsafe { DeleteService(svc) };
        unsafe { CloseServiceHandle(svc) };
    }
    unsafe { CloseServiceHandle(scm) };
}

fn delete_registry_value_cu(subkey: &str, val_name: &str) {
    let mut hkey = ptr::null_mut();
    let sk = wide(subkey);
    let vn = wide(val_name);
    if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, sk.as_ptr(), 0, KEY_WRITE, &mut hkey) } == 0 {
        let _ = unsafe { RegDeleteValueW(hkey, vn.as_ptr()) };
        unsafe { RegCloseKey(hkey) };
    }
}

fn delete_registry_key_lm(subkey: &str) {
    let sk = wide(subkey);
    let _ = unsafe { RegDeleteKeyW(HKEY_LOCAL_MACHINE, sk.as_ptr()) };
}

fn delete_registry_key_cu(subkey: &str) {
    let sk = wide(subkey);
    let _ = unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, sk.as_ptr()) };
}

fn remove_shortcuts() {
    let mut candidates = Vec::new();
    if let Some(pub_desk) = env::var_os("PUBLIC") {
        candidates.push(PathBuf::from(&pub_desk).join("Desktop").join("Mirrly TG Proxy.lnk"));
    }
    if let Some(up) = env::var_os("USERPROFILE") {
        let up_p = PathBuf::from(&up);
        candidates.push(up_p.join("Desktop").join("Mirrly TG Proxy.lnk"));
        candidates.push(up_p.join("OneDrive").join("Desktop").join("Mirrly TG Proxy.lnk"));
    }
    if let Ok(out) = Command::new("powershell")
        .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", "[Environment]::GetFolderPath('Desktop')"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
    {
        if out.status.success() {
            let d = String::from_utf8_lossy(&out.stdout).trim().to_owned();
            if !d.is_empty() {
                candidates.push(PathBuf::from(d).join("Mirrly TG Proxy.lnk"));
            }
        }
    }
    if let Some(pd) = env::var_os("ProgramData").filter(|v| !v.is_empty()) {
        candidates.push(
            PathBuf::from(pd)
                .join(r"Microsoft\Windows\Start Menu\Programs\Mirrly TG Proxy"),
        );
    }
    if let Some(appd) = env::var_os("APPDATA").filter(|v| !v.is_empty()) {
        candidates.push(
            PathBuf::from(appd)
                .join(r"Microsoft\Windows\Start Menu\Programs\Mirrly TG Proxy"),
        );
    }
    for p in candidates {
        if p.is_dir() {
            let _ = fs::remove_dir_all(p);
        } else if p.is_file() {
            let _ = fs::remove_file(p);
        }
    }
}

struct UiState {
    install_dir: Option<PathBuf>,
    dir_error: Option<String>,
    progress: AtomicU32,
    done: AtomicBool,
    started: AtomicBool,
    remove_user_data: AtomicBool,
    status_line: Mutex<String>,
    close_rect: Mutex<RECT>,
    check_rect: Mutex<RECT>,
    action_rect: Mutex<RECT>,
    hwnd_check: AtomicUsize,
    hwnd_status: AtomicUsize,
    hwnd_action: AtomicUsize,
    hwnd_close: AtomicUsize,
    font_title: AtomicUsize,
    font_body: AtomicUsize,
    brush_bg: AtomicUsize,
}

static mut GLOBAL_STATE: Option<Arc<UiState>> = None;

fn state_ref() -> &'static Arc<UiState> {
    // SAFETY: initialized once before window creation on main UI thread.
    unsafe { (*ptr::addr_of!(GLOBAL_STATE)).as_ref().expect("ui state") }
}

fn main() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    let args: Vec<String> = env::args().collect();
    let silent = args.iter().any(|a| a == "--silent" || a == "/S");
    let is_tmp_self = env::current_exe()
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().contains("tmp")))
        .unwrap_or(false);

    let mut explicit_target: Option<PathBuf> = None;

    let mut i = 0;
    while i < args.len() {
        if args[i] == "--target-dir" && i + 1 < args.len() {
            explicit_target = Some(PathBuf::from(&args[i + 1]));
            i += 2;
            continue;
        }
        i += 1;
    }

    let resolved = resolve_target_dir(explicit_target);

    // If launched directly from inside a validated install folder, copy to %TEMP% so we can remove the folder cleanly.
    if !is_tmp_self {
        if let Ok(ref valid_dir) = resolved {
            let extra = if silent { "--silent" } else { "" };
            if copy_to_temp_and_relaunch(valid_dir, extra) {
                return;
            }
        }
    }

    if !is_elevated() && resolved.is_ok() {
        let raw_args = args
            .iter()
            .skip(1)
            .map(|a| quote_cli_arg(a))
            .collect::<Vec<_>>()
            .join(" ");
        if elevate_self(&raw_args) {
            return;
        }
    }

    if silent {
        match resolved {
            Ok(ref valid_dir) => {
                if let Err(err) = run_uninstall_steps(valid_dir, true, |_, _| {}) {
                    eprintln!("{err}");
                    std::process::exit(1);
                }
            }
            Err(err) => {
                eprintln!("{err}");
                std::process::exit(1);
            }
        }
        return;
    }

    let (install_dir, dir_error, initial_status) = match resolved {
        Ok(dir) => (
            Some(dir),
            None,
            "Ready to remove Mirrly TG Proxy and MirrlyVpnService.".to_owned(),
        ),
        Err(err) => (None, Some(err.clone()), err),
    };

    let st = Arc::new(UiState {
        install_dir,
        dir_error,
        progress: AtomicU32::new(0),
        done: AtomicBool::new(false),
        started: AtomicBool::new(false),
        remove_user_data: AtomicBool::new(true),
        status_line: Mutex::new(initial_status),
        close_rect: Mutex::new(RECT { left: 0, top: 0, right: 0, bottom: 0 }),
        check_rect: Mutex::new(RECT { left: 0, top: 0, right: 0, bottom: 0 }),
        action_rect: Mutex::new(RECT { left: 0, top: 0, right: 0, bottom: 0 }),
        hwnd_check: AtomicUsize::new(0),
        hwnd_status: AtomicUsize::new(0),
        hwnd_action: AtomicUsize::new(0),
        hwnd_close: AtomicUsize::new(0),
        font_title: AtomicUsize::new(0),
        font_body: AtomicUsize::new(0),
        brush_bg: AtomicUsize::new(0),
    });
    unsafe {
        GLOBAL_STATE = Some(st);
    }

    let hinst = unsafe { GetModuleHandleW(ptr::null()) };
    let cls_name = wide("MirrlyUninstallerWnd");
    let wc = WNDCLASSEXW {
        cbSize: mem::size_of::<WNDCLASSEXW>() as u32,
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(wnd_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinst,
        hIcon: ptr::null_mut(),
        hCursor: unsafe { LoadCursorW(ptr::null_mut(), IDC_ARROW) },
        hbrBackground: ptr::null_mut(),
        lpszMenuName: ptr::null(),
        lpszClassName: cls_name.as_ptr(),
        hIconSm: ptr::null_mut(),
    };
    unsafe { RegisterClassExW(&wc) };

    let title = wide("Mirrly TG Proxy Uninstall");
    let win_w = 480;
    let win_h = 300;
    let pos_x = unsafe { (GetSystemMetrics(SM_CXSCREEN) - win_w) / 2 }.max(0);
    let pos_y = unsafe { (GetSystemMetrics(SM_CYSCREEN) - win_h) / 2 }.max(0);
    let hwnd = unsafe {
        CreateWindowExW(
            0,
            cls_name.as_ptr(),
            title.as_ptr(),
            WS_POPUP | WS_VISIBLE | WS_CLIPCHILDREN,
            pos_x,
            pos_y,
            win_w,
            win_h,
            ptr::null_mut(),
            ptr::null_mut(),
            hinst,
            ptr::null(),
        )
    };

    if !hwnd.is_null() {
        create_uninst_controls(hwnd, hinst, win_w, win_h);
        let pref = DWMWCP_ROUND;
        unsafe {
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &pref as *const u32 as *const _,
                mem::size_of::<u32>() as u32,
            );
            ShowWindow(hwnd, SW_SHOW);
        }
        let act_hwnd = state_ref().hwnd_action.load(Ordering::Acquire) as HWND;
        sync_uninst_controls();
        if !act_hwnd.is_null() && state_ref().dir_error.is_none() {
            unsafe { SetFocus(act_hwnd) };
        }
    }

    let mut msg: MSG = unsafe { mem::zeroed() };
    while unsafe { GetMessageW(&mut msg, ptr::null_mut(), 0, 0) } > 0 {
        unsafe {
            if IsDialogMessageW(hwnd, &msg) != 0 {
                continue;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

fn load_hwnd(slot: &AtomicUsize) -> HWND {
    slot.load(Ordering::Acquire) as HWND
}

fn create_uninst_controls(hwnd: HWND, hinst: *mut std::ffi::c_void, w: i32, h: i32) {
    let st = state_ref();
    let face = wide("Segoe UI");
    let f_title = unsafe { CreateFontW(-17, 0, 0, 0, 700, 0, 0, 0, 1, 0, 0, 5, 0, face.as_ptr()) };
    let f_body = unsafe { CreateFontW(-13, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, face.as_ptr()) };
    st.font_title.store(f_title as usize, Ordering::Release);
    st.font_body.store(f_body as usize, Ordering::Release);
    st.brush_bg.store(unsafe { CreateSolidBrush(0x0000_0000) } as usize, Ordering::Release);

    let mk = |cls: &str, text: &str, style: u32, x: i32, y: i32, cw: i32, ch: i32, id: usize, bold: bool| -> HWND {
        let cw_s = wide(cls);
        let tw_s = wide(text);
        let ctrl = unsafe {
            CreateWindowExW(
                0,
                cw_s.as_ptr(),
                tw_s.as_ptr(),
                style,
                x,
                y,
                cw,
                ch,
                hwnd,
                id as _,
                hinst,
                ptr::null(),
            )
        };
        if !ctrl.is_null() {
            let f = if bold { f_title } else { f_body };
            if !f.is_null() {
                unsafe { SendMessageW(ctrl, WM_SETFONT, f as WPARAM, 1) };
            }
        }
        ctrl
    };

    let dir_txt = match &st.install_dir {
        Some(dir) => format!("Directory: {}", dir.to_string_lossy()),
        None => "Directory: (unsafe or not found)".to_owned(),
    };
    let _ = mk(
        "STATIC",
        &dir_txt,
        WS_CHILD | WS_VISIBLE,
        22,
        68,
        w - 44,
        24,
        IDC_U_DIR,
        false,
    );

    let h_chk = mk(
        "BUTTON",
        "Also remove local user config and session logs",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_AUTOCHECKBOX as u32,
        22,
        106,
        18,
        18,
        IDC_U_CHECK,
        false,
    );
    if !h_chk.is_null() {
        unsafe {
            SendMessageW(
                h_chk,
                BM_SETCHECK_MSG,
                if st.remove_user_data.load(Ordering::Acquire) { BST_CHECKED_VAL } else { 0 },
                0,
            );
        }
    }
    st.hwnd_check.store(h_chk as usize, Ordering::Release);

    let status_txt = st.status_line.lock().expect("st").clone();
    let h_status = mk(
        "STATIC",
        &status_txt,
        WS_CHILD | WS_VISIBLE,
        22,
        146,
        w - 44,
        24,
        IDC_U_STATUS,
        false,
    );
    st.hwnd_status.store(h_status as usize, Ordering::Release);

    let h_act = mk(
        "BUTTON",
        "Uninstall",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_OWNERDRAW as u32,
        w - 170,
        h - 62,
        148,
        38,
        IDC_U_ACTION,
        true,
    );
    st.hwnd_action.store(h_act as usize, Ordering::Release);

    let h_close = mk(
        "BUTTON",
        "Close",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_OWNERDRAW as u32,
        w - 44,
        14,
        30,
        24,
        IDC_U_CLOSE,
        false,
    );
    st.hwnd_close.store(h_close as usize, Ordering::Release);
}

fn sync_uninst_controls() {
    let st = state_ref();
    let done = st.done.load(Ordering::Acquire);
    let started = st.started.load(Ordering::Acquire);
    let status_str = st.status_line.lock().expect("st").clone();

    let h_status = load_hwnd(&st.hwnd_status);
    if !h_status.is_null() {
        let sw = wide(&status_str);
        unsafe {
            SetWindowTextW(h_status, sw.as_ptr());
            NotifyWinEvent(EVENT_OBJECT_NAMECHANGE_VAL, h_status, OBJID_CLIENT_VAL, 0);
        }
    }

    let can_run = st.install_dir.is_some() && st.dir_error.is_none();
    let h_chk = load_hwnd(&st.hwnd_check);
    if !h_chk.is_null() {
        unsafe { EnableWindow(h_chk, if started || done || !can_run { 0 } else { 1 }) };
    }

    let h_act = load_hwnd(&st.hwnd_action);
    if !h_act.is_null() {
        let lbl = if done {
            "Finish"
        } else if started {
            "Removing..."
        } else {
            "Uninstall"
        };
        let lw = wide(lbl);
        unsafe {
            SetWindowTextW(h_act, lw.as_ptr());
            EnableWindow(h_act, if !can_run || (started && !done) { 0 } else { 1 });
        }
        if done {
            unsafe {
                SetFocus(h_act);
                NotifyWinEvent(EVENT_OBJECT_NAMECHANGE_VAL, h_act, OBJID_CLIENT_VAL, 0);
            }
        }
    }
}

fn trigger_uninstall(hwnd: HWND) {
    let st = state_ref();
    if st.done.load(Ordering::Acquire) {
        unsafe { DestroyWindow(hwnd) };
        return;
    }
    let Some(target_dir) = st.install_dir.clone() else {
        return;
    };
    if !st.started.swap(true, Ordering::AcqRel) {
        sync_uninst_controls();
        let st_bg = Arc::clone(st);
        let hwnd_val = hwnd as usize;
        thread::spawn(move || {
            let rem = st_bg.remove_user_data.load(Ordering::Acquire);
            if let Err(err) = run_uninstall_steps(&target_dir, rem, |pct, label| {
                st_bg.progress.store(pct, Ordering::Release);
                *st_bg.status_line.lock().expect("st") = label.to_owned();
                unsafe { PostMessageW(hwnd_val as HWND, WM_APP_UPDATE, 0, 0) };
            }) {
                *st_bg.status_line.lock().expect("st") = err;
            }
            st_bg.done.store(true, Ordering::Release);
            unsafe { PostMessageW(hwnd_val as HWND, WM_APP_UPDATE, 0, 0) };
        });
    }
}

fn pt_in(r: &RECT, x: i32, y: i32) -> bool {
    x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => 1,
        WM_NCHITTEST => {
            let mut rc: RECT = unsafe { mem::zeroed() };
            unsafe { GetClientRect(hwnd, &mut rc) };
            let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
            let mut pt_top = 42;
            let dpi = unsafe { GetDpiForWindow(hwnd) } as i32;
            if dpi > 0 {
                pt_top = 42 * dpi / 96;
            }
            let st = state_ref();
            let close_r = *st.close_rect.lock().expect("close");
            let x = (lparam & 0xFFFF) as i16 as i32;
            if y < pt_top && !pt_in(&close_r, x, y) {
                return HTCAPTION as LRESULT;
            }
            HTCLIENT as LRESULT
        }
        WM_LBUTTONDOWN => {
            let x = (lparam & 0xFFFF) as i16 as i32;
            let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
            let st = state_ref();
            if pt_in(&st.close_rect.lock().expect("c"), x, y) {
                unsafe { DestroyWindow(hwnd) };
                return 0;
            }
            if !st.started.load(Ordering::Acquire) && pt_in(&st.check_rect.lock().expect("chk"), x, y) {
                let h_chk = load_hwnd(&st.hwnd_check);
                if !h_chk.is_null() {
                    unsafe {
                        SetFocus(h_chk);
                        SendMessageW(h_chk, BM_CLICK_MSG, 0, 0);
                    }
                }
                return 0;
            }
            if pt_in(&st.action_rect.lock().expect("act"), x, y) {
                trigger_uninstall(hwnd);
            }
            0
        }
        DM_GETDEFID_MSG => ((DC_HASDEFID_VAL << 16) | IDC_U_ACTION) as LRESULT,
        WM_KEYDOWN => {
            if wparam as u16 == VK_ESCAPE && !state_ref().started.load(Ordering::Acquire) {
                unsafe { DestroyWindow(hwnd) };
                return 0;
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
            let hdc = wparam as HDC;
            let ctrl = lparam as HWND;
            let st = state_ref();
            let col: COLORREF = if ctrl == load_hwnd(&st.hwnd_status) {
                0x00D4_F500
            } else if ctrl == load_hwnd(&st.hwnd_check) {
                0x00E6_EDF5
            } else {
                0x00B8_C2CE
            };
            unsafe {
                SetTextColor(hdc, col);
                SetBkColor(hdc, 0x0000_0000);
            }
            st.brush_bg.load(Ordering::Acquire) as LRESULT
        }
        WM_DRAWITEM => {
            let dis = unsafe { &*(lparam as *const DRAWITEMSTRUCT) };
            paint_uninst_button(dis);
            1
        }
        WM_COMMAND => {
            let id = wparam & 0xFFFF;
            let code = ((wparam >> 16) & 0xFFFF) as u16;
            let st = state_ref();
            if code == BN_CLICKED_CODE {
                match id {
                    IDC_U_CLOSE => {
                        unsafe { DestroyWindow(hwnd) };
                        return 0;
                    }
                    IDC_U_ACTION => {
                        trigger_uninstall(hwnd);
                        return 0;
                    }
                    IDC_U_CHECK if !st.started.load(Ordering::Acquire) => {
                        let h_chk = load_hwnd(&st.hwnd_check);
                        let checked = if !h_chk.is_null() {
                            unsafe { SendMessageW(h_chk, BM_GETCHECK_MSG, 0, 0) as usize == BST_CHECKED_VAL }
                        } else {
                            false
                        };
                        st.remove_user_data.store(checked, Ordering::Release);
                        unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
                        return 0;
                    }
                    _ => {}
                }
            }
            0
        }
        WM_APP_UPDATE => {
            sync_uninst_controls();
            unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
            0
        }
        WM_PAINT => {
            paint_window(hwnd);
            0
        }
        WM_CLOSE => {
            unsafe { DestroyWindow(hwnd) };
            0
        }
        WM_DESTROY => {
            let st = state_ref();
            unsafe {
                for slot in [&st.font_title, &st.font_body, &st.brush_bg] {
                    let h = slot.swap(0, Ordering::AcqRel);
                    if h != 0 {
                        DeleteObject(h as _);
                    }
                }
                PostQuitMessage(0);
            }
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn paint_window(hwnd: HWND) {
    let mut ps: PAINTSTRUCT = unsafe { mem::zeroed() };
    let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
    let mut rc: RECT = unsafe { mem::zeroed() };
    unsafe { GetClientRect(hwnd, &mut rc) };

    let bg = unsafe { CreateSolidBrush(0x0000_0000) };
    unsafe { FillRect(hdc, &rc, bg) };
    unsafe { DeleteObject(bg as _) };

    let border_pen = unsafe { CreatePen(PS_SOLID, 1, 0x00D4_F500) };
    let muted_pen = unsafe { CreatePen(PS_SOLID, 1, 0x0040_3830) };
    let font_face = wide("Segoe UI");
    let f_title = unsafe { CreateFontW(-17, 0, 0, 0, 700, 0, 0, 0, 1, 0, 0, 5, 0, font_face.as_ptr()) };
    let f_body = unsafe { CreateFontW(-13, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, font_face.as_ptr()) };

    unsafe {
        SetBkMode(hdc, TRANSPARENT as i32);
        SelectObject(hdc, GetStockObject(NULL_BRUSH as i32));
        SelectObject(hdc, muted_pen as _);
        Rectangle(hdc, 0, 0, rc.right, rc.bottom);
    }

    let st = state_ref();

    // Title
    unsafe {
        SelectObject(hdc, f_title as _);
        SetTextColor(hdc, 0x00FF_FFFF);
    }
    let mut r_title = RECT { left: 22, top: 18, right: rc.right - 60, bottom: 48 };
    let mut t_txt = wide("MIRRLY TG PROXY // UNINSTALL");
    unsafe { DrawTextW(hdc, t_txt.as_mut_ptr(), -1, &mut r_title, DT_LEFT | DT_SINGLELINE) };

    // Close button [X]
    let close_r = RECT { left: rc.right - 44, top: 14, right: rc.right - 14, bottom: 38 };
    *st.close_rect.lock().expect("c") = close_r;

    // Divider line
    unsafe {
        SelectObject(hdc, muted_pen as _);
        MoveToEx(hdc, 22, 54, ptr::null_mut());
        LineTo(hdc, rc.right - 22, 54);
    }

    let chk_r = RECT { left: 22, top: 102, right: rc.right - 22, bottom: 130 };
    *st.check_rect.lock().expect("chk") = chk_r;
    if unsafe { GetFocus() == load_hwnd(&st.hwnd_check) } {
        unsafe {
            SelectObject(hdc, border_pen as _);
            RoundRect(hdc, chk_r.left - 4, chk_r.top - 2, chk_r.right, chk_r.bottom + 2, 6, 6);
        }
    }
    let mut r_chk_txt = RECT { left: 48, top: 104, right: rc.right - 22, bottom: 128 };
    let mut chk_txt = wide("Also remove local user config & session logs");
    unsafe {
        SetTextColor(hdc, 0x00E6_EDF5);
        DrawTextW(hdc, chk_txt.as_mut_ptr(), -1, &mut r_chk_txt, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
    }

    // Progress bar
    let pb_rc = RECT { left: 22, top: 178, right: rc.right - 22, bottom: 190 };
    unsafe {
        SelectObject(hdc, muted_pen as _);
        RoundRect(hdc, pb_rc.left, pb_rc.top, pb_rc.right, pb_rc.bottom, 6, 6);
    }
    let pct = st.progress.load(Ordering::Acquire).min(100);
    if pct > 0 {
        let fill_w = pb_rc.left + ((pb_rc.right - pb_rc.left) * pct as i32) / 100;
        let p_fill = unsafe { CreateSolidBrush(0x00D4_F500) };
        let f_rc = RECT { left: pb_rc.left + 1, top: pb_rc.top + 1, right: fill_w, bottom: pb_rc.bottom - 1 };
        unsafe { FillRect(hdc, &f_rc, p_fill) };
        unsafe { DeleteObject(p_fill as _) };
    }

    let act_r = RECT { left: rc.right - 170, top: rc.bottom - 62, right: rc.right - 22, bottom: rc.bottom - 24 };
    *st.action_rect.lock().expect("act") = act_r;

    unsafe {
        DeleteObject(border_pen as _);
        DeleteObject(muted_pen as _);
        DeleteObject(f_title as _);
        DeleteObject(f_body as _);
        EndPaint(hwnd, &ps);
    }
}

fn paint_uninst_button(dis: &DRAWITEMSTRUCT) {
    let st = state_ref();
    let id = dis.CtlID as usize;
    let focused = (dis.itemState & ODS_FOCUS) != 0;
    let pressed = (dis.itemState & ODS_SELECTED) != 0;
    let disabled = (dis.itemState & ODS_DISABLED) != 0;
    let hdc = dis.hDC;
    let mut rc = dis.rcItem;

    let bg = unsafe { CreateSolidBrush(0x0000_0000) };
    unsafe { FillRect(hdc, &rc, bg) };
    unsafe { DeleteObject(bg as _) };

    let border_col: COLORREF = if focused {
        0x00FF_FFFF
    } else if id == IDC_U_ACTION {
        0x00D4_F500
    } else {
        0x0040_3830
    };
    let fill_col: COLORREF = if id == IDC_U_ACTION {
        if pressed { 0x0044_4212 } else { 0x0026_2408 }
    } else if pressed {
        0x0020_1A16
    } else {
        0x000C_0C0E
    };

    let fill_b = unsafe { CreateSolidBrush(fill_col) };
    let border_p = unsafe { CreatePen(PS_SOLID as i32, if focused { 2 } else { 1 }, border_col) };
    unsafe {
        let old_b = SelectObject(hdc, fill_b as _);
        let old_p = SelectObject(hdc, border_p as _);
        RoundRect(hdc, rc.left, rc.top, rc.right, rc.bottom, 10, 10);
        SelectObject(hdc, old_b);
        SelectObject(hdc, old_p);
        DeleteObject(fill_b as _);
        DeleteObject(border_p as _);
    }

    let font = if id == IDC_U_ACTION {
        st.font_title.load(Ordering::Acquire) as HFONT
    } else {
        st.font_body.load(Ordering::Acquire) as HFONT
    };
    let label = if id == IDC_U_CLOSE {
        "X"
    } else if st.done.load(Ordering::Acquire) {
        "Finish"
    } else if st.started.load(Ordering::Acquire) {
        "Removing..."
    } else {
        "Uninstall"
    };
    let txt_col: COLORREF = if id == IDC_U_CLOSE {
        0x00AA_B4C0
    } else if disabled {
        0x0078_8088
    } else {
        0x00D4_F500
    };
    unsafe {
        let old_f = if !font.is_null() { Some(SelectObject(hdc, font as _)) } else { None };
        SetBkMode(hdc, TRANSPARENT as i32);
        SetTextColor(hdc, txt_col);
        let mut w_txt = wide(label);
        DrawTextW(hdc, w_txt.as_mut_ptr(), -1, &mut rc, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        if let Some(prev) = old_f {
            SelectObject(hdc, prev);
        }
    }
}
