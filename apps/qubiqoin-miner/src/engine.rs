// Derived from Genoryn Krypton (apps/krypton-miner/src/main.rs, `Engine`,
// `Probe`, `probe_devices`, `list_devices`, `pick_engine`); see NOTICE.

//! The mining backends and how one is chosen.
//!
//! The order under `--backend auto` is upstream's: every usable NVIDIA GPU
//! through CUDA, else every usable GPU through OpenCL, else the CPU. The
//! fallback is the user's choice: it happens **only** with `auto`. When
//! `cuda` or `opencl` was asked for and no device can mine, the miner stops
//! with an error; it never starts burning all CPU cores instead of the GPU
//! it was told to use. (Upstream's build without a GPU feature fell through
//! to the CPU even then; here that is an error too.)
//!
//! The GPU code itself, with its `unsafe` kernel launches, lives in
//! `qubiqoin-pow`; this crate has none.

use crate::cli::Backend;
use qubiqoin_pow::{Cache, Dataset, PowParams};
use serde_json::{Value, json};
use std::sync::Arc;

/// The engine a miner searches with.
pub enum Engine {
    Cpu {
        threads: usize,
        dataset: Option<Arc<Dataset>>,
    },
    #[cfg(feature = "cuda")]
    Cuda(Vec<qubiqoin_pow::cuda::CudaMiner>),
    #[cfg(feature = "opencl")]
    Opencl(Vec<qubiqoin_pow::opencl::ClMiner>),
}

/// One device an engine mines on, for reports.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceDesc {
    pub backend: &'static str,
    pub index: usize,
    pub name: String,
    /// GPU memory in MiB (`None` for the CPU, and where the driver does not
    /// say).
    pub memory_mib: Option<u64>,
    /// Threads (CPU only).
    pub threads: Option<usize>,
}

impl DeviceDesc {
    pub fn to_json(&self) -> Value {
        json!({
            "backend": self.backend,
            "index": self.index,
            "name": self.name,
            "memory_mib": self.memory_mib,
            "threads": self.threads,
        })
    }
    pub fn describe(&self) -> String {
        match self.backend {
            "cpu" => format!("CPU x{} threads", self.threads.unwrap_or(1)),
            "cuda" => format!("CUDA {} {}", self.index, self.name),
            _ => format!("OpenCL {} {}", self.index, self.name),
        }
    }
}

impl Engine {
    pub fn cpu(threads: usize) -> Self {
        Self::Cpu {
            threads: threads.max(1),
            dataset: None,
        }
    }

    /// `cpu`, `cuda` or `opencl`.
    pub fn backend(&self) -> &'static str {
        match self {
            Self::Cpu { .. } => "cpu",
            #[cfg(feature = "cuda")]
            Self::Cuda(_) => "cuda",
            #[cfg(feature = "opencl")]
            Self::Opencl(_) => "opencl",
        }
    }

    pub fn is_gpu(&self) -> bool {
        !matches!(self, Self::Cpu { .. })
    }

    /// The cards this engine mines on, for the GPU telemetry.
    pub fn in_use(&self) -> crate::telemetry::InUse {
        use crate::telemetry::InUse;
        match self {
            Self::Cpu { .. } => InUse::Nothing,
            #[cfg(feature = "cuda")]
            Self::Cuda(miners) => InUse::Cuda(
                miners
                    .iter()
                    .map(|m| (m.info.ordinal, m.info.pci))
                    .collect(),
            ),
            #[cfg(feature = "opencl")]
            Self::Opencl(_) => InUse::Unknown,
        }
    }

    /// The devices this engine mines on.
    pub fn devices(&self) -> Vec<DeviceDesc> {
        match self {
            Self::Cpu { threads, .. } => vec![DeviceDesc {
                backend: "cpu",
                index: 0,
                name: format!("{} logical cores", num_cpus::get()),
                memory_mib: None,
                threads: Some(*threads),
            }],
            #[cfg(feature = "cuda")]
            Self::Cuda(miners) => miners
                .iter()
                .map(|m| DeviceDesc {
                    backend: "cuda",
                    index: m.info.ordinal,
                    name: m.info.name.clone(),
                    memory_mib: Some((m.info.memory_bytes >> 20) as u64),
                    threads: None,
                })
                .collect(),
            #[cfg(feature = "opencl")]
            Self::Opencl(miners) => miners
                .iter()
                .map(|m| DeviceDesc {
                    backend: "opencl",
                    index: m.index,
                    name: m.name.clone(),
                    memory_mib: None,
                    threads: None,
                })
                .collect(),
        }
    }

    /// Builds the dataset of the cache's epoch: on the CPU in memory, on a
    /// GPU on the device. The caller marks the time as device time.
    pub fn prepare(&mut self, params: &PowParams, cache: &Cache) -> Result<(), String> {
        match self {
            Self::Cpu { threads, dataset } => {
                // The old dataset is released first: two of them need not
                // fit in memory at once.
                *dataset = None;
                *dataset = Some(Arc::new(Dataset::generate(params, cache, *threads)));
                Ok(())
            }
            #[cfg(feature = "cuda")]
            Self::Cuda(miners) => {
                for m in miners.iter_mut() {
                    m.prepare(params, cache)
                        .map_err(|e| format!("CUDA {} ({}): {e}", m.info.ordinal, m.info.name))?;
                }
                Ok(())
            }
            #[cfg(feature = "opencl")]
            Self::Opencl(miners) => {
                for m in miners.iter_mut() {
                    m.prepare(params, cache)
                        .map_err(|e| format!("OpenCL {} ({}): {e}", m.index, m.name))?;
                }
                Ok(())
            }
        }
    }
}

/// The engine chosen for a run, and what was passed over on the way.
pub struct Selection {
    pub engine: Engine,
    /// Why each GPU that was tried could not be used. Non-empty with a CPU
    /// engine means the miner fell back.
    pub skipped: Vec<String>,
}

fn reasons(why: &[String]) -> String {
    if why.is_empty() {
        "no GPU of this kind was found (see --list-devices)".into()
    } else {
        why.join("; ")
    }
}

#[cfg(feature = "cuda")]
fn cuda_miners(devices: &[usize], why: &mut Vec<String>) -> Vec<qubiqoin_pow::cuda::CudaMiner> {
    let mut miners = Vec::new();
    match qubiqoin_pow::cuda::devices() {
        Ok(found) => {
            for d in found
                .iter()
                .filter(|d| devices.is_empty() || devices.contains(&d.ordinal))
            {
                match qubiqoin_pow::cuda::CudaMiner::new(d.ordinal) {
                    Ok(m) => miners.push(m),
                    Err(e) => why.push(format!("CUDA {} ({}): {e}", d.ordinal, d.name)),
                }
            }
            if found.is_empty() {
                why.push("CUDA: no NVIDIA GPU found".into());
            } else if miners.is_empty() && why.is_empty() {
                why.push("CUDA: no NVIDIA GPU has one of the indices given with --devices".into());
            }
        }
        Err(e) => why.push(format!("CUDA: {e}")),
    }
    miners
}

#[cfg(feature = "opencl")]
fn opencl_miners(devices: &[usize], why: &mut Vec<String>) -> Vec<qubiqoin_pow::opencl::ClMiner> {
    let mut miners = Vec::new();
    let before = why.len();
    match qubiqoin_pow::opencl::devices() {
        Ok(found) => {
            for (i, name, _) in found
                .iter()
                .filter(|(i, _, _)| devices.is_empty() || devices.contains(i))
            {
                match qubiqoin_pow::opencl::ClMiner::new(*i) {
                    Ok(m) => miners.push(m),
                    Err(e) => why.push(format!("OpenCL {i} ({name}): {e}")),
                }
            }
            if found.is_empty() {
                why.push("OpenCL: no GPU found".into());
            } else if miners.is_empty() && why.len() == before {
                why.push("OpenCL: no GPU has one of the indices given with --devices".into());
            }
        }
        Err(e) => why.push(format!("OpenCL: {e}")),
    }
    miners
}

/// Chooses the engine for `backend`. `devices` are the GPU indices to use
/// (empty: all); `threads` is the CPU thread count.
///
/// An explicit GPU backend that cannot mine is an error, never the CPU.
pub fn select(backend: Backend, devices: &[usize], threads: usize) -> Result<Selection, String> {
    // Why each GPU that was tried could not be used.
    let mut why: Vec<String> = Vec::new();
    if matches!(backend, Backend::Auto | Backend::Cuda) {
        #[cfg(feature = "cuda")]
        {
            let miners = cuda_miners(devices, &mut why);
            if !miners.is_empty() {
                return Ok(Selection {
                    engine: Engine::Cuda(miners),
                    skipped: why,
                });
            }
        }
        #[cfg(not(feature = "cuda"))]
        why.push("CUDA: this build has no CUDA support".into());
        if backend == Backend::Cuda {
            return Err(format!("no usable NVIDIA GPU found: {}", reasons(&why)));
        }
    }
    if matches!(backend, Backend::Auto | Backend::Opencl) {
        #[cfg(feature = "opencl")]
        {
            let miners = opencl_miners(devices, &mut why);
            if !miners.is_empty() {
                return Ok(Selection {
                    engine: Engine::Opencl(miners),
                    skipped: why,
                });
            }
        }
        #[cfg(not(feature = "opencl"))]
        why.push("OpenCL: this build has no OpenCL support".into());
        if backend == Backend::Opencl {
            return Err(format!("no usable OpenCL GPU found: {}", reasons(&why)));
        }
    }
    let _ = devices;
    Ok(Selection {
        engine: Engine::cpu(threads),
        skipped: why,
    })
}

/// One GPU as the miner sees it, and whether it can mine (with the reason
/// if not).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Probe {
    pub backend: &'static str,
    pub index: usize,
    pub name: String,
    pub memory_mib: u64,
    pub error: Option<String>,
}

/// Lists every device and tries to set each one up for mining (compiling
/// the kernel), so a device that cannot mine says why.
pub fn probe_devices() -> (Vec<Probe>, Vec<String>) {
    let mut found: Vec<Probe> = Vec::new();
    let mut notes: Vec<String> = Vec::new();
    probe_cuda(&mut found, &mut notes);
    probe_opencl(&mut found, &mut notes);
    (found, notes)
}

#[cfg(not(feature = "cuda"))]
fn probe_cuda(_found: &mut Vec<Probe>, notes: &mut Vec<String>) {
    notes.push("CUDA: this build has no CUDA support".into());
}

#[cfg(not(feature = "opencl"))]
fn probe_opencl(_found: &mut Vec<Probe>, notes: &mut Vec<String>) {
    notes.push("OpenCL: this build has no OpenCL support".into());
}

#[cfg(feature = "cuda")]
fn probe_cuda(found: &mut Vec<Probe>, notes: &mut Vec<String>) {
    match qubiqoin_pow::cuda::devices() {
        Ok(devices) => {
            for d in devices {
                let error = qubiqoin_pow::cuda::CudaMiner::new(d.ordinal)
                    .err()
                    .map(|e| e.to_string());
                found.push(Probe {
                    backend: "cuda",
                    index: d.ordinal,
                    name: d.name,
                    memory_mib: (d.memory_bytes >> 20) as u64,
                    error,
                });
            }
        }
        Err(e) => notes.push(format!("CUDA: unavailable ({e})")),
    }
}

#[cfg(feature = "opencl")]
fn probe_opencl(found: &mut Vec<Probe>, notes: &mut Vec<String>) {
    match qubiqoin_pow::opencl::devices() {
        Ok(devices) => {
            for (index, name, memory) in devices {
                let error = qubiqoin_pow::opencl::ClMiner::new(index)
                    .err()
                    .map(|e| e.to_string());
                found.push(Probe {
                    backend: "opencl",
                    index,
                    name,
                    memory_mib: memory >> 20,
                    error,
                });
            }
        }
        Err(e) => notes.push(format!("OpenCL: unavailable ({e})")),
    }
}

/// The text `--list-devices` prints: one JSON object with `--json`, lines
/// for a person otherwise.
pub fn list_devices(json_out: bool) -> String {
    render_devices(num_cpus::get(), &probe_devices(), json_out)
}

fn render_devices(
    cpu_threads: usize,
    probed: &(Vec<Probe>, Vec<String>),
    json_out: bool,
) -> String {
    let (devices, notes) = probed;
    if json_out {
        let list: Vec<Value> = devices
            .iter()
            .map(|d| {
                json!({"backend": d.backend, "index": d.index, "name": d.name,
                       "memory_mib": d.memory_mib, "usable": d.error.is_none(), "error": d.error})
            })
            .collect();
        return format!(
            "{}\n",
            json!({"cpu_threads": cpu_threads, "gpus": list, "notes": notes})
        );
    }
    let mut out = format!("CPU: {cpu_threads} logical cores\n");
    for d in devices {
        let tag = if d.backend == "cuda" {
            "CUDA"
        } else {
            "OpenCL"
        };
        match &d.error {
            None => {
                out.push_str(&format!(
                    "{tag} {}: {} ({} MiB) - usable\n",
                    d.index, d.name, d.memory_mib
                ));
            }
            Some(e) => {
                out.push_str(&format!(
                    "{tag} {}: {} ({} MiB) - NOT usable: {e}\n",
                    d.index, d.name, d.memory_mib
                ));
            }
        }
    }
    for n in notes {
        out.push_str(n);
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cpu_engine_is_always_available() {
        let s = select(Backend::Cpu, &[], 3).unwrap();
        assert_eq!(s.engine.backend(), "cpu");
        assert!(!s.engine.is_gpu());
        assert_eq!(s.engine.in_use(), crate::telemetry::InUse::Nothing);
        assert!(s.skipped.is_empty(), "the CPU backend tries no GPU");
        let d = s.engine.devices();
        assert_eq!(d.len(), 1);
        assert_eq!((d[0].backend, d[0].threads), ("cpu", Some(3)));
        assert_eq!(d[0].describe(), "CPU x3 threads");
        // Zero threads is one thread.
        let e = Engine::cpu(0);
        assert_eq!(e.devices()[0].threads, Some(1));
    }

    /// An explicit GPU backend never turns into CPU mining. Device index
    /// 9999 exists on no machine, so this holds with and without a GPU.
    #[test]
    fn an_explicit_gpu_backend_never_falls_back_to_the_cpu() {
        for backend in [Backend::Cuda, Backend::Opencl] {
            let Err(e) = select(backend, &[9999], 4) else {
                panic!("{backend:?} with no usable device must be an error");
            };
            assert!(e.starts_with("no usable"), "{e}");
        }
        // `auto` is the user's permission to fall back, and says why.
        let s = select(Backend::Auto, &[9999], 4).unwrap();
        assert_eq!(s.engine.backend(), "cpu");
        assert!(!s.skipped.is_empty(), "the fallback names its reasons");
    }

    #[test]
    fn the_device_list_is_rendered_for_people_and_for_programs() {
        let probed = (
            vec![
                Probe {
                    backend: "cuda",
                    index: 0,
                    name: "Test GPU".into(),
                    memory_mib: 24_564,
                    error: None,
                },
                Probe {
                    backend: "opencl",
                    index: 1,
                    name: "Other GPU".into(),
                    memory_mib: 8_192,
                    error: Some("the driver could not compile the kernel".into()),
                },
            ],
            vec!["OpenCL: a note".to_string()],
        );
        let text = render_devices(16, &probed, false);
        assert_eq!(
            text,
            "CPU: 16 logical cores\n\
             CUDA 0: Test GPU (24564 MiB) - usable\n\
             OpenCL 1: Other GPU (8192 MiB) - NOT usable: the driver could not compile the kernel\n\
             OpenCL: a note\n"
        );
        let v: Value = serde_json::from_str(&render_devices(16, &probed, true)).unwrap();
        assert_eq!(v["cpu_threads"], 16);
        assert_eq!(v["gpus"][0]["backend"], "cuda");
        assert_eq!(v["gpus"][0]["usable"], true);
        assert_eq!(v["gpus"][0]["error"], Value::Null);
        assert_eq!(v["gpus"][0]["memory_mib"], 24_564);
        assert_eq!(v["gpus"][1]["usable"], false);
        assert_eq!(v["notes"][0], "OpenCL: a note");
        // No GPUs at all is still a complete answer.
        let none = render_devices(4, &(vec![], vec![]), false);
        assert_eq!(none, "CPU: 4 logical cores\n");
    }
}
