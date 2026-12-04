//! The `qubiqoin-walletd` binary.

use clap::Parser;

fn main() {
    let args = qubiqoin_walletd::config::Args::parse();
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(r) => r,
        Err(e) => {
            eprintln!("qubiqoin-walletd: cannot start: {e}");
            std::process::exit(1);
        }
    };
    let code = runtime.block_on(qubiqoin_walletd::server::run(args));
    // A thread blocked on the console must not keep the process alive.
    runtime.shutdown_background();
    std::process::exit(code);
}
