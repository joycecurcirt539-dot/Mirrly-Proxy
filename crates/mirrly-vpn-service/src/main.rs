//! Mirrly TG Proxy privileged Windows VPN service entry point.

use std::{
    path::PathBuf,
    sync::{Arc, atomic::AtomicBool},
};

use clap::Parser;
use tokio::sync::Notify;
use tracing_subscriber::EnvFilter;

use mirrly_vpn_service::{
    ipc::PIPE_NAME,
    server::{
        default_caller_policy, recover_for_maintenance, resolve_wintun_dll_path, run_pipe_server,
        run_windows_service, write_install_policy,
    },
};

#[derive(Debug, Parser)]
#[command(name = "mirrly-vpn-service", version)]
struct Cli {
    /// Run under Windows Service Control Manager.
    #[arg(long)]
    service: bool,

    /// Run as an elevated standalone helper bound to a specific caller PID.
    #[arg(long)]
    standalone: bool,

    /// Caller process ID allowed to connect in standalone mode.
    #[arg(long)]
    parent_pid: Option<u32>,

    /// Caller executable path allowed to connect in standalone mode.
    #[arg(long)]
    client_exe: Option<PathBuf>,

    /// Named pipe override for standalone mode.
    #[arg(long)]
    pipe: Option<String>,

    /// Record SHA-256 policy for the installed desktop client (run elevated during setup).
    #[arg(long)]
    install_policy: Option<PathBuf>,

    /// Clean up any leftover Wintun adapters, routes, DNS, or WFP filters and exit.
    #[arg(long)]
    recover: bool,

    /// Verify wintun.dll SHA-256 and exit.
    #[arg(long)]
    validate_only: bool,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env())
        .with_ansi(false)
        .init();

    let cli = Cli::parse();

    if cli.validate_only {
        let dll = resolve_wintun_dll_path()?;
        let _ = mirrly_vpn_service::wintun::WintunLibrary::load(&dll)?;
        return Ok(());
    }

    if let Some(client_exe) = cli.install_policy {
        write_install_policy(&client_exe)?;
        return Ok(());
    }

    if cli.recover {
        recover_for_maintenance()?;
        return Ok(());
    }

    if cli.service {
        run_windows_service()?;
        return Ok(());
    }

    let standalone_pair = if cli.standalone {
        let pid = cli
            .parent_pid
            .ok_or("--standalone requires --parent-pid")?;
        let exe = cli
            .client_exe
            .ok_or("--standalone requires --client-exe")?;
        Some((pid, exe))
    } else {
        None
    };

    let pipe_name = cli.pipe.unwrap_or_else(|| PIPE_NAME.to_owned());
    let policy = default_caller_policy(standalone_pair)?;
    let shutdown = Arc::new(AtomicBool::new(false));
    let notify = Arc::new(Notify::new());
    let notify_sig = Arc::clone(&notify);

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    rt.block_on(async move {
        tokio::spawn(async move {
            let _ = tokio::signal::ctrl_c().await;
            notify_sig.notify_waiters();
        });
        run_pipe_server(pipe_name, policy, shutdown, notify, false).await
    })?;

    Ok(())
}
