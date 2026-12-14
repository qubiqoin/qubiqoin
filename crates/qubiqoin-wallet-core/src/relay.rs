//! Verify the adaptive relay schedule of a single node before quoting
//! ordinary single-owner PAY transactions. The queue is a node observation.
//! Only the user can authorize a more expensive tier.
use crate::send::{PAY_OUTPUT_BYTES, RELAY_DUST_THRESHOLD, SINGLE_OWNER_INPUT_BYTES};
use qubiqoin_core::params::{MAX_BLOCK_BYTES, MAX_SHARES_PER_BLOCK, MAX_TX_BYTES};
use serde_json::Value;

const MIN_PAY: usize = 6 + SINGLE_OWNER_INPUT_BYTES + PAY_OUTPUT_BYTES;
const BAD: &str = "Invalid fee policy. Check the node and refresh the payment.";
const UNAVAILABLE: &str =
    "This fee is no longer available. Review the queue and choose another rate.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AdaptiveRelay {
    pub used_bytes: u64,
    pub standard_limit_bytes: u64,
}

impl AdaptiveRelay {
    /// Absent capability means a legacy peer. A malformed capability is
    /// never interpreted as permission to select a more expensive rate.
    pub fn from_response(response: &Value) -> Result<Option<Self>, &'static str> {
        let Some(a) = response.as_object().ok_or(BAD)?.get("adaptive") else {
            return Ok(None);
        };
        let used = a["used_bytes"].as_u64().ok_or(BAD)?;
        let limit = a["standard_limit_bytes"].as_u64().ok_or(BAD)?;
        let room = MAX_BLOCK_BYTES
            - qubiqoin_core::types::block_len(MAX_SHARES_PER_BLOCK, std::iter::empty());
        if response["min_relay"] != 1_000
            || response["dust_threshold"] != RELAY_DUST_THRESHOLD
            || a["version"] != 1
            || a["economy"] != 1
            || a["standard"] != 10
            || a["legacy"] != 1_000
            || a["incremental"] != 1_000
            || a["frame_bytes"] != 4
            || limit == 0
            || limit > room as u64
            || a["economy_limit_bytes"].as_u64() != Some(limit / 2)
            || used > 16 * 1024 * 1024 * 1024u64
        {
            return Err(BAD);
        }
        let relay = Self {
            used_bytes: used,
            standard_limit_bytes: limit,
        };
        let floor = relay.floor(MIN_PAY)?;
        let tier = match floor {
            1 => "economy",
            10 => "standard",
            _ => "legacy",
        };
        if a["min_relay"].as_u64() != Some(floor) || a["tier"] != tier {
            return Err(BAD);
        }
        Ok(Some(relay))
    }

    /// A payment that fills the remaining capacity exactly still qualifies.
    pub fn floor(&self, size: usize) -> Result<u64, &'static str> {
        if !(MIN_PAY..=MAX_TX_BYTES).contains(&size) {
            return Err("Invalid payment size.");
        }
        let after = self.used_bytes.checked_add(size as u64 + 4).ok_or(BAD)?;
        Ok(if after <= self.standard_limit_bytes / 2 {
            1
        } else if after <= self.standard_limit_bytes {
            10
        } else {
            1_000
        })
    }

    /// Used by clients which offer only the two low-cost tiers. A legacy
    /// or unavailable node must never silently replace the requested fee.
    pub fn check_discount(response: &Value, size: usize, rate: u64) -> Result<(), &'static str> {
        let relay = Self::from_response(response)?.ok_or(
            "This node does not offer low fees. Choose Compatible or connect to an upgraded node.",
        )?;
        if !matches!(rate, 1 | 10) || rate < relay.floor(size)? {
            return Err(UNAVAILABLE);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn response() -> Value {
        json!({"min_relay":1000, "dust_threshold":37156, "adaptive":{
            "version":1, "min_relay":1, "tier":"economy", "economy":1, "standard":10, "legacy":1000,
            "incremental":1000, "used_bytes":0, "frame_bytes":4,
            "economy_limit_bytes":2058598, "standard_limit_bytes":4117196}})
    }

    #[test]
    fn capacity_is_based_on_framed_size_and_never_switches_a_discount() {
        let mut reply = response();
        reply["adaptive"]["used_bytes"] = json!(2058598 - 37244 - 4);
        assert!(AdaptiveRelay::check_discount(&reply, 37244, 1).is_ok());
        assert!(AdaptiveRelay::check_discount(&reply, 37245, 1).is_err());
        assert!(AdaptiveRelay::check_discount(&reply, 37245, 10).is_ok());
        reply["adaptive"]["min_relay"] = json!(10);
        reply["adaptive"]["tier"] = json!("standard");
        reply["adaptive"]["used_bytes"] = json!(4117196 - 37244 - 4);
        assert!(AdaptiveRelay::check_discount(&reply, 37244, 10).is_ok());
        assert!(AdaptiveRelay::check_discount(&reply, 37245, 10).is_err());
        assert!(AdaptiveRelay::check_discount(&reply, 37244, 1000).is_err());
        assert!(AdaptiveRelay::check_discount(&reply, usize::MAX, 10).is_err());
    }

    #[test]
    fn unknown_or_inconsistent_node_fields_cannot_authorize_a_discount() {
        assert_eq!(
            AdaptiveRelay::from_response(&json!({"min_relay":1000})),
            Ok(None)
        );
        assert!(AdaptiveRelay::check_discount(&json!({"min_relay":1000}), 37244, 1).is_err());
        for field in [
            "economy",
            "standard",
            "legacy",
            "version",
            "tier",
            "incremental",
            "min_relay",
            "frame_bytes",
            "standard_limit_bytes",
            "economy_limit_bytes",
            "used_bytes",
        ] {
            let mut r = response();
            r["adaptive"][field] = json!(u64::MAX);
            assert!(AdaptiveRelay::from_response(&r).is_err(), "{field}");
        }
        let mut r = response();
        r["dust_threshold"] = json!(1);
        assert!(AdaptiveRelay::from_response(&r).is_err());
    }
}
