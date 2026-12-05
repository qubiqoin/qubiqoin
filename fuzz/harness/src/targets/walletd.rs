//! `qubiqoin-walletd`: the parsing of a JSON-RPC request (the request
//! envelope, batches, positional parameters, amounts, hashes) and of the
//! `Authorization` and `Host` headers. The methods themselves need a wallet,
//! a signer thread and a node and are not run here.

use super::common::text;
use crate::alloc::{self, Bound};
use crate::prop;
use qubiqoin_client::amount::parse_qbq;
use qubiqoin_wallet_core::transfer::base64_encode;
use qubiqoin_walletd::auth::{Auth, AuthResult, host_is_local};
use qubiqoin_walletd::json::{Jv, Param, RawRequest, amount_from_raw};
use qubiqoin_walletd::rpc::{Args, parse_hash};
use qubiqoin_walletd::server::{MAX_BATCH, MAX_BODY_BYTES};
use serde_json::value::RawValue;
use std::sync::OnceLock;

fn check_param(p: &Param, depth: usize) {
    let raw = p.raw();
    prop!(raw == raw.trim(), "Param::raw is not trimmed");
    let as_value: Option<serde_json::Value> = serde_json::from_str(raw).ok();
    let Some(v) = as_value else {
        // Valid JSON text that has no value in `serde_json::Value`: a number
        // beyond the range of a float (`1E999`). The daemon keeps the
        // characters; none of its typed readers may take it for anything.
        prop!(
            p.u64().is_none()
                && p.i64().is_none()
                && p.bool().is_none()
                && p.str().is_none()
                && p.amount().is_err(),
            "a number out of range was read as a value: {raw:?}"
        );
        prop!(!p.is_null(), "a number out of range is null");
        return;
    };
    prop!(p.is_null() == v.is_null(), "is_null");
    prop!(
        p.str().as_deref() == v.as_str(),
        "Param::str and the JSON value disagree"
    );
    prop!(
        p.bool() == v.as_bool(),
        "Param::bool and the JSON value disagree"
    );
    if let Some(n) = p.u64() {
        // Digits only: what a JSON number of that value looks like.
        prop!(v.as_u64() == Some(n), "Param::u64 read {raw:?} as {n}");
    }
    if let Some(n) = p.i64() {
        // `-0` is the integer zero; serde_json reads it as the float -0.0.
        prop!(
            v.as_i64() == Some(n) || (n == 0 && raw == "-0"),
            "Param::i64 read {raw:?} as {n}"
        );
    }
    match p.amount() {
        Ok(q) => {
            // An amount is a JSON number or a JSON string that states it
            // as a plain decimal.
            let text = v
                .as_str()
                .map(str::to_string)
                .unwrap_or_else(|| raw.to_string());
            prop!(
                parse_qbq(&text) == Ok(q),
                "Param::amount read {raw:?} as {q} qubit"
            );
            prop!(
                v.is_number() || v.is_string(),
                "an amount that is neither a number nor a string"
            );
        }
        Err(_) => {
            if let Some(s) = v.as_str() {
                prop!(parse_qbq(s).is_err(), "an amount in a string was refused");
            }
        }
    }
    prop!(
        amount_from_raw(raw) == p.amount(),
        "amount_from_raw and Param::amount disagree"
    );
    if depth < 3 {
        if let Some(items) = p.array() {
            prop!(
                v.as_array().is_some_and(|a| a.len() == items.len()),
                "Param::array length"
            );
            for item in items.iter().take(16) {
                check_param(item, depth + 1);
            }
        } else {
            prop!(!v.is_array(), "Param::array refused an array");
        }
        if let Some(fields) = p.object() {
            prop!(
                v.is_object(),
                "Param::object on a value that is not an object"
            );
            for (_, value) in fields.iter().take(16) {
                check_param(value, depth + 1);
            }
        } else {
            prop!(
                !v.is_object() || raw.len() > 1_000,
                "Param::object refused an object"
            );
        }
    }
}

fn check_request(raw: &RawValue) {
    let Ok(req) = serde_json::from_str::<RawRequest>(raw.get()) else {
        return;
    };
    let _ = req.jsonrpc.as_deref();
    if let Some(m) = &req.method {
        check_param(&Param(m.clone()), 3);
    }
    if let Some(id) = &req.id {
        check_param(&Param(id.clone()), 3);
    }
    let Some(params) = &req.params else { return };
    let params = Param(params.clone());
    check_param(&params, 0);
    let Some(list) = params.array() else { return };
    let args = Args(&list);
    prop!(
        args.max(list.len(), "m").is_ok(),
        "Args::max at the exact count"
    );
    if !list.is_empty() {
        prop!(
            args.max(list.len() - 1, "m").is_err(),
            "Args::max below the count"
        );
    }
    for i in 0..list.len().min(8) {
        let p = list.get(i);
        let null = p.is_none_or(Param::is_null);
        prop!(args.get(i).is_none() == null, "Args::get");
        match args.opt_str(i, "x") {
            Ok(None) => prop!(null, "a string parameter vanished"),
            Ok(Some(s)) => prop!(p.and_then(Param::str).as_ref() == Some(&s), "Args::opt_str"),
            Err(_) => prop!(
                p.and_then(Param::str).is_none(),
                "Args::opt_str refused a string"
            ),
        }
        prop!(
            args.str(i, "x").is_ok() == p.and_then(Param::str).is_some(),
            "Args::str"
        );
        prop!(
            args.opt_u64(i, "x").ok().flatten() == p.and_then(Param::u64),
            "Args::opt_u64"
        );
        prop!(
            args.opt_bool(i, "x").ok().flatten() == p.and_then(Param::bool),
            "Args::opt_bool"
        );
        prop!(
            args.amount(i, "x").ok() == p.and_then(|p| p.amount().ok()),
            "Args::amount"
        );
        if let Ok(h) = args.hash(i, "x") {
            let s = p.and_then(Param::str).unwrap_or_default();
            prop!(
                s.len() == 64 && hex::decode(&s).ok().as_deref() == Some(&h[..]),
                "Args::hash"
            );
        }
    }
    // One past the end: missing.
    prop!(
        args.get(list.len()).is_none() && args.opt_str(list.len(), "x") == Ok(None),
        "a parameter past the end"
    );
}

fn auth() -> &'static Auth {
    static A: OnceLock<Auth> = OnceLock::new();
    A.get_or_init(|| Auth::with_password("exchange", "correct horse battery staple"))
}

/// A JSON-RPC request body as the wallet daemon reads it, and the headers
/// it decides on.
pub fn walletd_request(data: &[u8]) {
    prop!(MAX_BATCH >= 1 && MAX_BODY_BYTES >= 1024, "limits");
    // The body: one request or a batch.
    let (parsed, used) = alloc::measured(|| serde_json::from_slice::<Box<RawValue>>(data));
    alloc::check(
        "walletd request body",
        data.len(),
        used,
        Bound::new(4, 4096),
    );
    if let Ok(raw) = parsed {
        let top = Param(raw.clone());
        match top.array() {
            Some(batch) => {
                for item in batch.iter().take(MAX_BATCH) {
                    check_request(&item.0);
                }
            }
            None => check_request(&raw),
        }
        check_param(&top, 0);
        // What the daemon writes is JSON, whatever text it carries.
        if let Some(s) = top.str() {
            let out = Jv::Str(s.clone()).to_json_string();
            prop!(
                serde_json::from_str::<String>(&out).ok().as_ref() == Some(&s),
                "the daemon's JSON writer does not round-trip a string"
            );
        }
    }
    // A hash parameter as text.
    let s = text(data);
    if let Ok(h) = parse_hash(&s, "txid") {
        prop!(
            s.len() == 64 && hex::decode(&s).ok().as_deref() == Some(&h[..]),
            "parse_hash"
        );
    }
    // The headers. Only the exact credentials are accepted.
    let a = auth();
    let good = format!(
        "Basic {}",
        base64_encode(b"exchange:correct horse battery staple")
    );
    prop!(a.accepts(Some(&good)), "the right credentials were refused");
    let accepted = a.accepts(Some(&s));
    prop!(
        !accepted || s.strip_prefix("Basic ").map(str::trim) == good.strip_prefix("Basic "),
        "credentials other than the configured ones were accepted: {s:?}"
    );
    prop!(
        !a.accepts(None),
        "a request without credentials was accepted"
    );
    match a.check(Some(&s)) {
        AuthResult::Ok => prop!(accepted, "check and accepts disagree"),
        AuthResult::Denied => a.failure_answered(),
        AuthResult::Busy => {
            panic!("PROPERTY VIOLATED: the failed-login gate filled up on one thread")
        }
    }
    if host_is_local(&s) {
        let host = s.rsplit_once(':').map_or(s.as_str(), |(h, port)| {
            if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) {
                h
            } else {
                s.as_str()
            }
        });
        prop!(
            matches!(host, "127.0.0.1" | "localhost" | "[::1]"),
            "host_is_local accepted {s:?}"
        );
    }
}
