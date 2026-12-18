use std::{
    collections::BTreeSet,
    env, fs,
    os::windows::fs::MetadataExt,
    path::{Component, Path, PathBuf, Prefix},
    ptr,
};

use windows_sys::Win32::{
    System::Com::CoTaskMemFree,
    UI::Shell::{
        FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_LocalAppData,
        FOLDERID_LocalAppDataLow, FOLDERID_Music, FOLDERID_Pictures, FOLDERID_Profile,
        FOLDERID_ProgramData, FOLDERID_ProgramFiles, FOLDERID_ProgramFilesCommon,
        FOLDERID_ProgramFilesCommonX64, FOLDERID_ProgramFilesCommonX86, FOLDERID_ProgramFilesX64,
        FOLDERID_ProgramFilesX86, FOLDERID_Public, FOLDERID_PublicDesktop,
        FOLDERID_PublicDocuments, FOLDERID_PublicDownloads, FOLDERID_PublicMusic,
        FOLDERID_PublicPictures, FOLDERID_PublicVideos, FOLDERID_RoamingAppData,
        FOLDERID_SkyDrive, FOLDERID_SkyDriveCameraRoll, FOLDERID_SkyDriveDocuments,
        FOLDERID_SkyDriveMusic, FOLDERID_SkyDrivePictures, FOLDERID_System, FOLDERID_SystemX86,
        FOLDERID_Videos, FOLDERID_Windows, SHGetKnownFolderPath,
    },
};

pub const INSTALL_MANIFEST_NAME: &str = ".mirrly-proxy-install-manifest.txt";
#[allow(dead_code)]
pub const KNOWN_INSTALL_FILES: &[&str] = &[
    "mirrly-proxy.exe",
    "mirrly-vpn-service.exe",
    "wintun.dll",
    "mirrly-proxy-uninstall.exe",
    INSTALL_MANIFEST_NAME,
];

const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0000_0400;

pub fn is_reparse_point(path: &Path) -> bool {
    match fs::symlink_metadata(path) {
        Ok(meta) => (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
        Err(_) => true,
    }
}

pub fn normalize_windows_path(raw: &Path) -> Result<PathBuf, String> {
    let raw_str = raw.to_string_lossy();
    let trimmed = raw_str.trim();
    if trimmed.is_empty() {
        return Err("Укажите каталог установки.".to_owned());
    }

    let cleaned = trimmed.strip_prefix(r"\\?\").unwrap_or(trimmed);
    if cleaned.starts_with(r"\\") {
        return Err("Сетевые пути UNC не поддерживаются для установки.".to_owned());
    }

    let p = Path::new(cleaned);
    let mut prefix_part: Option<String> = None;
    let mut has_root = false;
    let mut parts: Vec<String> = Vec::new();

    for comp in p.components() {
        match comp {
            Component::Prefix(pr) => match pr.kind() {
                Prefix::Disk(d) | Prefix::VerbatimDisk(d) => {
                    prefix_part = Some(format!("{}:", (d as char).to_ascii_uppercase()));
                }
                _ => return Err("Укажите локальный путь на диске (например C:\\Program Files\\Mirrly Proxy).".to_owned()),
            },
            Component::RootDir => {
                has_root = true;
            }
            Component::CurDir => {}
            Component::ParentDir => {
                if parts.pop().is_none() {
                    return Err("Некорректный путь с выходом за корень диска.".to_owned());
                }
            }
            Component::Normal(seg) => {
                let s = seg.to_string_lossy().trim().to_owned();
                if !s.is_empty() {
                    parts.push(s);
                }
            }
        }
    }

    let Some(drive) = prefix_part else {
        return Err("Укажите абсолютный путь с буквой диска.".to_owned());
    };
    if !has_root {
        return Err("Укажите абсолютный путь от корня диска.".to_owned());
    }

    let mut out = PathBuf::from(format!("{drive}\\"));
    for seg in parts {
        out.push(seg);
    }
    Ok(out)
}

fn known_folder_path(id: &windows_sys::core::GUID) -> Option<PathBuf> {
    let mut raw: *mut u16 = ptr::null_mut();
    let hr = unsafe { SHGetKnownFolderPath(id as *const _, 0, ptr::null_mut(), &mut raw) };
    if raw.is_null() {
        return None;
    }
    let result = if hr == 0 {
        let mut len = 0usize;
        unsafe {
            while *raw.add(len) != 0 {
                len += 1;
            }
            let slice = std::slice::from_raw_parts(raw, len);
            Some(PathBuf::from(String::from_utf16_lossy(slice)))
        }
    } else {
        None
    };
    unsafe { CoTaskMemFree(raw.cast()) };
    result
}

fn push_normalized(list: &mut Vec<PathBuf>, candidate: Option<PathBuf>) {
    if let Some(p) = candidate
        && let Ok(norm) = normalize_windows_path(&p)
    {
        let low = norm.to_string_lossy().to_ascii_lowercase();
        if !list
            .iter()
            .any(|existing| existing.to_string_lossy().to_ascii_lowercase() == low)
        {
            list.push(norm);
        }
    }
}

fn windows_system_roots() -> Vec<PathBuf> {
    let mut out = Vec::new();
    push_normalized(&mut out, known_folder_path(&FOLDERID_Windows));
    push_normalized(&mut out, env::var_os("SystemRoot").map(PathBuf::from));
    push_normalized(&mut out, env::var_os("WINDIR").map(PathBuf::from));
    out
}

fn protected_exact_and_ancestor_dirs() -> Vec<PathBuf> {
    let mut out = Vec::new();

    for fid in [
        &FOLDERID_Downloads,
        &FOLDERID_PublicDownloads,
        &FOLDERID_Desktop,
        &FOLDERID_PublicDesktop,
        &FOLDERID_Documents,
        &FOLDERID_PublicDocuments,
        &FOLDERID_Pictures,
        &FOLDERID_PublicPictures,
        &FOLDERID_Videos,
        &FOLDERID_PublicVideos,
        &FOLDERID_Music,
        &FOLDERID_PublicMusic,
        &FOLDERID_Profile,
        &FOLDERID_Public,
        &FOLDERID_SkyDrive,
        &FOLDERID_SkyDriveDocuments,
        &FOLDERID_SkyDrivePictures,
        &FOLDERID_SkyDriveMusic,
        &FOLDERID_SkyDriveCameraRoll,
        &FOLDERID_ProgramFiles,
        &FOLDERID_ProgramFilesX64,
        &FOLDERID_ProgramFilesX86,
        &FOLDERID_ProgramFilesCommon,
        &FOLDERID_ProgramFilesCommonX64,
        &FOLDERID_ProgramFilesCommonX86,
        &FOLDERID_ProgramData,
        &FOLDERID_RoamingAppData,
        &FOLDERID_LocalAppData,
        &FOLDERID_LocalAppDataLow,
        &FOLDERID_Windows,
        &FOLDERID_System,
        &FOLDERID_SystemX86,
    ] {
        push_normalized(&mut out, known_folder_path(fid));
    }

    if let Some(up) = env::var_os("USERPROFILE").map(PathBuf::from) {
        push_normalized(&mut out, Some(up.clone()));
        push_normalized(&mut out, Some(up.join("Downloads")));
        push_normalized(&mut out, Some(up.join("Desktop")));
        push_normalized(&mut out, Some(up.join("Documents")));
        push_normalized(&mut out, Some(up.join("OneDrive")));
    }

    for var in [
        "OneDrive",
        "OneDriveCommercial",
        "OneDriveConsumer",
        "PUBLIC",
        "ProgramData",
        "APPDATA",
        "LOCALAPPDATA",
        "ProgramFiles",
        "ProgramFiles(x86)",
        "SystemRoot",
        "WINDIR",
    ] {
        push_normalized(&mut out, env::var_os(var).map(PathBuf::from));
    }

    push_normalized(&mut out, Some(env::temp_dir()));
    out
}

pub fn validate_install_dir(raw: &Path) -> Result<PathBuf, String> {
    let norm = normalize_windows_path(raw)?;
    let norm_str = norm.to_string_lossy().trim_end_matches(['\\', '/']).to_owned();
    let norm_low = norm_str.to_ascii_lowercase();

    // Reject drive root (e.g. "C:")
    if norm.parent().is_none() || (norm_str.len() == 2 && norm_str.ends_with(':')) {
        return Err("Нельзя использовать корень диска. Выберите отдельную подпапку.".to_owned());
    }

    for win_dir in windows_system_roots() {
        let win_low = win_dir
            .to_string_lossy()
            .trim_end_matches(['\\', '/'])
            .to_ascii_lowercase();
        if norm_low == win_low || norm_low.starts_with(&format!("{win_low}\\")) {
            return Err("Нельзя использовать системную папку Windows.".to_owned());
        }
    }

    for prot in protected_exact_and_ancestor_dirs() {
        let prot_low = prot
            .to_string_lossy()
            .trim_end_matches(['\\', '/'])
            .to_ascii_lowercase();
        if prot_low.is_empty() {
            continue;
        }
        if norm_low == prot_low || prot_low.starts_with(&format!("{norm_low}\\")) {
            return Err(
                "Нельзя использовать Загрузки, Рабочий стол, Документы, профиль пользователя или системную папку напрямую — выберите отдельную подпапку."
                    .to_owned(),
            );
        }
    }

    if is_reparse_point(&norm) {
        return Err("Целевой каталог является символической ссылкой или junction.".to_owned());
    }

    Ok(norm)
}

#[allow(dead_code)]
pub fn has_product_marker(dir: &Path) -> bool {
    dir.join("mirrly-proxy.exe").is_file()
        || dir.join("mirrly-vpn-service.exe").is_file()
        || dir.join(INSTALL_MANIFEST_NAME).is_file()
}

#[allow(dead_code)]
pub fn normalize_relative_manifest_entry(raw: &str) -> Option<PathBuf> {
    let candidate = raw.trim().replace('/', "\\");
    if candidate.is_empty() {
        return None;
    }
    let p = Path::new(&candidate);
    let mut clean = PathBuf::new();
    for comp in p.components() {
        match comp {
            Component::Normal(seg) if !seg.is_empty() => clean.push(seg),
            _ => return None,
        }
    }
    if clean.as_os_str().is_empty() {
        None
    } else {
        Some(clean)
    }
}

#[allow(dead_code)]
pub fn format_manifest_contents(entries: &[&str]) -> String {
    let mut set = BTreeSet::new();
    for entry in entries {
        if let Some(clean) = normalize_relative_manifest_entry(entry) {
            set.insert(clean.to_string_lossy().into_owned());
        }
    }
    let mut out = String::new();
    for item in set {
        out.push_str(&item);
        out.push('\n');
    }
    out
}

#[allow(dead_code)]
pub fn collect_uninstall_relative_files(install_dir: &Path) -> Vec<PathBuf> {
    let mut set = BTreeSet::new();
    for known in KNOWN_INSTALL_FILES {
        if let Some(clean) = normalize_relative_manifest_entry(known) {
            set.insert(clean);
        }
    }

    let manifest_path = install_dir.join(INSTALL_MANIFEST_NAME);
    if manifest_path.is_file()
        && !is_reparse_point(&manifest_path)
        && let Ok(content) = fs::read_to_string(&manifest_path)
    {
        for line in content.lines() {
            if let Some(clean) = normalize_relative_manifest_entry(line) {
                set.insert(clean);
            }
        }
    }

    set.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_downloads_profile_drive_root_and_windows() {
        assert!(validate_install_dir(Path::new(r"C:\")).is_err());
        assert!(validate_install_dir(Path::new(r"C:\Windows")).is_err());
        assert!(validate_install_dir(Path::new(r"C:\Windows\System32")).is_err());
        assert!(validate_install_dir(Path::new(r"C:\Users")).is_err());

        if let Some(dl) = known_folder_path(&FOLDERID_Downloads) {
            assert!(validate_install_dir(&dl).is_err());
            if let Some(parent) = dl.parent() {
                assert!(validate_install_dir(parent).is_err());
            }
            let dedicated = dl.join("Mirrly Proxy");
            assert!(validate_install_dir(&dedicated).is_ok());
        }

        if let Some(pf) = known_folder_path(&FOLDERID_ProgramFiles) {
            assert!(validate_install_dir(&pf).is_err());
            assert!(validate_install_dir(&pf.join("Mirrly Proxy")).is_ok());
        }
    }

    #[test]
    fn manifest_rejects_traversal_and_absolute_paths() {
        assert!(normalize_relative_manifest_entry(r"..\secret.txt").is_none());
        assert!(normalize_relative_manifest_entry(r"C:\Windows\win.ini").is_none());
        assert!(normalize_relative_manifest_entry(r"\abs.txt").is_none());
        assert_eq!(
            normalize_relative_manifest_entry("mirrly-proxy.exe"),
            Some(PathBuf::from("mirrly-proxy.exe"))
        );
    }

    struct TempDirGuard(PathBuf);
    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn collect_uninstall_files_never_includes_unrelated_user_files() {
        let root = env::temp_dir().join(format!(
            "mirrly-guard-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&root).unwrap();
        let _guard = TempDirGuard(root.clone());

        let unrelated = root.join("important_archive.zip");
        fs::write(&unrelated, b"keep me").unwrap();
        fs::write(root.join("mirrly-proxy.exe"), b"bin").unwrap();
        fs::write(
            root.join(INSTALL_MANIFEST_NAME),
            "mirrly-proxy.exe\n..\\escape.txt\n",
        )
        .unwrap();

        let files = collect_uninstall_relative_files(&root);
        assert!(!files.contains(&PathBuf::from("important_archive.zip")));
        assert!(!files.contains(&PathBuf::from("..\\escape.txt")));
        assert!(files.contains(&PathBuf::from("mirrly-proxy.exe")));
        assert!(files.contains(&PathBuf::from(INSTALL_MANIFEST_NAME)));
    }
}
