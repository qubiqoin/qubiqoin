//! Test-only counterparty for test_market.py. No network, wallet or files.
//! The loopback test acknowledges publication before we sign its check-in.
use qubiqoin_wallet_core::{
    RecoveryPhrase,
    market::{self, Action, Presence},
};
use std::io::{self, Write};

fn main() {
    let buyer = RecoveryPhrase::generate().unwrap();
    let now = qubiqoin_core::now;
    for (quantity, hours) in [(1, 1), (2, 336)] {
        let created = now();
        let action = Action {
            kind: "publish".into(),
            id: String::new(),
            side: "buy".into(),
            qbq_qubits: quantity * 100_000_000,
            btc_sats: 10_000,
            created,
            expires: created + hours * 3600,
            nonce: format!("{quantity:032x}"),
        };
        let request = market::sign(&buyer, action).unwrap();
        println!("{}", serde_json::to_string(&request).unwrap());
    }
    io::stdout().flush().unwrap();
    let mut reply = String::new();
    io::stdin().read_line(&mut reply).unwrap();
    assert_eq!(reply.trim(), "published");
    let pulse = Presence::sign(&buyer, now()).unwrap();
    println!("{}", serde_json::to_string(&pulse).unwrap());
}
