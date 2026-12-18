#![windows_subsystem = "windows"]

mod d2d_ui;
#[path = "../../mirrly-uninstaller/src/install_guard.rs"]
mod install_guard;
mod payloads;

use std::{
    env, fs, io, mem,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    ptr,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    thread,
    time::Duration,
};

use d2d_ui::{
    ARGB_ACCENT, ARGB_BORDER, ARGB_CARD, ARGB_DANGER, ARGB_DIVIDER, ARGB_FIELD, ARGB_MUTED,
    ARGB_TEXT, D2dCanvas, RectF, rect_i,
};
use windows_sys::Win32::{
    Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM},
    Graphics::{
        Dwm::DwmSetWindowAttribute,
        Gdi::{
            BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW,
            CreatePen, CreateSolidBrush, DT_CENTER, DT_SINGLELINE, DT_VCENTER, DeleteDC,
            DeleteObject, DrawTextW, EndPaint, FillRect, HDC, HFONT, InvalidateRect,
            LineTo, MoveToEx, PAINTSTRUCT, PS_SOLID, RoundRect, SRCCOPY, SelectObject,
            SetBkColor, SetBkMode, SetTextColor, TRANSPARENT,
        },
    },
    Security::{AllocateAndInitializeSid, CheckTokenMembership, FreeSid, SID_IDENTIFIER_AUTHORITY},
    System::{
        Com::CoTaskMemFree,
        LibraryLoader::GetModuleHandleW,
        Registry::{
            HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_WRITE, REG_DWORD, REG_SZ,
            RegCloseKey, RegCreateKeyExW, RegSetValueExW,
        },
        Services::{
            ChangeServiceConfig2W, CloseServiceHandle, ControlService, CreateServiceW,
            OpenSCManagerW, OpenServiceW, QueryServiceStatusEx, SC_MANAGER_ALL_ACCESS,
            SC_STATUS_PROCESS_INFO, SERVICE_ALL_ACCESS, SERVICE_CONFIG_DESCRIPTION,
            SERVICE_CONFIG_PRESHUTDOWN_INFO, SERVICE_CONTROL_STOP, SERVICE_DEMAND_START,
            SERVICE_DESCRIPTIONW, SERVICE_ERROR_NORMAL, SERVICE_PRESHUTDOWN_INFO, SERVICE_STATUS,
            SERVICE_STATUS_PROCESS, SERVICE_STOPPED, SERVICE_WIN32_OWN_PROCESS,
        },
    },
    UI::{
        Controls::{DRAWITEMSTRUCT, ODS_DISABLED, ODS_FOCUS, ODS_SELECTED},
        HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext},
        Input::KeyboardAndMouse::{EnableWindow, GetFocus, SetFocus, VK_ESCAPE},
        Shell::{
            BIF_NEWDIALOGSTYLE, BIF_RETURNONLYFSDIRS, BROWSEINFOW, SHBrowseForFolderW,
            SHGetPathFromIDListW, ShellExecuteW,
        },
        WindowsAndMessaging::{
            BS_AUTOCHECKBOX, BS_OWNERDRAW, CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW,
            DestroyWindow, DispatchMessageW, ES_AUTOHSCROLL, ES_LEFT, GetClientRect, GetMessageW,
            GetSystemMetrics, GetWindowTextW, HTCAPTION, HTCLIENT, IDC_ARROW, IsDialogMessageW,
            KillTimer, LoadCursorW, MSG, PostMessageW, PostQuitMessage, RegisterClassExW,
            SM_CXSCREEN, SM_CYSCREEN, SPI_GETCLIENTAREAANIMATION, SW_MINIMIZE, SW_SHOW,
            SW_SHOWNORMAL, SendMessageW, SetTimer, SetWindowTextW, ShowWindow,
            SystemParametersInfoW, TranslateMessage, WM_CLOSE, WM_COMMAND, WM_CTLCOLORBTN,
            WM_CTLCOLOREDIT, WM_CTLCOLORSTATIC, WM_DESTROY, WM_DRAWITEM, WM_ERASEBKGND,
            WM_KEYDOWN, WM_LBUTTONDOWN, WM_MOUSEMOVE, WM_NCHITTEST, WM_PAINT, WM_SETFONT,
            WM_TIMER, WM_USER, WNDCLASSEXW, WS_CHILD, WS_CLIPCHILDREN, WS_POPUP, WS_TABSTOP,
            WS_VISIBLE,
        },
    },
};

use std::sync::atomic::AtomicUsize;

#[link(name = "user32")]
unsafe extern "system" {
    fn NotifyWinEvent(event: u32, hwnd: HWND, id_object: i32, id_child: i32);
}

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const WM_APP_PROGRESS: u32 = WM_USER + 2;
const TIMER_ORBIT: usize = 1;
const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
const DWMWCP_ROUND: u32 = 2;
const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
const SERVICE_NAME: &str = "MirrlyVpnService";
const UNINSTALL_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\MirrlyTgProxy";

const IDC_DIR_LABEL: usize = 101;
const IDC_DIR_EDIT: usize = 102;
const IDC_BROWSE: usize = 103;
const IDC_CHK_SERVICE: usize = 104;
const IDC_CHK_DESKTOP: usize = 105;
const IDC_CHK_STARTMENU: usize = 106;
const IDC_CHK_LAUNCH: usize = 107;
const IDC_STATUS: usize = 108;
const IDC_CTA: usize = 109;
const IDC_MIN: usize = 110;
const IDC_CLOSE: usize = 111;

const BM_GETCHECK_MSG: u32 = 0x00F0;
const BM_SETCHECK_MSG: u32 = 0x00F1;
const BM_CLICK_MSG: u32 = 0x00F5;
const BST_CHECKED_VAL: usize = 1;
const BST_UNCHECKED_VAL: usize = 0;
const BN_CLICKED_CODE: u16 = 0;
const EN_CHANGE_CODE: u16 = 0x0300;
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
            0x0000_0020,
            0x0000_0220,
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

fn elevate_self(args_line: &str) -> bool {
    let Ok(exe) = env::current_exe() else {
        return false;
    };
    let exe_w = wide(&exe.to_string_lossy());
    let verb_w = wide("runas");
    let args_w = wide(args_line);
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

#[derive(Clone)]
struct InstallOptions {
    install_dir: PathBuf,
    install_service: bool,
    desktop_shortcut: bool,
    start_menu_shortcut: bool,
    launch_after: bool,
}

impl Default for InstallOptions {
    fn default() -> Self {
        Self {
            install_dir: PathBuf::from(r"C:\Program Files\Mirrly Proxy"),
            install_service: true,
            desktop_shortcut: true,
            start_menu_shortcut: true,
            launch_after: true,
        }
    }
}

fn run_install(
    opts: &InstallOptions,
    on_progress: impl Fn(u32, &str),
) -> Result<(), String> {
    let safe_install_dir = install_guard::validate_install_dir(&opts.install_dir)?;
    let mut safe_opts = opts.clone();
    safe_opts.install_dir = safe_install_dir;
    let opts = &safe_opts;

    let bundle = payloads::payloads();
    if bundle.proxy_exe.is_empty() || bundle.vpn_service_exe.is_empty() {
        return Err("Installer binary built without --features embed-payloads.".to_owned());
    }

    on_progress(10, "Остановка активной копии программы...");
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
    stop_existing_service(SERVICE_NAME);
    thread::sleep(Duration::from_millis(250));

    on_progress(28, "Копирование файлов программы...");
    fs::create_dir_all(&opts.install_dir).map_err(|e| format!("mkdir failed: {e}"))?;

    let proxy_dest = opts.install_dir.join("mirrly-proxy.exe");
    let svc_dest = opts.install_dir.join("mirrly-vpn-service.exe");
    let uninst_dest = opts.install_dir.join("mirrly-proxy-uninstall.exe");
    let wintun_dest = opts.install_dir.join("wintun.dll");

    write_atomic(&proxy_dest, bundle.proxy_exe)?;
    write_atomic(&svc_dest, bundle.vpn_service_exe)?;
    write_atomic(&uninst_dest, bundle.uninstaller_exe)?;
    write_atomic(&wintun_dest, bundle.wintun_dll)?;
    let manifest_dest = opts.install_dir.join(install_guard::INSTALL_MANIFEST_NAME);
    let manifest_bytes = install_guard::format_manifest_contents(&[
        "mirrly-proxy.exe",
        "mirrly-vpn-service.exe",
        "mirrly-proxy-uninstall.exe",
        "wintun.dll",
        install_guard::INSTALL_MANIFEST_NAME,
    ]);
    write_atomic(&manifest_dest, manifest_bytes.as_bytes())?;

    let total_kb = ((bundle.proxy_exe.len()
        + bundle.vpn_service_exe.len()
        + bundle.uninstaller_exe.len()
        + bundle.wintun_dll.len())
        / 1024) as u32;

    on_progress(52, "Проверка драйвера Wintun и политики безопасности...");
    let val_out = Command::new(&svc_dest)
        .arg("--validate-only")
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("failed to run service validation: {e}"))?;
    if !val_out.status.success() {
        return Err(format!(
            "Wintun validation failed: {}",
            String::from_utf8_lossy(&val_out.stderr)
        ));
    }

    if is_elevated() {
        let pol_out = Command::new(&svc_dest)
            .arg("--install-policy")
            .arg(&proxy_dest)
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| format!("failed to install client SHA-256 policy: {e}"))?;
        if !pol_out.status.success() {
            return Err(format!(
                "Policy write failed: {}",
                String::from_utf8_lossy(&pol_out.stderr)
            ));
        }

        on_progress(68, "Настройка доступа Unigram UWP к localhost...");
        let _ = mirrly_uwp::grant_unigram_loopback();
    }

    if opts.install_service && is_elevated() {
        on_progress(72, "Регистрация системной службы VPN...");
        install_or_update_service(&svc_dest)?;
    }

    on_progress(86, "Создание ярлыков...");
    write_uninstall_registry(&opts.install_dir, &proxy_dest, &uninst_dest, total_kb)?;

    if opts.desktop_shortcut {
        let desktop_dir = if is_elevated() {
            env::var_os("PUBLIC")
                .map(|p| PathBuf::from(p).join("Desktop"))
                .unwrap_or_else(|| PathBuf::from(r"C:\Users\Public\Desktop"))
        } else {
            resolve_user_desktop_dir()
        };
        let _ = create_shortcut(
            &desktop_dir.join("Mirrly TG Proxy.lnk"),
            &proxy_dest,
            &opts.install_dir,
            "Mirrly TG Proxy — MTProto, SOCKS5 & MASQUE VPN",
        );
    }

    if opts.start_menu_shortcut {
        let sm_base = if is_elevated() {
            env::var_os("ProgramData")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from(r"C:\ProgramData"))
        } else {
            env::var_os("APPDATA")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from(r"C:\ProgramData"))
        };
        let sm_dir = sm_base.join(r"Microsoft\Windows\Start Menu\Programs\Mirrly TG Proxy");
        let _ = fs::create_dir_all(&sm_dir);
        let _ = create_shortcut(
            &sm_dir.join("Mirrly TG Proxy.lnk"),
            &proxy_dest,
            &opts.install_dir,
            "Mirrly TG Proxy",
        );
        let _ = create_shortcut(
            &sm_dir.join("Uninstall Mirrly TG Proxy.lnk"),
            &uninst_dest,
            &opts.install_dir,
            "Uninstall Mirrly TG Proxy",
        );
    }

    if opts.launch_after {
        on_progress(96, "Запуск Mirrly TG Proxy...");
        launch_user_process(&proxy_dest);
    }

    on_progress(100, "Установка завершена.");
    Ok(())
}

fn write_atomic(dest: &Path, bytes: &[u8]) -> Result<(), String> {
    let tmp = dest.with_extension("tmp");
    fs::write(&tmp, bytes).map_err(|e| format!("write {}: {e}", tmp.display()))?;
    if dest.exists() {
        let _ = fs::remove_file(dest);
    }
    fs::rename(&tmp, dest).map_err(|e| format!("rename {}: {e}", dest.display()))
}

fn stop_existing_service(name: &str) {
    let scm = unsafe { OpenSCManagerW(ptr::null(), ptr::null(), SC_MANAGER_ALL_ACCESS) };
    if scm.is_null() {
        return;
    }
    let wname = wide(name);
    let svc = unsafe { OpenServiceW(scm, wname.as_ptr(), SERVICE_ALL_ACCESS) };
    if !svc.is_null() {
        let mut st: SERVICE_STATUS = unsafe { mem::zeroed() };
        let _ = unsafe { ControlService(svc, SERVICE_CONTROL_STOP, &mut st) };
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
            thread::sleep(Duration::from_millis(150));
        }
        unsafe { CloseServiceHandle(svc) };
    }
    unsafe { CloseServiceHandle(scm) };
}

fn install_or_update_service(svc_exe: &Path) -> Result<(), String> {
    let scm = unsafe { OpenSCManagerW(ptr::null(), ptr::null(), SC_MANAGER_ALL_ACCESS) };
    if scm.is_null() {
        return Err(format!("OpenSCManagerW failed: {}", io::Error::last_os_error()));
    }

    let name_w = wide(SERVICE_NAME);
    let disp_w = wide("Mirrly TG Proxy MASQUE VPN Service");
    let bin_cmd = format!("\"{}\" --service", svc_exe.to_string_lossy());
    let bin_w = wide(&bin_cmd);

    let mut svc = unsafe { OpenServiceW(scm, name_w.as_ptr(), SERVICE_ALL_ACCESS) };
    if svc.is_null() {
        svc = unsafe {
            CreateServiceW(
                scm,
                name_w.as_ptr(),
                disp_w.as_ptr(),
                SERVICE_ALL_ACCESS,
                SERVICE_WIN32_OWN_PROCESS,
                SERVICE_DEMAND_START,
                SERVICE_ERROR_NORMAL,
                bin_w.as_ptr(),
                ptr::null(),
                ptr::null_mut(),
                ptr::null(),
                ptr::null(),
                ptr::null(),
            )
        };
    } else {
        unsafe {
            let _ = windows_sys::Win32::System::Services::ChangeServiceConfigW(
                svc,
                SERVICE_WIN32_OWN_PROCESS,
                SERVICE_DEMAND_START,
                SERVICE_ERROR_NORMAL,
                bin_w.as_ptr(),
                ptr::null(),
                ptr::null_mut(),
                ptr::null(),
                ptr::null(),
                ptr::null(),
                disp_w.as_ptr(),
            );
        }
    }

    if svc.is_null() {
        let err = io::Error::last_os_error();
        unsafe { CloseServiceHandle(scm) };
        return Err(format!("CreateServiceW failed: {err}"));
    }

    let mut desc_buf = wide("Manages Wintun interface, routes, DNS, and WFP kill switch for Mirrly TG Proxy.");
    let desc = SERVICE_DESCRIPTIONW {
        lpDescription: desc_buf.as_mut_ptr(),
    };
    unsafe {
        let _ = ChangeServiceConfig2W(
            svc,
            SERVICE_CONFIG_DESCRIPTION,
            &desc as *const SERVICE_DESCRIPTIONW as *const _,
        );
    }

    let preshutdown = SERVICE_PRESHUTDOWN_INFO {
        dwPreshutdownTimeout: 30_000,
    };
    unsafe {
        let _ = ChangeServiceConfig2W(
            svc,
            SERVICE_CONFIG_PRESHUTDOWN_INFO,
            &preshutdown as *const SERVICE_PRESHUTDOWN_INFO as *const _,
        );
        CloseServiceHandle(svc);
        CloseServiceHandle(scm);
    }
    Ok(())
}

fn write_uninstall_registry(
    install_dir: &Path,
    proxy_exe: &Path,
    uninst_exe: &Path,
    size_kb: u32,
) -> Result<(), String> {
    let root_key = if is_elevated() {
        HKEY_LOCAL_MACHINE
    } else {
        HKEY_CURRENT_USER
    };
    let subkey = wide(UNINSTALL_SUBKEY);
    let mut hkey: HKEY = ptr::null_mut();
    let mut disp = 0_u32;
    let rc = unsafe {
        RegCreateKeyExW(
            root_key,
            subkey.as_ptr(),
            0,
            ptr::null_mut(),
            0,
            KEY_WRITE,
            ptr::null(),
            &mut hkey,
            &mut disp,
        )
    };
    if rc != 0 {
        return Err(format!("RegCreateKeyExW uninstall key failed: {rc}"));
    }

    let set_sz = |name: &str, val: &str| {
        let nw = wide(name);
        let vw = wide(val);
        unsafe {
            RegSetValueExW(
                hkey,
                nw.as_ptr(),
                0,
                REG_SZ,
                vw.as_ptr() as *const u8,
                (vw.len() * 2) as u32,
            );
        }
    };
    let set_dw = |name: &str, val: u32| {
        let nw = wide(name);
        unsafe {
            RegSetValueExW(
                hkey,
                nw.as_ptr(),
                0,
                REG_DWORD,
                &val as *const u32 as *const u8,
                4,
            );
        }
    };

    set_sz("DisplayName", "Mirrly TG Proxy");
    set_sz("DisplayVersion", APP_VERSION);
    set_sz("Publisher", "Mirrly");
    set_sz("InstallLocation", &install_dir.to_string_lossy());
    set_sz("DisplayIcon", &format!("{},0", proxy_exe.to_string_lossy()));
    set_sz("UninstallString", &format!("\"{}\"", uninst_exe.to_string_lossy()));
    set_sz("QuietUninstallString", &format!("\"{}\" --silent", uninst_exe.to_string_lossy()));
    set_dw("EstimatedSize", size_kb);
    set_dw("NoModify", 1);
    set_dw("NoRepair", 1);

    unsafe { RegCloseKey(hkey) };
    Ok(())
}

fn resolve_user_desktop_dir() -> PathBuf {
    if let Ok(out) = Command::new("powershell")
        .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", "[Environment]::GetFolderPath('Desktop')"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
    {
        if out.status.success() {
            let trimmed = String::from_utf8_lossy(&out.stdout).trim().to_owned();
            if !trimmed.is_empty() {
                return PathBuf::from(trimmed);
            }
        }
    }
    env::var_os("USERPROFILE")
        .map(|p| PathBuf::from(p).join("Desktop"))
        .unwrap_or_else(|| PathBuf::from(r"C:\Users\Public\Desktop"))
}

fn create_shortcut(lnk: &Path, target: &Path, workdir: &Path, desc: &str) -> Result<(), String> {
    let lnk_s = lnk.to_string_lossy().replace('\'', "''");
    let tgt_s = target.to_string_lossy().replace('\'', "''");
    let wd_s = workdir.to_string_lossy().replace('\'', "''");
    let ds_s = desc.replace('\'', "''");

    let script = format!(
        "$w = New-Object -ComObject WScript.Shell; $s = $w.CreateShortcut('{lnk_s}'); $s.TargetPath = '{tgt_s}'; $s.WorkingDirectory = '{wd_s}'; $s.IconLocation = '{tgt_s},0'; $s.Description = '{ds_s}'; $s.Save()"
    );
    let out = Command::new("powershell")
        .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).into_owned());
    }
    Ok(())
}

fn launch_user_process(exe: &Path) {
    if is_elevated() {
        // Explorer runs in the logged-in user's standard medium-integrity desktop token.
        let _ = Command::new("explorer.exe").arg(exe).spawn();
    } else {
        let _ = Command::new(exe).spawn();
    }
}

struct InstallerUi {
    opts: Mutex<InstallOptions>,
    installing: AtomicBool,
    done: AtomicBool,
    failed: AtomicBool,
    path_error: AtomicBool,
    progress: AtomicU32,
    tick_phase: AtomicU32,
    hover_id: AtomicU32,
    status_line: Mutex<String>,

    close_rect: Mutex<RECT>,
    min_rect: Mutex<RECT>,
    dir_rect: Mutex<RECT>,
    browse_rect: Mutex<RECT>,
    chk_service_rect: Mutex<RECT>,
    chk_desktop_rect: Mutex<RECT>,
    chk_startmenu_rect: Mutex<RECT>,
    chk_launch_rect: Mutex<RECT>,
    cta_rect: Mutex<RECT>,

    hwnd_dir_edit: AtomicUsize,
    hwnd_browse: AtomicUsize,
    hwnd_chk_service: AtomicUsize,
    hwnd_chk_desktop: AtomicUsize,
    hwnd_chk_startmenu: AtomicUsize,
    hwnd_chk_launch: AtomicUsize,
    hwnd_status: AtomicUsize,
    hwnd_cta: AtomicUsize,
    hwnd_min: AtomicUsize,
    hwnd_close: AtomicUsize,
    font_body: AtomicUsize,
    font_bold: AtomicUsize,
    brush_bg: AtomicUsize,
    brush_card: AtomicUsize,
    brush_field: AtomicUsize,
}

static mut GLOBAL_UI: Option<Arc<InstallerUi>> = None;

fn ui_ref() -> &'static Arc<InstallerUi> {
    unsafe { (*ptr::addr_of!(GLOBAL_UI)).as_ref().expect("ui state") }
}

fn quote_cli_arg(s: &str) -> String {
    format!("\"{}\"", s.replace('"', ""))
}

fn build_elevated_args(opts: &InstallOptions, silent: bool) -> String {
    let mut parts = vec![
        "--dir".to_owned(),
        quote_cli_arg(&opts.install_dir.to_string_lossy()),
    ];
    if silent {
        parts.push("--silent".to_owned());
    } else {
        parts.push("--auto-install".to_owned());
    }
    if !opts.install_service {
        parts.push("--no-service".to_owned());
    }
    if !opts.desktop_shortcut {
        parts.push("--no-desktop".to_owned());
    }
    if !opts.start_menu_shortcut {
        parts.push("--no-startmenu".to_owned());
    }
    if !opts.launch_after {
        parts.push("--no-launch".to_owned());
    }
    parts.join(" ")
}

fn needs_elevation(opts: &InstallOptions) -> bool {
    if opts.install_service {
        return true;
    }
    let dir_low = opts.install_dir.to_string_lossy().to_ascii_lowercase();
    dir_low.contains("program files") || dir_low.starts_with(r"c:\windows")
}

fn browse_folder(owner: HWND) -> Option<PathBuf> {
    let mut display_buf = [0_u16; 260];
    let title = wide("Select Mirrly TG Proxy installation folder");
    let mut bi = BROWSEINFOW {
        hwndOwner: owner,
        pidlRoot: ptr::null_mut(),
        pszDisplayName: display_buf.as_mut_ptr(),
        lpszTitle: title.as_ptr(),
        ulFlags: BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE,
        lpfn: None,
        lParam: 0,
        iImage: 0,
    };
    let pidl = unsafe { SHBrowseForFolderW(&mut bi) };
    if pidl.is_null() {
        return None;
    }
    let mut path_buf = [0_u16; 520];
    let ok = unsafe { SHGetPathFromIDListW(pidl, path_buf.as_mut_ptr()) };
    unsafe { CoTaskMemFree(pidl as *const _) };
    if ok == 0 {
        return None;
    }
    let len = path_buf.iter().position(|&c| c == 0).unwrap_or(path_buf.len());
    let chosen = PathBuf::from(String::from_utf16_lossy(&path_buf[..len]));
    if chosen
        .file_name()
        .map(|n| n.to_string_lossy().eq_ignore_ascii_case("Mirrly Proxy"))
        .unwrap_or(false)
    {
        Some(chosen)
    } else {
        Some(chosen.join("Mirrly Proxy"))
    }
}

fn main() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    let args: Vec<String> = env::args().collect();
    let silent = args.iter().any(|a| a == "--silent" || a == "/S");
    let auto_install = args.iter().any(|a| a == "--auto-install");

    let mut opts = InstallOptions::default();
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--dir" if i + 1 < args.len() => {
                opts.install_dir = PathBuf::from(&args[i + 1]);
                i += 2;
                continue;
            }
            "--no-service" => opts.install_service = false,
            "--no-desktop" => opts.desktop_shortcut = false,
            "--no-startmenu" => opts.start_menu_shortcut = false,
            "--no-launch" => opts.launch_after = false,
            _ => {}
        }
        i += 1;
    }

    if silent {
        if let Err(err) = install_guard::validate_install_dir(&opts.install_dir) {
            eprintln!("{err}");
            std::process::exit(1);
        }
        if !is_elevated() && needs_elevation(&opts) {
            if elevate_self(&build_elevated_args(&opts, true)) {
                return;
            }
        }
        if let Err(err) = run_install(&opts, |_, _| {}) {
            eprintln!("{err}");
            std::process::exit(1);
        }
        return;
    }

    let st = Arc::new(InstallerUi {
        opts: Mutex::new(opts),
        installing: AtomicBool::new(false),
        done: AtomicBool::new(false),
        failed: AtomicBool::new(false),
        path_error: AtomicBool::new(false),
        progress: AtomicU32::new(0),
        tick_phase: AtomicU32::new(0),
        hover_id: AtomicU32::new(0),
        status_line: Mutex::new("Готов к установке".to_owned()),
        close_rect: Mutex::new(empty_rc()),
        min_rect: Mutex::new(empty_rc()),
        dir_rect: Mutex::new(empty_rc()),
        browse_rect: Mutex::new(empty_rc()),
        chk_service_rect: Mutex::new(empty_rc()),
        chk_desktop_rect: Mutex::new(empty_rc()),
        chk_startmenu_rect: Mutex::new(empty_rc()),
        chk_launch_rect: Mutex::new(empty_rc()),
        cta_rect: Mutex::new(empty_rc()),
        hwnd_dir_edit: AtomicUsize::new(0),
        hwnd_browse: AtomicUsize::new(0),
        hwnd_chk_service: AtomicUsize::new(0),
        hwnd_chk_desktop: AtomicUsize::new(0),
        hwnd_chk_startmenu: AtomicUsize::new(0),
        hwnd_chk_launch: AtomicUsize::new(0),
        hwnd_status: AtomicUsize::new(0),
        hwnd_cta: AtomicUsize::new(0),
        hwnd_min: AtomicUsize::new(0),
        hwnd_close: AtomicUsize::new(0),
        font_body: AtomicUsize::new(0),
        font_bold: AtomicUsize::new(0),
        brush_bg: AtomicUsize::new(0),
        brush_card: AtomicUsize::new(0),
        brush_field: AtomicUsize::new(0),
    });
    unsafe {
        GLOBAL_UI = Some(st);
    }

    let hinst = unsafe { GetModuleHandleW(ptr::null()) };
    let cls_name = wide("MirrlyInstallerWnd");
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

    let title = wide("Mirrly TG Proxy — Установка");
    let win_w = 560;
    let win_h = 456;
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
        create_installer_controls(hwnd, hinst, win_w, win_h);
        let pref = DWMWCP_ROUND;
        let mut anim_enabled = 1_i32;
        unsafe {
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &pref as *const u32 as *const _,
                mem::size_of::<u32>() as u32,
            );
            ShowWindow(hwnd, SW_SHOW);
            let _ = SystemParametersInfoW(
                SPI_GETCLIENTAREAANIMATION,
                0,
                &raw mut anim_enabled as *mut _,
                0,
            );
            if anim_enabled != 0 {
                SetTimer(hwnd, TIMER_ORBIT, 33, None);
            }
        }
        let cta_hwnd = ui_ref().hwnd_cta.load(Ordering::Acquire) as HWND;
        if !cta_hwnd.is_null() {
            unsafe { SetFocus(cta_hwnd) };
        }
        if auto_install {
            trigger_install(hwnd);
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

fn sync_installer_controls_state() {
    let st = ui_ref();
    let is_installing = st.installing.load(Ordering::Acquire);
    let is_done = st.done.load(Ordering::Acquire);
    let is_failed = st.failed.load(Ordering::Acquire);
    let status_str = st.status_line.lock().expect("status").clone();

    let status_hwnd = load_hwnd(&st.hwnd_status);
    if !status_hwnd.is_null() {
        let sw = wide(&status_str);
        unsafe {
            SetWindowTextW(status_hwnd, sw.as_ptr());
            NotifyWinEvent(EVENT_OBJECT_NAMECHANGE_VAL, status_hwnd, OBJID_CLIENT_VAL, 0);
        }
    }

    let cta_hwnd = load_hwnd(&st.hwnd_cta);
    if !cta_hwnd.is_null() {
        let cta_label = if is_done {
            "Готово"
        } else if is_failed {
            "Закрыть"
        } else if is_installing {
            "Установка..."
        } else {
            "Установить"
        };
        let cw = wide(cta_label);
        unsafe {
            SetWindowTextW(cta_hwnd, cw.as_ptr());
            EnableWindow(cta_hwnd, if is_installing && !is_done && !is_failed { 0 } else { 1 });
        }
        if is_done || is_failed {
            unsafe {
                SetFocus(cta_hwnd);
                NotifyWinEvent(EVENT_OBJECT_NAMECHANGE_VAL, cta_hwnd, OBJID_CLIENT_VAL, 0);
            }
        }
    }

    let edit_en = if is_installing || is_done || is_failed { 0 } else { 1 };
    for slot in [
        &st.hwnd_dir_edit,
        &st.hwnd_browse,
        &st.hwnd_chk_service,
        &st.hwnd_chk_desktop,
        &st.hwnd_chk_startmenu,
        &st.hwnd_chk_launch,
    ] {
        let h = load_hwnd(slot);
        if !h.is_null() {
            unsafe { EnableWindow(h, edit_en) };
        }
    }
}

fn create_installer_controls(hwnd: HWND, hinst: *mut std::ffi::c_void, w: i32, h: i32) {
    let st = ui_ref();
    let opts = st.opts.lock().expect("opts").clone();
    let face = wide("Segoe UI");
    let f_body = unsafe { CreateFontW(-14, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, face.as_ptr()) };
    let f_bold = unsafe { CreateFontW(-15, 0, 0, 0, 600, 0, 0, 0, 1, 0, 0, 5, 0, face.as_ptr()) };
    st.font_body.store(f_body as usize, Ordering::Release);
    st.font_bold.store(f_bold as usize, Ordering::Release);

    unsafe {
        st.brush_bg.store(CreateSolidBrush(0x0010_0A08) as usize, Ordering::Release);
        st.brush_card.store(CreateSolidBrush(0x0014_0F0B) as usize, Ordering::Release);
        st.brush_field.store(CreateSolidBrush(0x0014_0F0B) as usize, Ordering::Release);
    }

    let mk_child = |cls: &str, text: &str, style: u32, x: i32, y: i32, cw: i32, ch: i32, id: usize, bold: bool| -> HWND {
        let cw_str = wide(cls);
        let tw_str = wide(text);
        let child = unsafe {
            CreateWindowExW(
                0,
                cw_str.as_ptr(),
                tw_str.as_ptr(),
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
        if !child.is_null() {
            let font = if bold { f_bold } else { f_body };
            if !font.is_null() {
                unsafe { SendMessageW(child, WM_SETFONT, font as WPARAM, 1) };
            }
        }
        child
    };

    // Static label right before EDIT in tab/Z-order makes screen readers announce the edit field name.
    let _ = mk_child(
        "STATIC",
        "Папка установки",
        WS_CHILD | WS_VISIBLE,
        26,
        107,
        200,
        18,
        IDC_DIR_LABEL,
        false,
    );
    let h_edit = mk_child(
        "EDIT",
        &opts.install_dir.to_string_lossy(),
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | ES_LEFT as u32 | ES_AUTOHSCROLL as u32,
        34,
        136,
        w - 160,
        20,
        IDC_DIR_EDIT,
        false,
    );
    st.hwnd_dir_edit.store(h_edit as usize, Ordering::Release);

    let h_browse = mk_child(
        "BUTTON",
        "Обзор",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_OWNERDRAW as u32,
        w - 108,
        128,
        84,
        34,
        IDC_BROWSE,
        true,
    );
    st.hwnd_browse.store(h_browse as usize, Ordering::Release);

    let mk_chk = |id: usize, text: &str, row_y: i32, row_h: i32, checked: bool| -> HWND {
        let by = row_y + (row_h - 18) / 2;
        let ch = mk_child(
            "BUTTON",
            text,
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_AUTOCHECKBOX as u32,
            38,
            by,
            18,
            18,
            id,
            false,
        );
        if !ch.is_null() {
            unsafe {
                SendMessageW(
                    ch,
                    BM_SETCHECK_MSG,
                    if checked { BST_CHECKED_VAL } else { BST_UNCHECKED_VAL },
                    0,
                );
            }
        }
        ch
    };

    st.hwnd_chk_service.store(
        mk_chk(
            IDC_CHK_SERVICE,
            "Системная служба VPN — позволяет включать туннель без подтверждения прав администратора",
            178,
            48,
            opts.install_service,
        ) as usize,
        Ordering::Release,
    );
    st.hwnd_chk_desktop.store(
        mk_chk(IDC_CHK_DESKTOP, "Ярлык на рабочем столе", 228, 35, opts.desktop_shortcut) as usize,
        Ordering::Release,
    );
    st.hwnd_chk_startmenu.store(
        mk_chk(IDC_CHK_STARTMENU, "Добавить в меню Пуск", 264, 35, opts.start_menu_shortcut) as usize,
        Ordering::Release,
    );
    st.hwnd_chk_launch.store(
        mk_chk(IDC_CHK_LAUNCH, "Запустить после установки", 300, 35, opts.launch_after) as usize,
        Ordering::Release,
    );

    let h_status = mk_child(
        "STATIC",
        "Готов к установке",
        WS_CHILD | WS_VISIBLE,
        26,
        348,
        w - 52,
        20,
        IDC_STATUS,
        true,
    );
    st.hwnd_status.store(h_status as usize, Ordering::Release);

    let h_cta = mk_child(
        "BUTTON",
        "Установить",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_OWNERDRAW as u32,
        w - 200,
        h - 62,
        176,
        40,
        IDC_CTA,
        true,
    );
    st.hwnd_cta.store(h_cta as usize, Ordering::Release);

    let h_min = mk_child(
        "BUTTON",
        "Свернуть",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_OWNERDRAW as u32,
        w - 78,
        18,
        26,
        26,
        IDC_MIN,
        false,
    );
    st.hwnd_min.store(h_min as usize, Ordering::Release);

    let h_close = mk_child(
        "BUTTON",
        "Закрыть",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_OWNERDRAW as u32,
        w - 46,
        18,
        26,
        26,
        IDC_CLOSE,
        false,
    );
    st.hwnd_close.store(h_close as usize, Ordering::Release);
}

fn empty_rc() -> RECT {
    RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    }
}

fn pt_in(r: &RECT, x: i32, y: i32) -> bool {
    x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
}

fn update_dir_validation_feedback(dir: &Path) -> bool {
    let st = ui_ref();
    match install_guard::validate_install_dir(dir) {
        Ok(_) => {
            st.path_error.store(false, Ordering::Release);
            *st.status_line.lock().expect("status") = "Готов к установке".to_owned();
            true
        }
        Err(err) => {
            st.path_error.store(true, Ordering::Release);
            *st.status_line.lock().expect("status") = err;
            false
        }
    }
}

fn trigger_install(hwnd: HWND) {
    let st = ui_ref();
    let mut opts = st.opts.lock().expect("opts").clone();
    match install_guard::validate_install_dir(&opts.install_dir) {
        Ok(valid_dir) => {
            st.path_error.store(false, Ordering::Release);
            opts.install_dir = valid_dir;
        }
        Err(err) => {
            st.path_error.store(true, Ordering::Release);
            *st.status_line.lock().expect("status") = err;
            sync_installer_controls_state();
            unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
            return;
        }
    }
    if !is_elevated() && needs_elevation(&opts) {
        if elevate_self(&build_elevated_args(&opts, false)) {
            unsafe { DestroyWindow(hwnd) };
            return;
        }
    }

    if st.installing.swap(true, Ordering::AcqRel) {
        return;
    }
    sync_installer_controls_state();

    let st_bg = Arc::clone(st);
    let hwnd_val = hwnd as usize;
    thread::spawn(move || {
        let res = run_install(&opts, |pct, label| {
            st_bg.progress.store(pct, Ordering::Release);
            *st_bg.status_line.lock().expect("status") = label.to_owned();
            unsafe {
                PostMessageW(hwnd_val as HWND, WM_APP_PROGRESS, 0, 0);
            }
        });
        match res {
            Ok(()) => {
                st_bg.progress.store(100, Ordering::Release);
                st_bg.done.store(true, Ordering::Release);
            }
            Err(err) => {
                st_bg.failed.store(true, Ordering::Release);
                *st_bg.status_line.lock().expect("status") = err;
            }
        }
        unsafe {
            PostMessageW(hwnd_val as HWND, WM_APP_PROGRESS, 0, 0);
        }
    });
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => 1,
        WM_TIMER => {
            let st = ui_ref();
            st.tick_phase.fetch_add(1, Ordering::Relaxed);
            let orbit_rc = RECT {
                left: 14,
                top: 14,
                right: 98,
                bottom: 94,
            };
            unsafe { InvalidateRect(hwnd, &raw const orbit_rc, 0) };
            0
        }
        DM_GETDEFID_MSG => ((DC_HASDEFID_VAL << 16) | IDC_CTA) as LRESULT,
        WM_KEYDOWN => {
            if wparam as u16 == VK_ESCAPE && !ui_ref().installing.load(Ordering::Acquire) {
                unsafe { DestroyWindow(hwnd) };
                return 0;
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_CTLCOLOREDIT => {
            let hdc = wparam as HDC;
            unsafe {
                SetTextColor(hdc, 0x00FA_F6F4);
                SetBkColor(hdc, 0x0014_0F0B);
            }
            ui_ref().brush_field.load(Ordering::Acquire) as LRESULT
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
            let hdc = wparam as HDC;
            let ctrl = lparam as HWND;
            let st = ui_ref();
            if ctrl == load_hwnd(&st.hwnd_status) {
                let col: COLORREF = if st.failed.load(Ordering::Acquire) || st.path_error.load(Ordering::Acquire) {
                    0x006C_5CFF
                } else {
                    0x00D4_F500
                };
                unsafe {
                    SetTextColor(hdc, col);
                    SetBkColor(hdc, 0x0010_0A08);
                }
                return st.brush_bg.load(Ordering::Acquire) as LRESULT;
            }
            let is_chk = [
                load_hwnd(&st.hwnd_chk_service),
                load_hwnd(&st.hwnd_chk_desktop),
                load_hwnd(&st.hwnd_chk_startmenu),
                load_hwnd(&st.hwnd_chk_launch),
            ]
            .contains(&ctrl);
            if is_chk {
                unsafe {
                    SetTextColor(hdc, 0x00FA_F6F4);
                    SetBkColor(hdc, 0x0014_0F0B);
                }
                return st.brush_card.load(Ordering::Acquire) as LRESULT;
            }
            unsafe {
                SetTextColor(hdc, 0x00B3_A198);
                SetBkColor(hdc, 0x0010_0A08);
            }
            st.brush_bg.load(Ordering::Acquire) as LRESULT
        }
        WM_DRAWITEM => {
            let dis = unsafe { &*(lparam as *const DRAWITEMSTRUCT) };
            paint_owner_button(dis);
            1
        }
        WM_COMMAND => {
            let id = wparam & 0xFFFF;
            let code = ((wparam >> 16) & 0xFFFF) as u16;
            let st = ui_ref();
            if code == EN_CHANGE_CODE && id == IDC_DIR_EDIT && !st.installing.load(Ordering::Acquire) {
                let h_edit = load_hwnd(&st.hwnd_dir_edit);
                if !h_edit.is_null() {
                    let mut buf = [0_u16; 520];
                    let n = unsafe { GetWindowTextW(h_edit, buf.as_mut_ptr(), buf.len() as i32) };
                    let raw = if n > 0 {
                        String::from_utf16_lossy(&buf[..n as usize]).trim().to_owned()
                    } else {
                        String::new()
                    };
                    let new_dir = PathBuf::from(&raw);
                    st.opts.lock().expect("o").install_dir = new_dir.clone();
                    update_dir_validation_feedback(&new_dir);
                    sync_installer_controls_state();
                    unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
                }
                return 0;
            }
            if code == BN_CLICKED_CODE {
                match id {
                    IDC_CLOSE => {
                        unsafe { DestroyWindow(hwnd) };
                        return 0;
                    }
                    IDC_MIN => {
                        unsafe { ShowWindow(hwnd, SW_MINIMIZE) };
                        return 0;
                    }
                    IDC_BROWSE if !st.installing.load(Ordering::Acquire) => {
                        if let Some(chosen) = browse_folder(hwnd) {
                            st.opts.lock().expect("o").install_dir = chosen.clone();
                            let h_edit = load_hwnd(&st.hwnd_dir_edit);
                            if !h_edit.is_null() {
                                let w = wide(&chosen.to_string_lossy());
                                unsafe { SetWindowTextW(h_edit, w.as_ptr()) };
                            }
                            update_dir_validation_feedback(&chosen);
                            sync_installer_controls_state();
                        }
                        unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
                        return 0;
                    }
                    IDC_CTA => {
                        if st.done.load(Ordering::Acquire) || st.failed.load(Ordering::Acquire) {
                            unsafe { DestroyWindow(hwnd) };
                        } else {
                            trigger_install(hwnd);
                        }
                        return 0;
                    }
                    IDC_CHK_SERVICE | IDC_CHK_DESKTOP | IDC_CHK_STARTMENU | IDC_CHK_LAUNCH
                        if !st.installing.load(Ordering::Acquire) =>
                    {
                        let h_chk = lparam as HWND;
                        let checked = if !h_chk.is_null() {
                            unsafe { SendMessageW(h_chk, BM_GETCHECK_MSG, 0, 0) as usize == BST_CHECKED_VAL }
                        } else {
                            false
                        };
                        {
                            let mut g = st.opts.lock().expect("o");
                            match id {
                                IDC_CHK_SERVICE => g.install_service = checked,
                                IDC_CHK_DESKTOP => g.desktop_shortcut = checked,
                                IDC_CHK_STARTMENU => g.start_menu_shortcut = checked,
                                IDC_CHK_LAUNCH => g.launch_after = checked,
                                _ => {}
                            }
                        }
                        unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
                        return 0;
                    }
                    _ => {}
                }
            }
            0
        }
        WM_NCHITTEST => {
            let x = (lparam & 0xFFFF) as i16 as i32;
            let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
            let st = ui_ref();
            let close_r = *st.close_rect.lock().expect("c");
            let min_r = *st.min_rect.lock().expect("m");
            if y < 60 && !pt_in(&close_r, x, y) && !pt_in(&min_r, x, y) {
                return HTCAPTION as LRESULT;
            }
            HTCLIENT as LRESULT
        }
        WM_MOUSEMOVE => {
            let x = (lparam & 0xFFFF) as i16 as i32;
            let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
            let st = ui_ref();
            let next_hover = if pt_in(&st.close_rect.lock().expect("c"), x, y) {
                1
            } else if pt_in(&st.browse_rect.lock().expect("b"), x, y) {
                2
            } else if pt_in(&st.cta_rect.lock().expect("cta"), x, y) {
                3
            } else if pt_in(&st.min_rect.lock().expect("m"), x, y) {
                4
            } else {
                0
            };
            st.hover_id.store(next_hover, Ordering::Release);
            0
        }
        WM_LBUTTONDOWN => {
            let x = (lparam & 0xFFFF) as i16 as i32;
            let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
            let st = ui_ref();

            if pt_in(&st.close_rect.lock().expect("c"), x, y) {
                unsafe { DestroyWindow(hwnd) };
                return 0;
            }
            if pt_in(&st.min_rect.lock().expect("m"), x, y) {
                unsafe { ShowWindow(hwnd, SW_MINIMIZE) };
                return 0;
            }
            if pt_in(&st.cta_rect.lock().expect("cta"), x, y) {
                if st.done.load(Ordering::Acquire) || st.failed.load(Ordering::Acquire) {
                    unsafe { DestroyWindow(hwnd) };
                } else {
                    trigger_install(hwnd);
                }
                return 0;
            }

            if !st.installing.load(Ordering::Acquire) {
                let toggle_row = |rect_mutex: &Mutex<RECT>, slot: &AtomicUsize| -> bool {
                    if pt_in(&rect_mutex.lock().expect("chk"), x, y) {
                        let ch = load_hwnd(slot);
                        if !ch.is_null() {
                            unsafe {
                                SetFocus(ch);
                                SendMessageW(ch, BM_CLICK_MSG, 0, 0);
                            }
                        }
                        return true;
                    }
                    false
                };
                if pt_in(&st.browse_rect.lock().expect("b"), x, y) {
                    if let Some(chosen) = browse_folder(hwnd) {
                        st.opts.lock().expect("o").install_dir = chosen.clone();
                        let h_edit = load_hwnd(&st.hwnd_dir_edit);
                        if !h_edit.is_null() {
                            let w = wide(&chosen.to_string_lossy());
                            unsafe { SetWindowTextW(h_edit, w.as_ptr()) };
                        }
                        update_dir_validation_feedback(&chosen);
                        sync_installer_controls_state();
                    }
                    unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
                    return 0;
                }
                if toggle_row(&st.chk_service_rect, &st.hwnd_chk_service)
                    || toggle_row(&st.chk_desktop_rect, &st.hwnd_chk_desktop)
                    || toggle_row(&st.chk_startmenu_rect, &st.hwnd_chk_startmenu)
                    || toggle_row(&st.chk_launch_rect, &st.hwnd_chk_launch)
                {
                    return 0;
                }
            }
            0
        }
        WM_APP_PROGRESS => {
            sync_installer_controls_state();
            unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
            0
        }
        WM_PAINT => {
            paint_installer(hwnd);
            0
        }
        WM_CLOSE => {
            unsafe { DestroyWindow(hwnd) };
            0
        }
        WM_DESTROY => {
            let st = ui_ref();
            unsafe {
                let _ = KillTimer(hwnd, TIMER_ORBIT);
                for h_slot in [
                    &st.font_body,
                    &st.font_bold,
                    &st.brush_bg,
                    &st.brush_card,
                    &st.brush_field,
                ] {
                    let h = h_slot.swap(0, Ordering::AcqRel);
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

fn paint_installer(hwnd: HWND) {
    let mut ps: PAINTSTRUCT = unsafe { mem::zeroed() };
    let hdc_screen = unsafe { BeginPaint(hwnd, &mut ps) };
    let mut rc: RECT = unsafe { mem::zeroed() };
    unsafe { GetClientRect(hwnd, &mut rc) };

    let w = (rc.right - rc.left).max(1);
    let h = (rc.bottom - rc.top).max(1);
    let hdc = unsafe { CreateCompatibleDC(hdc_screen) };
    let hbmp = unsafe { CreateCompatibleBitmap(hdc_screen, w, h) };
    let old_bmp = unsafe { SelectObject(hdc, hbmp as _) };

    let st = ui_ref();
    let opts = st.opts.lock().expect("o").clone();
    let phase = st.tick_phase.load(Ordering::Relaxed) as f32 * 0.055;
    let hover = st.hover_id.load(Ordering::Acquire);
    let is_installing = st.installing.load(Ordering::Acquire);
    let is_done = st.done.load(Ordering::Acquire);
    let is_failed = st.failed.load(Ordering::Acquire);
    let pct = st.progress.load(Ordering::Acquire).min(100);
    let status_str = st.status_line.lock().expect("st").clone();

    if let Some(gc) = D2dCanvas::from_hdc(hdc, w as f32, h as f32) {
        // 1. Header: Mascot Orbit + Dynamic Title & Version Pill + Subtitle
        gc.draw_mirrly_hero(56.0, 54.0, phase, is_installing || is_done);

        let title_txt = "Mirrly TG Proxy";
        let title_x = 100.0_f32;
        let title_w = gc.measure_text_width(title_txt, 19.5, true).ceil();
        gc.draw_text(
            title_txt,
            RectF { x: title_x, y: 24.0, w: title_w + 10.0, h: 28.0 },
            19.5,
            true,
            ARGB_TEXT,
            0,
            false,
        );

        let badge_x = title_x + title_w + 12.0;
        let ver_txt = format!("v{APP_VERSION}");
        let badge_w = (gc.measure_text_width(&ver_txt, 10.5, true) + 18.0).max(50.0);
        gc.draw_round_box(
            badge_x,
            28.5,
            badge_w,
            20.0,
            10.0,
            Some(0x1800F5D4),
            Some((0x5500F5D4, 1.0)),
        );
        gc.draw_text(
            &ver_txt,
            RectF { x: badge_x, y: 28.5, w: badge_w, h: 20.0 },
            10.5,
            true,
            ARGB_ACCENT,
            1,
            false,
        );

        gc.draw_text(
            "Локальный прокси Telegram и системный VPN",
            RectF { x: title_x, y: 56.0, w: 340.0, h: 20.0 },
            12.0,
            false,
            ARGB_MUTED,
            0,
            false,
        );

        // Window chrome child controls (IDC_MIN / IDC_CLOSE) clip via WS_CLIPCHILDREN
        let (min_rc, _) = rect_i(w - 78, 18, 26, 26);
        *st.min_rect.lock().expect("m") = min_rc;

        let (cls_rc, _) = rect_i(w - 46, 18, 26, 26);
        *st.close_rect.lock().expect("c") = cls_rc;

        // Subtle divider below header
        gc.draw_line(24.0, 98.0, (w - 24) as f32, 98.0, ARGB_DIVIDER, 1.0);

        // 2. Install directory bar (border drawn slightly around native EDIT HWND, browse button is BS_OWNERDRAW)
        gc.draw_text(
            "Папка установки",
            RectF { x: 26.0, y: 107.0, w: 200.0, h: 18.0 },
            11.5,
            false,
            ARGB_MUTED,
            0,
            false,
        );
        let (dir_rc, dir_rf) = rect_i(24, 128, w - 140, 34);
        *st.dir_rect.lock().expect("d") = dir_rc;
        gc.draw_round_box(dir_rf.x, dir_rf.y, dir_rf.w, dir_rf.h, 10.0, Some(ARGB_FIELD), Some((ARGB_BORDER, 1.0)));

        let (br_rc, _) = rect_i(w - 108, 128, 84, 34);
        *st.browse_rect.lock().expect("b") = br_rc;

        // 3. Grouped Outline Options Card (1px hairlines, clean Russian copy)
        let card_x = 24.0_f32;
        let card_y = 176.0_f32;
        let card_w = (w - 48) as f32;
        let card_h = 160.0_f32;
        gc.draw_round_box(card_x, card_y, card_w, card_h, 14.0, Some(ARGB_CARD), Some((ARGB_BORDER, 1.0)));

        let draw_opt = |row_y: i32, row_h: i32, checked: bool, title: &str, subtitle: Option<&str>, rect_out: &Mutex<RECT>| {
            let (rc_i, _) = rect_i(32, row_y, w - 64, row_h);
            *rect_out.lock().expect("chk") = rc_i;

            let bx = 38.0_f32;
            let by = row_y as f32 + (row_h as f32 - 18.0) * 0.5;
            gc.draw_round_box(
                bx,
                by,
                18.0,
                18.0,
                5.5,
                Some(if checked { 0x2600F5D4 } else { 0xFF131720 }),
                Some((if checked { ARGB_ACCENT } else { 0xFF3E4658 }, 1.2)),
            );
            if checked {
                gc.draw_check_mark(bx, by, 18.0, ARGB_ACCENT);
            }

            if let Some(sub) = subtitle {
                gc.draw_text(
                    title,
                    RectF { x: 66.0, y: row_y as f32 + 6.0, w: card_w - 50.0, h: 19.0 },
                    12.5,
                    true,
                    if checked { ARGB_TEXT } else { ARGB_MUTED },
                    0,
                    false,
                );
                gc.draw_text(
                    sub,
                    RectF { x: 66.0, y: row_y as f32 + 25.0, w: card_w - 50.0, h: 16.0 },
                    10.5,
                    false,
                    ARGB_MUTED,
                    0,
                    false,
                );
            } else {
                gc.draw_text(
                    title,
                    RectF { x: 66.0, y: row_y as f32, w: card_w - 50.0, h: row_h as f32 },
                    12.5,
                    false,
                    if checked { ARGB_TEXT } else { ARGB_MUTED },
                    0,
                    false,
                );
            }
        };

        draw_opt(
            178,
            48,
            opts.install_service,
            "Системная служба VPN",
            Some("Позволяет включать туннель без подтверждения прав администратора"),
            &st.chk_service_rect,
        );
        if unsafe { GetFocus() == load_hwnd(&st.hwnd_chk_service) } {
            gc.draw_round_box(card_x + 6.0, 180.0, card_w - 12.0, 44.0, 9.0, None, Some((ARGB_ACCENT, 1.4)));
        }
        gc.draw_line(card_x + 12.0, 227.0, card_x + card_w - 12.0, 227.0, ARGB_DIVIDER, 1.0);
        draw_opt(228, 35, opts.desktop_shortcut, "Ярлык на рабочем столе", None, &st.chk_desktop_rect);
        if unsafe { GetFocus() == load_hwnd(&st.hwnd_chk_desktop) } {
            gc.draw_round_box(card_x + 6.0, 230.0, card_w - 12.0, 31.0, 9.0, None, Some((ARGB_ACCENT, 1.4)));
        }
        gc.draw_line(card_x + 12.0, 263.0, card_x + card_w - 12.0, 263.0, ARGB_DIVIDER, 1.0);
        draw_opt(264, 35, opts.start_menu_shortcut, "Добавить в меню «Пуск»", None, &st.chk_startmenu_rect);
        if unsafe { GetFocus() == load_hwnd(&st.hwnd_chk_startmenu) } {
            gc.draw_round_box(card_x + 6.0, 266.0, card_w - 12.0, 31.0, 9.0, None, Some((ARGB_ACCENT, 1.4)));
        }
        gc.draw_line(card_x + 12.0, 299.0, card_x + card_w - 12.0, 299.0, ARGB_DIVIDER, 1.0);
        draw_opt(300, 35, opts.launch_after, "Запустить после установки", None, &st.chk_launch_rect);
        if unsafe { GetFocus() == load_hwnd(&st.hwnd_chk_launch) } {
            gc.draw_round_box(card_x + 6.0, 302.0, card_w - 12.0, 31.0, 9.0, None, Some((ARGB_ACCENT, 1.4)));
        }

        // 4. Status + Neon Gradient Progress Bar + CTA Button
        let _ = status_str;
        gc.draw_gradient_bar(24.0, 374.0, (w - 48) as f32, 6.0, pct);

        if opts.install_service && !is_installing && !is_done {
            gc.draw_text(
                "Потребуются права администратора",
                RectF { x: 26.0, y: (h - 54) as f32, w: 260.0, h: 26.0 },
                11.0,
                false,
                ARGB_MUTED,
                0,
                false,
            );
        }

        let (cta_rc, _) = rect_i(w - 200, h - 62, 176, 40);
        *st.cta_rect.lock().expect("cta") = cta_rc;
        let _ = hover;
        let _ = is_failed;
        let _ = ARGB_DANGER;
    }

    unsafe {
        BitBlt(hdc_screen, 0, 0, w, h, hdc, 0, 0, SRCCOPY);
        SelectObject(hdc, old_bmp);
        DeleteObject(hbmp as _);
        DeleteDC(hdc);
        EndPaint(hwnd, &ps);
    }
}

fn paint_owner_button(dis: &DRAWITEMSTRUCT) {
    let st = ui_ref();
    let id = dis.CtlID as usize;
    let focused = (dis.itemState & ODS_FOCUS) != 0;
    let pressed = (dis.itemState & ODS_SELECTED) != 0;
    let disabled = (dis.itemState & ODS_DISABLED) != 0;
    let hdc = dis.hDC;
    let mut rc = dis.rcItem;

    let bg = unsafe { CreateSolidBrush(0x0010_0A08) };
    unsafe { FillRect(hdc, &rc, bg) };
    unsafe { DeleteObject(bg as _) };

    let is_failed = st.failed.load(Ordering::Acquire);
    let hover = st.hover_id.load(Ordering::Acquire);

    let (fill_col, border_col, txt_col, radius, label): (COLORREF, COLORREF, COLORREF, i32, &str) = match id {
        IDC_CLOSE => (
            if pressed || hover == 1 { 0x0024_182D } else { 0x0010_0A08 },
            if focused { 0x00D4_F500 } else if hover == 1 { 0x006C_5CFF } else { 0x0024_1D1A },
            if hover == 1 { 0x006C_5CFF } else { 0x00B3_A198 },
            8,
            "",
        ),
        IDC_MIN => (
            if pressed || hover == 4 { 0x0020_1A16 } else { 0x0010_0A08 },
            if focused { 0x00D4_F500 } else if hover == 4 { 0x00B3_A198 } else { 0x0024_1D1A },
            if hover == 4 { 0x00FA_F6F4 } else { 0x00B3_A198 },
            8,
            "",
        ),
        IDC_BROWSE => (
            if pressed { 0x0028_221C } else if hover == 2 { 0x0020_1A16 } else { 0x0014_0F0B },
            if focused || hover == 2 { 0x00D4_F500 } else { 0x0040_3830 },
            if disabled { 0x0078_6F68 } else { 0x00FA_F6F4 },
            10,
            "Обзор",
        ),
        _ => {
            let lbl = if st.done.load(Ordering::Acquire) {
                "Готово"
            } else if is_failed {
                "Закрыть"
            } else if st.installing.load(Ordering::Acquire) {
                "Установка..."
            } else {
                "Установить"
            };
            (
                if is_failed { 0x0024_1529 } else if pressed { 0x0048_4610 } else { 0x0034_300B },
                if focused { 0x00FF_FFFF } else if is_failed { 0x006C_5CFF } else { 0x00D4_F500 },
                if is_failed { 0x006C_5CFF } else if disabled { 0x0090_A49F } else { 0x00FA_F6F4 },
                11,
                lbl,
            )
        }
    };

    let fill_b = unsafe { CreateSolidBrush(fill_col) };
    let border_p = unsafe { CreatePen(PS_SOLID as i32, if focused { 2 } else { 1 }, border_col) };
    unsafe {
        let old_b = SelectObject(hdc, fill_b as _);
        let old_p = SelectObject(hdc, border_p as _);
        RoundRect(hdc, rc.left, rc.top, rc.right, rc.bottom, radius, radius);
        SelectObject(hdc, old_b);
        SelectObject(hdc, old_p);
        DeleteObject(fill_b as _);
        DeleteObject(border_p as _);
    }

    if id == IDC_CLOSE || id == IDC_MIN {
        let icon_p = unsafe { CreatePen(PS_SOLID as i32, 2, txt_col) };
        let cx = (rc.left + rc.right) / 2;
        let cy = (rc.top + rc.bottom) / 2;
        unsafe {
            let old_p = SelectObject(hdc, icon_p as _);
            if id == IDC_MIN {
                MoveToEx(hdc, cx - 5, cy, ptr::null_mut());
                LineTo(hdc, cx + 5, cy);
            } else {
                MoveToEx(hdc, cx - 4, cy - 4, ptr::null_mut());
                LineTo(hdc, cx + 5, cy + 5);
                MoveToEx(hdc, cx + 4, cy - 4, ptr::null_mut());
                LineTo(hdc, cx - 5, cy + 5);
            }
            SelectObject(hdc, old_p);
            DeleteObject(icon_p as _);
        }
        return;
    }

    let font = st.font_bold.load(Ordering::Acquire) as HFONT;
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
