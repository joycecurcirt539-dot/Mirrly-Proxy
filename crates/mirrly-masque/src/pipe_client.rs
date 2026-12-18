//! Named Pipe client connecting mirrly-desktop to MirrlyVpnService (or an elevated helper).

use std::{
    env, io,
    path::{Path, PathBuf},
    process, ptr,
    time::{Duration, Instant},
};

use mirrly_vpn_service::ipc::{PIPE_NAME, PROTOCOL_VERSION, ServiceRequest, ServiceResponse, read_frame, write_frame};
use tokio::net::windows::named_pipe::{ClientOptions, NamedPipeClient};
use windows_sys::Win32::{
    Foundation::ERROR_PIPE_BUSY,
    UI::{
        Shell::ShellExecuteW,
        WindowsAndMessaging::SW_HIDE,
    },
};

pub struct VpnServiceConnection {
    pipe: NamedPipeClient,
    pub is_standalone: bool,
}

impl VpnServiceConnection {
    pub async fn connect_or_elevate() -> Result<Self, String> {
        match connect_pipe_with_retry(PIPE_NAME, Duration::from_millis(800)).await {
            Ok(pipe) => Self::handshake_pipe(pipe, false).await,
            Err(_) => {
                // Try launching installed SCM service or elevated standalone helper fallback
                let service_exe = resolve_service_binary()?;
                let standalone_pipe = format!(r"\\.\pipe\mirrly-vpn-standalone-{}", process::id());
                let current_exe = env::current_exe().map_err(|e| e.to_string())?;
                let args = format!(
                    "--standalone --parent-pid {} --client-exe \"{}\" --pipe \"{}\"",
                    process::id(),
                    current_exe.display(),
                    standalone_pipe
                );
                launch_elevated(&service_exe, &args)?;
                let pipe =
                    connect_pipe_with_retry(&standalone_pipe, Duration::from_secs(12)).await?;
                Self::handshake_pipe(pipe, true).await
            }
        }
    }

    /// Connects to an already-running Windows VPN service pipe without triggering a UAC prompt.
    pub async fn connect_existing() -> Result<Self, String> {
        let pipe = connect_pipe_with_retry(PIPE_NAME, Duration::from_millis(120)).await?;
        Self::handshake_pipe(pipe, false).await
    }

    async fn handshake_pipe(mut pipe: NamedPipeClient, is_standalone: bool) -> Result<Self, String> {
        let prefix = if is_standalone {
            "Elevated helper"
        } else {
            "VPN service"
        };
        write_frame(
            &mut pipe,
            &ServiceRequest::Ping {
                protocol_version: PROTOCOL_VERSION,
            },
        )
        .await
        .map_err(|e| format!("{prefix} handshake failed: {e}"))?;
        let resp: ServiceResponse = read_frame(&mut pipe)
            .await
            .map_err(|e| format!("{prefix} handshake failed: {e}"))?;
        match resp {
            ServiceResponse::Pong { .. } => Ok(Self {
                pipe,
                is_standalone,
            }),
            ServiceResponse::Error { code, message } => {
                Err(format!("{prefix} rejected client ({code}): {message}"))
            }
            other => Err(format!("Unexpected Ping response: {other:?}")),
        }
    }

    pub async fn request(&mut self, req: &ServiceRequest) -> Result<ServiceResponse, String> {
        write_frame(&mut self.pipe, req)
            .await
            .map_err(|e| format!("VPN pipe write failed: {e}"))?;
        let resp: ServiceResponse = read_frame(&mut self.pipe)
            .await
            .map_err(|e| format!("VPN pipe read failed: {e}"))?;
        if let ServiceResponse::Error { code, message } = resp {
            return Err(format!("{code}: {message}"));
        }
        Ok(resp)
    }
}

async fn connect_pipe_with_retry(
    pipe_name: &str,
    timeout: Duration,
) -> Result<NamedPipeClient, String> {
    let deadline = Instant::now() + timeout;
    loop {
        match ClientOptions::new().open(pipe_name) {
            Ok(client) => return Ok(client),
            Err(err) if err.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) => {
                if Instant::now() >= deadline {
                    return Err(format!("Timed out waiting for busy pipe {pipe_name}"));
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            Err(err) => {
                if Instant::now() >= deadline {
                    return Err(format!("Could not open {pipe_name}: {err}"));
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        }
    }
}

pub fn resolve_service_binary() -> Result<PathBuf, String> {
    let current = env::current_exe().map_err(|e| e.to_string())?;
    let dir = current
        .parent()
        .ok_or_else(|| "missing exe parent dir".to_owned())?;
    let sibling = dir.join("mirrly-vpn-service.exe");
    if sibling.is_file() {
        return Ok(sibling);
    }
    Err(format!(
        "mirrly-vpn-service.exe not found next to {}",
        current.display()
    ))
}

fn launch_elevated(exe: &Path, args: &str) -> Result<(), String> {
    let verb: Vec<u16> = "runas\0".encode_utf16().collect();
    let file: Vec<u16> = exe
        .as_os_str()
        .to_string_lossy()
        .encode_utf16()
        .chain([0])
        .collect();
    let params: Vec<u16> = args.encode_utf16().chain([0]).collect();

    // SAFETY: verb, file, params remain valid NUL-terminated UTF-16 strings for ShellExecuteW.
    let result = unsafe {
        ShellExecuteW(
            ptr::null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            params.as_ptr(),
            ptr::null(),
            SW_HIDE,
        )
    };
    if (result as usize) <= 32 {
        return Err(format!(
            "Elevation rejected or failed (ShellExecuteW code {}): {}",
            result as usize,
            io::Error::last_os_error()
        ));
    }
    Ok(())
}
