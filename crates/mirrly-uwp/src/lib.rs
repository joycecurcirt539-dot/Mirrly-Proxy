//! Windows UWP / MSIX AppContainer loopback exemption inspection and remediation.
//!
//! Unigram runs inside Windows AppContainer, which blocks connections to `127.0.0.1` and `[::1]`
//! unless its AppContainer SID has a LoopbackExempt entry in Windows Network Isolation.

use std::{
    collections::{HashMap, HashSet},
    ffi::c_void,
    os::windows::process::CommandExt,
    process::Command,
    ptr,
};

use windows_sys::Win32::{
    Foundation::{ERROR_SUCCESS, FreeLibrary, HLOCAL, HMODULE, LocalFree},
    Security::{
        Authorization::{ConvertSidToStringSidW, ConvertStringSidToSidW},
        EqualSid, FreeSid, PSID, SID_AND_ATTRIBUTES,
    },
    System::{
        LibraryLoader::{GetProcAddress, LoadLibraryW},
        Memory::{GetProcessHeap, HeapFree},
        Registry::{HKEY_CURRENT_USER, KEY_READ, RegCloseKey, RegEnumKeyExW, RegOpenKeyExW},
    },
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const APPMODEL_FAMILIES_KEY: &str =
    r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Families";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UwpAppLoopbackInfo {
    pub package_family: String,
    pub display_name: String,
    pub sid_string: String,
    pub exempt: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UwpLoopbackStatus {
    pub apps: Vec<UwpAppLoopbackInfo>,
    pub all_exempt: bool,
    pub needs_fix: bool,
    pub error: Option<String>,
}

#[repr(C)]
struct InetFirewallAcCapabilities {
    count: u32,
    capabilities: *mut SID_AND_ATTRIBUTES,
}

#[repr(C)]
struct InetFirewallAcBinaries {
    count: u32,
    binaries: *mut *mut u16,
}

#[repr(C)]
struct InetFirewallAppContainer {
    app_container_sid: PSID,
    user_sid: PSID,
    app_container_name: *mut u16,
    display_name: *mut u16,
    description: *mut u16,
    capabilities: InetFirewallAcCapabilities,
    binaries: InetFirewallAcBinaries,
    working_directory: *mut u16,
    package_full_name: *mut u16,
}

type FnEnumAppContainers = unsafe extern "system" fn(
    flags: u32,
    pdw_num_public_app_cs: *mut u32,
    pp_public_app_cs: *mut *mut InetFirewallAppContainer,
) -> u32;

type FnFreeAppContainers =
    unsafe extern "system" fn(p_public_app_cs: *mut InetFirewallAppContainer) -> u32;

type FnGetAppContainerConfig = unsafe extern "system" fn(
    pdw_num_public_app_cs: *mut u32,
    app_container_sids: *mut *mut SID_AND_ATTRIBUTES,
) -> u32;

type FnSetAppContainerConfig = unsafe extern "system" fn(
    dw_num_public_app_cs: u32,
    app_container_sids: *const SID_AND_ATTRIBUTES,
) -> u32;

type FnDeriveAppContainerSidFromName =
    unsafe extern "system" fn(app_container_name: *const u16, sid: *mut PSID) -> i32;

fn wide_z(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

unsafe fn read_pwstr(ptr: *const u16) -> String {
    if ptr.is_null() {
        return String::new();
    }
    let mut len = 0_usize;
    while len < 4096 {
        // SAFETY: bounded null-terminated wide string scan.
        if unsafe { *ptr.add(len) } == 0 {
            break;
        }
        len += 1;
    }
    // SAFETY: slice up to the terminating NUL.
    let slice = unsafe { std::slice::from_raw_parts(ptr, len) };
    String::from_utf16_lossy(slice)
}

unsafe fn psid_to_string(sid: PSID) -> Option<String> {
    if sid.is_null() {
        return None;
    }
    let mut wstr: *mut u16 = ptr::null_mut();
    // SAFETY: Win32 ConvertSidToStringSidW writes an allocated UTF-16 buffer freed by LocalFree.
    let ok = unsafe { ConvertSidToStringSidW(sid, &mut wstr) };
    if ok == 0 || wstr.is_null() {
        return None;
    }
    // SAFETY: wstr is null-terminated by Win32.
    let s = unsafe { read_pwstr(wstr) }.to_ascii_uppercase();
    // SAFETY: ConvertSidToStringSidW buffer must be freed with LocalFree.
    unsafe { LocalFree(wstr as HLOCAL) };
    if s.is_empty() { None } else { Some(s) }
}

pub fn is_unigram_package_match(name: &str, display_name: &str, pkg_full: &str) -> bool {
    for candidate in [name, display_name, pkg_full] {
        let low = candidate.to_ascii_lowercase();
        if low.contains("unigram")
            || low.contains("38833ff26ba1d.unigram")
            || low.contains("telegrammessenger")
        {
            return true;
        }
    }
    false
}

struct FirewallApi {
    module: HMODULE,
    enum_ac: FnEnumAppContainers,
    free_ac: FnFreeAppContainers,
    get_cfg: FnGetAppContainerConfig,
    set_cfg: FnSetAppContainerConfig,
}

impl FirewallApi {
    fn load() -> Result<Self, String> {
        let dll_w = wide_z("FirewallAPI.dll");
        // SAFETY: loading system Windows FirewallAPI DLL.
        let module = unsafe { LoadLibraryW(dll_w.as_ptr()) };
        if module.is_null() {
            return Err(format!(
                "LoadLibraryW(FirewallAPI.dll) failed: {}",
                std::io::Error::last_os_error()
            ));
        }
        unsafe fn sym<T>(module: HMODULE, name: &[u8]) -> Result<T, String> {
            // SAFETY: symbol names are NUL-terminated ASCII strings.
            let p = unsafe { GetProcAddress(module, name.as_ptr()) };
            let Some(func) = p else {
                return Err(format!(
                    "Missing symbol {} in FirewallAPI.dll",
                    String::from_utf8_lossy(&name[..name.len().saturating_sub(1)])
                ));
            };
            // SAFETY: caller ensures exact signature T matches Windows NetFw.h.
            Ok(unsafe { std::mem::transmute_copy(&func) })
        }

        let res = (|| -> Result<Self, String> {
            // SAFETY: Win32 NetFw.h signatures verified against Windows SDK 10.0.26100.
            unsafe {
                Ok(Self {
                    module,
                    enum_ac: sym(module, b"NetworkIsolationEnumAppContainers\0")?,
                    free_ac: sym(module, b"NetworkIsolationFreeAppContainers\0")?,
                    get_cfg: sym(module, b"NetworkIsolationGetAppContainerConfig\0")?,
                    set_cfg: sym(module, b"NetworkIsolationSetAppContainerConfig\0")?,
                })
            }
        })();

        if res.is_err() {
            // SAFETY: release module on failure before returning.
            unsafe { FreeLibrary(module) };
        }
        res
    }
}

impl Drop for FirewallApi {
    fn drop(&mut self) {
        if !self.module.is_null() {
            // SAFETY: matching LoadLibraryW call.
            unsafe { FreeLibrary(self.module) };
        }
    }
}

fn read_exempt_sids(api: &FirewallApi) -> Result<HashSet<String>, String> {
    let mut count = 0_u32;
    let mut ptr: *mut SID_AND_ATTRIBUTES = ptr::null_mut();
    // SAFETY: NetFw API allocates PSID_AND_ATTRIBUTES buffer freed via HeapFree.
    let rc = unsafe { (api.get_cfg)(&mut count, &mut ptr) };
    if rc != ERROR_SUCCESS {
        return Err(format!("NetworkIsolationGetAppContainerConfig failed: {rc}"));
    }
    let mut out = HashSet::new();
    if !ptr.is_null() && count > 0 {
        // SAFETY: slice valid for count elements.
        let items = unsafe { std::slice::from_raw_parts(ptr, count as usize) };
        for item in items {
            // SAFETY: item.Sid points into the NetFw buffer until HeapFree.
            if let Some(sid_str) = unsafe { psid_to_string(item.Sid) } {
                out.insert(sid_str);
            }
        }
    }
    if !ptr.is_null() {
        // SAFETY: NetFw specifies HeapFree(GetProcessHeap(), 0, ...) for GetAppContainerConfig.
        unsafe { HeapFree(GetProcessHeap(), 0, ptr as *const c_void) };
    }
    Ok(out)
}

fn enumerate_hkcu_unigram_families() -> Vec<(String, String)> {
    let mut out = Vec::new();
    let userenv_w = wide_z("userenv.dll");
    // SAFETY: system userenv.dll provides DeriveAppContainerSidFromAppContainerName.
    let userenv = unsafe { LoadLibraryW(userenv_w.as_ptr()) };
    if userenv.is_null() {
        return out;
    }
    let derive_opt: Option<FnDeriveAppContainerSidFromName> = unsafe {
        GetProcAddress(userenv, b"DeriveAppContainerSidFromAppContainerName\0".as_ptr())
            .map(|f| std::mem::transmute_copy(&f))
    };

    if let Some(derive_fn) = derive_opt {
        let key_w = wide_z(APPMODEL_FAMILIES_KEY);
        let mut hkey = ptr::null_mut();
        // SAFETY: reading HKCU Store repository package families (no admin needed).
        if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, key_w.as_ptr(), 0, KEY_READ, &mut hkey) }
            == ERROR_SUCCESS
        {
            let mut idx = 0_u32;
            loop {
                let mut buf = [0_u16; 260];
                let mut len = buf.len() as u32;
                let rc = unsafe {
                    RegEnumKeyExW(
                        hkey,
                        idx,
                        buf.as_mut_ptr(),
                        &mut len,
                        ptr::null_mut(),
                        ptr::null_mut(),
                        ptr::null_mut(),
                        ptr::null_mut(),
                    )
                };
                if rc != ERROR_SUCCESS {
                    break;
                }
                idx += 1;
                let family = String::from_utf16_lossy(&buf[..len as usize]);
                if !is_unigram_package_match(&family, "", "") {
                    continue;
                }
                let fam_w = wide_z(&family);
                let mut sid: PSID = ptr::null_mut();
                // SAFETY: allocates SID freed via FreeSid.
                let hr = unsafe { derive_fn(fam_w.as_ptr(), &mut sid) };
                if hr >= 0 && !sid.is_null() {
                    // SAFETY: valid derived SID.
                    if let Some(sid_str) = unsafe { psid_to_string(sid) } {
                        out.push((family, sid_str));
                    }
                    // SAFETY: DeriveAppContainerSidFromAppContainerName documents FreeSid.
                    unsafe { FreeSid(sid) };
                }
            }
            // SAFETY: close opened HKCU key handle.
            unsafe { RegCloseKey(hkey) };
        }
    }

    // SAFETY: free loaded userenv module handle.
    unsafe { FreeLibrary(userenv) };
    out
}

/// Inspects installed Unigram UWP/MSIX AppContainers and checks whether loopback is exempted.
/// Does not require Administrator elevation.
pub fn inspect_unigram_loopback() -> UwpLoopbackStatus {
    let api = match FirewallApi::load() {
        Ok(api) => api,
        Err(e) => {
            return UwpLoopbackStatus {
                apps: Vec::new(),
                all_exempt: true,
                needs_fix: false,
                error: Some(e),
            };
        }
    };

    let exempt_sids = match read_exempt_sids(&api) {
        Ok(s) => s,
        Err(e) => {
            return UwpLoopbackStatus {
                apps: Vec::new(),
                all_exempt: true,
                needs_fix: false,
                error: Some(e),
            };
        }
    };

    let mut by_sid: HashMap<String, UwpAppLoopbackInfo> = HashMap::new();

    let mut ac_count = 0_u32;
    let mut ac_ptr: *mut InetFirewallAppContainer = ptr::null_mut();
    // SAFETY: NetFw enumerates registered AppContainers into a buffer freed via NetworkIsolationFreeAppContainers.
    let enum_rc = unsafe { (api.enum_ac)(0, &mut ac_count, &mut ac_ptr) };
    if enum_rc == ERROR_SUCCESS && !ac_ptr.is_null() && ac_count > 0 {
        // SAFETY: slice of ac_count items allocated by NetFw.
        let items = unsafe { std::slice::from_raw_parts(ac_ptr, ac_count as usize) };
        for ac in items {
            // SAFETY: NetFw populates NUL-terminated wide pointers or null.
            let name = unsafe { read_pwstr(ac.app_container_name) };
            let display = unsafe { read_pwstr(ac.display_name) };
            let pkg_full = unsafe { read_pwstr(ac.package_full_name) };
            if !is_unigram_package_match(&name, &display, &pkg_full) {
                continue;
            }
            // SAFETY: ac.app_container_sid is valid until NetworkIsolationFreeAppContainers.
            let Some(sid_str) = (unsafe { psid_to_string(ac.app_container_sid) }) else {
                continue;
            };
            let exempt = exempt_sids.contains(&sid_str);
            let pkg = if !name.is_empty() { name } else { pkg_full };
            let disp = if display.is_empty() {
                "Unigram".to_owned()
            } else {
                display
            };
            by_sid.insert(
                sid_str.clone(),
                UwpAppLoopbackInfo {
                    package_family: pkg,
                    display_name: disp,
                    sid_string: sid_str,
                    exempt,
                },
            );
        }
    }
    if !ac_ptr.is_null() {
        // SAFETY: free enumeration buffer allocated by NetworkIsolationEnumAppContainers.
        unsafe { (api.free_ac)(ac_ptr) };
    }

    for (family, sid_str) in enumerate_hkcu_unigram_families() {
        by_sid.entry(sid_str.clone()).or_insert_with(|| {
            let exempt = exempt_sids.contains(&sid_str);
            UwpAppLoopbackInfo {
                package_family: family,
                display_name: "Unigram".to_owned(),
                sid_string: sid_str,
                exempt,
            }
        });
    }

    let mut apps: Vec<UwpAppLoopbackInfo> = by_sid.into_values().collect();
    apps.sort_by(|a, b| a.package_family.cmp(&b.package_family));

    let all_exempt = apps.is_empty() || apps.iter().all(|a| a.exempt);
    let needs_fix = !apps.is_empty() && !all_exempt;
    UwpLoopbackStatus {
        apps,
        all_exempt,
        needs_fix,
        error: None,
    }
}

/// Grants Windows AppContainer loopback exemptions for all detected Unigram packages.
/// Requires Administrator privileges (`ERROR_ACCESS_DENIED` = 5 when unelevated).
pub fn grant_unigram_loopback() -> Result<UwpLoopbackStatus, String> {
    let before = inspect_unigram_loopback();
    if let Some(err) = &before.error {
        return Err(err.clone());
    }
    if !before.needs_fix {
        return Ok(before);
    }

    let api = FirewallApi::load()?;

    let mut cur_count = 0_u32;
    let mut cur_ptr: *mut SID_AND_ATTRIBUTES = ptr::null_mut();
    // SAFETY: reads existing AppContainer loopback exemptions before appending Unigram SIDs.
    let rc_get = unsafe { (api.get_cfg)(&mut cur_count, &mut cur_ptr) };
    if rc_get != ERROR_SUCCESS {
        return Err(format!("NetworkIsolationGetAppContainerConfig failed: {rc_get}"));
    }

    let mut merged: Vec<SID_AND_ATTRIBUTES> = Vec::new();
    let mut allocated_sids: Vec<PSID> = Vec::new();

    if !cur_ptr.is_null() && cur_count > 0 {
        // SAFETY: cur_ptr holds cur_count entries valid until HeapFree.
        let existing = unsafe { std::slice::from_raw_parts(cur_ptr, cur_count as usize) };
        merged.extend_from_slice(existing);
    }

    for app in before.apps.iter().filter(|a| !a.exempt) {
        let sid_w = wide_z(&app.sid_string);
        let mut sid: PSID = ptr::null_mut();
        // SAFETY: allocates PSID freed via LocalFree after SetAppContainerConfig.
        if unsafe { ConvertStringSidToSidW(sid_w.as_ptr(), &mut sid) } == 0 || sid.is_null() {
            continue;
        }
        let already = merged
            .iter()
            .any(|item| !item.Sid.is_null() && unsafe { EqualSid(item.Sid, sid) } != 0);
        if already {
            // SAFETY: free unused sid allocation.
            unsafe { LocalFree(sid as HLOCAL) };
        } else {
            allocated_sids.push(sid);
            merged.push(SID_AND_ATTRIBUTES { Sid: sid, Attributes: 0 });
        }
    }

    let rc_set = if allocated_sids.is_empty() {
        ERROR_SUCCESS
    } else {
        // SAFETY: merged contains valid PSIDs from cur_ptr and allocated_sids.
        unsafe { (api.set_cfg)(merged.len() as u32, merged.as_ptr()) }
    };

    for sid in allocated_sids {
        // SAFETY: free SIDs created by ConvertStringSidToSidW.
        unsafe { LocalFree(sid as HLOCAL) };
    }
    if !cur_ptr.is_null() {
        // SAFETY: release buffer allocated by NetworkIsolationGetAppContainerConfig.
        unsafe { HeapFree(GetProcessHeap(), 0, cur_ptr as *const c_void) };
    }

    if rc_set != ERROR_SUCCESS {
        // Fallback via hidden CheckNetIsolation.exe using explicit SID and family name.
        let mut cli_ok = true;
        for app in before.apps.iter().filter(|a| !a.exempt) {
            let sid_arg = format!("-p={}", app.sid_string);
            let out = Command::new("CheckNetIsolation.exe")
                .args(["LoopbackExempt", "-a", &sid_arg])
                .creation_flags(CREATE_NO_WINDOW)
                .output();
            if !matches!(out, Ok(o) if o.status.success()) {
                cli_ok = false;
            }
        }
        if !cli_ok {
            return Err(format!(
                "NetworkIsolationSetAppContainerConfig failed with Windows error {rc_set}"
            ));
        }
    }

    let after = inspect_unigram_loopback();
    if after.needs_fix {
        Err("Failed to verify Unigram AppContainer loopback exemption after applying rule".to_owned())
    } else {
        Ok(after)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_known_unigram_families() {
        assert!(is_unigram_package_match(
            "38833FF26BA1D.Unigram_g9c9v27vpyspw",
            "",
            ""
        ));
        assert!(is_unigram_package_match(
            "TelegramMessengerLLP.TelegramDesktop_..." ,
            "Unigram",
            ""
        ));
        assert!(!is_unigram_package_match(
            "Microsoft.WindowsTerminal_8wekyb3d8bbwe",
            "Windows Terminal",
            ""
        ));
    }

    #[test]
    fn inspect_runs_safely_without_panicking() {
        let status = inspect_unigram_loopback();
        assert!(status.error.is_none());
    }
}
