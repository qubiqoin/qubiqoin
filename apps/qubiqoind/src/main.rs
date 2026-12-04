// Derived from Genoryn Krypton (kryptond/src/main.rs); see NOTICE.

//! qubiqoind: the QUBIQOIN full node (DNA).

#![forbid(unsafe_code)]

use clap::Parser;

fn main() -> std::process::ExitCode {
    let args = qubiqoind::cli::Args::parse();
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(r) => r,
        Err(e) => {
            eprintln!("qubiqoind: cannot start the runtime: {e}");
            return std::process::ExitCode::from(1);
        }
    };
    let code = runtime.block_on(qubiqoind::cli::run(args));
    // Tasks still waiting on a peer or a subscriber do not hold the exit.
    runtime.shutdown_timeout(std::time::Duration::from_secs(2));
    std::process::ExitCode::from(code.clamp(0, 255) as u8)
}
