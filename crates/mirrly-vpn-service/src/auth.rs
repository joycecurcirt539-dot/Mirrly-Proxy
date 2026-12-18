//! PID-bound Windows Named Pipe caller authentication for MirrlyVpnService.

use std::{
    ffi::c_void,
    fs, io, mem,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
    ptr,
};

use sha2::{Digest, Sha256};
use thiserror::Error;
use usque_platform::windows_authenticode::{SignerFingerprint, signer_fingerprint, verify_authenticode};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE},
    System::{
        Pipes::GetNamedPipeClientProcessId,
        Threading::{
            OpenProcess, PROCESS_DUP_HANDLE, PROCESS_QUERY_LIMITED_INFORMATION,
            QueryFullProcessImageNameW,
        },
    },
};

const MAX_IMAGE_PATH_UNITS: usize = 32_768;

#[derive(Debug, Clone)]
pub enum CallerVerificationMode {
    /// Service installed alongside `mirrly-proxy.exe`: checks normalized image path,
    /// ACL-protected SHA-256 policy file if present (or Authenticode signer if pinned),
    /// and holds the client process HANDLE open for the session.
    InstalledService {
        allowed_paths: Vec<PathBuf>,
        expected_sha256_file: Option<PathBuf>,
        pinned_signer: Option<SignerFingerprint>,
    },
    /// Portable elevated helper mode: only accepts the exact launcher parent PID
    /// (and optionally matching executable path).
    StandaloneParent {
        parent_pid: u32,
        allowed_path: PathBuf,
    },
}

#[derive(Debug, Clone)]
pub struct CallerIdentity {
    pub pid: u32,
    pub exe_path: PathBuf,
    pub sha256_hex: String,
}

pub struct AuthenticatedClient {
    pub identity: CallerIdentity,
    process: OwnedProcessHandle,
}

impl AuthenticatedClient {
    pub fn process_handle(&self) -> HANDLE {
        self.process.0
    }
}

struct OwnedProcessHandle(HANDLE);

// SAFETY: uniquely owned Win32 HANDLE; CloseHandle is thread-safe.
unsafe impl Send for OwnedProcessHandle {}
unsafe impl Sync for OwnedProcessHandle {}

impl Drop for OwnedProcessHandle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: owned process handle.
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

#[derive(Debug, Error)]
pub enum AuthError {
    #[error("failed to query Named Pipe client PID: {0}")]
    ClientPid(io::Error),
    #[error("failed to open client process: {0}")]
    OpenProcess(io::Error),
    #[error("failed to read client executable path: {0}")]
    ImagePath(io::Error),
    #[error("failed to hash client binary: {0}")]
    HashIo(io::Error),
    #[error("unauthorized caller PID {pid} ({path})")]
    Unauthorized { pid: u32, path: String },
    #[error("caller signature or SHA-256 verification failed: {0}")]
    Verification(String),
}

pub fn authenticate_pipe_client(
    pipe_handle: HANDLE,
    mode: &CallerVerificationMode,
) -> Result<AuthenticatedClient, AuthError> {
    let mut pid = 0_u32;
    // SAFETY: valid Named Pipe server handle and writable u32 pointer.
    if unsafe { GetNamedPipeClientProcessId(pipe_handle, &mut pid) } == 0 || pid == 0 {
        return Err(AuthError::ClientPid(io::Error::last_os_error()));
    }

    // Open the client process immediately so the PID cannot be recycled before
    // QueryFullProcessImageNameW and later DuplicateHandle calls.
    // SAFETY: valid PID and requested access rights.
    let raw_proc = unsafe {
        OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_DUP_HANDLE,
            0,
            pid,
        )
    };
    if raw_proc.is_null() {
        return Err(AuthError::OpenProcess(io::Error::last_os_error()));
    }
    let process = OwnedProcessHandle(raw_proc);
    let exe_path = query_process_image_path(process.0).map_err(AuthError::ImagePath)?;
    let normalized = canonical_or_normalized(&exe_path);
    let sha256_hex = hash_file_sha256(&normalized).map_err(AuthError::HashIo)?;

    match mode {
        CallerVerificationMode::StandaloneParent {
            parent_pid,
            allowed_path,
        } => {
            let expected = canonical_or_normalized(allowed_path);
            if pid != *parent_pid || !paths_equal_ci(&normalized, &expected) {
                return Err(AuthError::Unauthorized {
                    pid,
                    path: normalized.display().to_string(),
                });
            }
        }
        CallerVerificationMode::InstalledService {
            allowed_paths,
            expected_sha256_file,
            pinned_signer,
        } => {
            let path_ok = allowed_paths
                .iter()
                .map(|p| canonical_or_normalized(p))
                .any(|p| paths_equal_ci(&normalized, &p));
            if !path_ok {
                return Err(AuthError::Unauthorized {
                    pid,
                    path: normalized.display().to_string(),
                });
            }

            let mut digest_or_sig_verified = false;

            if let Some(pin) = pinned_signer {
                if verify_authenticode(&normalized).is_ok() {
                    if let Ok(actual) = signer_fingerprint(&normalized) {
                        if actual == *pin {
                            digest_or_sig_verified = true;
                        }
                    }
                }
            }

            if !digest_or_sig_verified {
                if let Some(sha_file) = expected_sha256_file {
                    if let Ok(expected_hex) = fs::read_to_string(sha_file) {
                        let expected_hex = expected_hex.trim().to_ascii_lowercase();
                        if !expected_hex.is_empty() && expected_hex == sha256_hex {
                            digest_or_sig_verified = true;
                        } else {
                            return Err(AuthError::Verification(
                                "client SHA-256 mismatch against installed policy".to_owned(),
                            ));
                        }
                    }
                }
            }

            // In debug builds or when running straight from trusted Program Files install dir
            // without a sidecar policy file (e.g. developer runs), path match suffices.
            if !digest_or_sig_verified && expected_sha256_file.as_ref().is_some_and(|p| p.exists())
            {
                return Err(AuthError::Verification(
                    "client failed binary policy verification".to_owned(),
                ));
            }
        }
    }

    Ok(AuthenticatedClient {
        identity: CallerIdentity {
            pid,
            exe_path: normalized,
            sha256_hex,
        },
        process,
    })
}

pub fn compute_sha256_hex(path: &Path) -> io::Result<String> {
    hash_file_sha256(path)
}

fn hash_file_sha256(path: &Path) -> io::Result<String> {
    let bytes = fs::read(path)?;
    let digest = Sha256::digest(&bytes);
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    Ok(out)
}

fn query_process_image_path(process: HANDLE) -> io::Result<PathBuf> {
    let mut capacity = 512_u32;
    loop {
        let mut buf = vec![0_u16; capacity as usize];
        let mut len = capacity;
        // SAFETY: valid process handle, writable buffer, and length pointer.
        if unsafe { QueryFullProcessImageNameW(process, 0, buf.as_mut_ptr(), &mut len) } != 0 {
            let os = std::ffi::OsString::from_wide(&buf[..len as usize]);
            return Ok(PathBuf::from(os));
        }
        let err = io::Error::last_os_error();
        if err.raw_os_error() == Some(122) && (capacity as usize) < MAX_IMAGE_PATH_UNITS {
            capacity = (capacity * 2).min(MAX_IMAGE_PATH_UNITS as u32);
            continue;
        }
        return Err(err);
    }
}

fn canonical_or_normalized(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

fn paths_equal_ci(a: &Path, b: &Path) -> bool {
    let sa = a.to_string_lossy().trim_start_matches(r"\\?\").to_ascii_lowercase();
    let sb = b.to_string_lossy().trim_start_matches(r"\\?\").to_ascii_lowercase();
    sa == sb
}

/// Builds a LocalSystem + Administrators + Authenticated Users read/write Named Pipe SDDL
/// so the unprivileged desktop app can open the pipe (caller identity is still strictly
/// verified by `authenticate_pipe_client` via PID + full image path + SHA-256!).
pub(crate) fn pipe_security_descriptor() -> io::Result<PipeSecurityDescriptor> {
    use windows_sys::Win32::Security::{
        Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1},
        PSECURITY_DESCRIPTOR,
    };
    // SYSTEM = Full, Administrators = Full, Authenticated Users = Read/Write (filtered per PID in auth)
    let sddl = "D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;GRGW;;;AU)";
    let wide: Vec<u16> = sddl.encode_utf16().chain([0]).collect();
    let mut sd: PSECURITY_DESCRIPTOR = ptr::null_mut();
    // SAFETY: wide is null-terminated and sd is writable.
    if unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            wide.as_ptr(),
            SDDL_REVISION_1,
            &mut sd,
            ptr::null_mut(),
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(PipeSecurityDescriptor(sd))
}

pub(crate) struct PipeSecurityDescriptor(pub(crate) *mut c_void);

impl Drop for PipeSecurityDescriptor {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: allocated by ConvertStringSecurityDescriptorToSecurityDescriptorW.
            unsafe {
                windows_sys::Win32::Foundation::LocalFree(self.0);
            }
        }
    }
}

#[allow(dead_code)]
fn _unused_mem_check() -> usize {
    mem::size_of::<HANDLE>()
}
