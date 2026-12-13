// Derived from Genoryn Krypton (apps/krypton-wallet/src/main.rs: `main`); see NOTICE.

// A release build has no console window; a debug build keeps it.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use anyhow::{Context, Result};
use clap::Parser;
use qubiqoin_core::Network;
use qubiqoin_wallet::app::{App, Options};
use qubiqoin_wallet::proc::OsLauncher;
use qubiqoin_wallet::{ask_main_window, running_instance, serve, settings, window};
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Parser)]
#[command(name = "qubiqoin-wallet", about = "QUBIQOIN desktop wallet")]
#[cfg_attr(feature = "preview", command(version = "1.1.0-preview.1"))]
#[cfg_attr(not(feature = "preview"), command(version))]
struct Args {
    /// mainnet or devnet (default: saved network, initially devnet for preview builds)
    #[arg(long)]
    network: Option<String>,
    /// Directory for wallet files, settings and the DNA's data (default: the user's QUBIQOIN directory)
    #[arg(long)]
    data_dir: Option<PathBuf>,
    /// Port of the local interface (0 = a free one)
    #[arg(long, default_value_t = 0)]
    port: u16,
    /// Run the server, the DNA and the miner supervision without a window
    #[arg(long)]
    headless: bool,
    /// For screenshots: show sample words ("example-00") wherever a recovery phrase would be shown
    #[arg(long)]
    screenshot_fixture: bool,
    /// API port of the wallet's own DNA (default: the network's)
    #[arg(long)]
    dna_api_port: Option<u16>,
    /// P2P port of the wallet's own DNA (default: the network's)
    #[arg(long)]
    dna_p2p_port: Option<u16>,
}

fn main() -> Result<()> {
    let a = Args::parse();
    let base_dir = a.data_dir.clone().unwrap_or_else(|| {
        if cfg!(feature = "preview") {
            settings::default_base_dir().join("preview-1.1")
        } else {
            settings::default_base_dir()
        }
    });
    std::fs::create_dir_all(&base_dir).with_context(|| format!("create {}", base_dir.display()))?;
    let network_name = a.network.clone().unwrap_or_else(|| {
        if !cfg!(feature = "preview") || base_dir.join("app.json").exists() {
            settings::load_base(&base_dir).network
        } else {
            "devnet".into()
        }
    });
    let network =
        Network::parse(&network_name).context("unknown network: use mainnet or devnet")?;
    let dir = settings::network_dir(&base_dir, network);
    std::fs::create_dir_all(&dir)?;

    // Only one wallet may use a data directory: two would overwrite each
    // other's wallet files. The lock is held until this process ends. A
    // wallet that holds it is asked to show itself (the icon clicked again).
    let instance_lock = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(dir.join("wallet.lock"))
        .context("open the wallet lock file")?;
    let mut waited = 0;
    while instance_lock.try_lock().is_err() {
        if let Some(url) = running_instance(&dir, waited > 0) {
            if !a.headless && !ask_main_window(&url) {
                window::show(&url, None, None);
            }
            return Ok(());
        }
        waited += 1;
        anyhow::ensure!(
            waited < 30,
            "QUBIQOIN Wallet is already running on this data directory but does not answer; wait a moment and try again"
        );
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    let _ = std::fs::remove_file(dir.join(qubiqoin_wallet::INSTANCE_FILE));

    let app = App::new(
        Options {
            network,
            base_dir,
            port: a.port,
            headless: a.headless,
            fixture: a.screenshot_fixture,
            dna_api_port: a.dna_api_port,
            dna_p2p_port: a.dna_p2p_port,
        },
        Arc::new(OsLauncher),
    )?;
    let (tx, rx) = std::sync::mpsc::channel();
    let server_app = app.clone();
    let server = std::thread::spawn(move || -> Result<()> {
        let rt = tokio::runtime::Runtime::new()?;
        rt.block_on(serve(server_app, tx))
    });
    let url = rx.recv().context("the wallet server stopped")??;
    if a.headless {
        return match server.join() {
            Ok(r) => r,
            Err(_) => anyhow::bail!("the wallet server ended unexpectedly"),
        };
    }
    window::show(&url, Some(app), Some(server));
    Ok(())
}
