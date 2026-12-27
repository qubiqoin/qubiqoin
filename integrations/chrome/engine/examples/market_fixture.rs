//! Legacy records for test_market.py. No network or persistent key files.
//! All publications and matches predate the live relay freshness window.
use qubiqoin_wallet_core::{
    RecoveryPhrase,
    market::{self, Action},
};
use serde_json::{Value, json};

fn main() {
    let mut password = String::new();
    std::io::stdin().read_line(&mut password).unwrap();
    let seller = RecoveryPhrase::generate().unwrap();
    let buyer = RecoveryPhrase::generate().unwrap();
    let vault = |words: &RecoveryPhrase| {
        let encoded = qubiqoin_chrome::protect(&words.to_text(), password.trim()).unwrap();
        serde_json::from_str::<Value>(&encoded).unwrap()
    };
    let created = qubiqoin_core::now() - 600;
    let mut records = serde_json::Map::new();
    for quantity in [1, 2] {
        let action = Action {
            kind: "publish".into(),
            id: String::new(),
            side: "sell".into(),
            qbq_qubits: quantity * 100_000_000,
            btc_sats: 10_000,
            created,
            expires: created + 3600,
            nonce: format!("{quantity:032x}"),
        };
        let original = market::sign(&seller, action).unwrap();
        let matched = (quantity == 2).then_some(created + 5);
        let matching = matched.map(|time| {
            market::sign(
                &buyer,
                Action {
                    kind: "match".into(),
                    id: original.id(),
                    created: time,
                    nonce: "f".repeat(32),
                    ..original.action.clone()
                },
            )
            .unwrap()
        });
        records.insert(
            original.id(),
            json!({
                "proof":{"publish":original,"matching":matching,"cancel":null},
                "published":created,"matched":matched,"cancelled":null
            }),
        );
    }
    let data = json!({"seller":vault(&seller),"buyer":vault(&buyer),"records":records});
    println!("{data}");
}
