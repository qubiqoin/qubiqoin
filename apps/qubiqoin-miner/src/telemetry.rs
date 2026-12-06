//! GPU telemetry: what NVIDIA's NVML says about every NVIDIA card, written
//! as a `telemetry` event every report interval.
//!
//! Read-only: temperature, power, fan, clocks, utilisation and memory are
//! read; nothing is ever set (`qubiqoin_pow::nvml`). Without the NVIDIA
//! driver, or with `--no-gpu-telemetry`, there is no `telemetry` event at
//! all: absent, not an error.
//!
//! Every card the driver manages is reported, with `mining` saying whether
//! this miner uses it: `true` or `false` for the CUDA backend (matched by
//! PCI address) and the CPU, `null` for OpenCL, which does not say which
//! card it drives in a way that can be matched.

use crate::events::Output;
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::Mutex;
use std::time::Duration;

/// PCI domain, bus and device of a card.
pub type Pci = (u32, u32, u32);

/// Which cards the engine mines on, as far as can be known.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum InUse {
    /// The CPU engine: no card.
    #[default]
    Nothing,
    /// CUDA devices: ordinal and PCI address (when the driver gave one).
    Cuda(Vec<(usize, Option<Pci>)>),
    /// A backend that cannot be matched with NVML's cards.
    Unknown,
}

impl InUse {
    /// `(mining, cuda_index)` of the card at `pci`.
    pub fn of(&self, pci: Option<Pci>) -> (Option<bool>, Option<usize>) {
        match self {
            Self::Nothing => (Some(false), None),
            Self::Unknown => (None, None),
            Self::Cuda(list) => {
                let Some(pci) = pci else { return (None, None) };
                // A CUDA device without an address leaves every card unknown.
                if list.iter().any(|(_, p)| p.is_none()) {
                    return (None, None);
                }
                match list.iter().find(|(_, p)| *p == Some(pci)) {
                    Some((ordinal, _)) => (Some(true), Some(*ordinal)),
                    None => (Some(false), None),
                }
            }
        }
    }
}

/// One card as the `telemetry` event carries it. Readings the card did not
/// give are `null`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Card {
    pub index: u32,
    pub name: String,
    pub pci: Option<Pci>,
    pub temperature_c: Option<u32>,
    pub power_w: Option<f64>,
    pub power_limit_w: Option<f64>,
    pub fan_percent: Option<u32>,
    pub clock_sm_mhz: Option<u32>,
    pub clock_mem_mhz: Option<u32>,
    pub utilization_gpu_percent: Option<u32>,
    pub utilization_mem_percent: Option<u32>,
    pub memory_used_mib: Option<u64>,
    pub memory_total_mib: Option<u64>,
}

fn bus_id((domain, bus, device): Pci) -> String {
    format!("{domain:08x}:{bus:02x}:{device:02x}.0")
}

/// Watts to one decimal: more is noise.
fn tenth(w: f64) -> f64 {
    (w * 10.0).round() / 10.0
}

/// The fields of a `telemetry` event.
pub fn event_fields(cards: &[Card], in_use: &InUse) -> Value {
    let gpus: Vec<Value> = cards
        .iter()
        .map(|c| {
            let (mining, cuda_index) = in_use.of(c.pci);
            json!({
                "index": c.index,
                "name": c.name,
                "pci_bus_id": c.pci.map(bus_id),
                "mining": mining,
                "cuda_index": cuda_index,
                "temperature_c": c.temperature_c,
                "power_w": c.power_w.map(tenth),
                "power_limit_w": c.power_limit_w.map(tenth),
                "fan_percent": c.fan_percent,
                "clock_sm_mhz": c.clock_sm_mhz,
                "clock_mem_mhz": c.clock_mem_mhz,
                "utilization_gpu_percent": c.utilization_gpu_percent,
                "utilization_mem_percent": c.utilization_mem_percent,
                "memory_used_mib": c.memory_used_mib,
                "memory_total_mib": c.memory_total_mib,
            })
        })
        .collect();
    json!({ "source": "nvml", "gpus": gpus })
}

/// The line a person reads: the cards this miner mines on, one line each.
pub fn human(cards: &[Card], in_use: &InUse) -> String {
    let mut lines = Vec::new();
    for c in cards {
        let (mining, cuda) = in_use.of(c.pci);
        if mining != Some(true) {
            continue;
        }
        let mut parts = vec![format!(
            "[GPU {}] {}",
            cuda.unwrap_or(c.index as usize),
            c.name
        )];
        if let Some(t) = c.temperature_c {
            parts.push(format!("{t} C"));
        }
        match (c.power_w, c.power_limit_w) {
            (Some(p), Some(l)) => parts.push(format!("{:.0} W of {:.0} W", p, l)),
            (Some(p), None) => parts.push(format!("{p:.0} W")),
            _ => {}
        }
        if let Some(f) = c.fan_percent {
            parts.push(format!("fan {f} %"));
        }
        if let Some(s) = c.clock_sm_mhz {
            parts.push(format!("SM {s} MHz"));
        }
        if let Some(m) = c.clock_mem_mhz {
            parts.push(format!("mem {m} MHz"));
        }
        if let Some(u) = c.utilization_gpu_percent {
            parts.push(format!("busy {u} %"));
        }
        lines.push(parts.join(" | "));
    }
    lines.join("\n")
}

#[cfg(feature = "nvml")]
fn cards(n: &qubiqoin_pow::nvml::Nvml) -> Vec<Card> {
    n.read()
        .into_iter()
        .map(|r| Card {
            index: r.index,
            name: r.name,
            pci: r.pci.map(|p| (p.domain, p.bus, p.device)),
            temperature_c: r.temperature_c,
            power_w: r.power_w,
            power_limit_w: r.power_limit_w,
            fan_percent: r.fan_percent,
            clock_sm_mhz: r.clock_sm_mhz,
            clock_mem_mhz: r.clock_mem_mhz,
            utilization_gpu_percent: r.utilization_gpu_percent,
            utilization_mem_percent: r.utilization_mem_percent,
            memory_used_mib: r.memory_used_mib,
            memory_total_mib: r.memory_total_mib,
        })
        .collect()
}

/// Writes a `telemetry` event every `interval` while the miner runs, if
/// NVML is there. Returns at once (and writes nothing, ever) if it is not.
#[cfg(feature = "nvml")]
pub fn watch(out: Arc<Output>, in_use: Arc<Mutex<InUse>>, interval: Duration) {
    std::thread::spawn(move || {
        let Some(nvml) = qubiqoin_pow::nvml::Nvml::open() else {
            return;
        };
        while !crate::control::stopping() {
            let list = cards(&nvml);
            if !list.is_empty() {
                let used = in_use.lock().map(|u| u.clone()).unwrap_or_default();
                out.event(
                    "telemetry",
                    event_fields(&list, &used),
                    &human(&list, &used),
                );
            }
            crate::control::sleep(interval);
        }
    });
}

/// A build without NVML support has no telemetry.
#[cfg(not(feature = "nvml"))]
pub fn watch(_out: Arc<Output>, _in_use: Arc<Mutex<InUse>>, _interval: Duration) {}

#[cfg(test)]
mod tests {
    use super::*;

    fn card() -> Card {
        Card {
            index: 0,
            name: "NVIDIA GeForce RTX 4090".into(),
            pci: Some((0, 1, 0)),
            temperature_c: Some(63),
            power_w: Some(199.53),
            power_limit_w: Some(450.0),
            fan_percent: Some(37),
            clock_sm_mhz: Some(2655),
            clock_mem_mhz: Some(10_501),
            utilization_gpu_percent: Some(99),
            utilization_mem_percent: Some(32),
            memory_used_mib: Some(4676),
            memory_total_mib: Some(24_564),
        }
    }

    #[test]
    fn the_event_says_which_card_this_miner_uses() {
        let cuda = InUse::Cuda(vec![(0, Some((0, 1, 0)))]);
        let v = event_fields(&[card()], &cuda);
        assert_eq!(v["source"], "nvml");
        let g = &v["gpus"][0];
        assert_eq!(g["pci_bus_id"], "00000000:01:00.0");
        assert_eq!(g["mining"], true);
        assert_eq!(g["cuda_index"], 0);
        assert_eq!(g["temperature_c"], 63);
        assert_eq!(g["power_w"], 199.5);
        assert_eq!(g["power_limit_w"], 450.0);
        assert_eq!(g["memory_total_mib"], 24_564);
        // Another card, the CPU, OpenCL, and a CUDA device without an address.
        let other = InUse::Cuda(vec![(1, Some((0, 2, 0)))]);
        assert_eq!(event_fields(&[card()], &other)["gpus"][0]["mining"], false);
        assert_eq!(
            event_fields(&[card()], &InUse::Nothing)["gpus"][0]["mining"],
            false
        );
        assert!(event_fields(&[card()], &InUse::Unknown)["gpus"][0]["mining"].is_null());
        let blind = InUse::Cuda(vec![(0, None)]);
        assert!(event_fields(&[card()], &blind)["gpus"][0]["mining"].is_null());
        // A card without an address is unknown under CUDA.
        let no_pci = Card {
            pci: None,
            ..card()
        };
        assert!(event_fields(&[no_pci], &cuda)["gpus"][0]["mining"].is_null());
    }

    #[test]
    fn readings_a_card_does_not_give_are_null() {
        let bare = Card {
            index: 3,
            name: "Old card".into(),
            ..Card::default()
        };
        let v = event_fields(&[bare], &InUse::Nothing);
        let g = v["gpus"][0].as_object().unwrap();
        for k in [
            "pci_bus_id",
            "temperature_c",
            "power_w",
            "power_limit_w",
            "fan_percent",
            "clock_sm_mhz",
            "clock_mem_mhz",
            "utilization_gpu_percent",
            "utilization_mem_percent",
            "memory_used_mib",
            "memory_total_mib",
        ] {
            assert!(g[k].is_null(), "{k}");
        }
        // Every field is documented in the user guide.
        let guide = include_str!("../../../docs/mining/README.md");
        for k in g.keys() {
            assert!(guide.contains(&format!("`{k}`")), "{k} is not documented");
        }
        assert!(guide.contains("`telemetry`"));
    }

    #[test]
    fn a_person_reads_the_cards_this_miner_uses() {
        let cuda = InUse::Cuda(vec![(0, Some((0, 1, 0)))]);
        assert_eq!(
            human(&[card()], &cuda),
            "[GPU 0] NVIDIA GeForce RTX 4090 | 63 C | 200 W of 450 W | fan 37 % | SM 2655 MHz | mem 10501 MHz | busy 99 %"
        );
        assert_eq!(human(&[card()], &InUse::Nothing), "");
        assert_eq!(human(&[], &cuda), "");
    }

    /// Without NVML, or with it, starting the watcher neither fails nor
    /// panics; it is read-only either way.
    #[test]
    fn the_watcher_starts_whatever_is_installed() {
        watch(
            Arc::new(Output::new(false)),
            Arc::new(Mutex::new(InUse::Nothing)),
            Duration::from_secs(3600),
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}
