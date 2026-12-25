use std::net::SocketAddr;
use std::path::PathBuf;

use anyhow::Context;
use clap::{Parser, Subcommand};
use hrm_protocol::{DEFAULT_PORT, MDNS_SERVICE};
use hrm_server::db::{self, Db};
use hrm_server::{AppState, router, run_housekeeping};
use mdns_sd::{ServiceDaemon, ServiceInfo};
use tokio::net::TcpListener;

/// Self-hosted heart rate server, dashboard and stream overlays.
#[derive(Parser)]
#[command(version)]
struct Cli {
    /// Address to listen on. Watches need to reach it, so the default covers the whole network.
    #[arg(long, env = "HRM_BIND", default_value_t = SocketAddr::from(([0, 0, 0, 0], DEFAULT_PORT)))]
    bind: SocketAddr,

    /// Where to keep the database. Defaults to the usual per-user data folder.
    #[arg(long, env = "HRM_DATA_DIR", global = true)]
    data_dir: Option<PathBuf>,

    /// Set this when an HTTPS reverse proxy sits in front: trusts X-Forwarded-For and marks
    /// cookies as HTTPS-only. Leave it off otherwise, or clients can fake their address.
    #[arg(long, env = "HRM_BEHIND_PROXY")]
    behind_proxy: bool,

    /// Do not announce the server on the local network.
    #[arg(long, env = "HRM_NO_MDNS")]
    no_mdns: bool,

    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Forget the account after a lost password. Devices, overlays and history are kept.
    ResetAccount,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info,mdns_sd=off".into()),
        )
        .init();
    let cli = Cli::parse();

    let data_dir = match cli.data_dir {
        Some(dir) => dir,
        None => directories::ProjectDirs::from("", "", "open-hrmonitor")
            .context("no home directory found, use --data-dir")?
            .data_dir()
            .to_owned(),
    };
    create_private_dir(&data_dir).with_context(|| format!("cannot create {}", data_dir.display()))?;
    let db = Db::open(&data_dir.join("hrmonitor.db"))
        .with_context(|| format!("cannot open the database in {}", data_dir.display()))?;

    if let Some(Command::ResetAccount) = cli.command {
        db.call(|db| db::reset_owner(db)).await.map_err(|error| anyhow::anyhow!(error.message))?;
        println!("Account removed. Restart the server to get a new setup link.");
        return Ok(());
    }

    let state = AppState::new(db, cli.behind_proxy).await?;
    let listener = TcpListener::bind(cli.bind).await.with_context(|| format!("cannot listen on {}", cli.bind))?;
    let port = listener.local_addr()?.port();
    tracing::info!("listening on {}", listener.local_addr()?);

    match state.setup_token() {
        Some(token) => println!("\n  Create your account:  http://localhost:{port}/#setup={token}\n"),
        None => println!("\n  Dashboard:  http://localhost:{port}/\n"),
    }

    // Kept alive until shutdown; dropping the daemon stops the announcements.
    let mdns = if cli.no_mdns || cli.bind.ip().is_loopback() {
        None
    } else {
        announce(port).inspect_err(|error| tracing::warn!("cannot announce on the network: {error}")).ok()
    };

    tokio::spawn(run_housekeeping(state.clone()));
    let service = router(state).into_make_service_with_connect_info::<SocketAddr>();
    tokio::select! {
        result = axum::serve(listener, service) => result?,
        () = shutdown_signal() => tracing::info!("shutting down"),
    }
    if let Some(mdns) = mdns
        && let Ok(done) = mdns.shutdown()
    {
        let _ = done.recv_timeout(std::time::Duration::from_millis(500));
    }
    Ok(())
}

/// The folder holds health data, so other local users have no business in it.
fn create_private_dir(path: &std::path::Path) -> std::io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(path)
}

fn announce(port: u16) -> Result<ServiceDaemon, mdns_sd::Error> {
    let daemon = ServiceDaemon::new()?;
    let service =
        ServiceInfo::new(MDNS_SERVICE, "Open HR Monitor", "open-hrmonitor.local.", "", port, None)?.enable_addr_auto();
    daemon.register(service)?;
    Ok(daemon)
}

async fn shutdown_signal() {
    let interrupt = async { tokio::signal::ctrl_c().await.expect("cannot listen for Ctrl+C") };
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let mut terminate = signal(SignalKind::terminate()).expect("cannot listen for SIGTERM");
        tokio::select! {
            () = interrupt => {}
            _ = terminate.recv() => {}
        }
    }
    #[cfg(not(unix))]
    interrupt.await;
}
