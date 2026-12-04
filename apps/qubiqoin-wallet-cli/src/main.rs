//! `qubiqoin-wallet-cli`: the command-line wallet.
//!
//! Every command opens the encrypted wallet file with the password, does one
//! thing and writes the file back. Chain data comes from one or several
//! nodes through `qubiqoin-client`, which verifies it; the wallet engine is
//! `qubiqoin-wallet-core`.
//!
//! Secrets:
//!
//! * The password is read from the terminal without echo, or from the
//!   environment variable `QUBIQOIN_WALLET_PASSWORD` (for automation; less
//!   safe). It is never an argument.
//! * The recovery phrase leaves the program in exactly one way, once: `new`
//!   shows it on the terminal, or writes it to a new file only the user can
//!   read. If standard output is not a terminal and no file was given,
//!   `new` refuses before it creates anything. `restore` reads the phrase
//!   from the terminal without echo, or from a file.
//! * No error message, and no output of any other command, contains a
//!   password, a phrase or key material.

#![forbid(unsafe_code)]

mod cli;
mod commands;
mod output;

use clap::Parser;
use output::Fail;

fn main() {
    let args = cli::Cli::parse();
    let json = args.json;
    match commands::run(args) {
        Ok(value) => {
            output::emit(json, &value);
        }
        Err(Fail(message)) => {
            if json {
                println!("{}", serde_json::json!({ "error": message }));
            }
            eprintln!("qubiqoin-wallet-cli: {message}");
            std::process::exit(1);
        }
    }
}
