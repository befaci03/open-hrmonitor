use std::net::SocketAddr;
use std::path::PathBuf;

use anyhow::{Context, bail};
use axum::serve::ListenerExt;
use clap::{Parser, Subcommand};
use hrm_protocol::MDNS_SERVICE;
use hrm_server::automations::run_automations;
use hrm_server::db::{self, Db};
use hrm_server::integrations::run_integrations;
use hrm_server::online::{self, run_online};
use hrm_server::{AppState, Options, network, router, run_housekeeping, run_watch};
use mdns_sd::{ServiceDaemon, ServiceInfo};
use tokio::net::TcpListener;

/// Self-hosted heart rate server, dashboard and stream overlays.
#[derive(Parser)]
#[command(version)]
struct Cli {
    /// Address to listen on, or just an IP or a port. Watches need to reach it, so the default covers
    /// the whole network.
    #[arg(long, env = "HRM_BIND", default_value = "0.0.0.0:7373", value_parser = network::parse_bind)]
    bind: SocketAddr,

    /// Where to keep the database. Defaults to the usual per-user data folder.
    #[arg(long, env = "HRM_DATA_DIR", global = true)]
    data_dir: Option<PathBuf>,

    /// Trust an HTTPS reverse proxy that runs in a container or on another computer of this network.
    /// A proxy or tunnel on this computer works without it.
    #[arg(long, env = "HRM_BEHIND_PROXY", value_parser = switch())]
    behind_proxy: bool,

    /// Answer the internet without HTTPS. Everyone on the way can read your password and your heart
    /// rate, so better use a VPN or a reverse proxy.
    #[arg(long, env = "HRM_ALLOW_PUBLIC_HTTP", value_parser = switch())]
    allow_public_http: bool,

    /// Where to get the list of widget galleries that are known to be good or bad.
    #[arg(long, env = "HRM_SOURCES_URL", default_value = online::KNOWN_SOURCES_URL)]
    sources_url: String,

    /// Do not announce the server on the local network.
    #[arg(long, env = "HRM_NO_MDNS", value_parser = switch())]
    no_mdns: bool,

    #[command(subcommand)]
    command: Option<Command>,
}

/// Environment variables get "1", "yes" and even nothing at all. Take them for what they mean.
fn switch() -> clap::builder::FalseyValueParser {
    clap::builder::FalseyValueParser::new()
}

#[derive(Subcommand)]
enum Command {
    /// Forget the account after a lost password. Devices, overlays and history are kept.
    ResetAccount,
    /// Copy the database into a file, also while the server runs. Treat it like a password: it
    /// holds your readings and widget links.
    Backup { file: PathBuf },
    /// Go back to a backup, also on a new computer. Stop the server first. The current database is kept
    /// under another name.
    Restore { file: PathBuf },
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
    let db_path = data_dir.join("hrmonitor.db");
    if let Some(Command::Restore { file }) = &cli.command {
        create_private_dir(&data_dir).with_context(|| format!("cannot create {}", data_dir.display()))?;
        let previous = db::restore(file, &db_path).with_context(|| format!("cannot restore {}", file.display()))?;
        println!("Restored {}. You can start the server now.", file.display());
        if let Some(previous) = previous {
            println!("The previous database is now {}. Delete it when you no longer need it.", previous.display());
        }
        return Ok(());
    }
    if cli.command.is_some() && !db_path.exists() {
        bail!("there is no database in {}. Pass the same --data-dir as to the server", data_dir.display());
    }
    create_private_dir(&data_dir).with_context(|| format!("cannot create {}", data_dir.display()))?;
    let db = Db::open(&db_path).with_context(|| format!("cannot open the database in {}", data_dir.display()))?;

    match cli.command {
        Some(Command::ResetAccount) => {
            db.call(|db| db::reset_owner(db)).await.map_err(|error| anyhow::anyhow!(error.message))?;
            println!("Account removed. Restart the server to get a new setup link.");
            return Ok(());
        }
        Some(Command::Backup { file }) => {
            db::backup(&db_path, &file).with_context(|| format!("cannot back up to {}", file.display()))?;
            println!("Saved to {0}. To go back to it, stop the server and run: hrmonitor restore {0}", file.display());
            return Ok(());
        }
        // Handled above, since it has to happen before the database is opened.
        Some(Command::Restore { .. }) | None => {}
    }

    let listener = TcpListener::bind(cli.bind).await.with_context(|| {
        format!("cannot listen on {}. Is the server already running? Pick another port with --bind", cli.bind)
    })?;
    let listen = listener.local_addr()?;
    let port = listen.port();
    let state = AppState::new(
        db,
        Options {
            listen,
            behind_proxy: cli.behind_proxy,
            allow_public_http: cli.allow_public_http,
            sources_url: cli.sources_url,
        },
    )
    .await?;
    tracing::info!("listening on {listen}");

    match state.setup_token() {
        Some(token) => println!("\n  Create your account:  http://localhost:{port}/#setup={token}\n"),
        None => println!("\n  Dashboard:  http://localhost:{port}/\n"),
    }
    if cli.allow_public_http {
        tracing::warn!("visitors from the internet are let in without encryption");
    }
    if let Some(address) = network::reachable_addresses(listen).first() {
        println!("  From your watch and other devices:  {address}\n");
    }

    // Kept alive until shutdown; dropping the daemon stops the announcements.
    let mdns = if cli.no_mdns || cli.bind.ip().is_loopback() {
        None
    } else {
        announce(port).inspect_err(|error| tracing::warn!("cannot announce on the network: {error}")).ok()
    };

    tokio::spawn(run_housekeeping(state.clone()));
    tokio::spawn(run_watch(state.clone()));
    tokio::spawn(run_automations(state.clone()));
    tokio::spawn(run_integrations(state.clone()));
    tokio::spawn(run_online(state.clone()));
    // Readings are tiny. Do not let the network stack wait for more to fill a packet.
    let listener = listener.tap_io(|stream| {
        let _ = stream.set_nodelay(true);
    });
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
