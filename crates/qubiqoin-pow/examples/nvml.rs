//! Prints what NVML reports about every NVIDIA card, once. Read-only: it
//! changes nothing on any card and starts no work on it.
//! `cargo run --release -p qubiqoin-pow --features nvml --example nvml`

fn main() {
    let Some(nvml) = qubiqoin_pow::nvml::Nvml::open() else {
        println!("NVML: not found (no NVIDIA driver, or a driver without NVML)");
        return;
    };
    let cards = nvml.read();
    println!("NVML: {} card(s)", cards.len());
    let show = |v: Option<String>| v.unwrap_or_else(|| "not reported".into());
    for r in cards {
        println!("card {}: {}", r.index, r.name);
        println!("  pci bus id      {}", show(r.pci.map(|p| p.bus_id())));
        println!(
            "  temperature     {}",
            show(r.temperature_c.map(|t| format!("{t} C")))
        );
        println!(
            "  power draw      {}",
            show(r.power_w.map(|w| format!("{w:.1} W")))
        );
        println!(
            "  power limit     {}",
            show(r.power_limit_w.map(|w| format!("{w:.1} W")))
        );
        println!(
            "  fan             {}",
            show(r.fan_percent.map(|f| format!("{f} %")))
        );
        println!(
            "  SM clock        {}",
            show(r.clock_sm_mhz.map(|c| format!("{c} MHz")))
        );
        println!(
            "  memory clock    {}",
            show(r.clock_mem_mhz.map(|c| format!("{c} MHz")))
        );
        println!(
            "  utilisation     {}",
            show(r.utilization_gpu_percent.map(|u| format!("{u} % GPU")))
        );
        println!(
            "  memory busy     {}",
            show(r.utilization_mem_percent.map(|u| format!("{u} %")))
        );
        println!(
            "  memory          {}",
            show(
                r.memory_used_mib
                    .zip(r.memory_total_mib)
                    .map(|(u, t)| format!("{u} of {t} MiB"))
            )
        );
    }
}
