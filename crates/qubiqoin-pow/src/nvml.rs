//! NVIDIA GPU telemetry through NVML, the management library the NVIDIA
//! driver installs, loaded at runtime like the CUDA driver (no toolkit, no
//! link-time dependency).
//!
//! Read-only: temperature, power draw and limit, fan, clocks, utilisation
//! and memory. Nothing here sets a clock, a fan, a power limit or any other
//! state of a card; the functions that could are never even looked up.
//!
//! Absent is a normal answer. A computer without the NVIDIA driver, a
//! driver without NVML, a library that lacks a function, a card that does
//! not support a reading: each gives fewer readings (`None`), never an error
//! the caller has to handle and never a panic.
//!
//! On Windows the library is loaded from the system directory only
//! (`LOAD_LIBRARY_SEARCH_SYSTEM32`) or from the absolute path of the NVSMI
//! folder of older drivers, so a `nvml.dll` placed next to the miner is
//! never picked up.
#![allow(unsafe_code)]
#![deny(clippy::undocumented_unsafe_blocks)]

use libloading::Library;
use std::ffi::{c_char, c_uint, c_ulonglong, c_void};

/// `nvmlReturn_t`; 0 is `NVML_SUCCESS`.
type Ret = c_uint;
type Device = *mut c_void;

const SUCCESS: Ret = 0;
/// `NVML_TEMPERATURE_GPU`.
const SENSOR_GPU: c_uint = 0;
/// `NVML_CLOCK_SM` and `NVML_CLOCK_MEM`.
const CLOCK_SM: c_uint = 1;
const CLOCK_MEM: c_uint = 2;
/// `NVML_DEVICE_NAME_V2_BUFFER_SIZE`.
const NAME_LEN: usize = 96;

/// `nvmlUtilization_t`.
#[repr(C)]
#[derive(Default)]
struct Utilization {
    gpu: c_uint,
    memory: c_uint,
}

/// `nvmlMemory_t`.
#[repr(C)]
#[derive(Default)]
#[allow(dead_code)]
struct Memory {
    total: c_ulonglong,
    free: c_ulonglong,
    used: c_ulonglong,
}

/// `nvmlMemory_v2_t`: `used` without the memory the driver reserves, as
/// `nvidia-smi` shows it.
#[repr(C)]
#[derive(Default)]
#[allow(dead_code)]
struct MemoryV2 {
    version: c_uint,
    total: c_ulonglong,
    reserved: c_ulonglong,
    free: c_ulonglong,
    used: c_ulonglong,
}

/// `nvmlMemory_v2` (`NVML_STRUCT_VERSION(Memory, 2)`).
const MEMORY_V2: c_uint = std::mem::size_of::<MemoryV2>() as c_uint | (2 << 24);

/// `nvmlPciInfo_t`, the layout of `nvmlDeviceGetPciInfo_v2` and `_v3`.
#[repr(C)]
#[allow(dead_code)]
struct PciInfo {
    bus_id_legacy: [c_char; 16],
    domain: c_uint,
    bus: c_uint,
    device: c_uint,
    pci_device_id: c_uint,
    pci_sub_system_id: c_uint,
    bus_id: [c_char; 32],
}

type FnVoid = unsafe extern "C" fn() -> Ret;
type FnCount = unsafe extern "C" fn(*mut c_uint) -> Ret;
type FnHandle = unsafe extern "C" fn(c_uint, *mut Device) -> Ret;
type FnName = unsafe extern "C" fn(Device, *mut c_char, c_uint) -> Ret;
type FnU32 = unsafe extern "C" fn(Device, *mut c_uint) -> Ret;
type FnU32Arg = unsafe extern "C" fn(Device, c_uint, *mut c_uint) -> Ret;
type FnUtil = unsafe extern "C" fn(Device, *mut Utilization) -> Ret;
type FnMem = unsafe extern "C" fn(Device, *mut Memory) -> Ret;
type FnMemV2 = unsafe extern "C" fn(Device, *mut MemoryV2) -> Ret;
type FnPci = unsafe extern "C" fn(Device, *mut PciInfo) -> Ret;

/// The functions used, copied out of the library. Valid while `Nvml::_lib`
/// is loaded. The optional ones are missing from some drivers.
struct Fns {
    shutdown: FnVoid,
    count: FnCount,
    handle: FnHandle,
    name: FnName,
    temperature: Option<FnU32Arg>,
    power: Option<FnU32>,
    power_limit: Option<FnU32>,
    fan: Option<FnU32>,
    clock: Option<FnU32Arg>,
    utilization: Option<FnUtil>,
    memory: Option<FnMem>,
    memory_v2: Option<FnMemV2>,
    pci: Option<FnPci>,
}

/// Where the PCI bus puts a card: what CUDA and NVML both report, so a
/// CUDA device can be matched with its NVML readings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PciAddr {
    pub domain: u32,
    pub bus: u32,
    pub device: u32,
}

impl PciAddr {
    /// `00000000:01:00.0`, the form `nvidia-smi` prints.
    pub fn bus_id(&self) -> String {
        format!("{:08x}:{:02x}:{:02x}.0", self.domain, self.bus, self.device)
    }
}

/// One card at one moment. Every reading the driver or the card did not
/// give, or gave out of any plausible range, is `None`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reading {
    /// NVML's index (PCI order; it can differ from the CUDA ordinal).
    pub index: u32,
    pub name: String,
    pub pci: Option<PciAddr>,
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

/// The raw numbers of one card as NVML gives them (`None`: not given).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Raw {
    pub temperature_c: Option<u32>,
    pub power_mw: Option<u32>,
    pub power_limit_mw: Option<u32>,
    pub fan_percent: Option<u32>,
    pub clock_sm_mhz: Option<u32>,
    pub clock_mem_mhz: Option<u32>,
    pub utilization: Option<(u32, u32)>,
    /// (used, total) in bytes.
    pub memory: Option<(u64, u64)>,
}

/// Turns raw numbers into a reading, dropping the implausible ones: a
/// driver in a bad state answers "success" with garbage (a temperature of
/// 4,294,967,295 °C has been seen on broken installs).
pub fn reading(index: u32, name: String, pci: Option<PciAddr>, raw: &Raw) -> Reading {
    let within = |v: Option<u32>, max: u32| v.filter(|x| *x <= max);
    let watts = |mw: Option<u32>| {
        mw.filter(|x| *x > 0 && *x <= 5_000_000)
            .map(|x| f64::from(x) / 1000.0)
    };
    let (memory_used_mib, memory_total_mib) = match raw.memory {
        Some((used, total)) if total > 0 && used <= total => (Some(used >> 20), Some(total >> 20)),
        _ => (None, None),
    };
    let (util_gpu, util_mem) = raw.utilization.unzip();
    Reading {
        index,
        name,
        pci,
        temperature_c: within(raw.temperature_c, 150),
        power_w: watts(raw.power_mw),
        power_limit_w: watts(raw.power_limit_mw),
        fan_percent: within(raw.fan_percent, 100),
        clock_sm_mhz: within(raw.clock_sm_mhz, 20_000).filter(|x| *x > 0),
        clock_mem_mhz: within(raw.clock_mem_mhz, 50_000).filter(|x| *x > 0),
        utilization_gpu_percent: within(util_gpu, 100),
        utilization_mem_percent: within(util_mem, 100),
        memory_used_mib,
        memory_total_mib,
    }
}

/// The text of a NUL-terminated buffer the library filled; bounded, and
/// without control characters (a name is shown to people).
pub fn text_of(buf: &[c_char]) -> String {
    let bytes: Vec<u8> = buf
        .iter()
        .take_while(|c| **c != 0)
        .map(|c| *c as u8)
        .collect();
    String::from_utf8_lossy(&bytes)
        .chars()
        .filter(|c| !c.is_control())
        .take(NAME_LEN)
        .collect::<String>()
        .trim()
        .to_string()
}

/// A loaded and initialised NVML. Shut down when dropped.
pub struct Nvml {
    f: Fns,
    _lib: Library,
}

/// The library files tried, in order.
#[cfg(windows)]
fn candidates() -> Vec<String> {
    let mut v = vec!["nvml.dll".to_string()];
    if let Some(pf) = std::env::var_os("ProgramW6432").or_else(|| std::env::var_os("ProgramFiles"))
    {
        let p = std::path::Path::new(&pf).join("NVIDIA Corporation\\NVSMI\\nvml.dll");
        v.push(p.to_string_lossy().into_owned());
    }
    v
}

#[cfg(not(windows))]
fn candidates() -> Vec<String> {
    vec!["libnvidia-ml.so.1".into(), "libnvidia-ml.so".into()]
}

/// A function of `lib`, copied out of it.
///
/// # Safety
///
/// `T` must be the function-pointer type of the symbol's declaration, and
/// the pointer must not be called after `lib` is unloaded.
unsafe fn sym<T: Copy>(lib: &Library, name: &[u8]) -> Option<T> {
    // SAFETY: the caller states the type of the symbol.
    unsafe { lib.get::<T>(name) }.ok().map(|s| *s)
}

#[cfg(windows)]
fn load(file: &str) -> Option<Library> {
    use libloading::os::windows::{
        LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32, Library as WinLib,
    };
    // A bare name is looked up in the system directory only; an absolute
    // path in its own directory (for the DLLs it depends on) and the system
    // directory. Never the program's directory or the current one.
    let flags = if std::path::Path::new(file).is_absolute() {
        LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32
    } else {
        LOAD_LIBRARY_SEARCH_SYSTEM32
    };
    // SAFETY: loading runs the library's initialisation routine. The file
    // is NVIDIA's management library from the system directory (or the
    // driver's own NVSMI folder); its initialisation has no precondition.
    unsafe { WinLib::load_with_flags(file, flags) }
        .ok()
        .map(Library::from)
}

#[cfg(not(windows))]
fn load(file: &str) -> Option<Library> {
    // SAFETY: as above: NVIDIA's management library, whose initialisation
    // routine has no precondition.
    unsafe { Library::new(file) }.ok()
}

impl Nvml {
    /// NVML of the installed NVIDIA driver, or `None` when there is none.
    pub fn open() -> Option<Self> {
        candidates().iter().find_map(|c| Self::open_file(c))
    }

    /// NVML from one library file: `None` when it cannot be loaded, lacks
    /// a required function, or does not initialise.
    pub fn open_file(file: &str) -> Option<Self> {
        let lib = load(file)?;
        // SAFETY: each symbol is looked up with the type of its declaration
        // in NVIDIA's `nvml.h`; the function pointers are used only while
        // `lib` stays loaded, which `Nvml` guarantees by owning it.
        let (init, f) = unsafe {
            (
                sym::<FnVoid>(&lib, b"nvmlInit_v2\0")?,
                Fns {
                    shutdown: sym(&lib, b"nvmlShutdown\0")?,
                    count: sym(&lib, b"nvmlDeviceGetCount_v2\0")?,
                    handle: sym(&lib, b"nvmlDeviceGetHandleByIndex_v2\0")?,
                    name: sym(&lib, b"nvmlDeviceGetName\0")?,
                    temperature: sym(&lib, b"nvmlDeviceGetTemperature\0"),
                    power: sym(&lib, b"nvmlDeviceGetPowerUsage\0"),
                    power_limit: sym(&lib, b"nvmlDeviceGetEnforcedPowerLimit\0"),
                    fan: sym(&lib, b"nvmlDeviceGetFanSpeed\0"),
                    clock: sym(&lib, b"nvmlDeviceGetClockInfo\0"),
                    utilization: sym(&lib, b"nvmlDeviceGetUtilizationRates\0"),
                    memory: sym(&lib, b"nvmlDeviceGetMemoryInfo\0"),
                    memory_v2: sym(&lib, b"nvmlDeviceGetMemoryInfo_v2\0"),
                    pci: sym(&lib, b"nvmlDeviceGetPciInfo_v3\0")
                        .or_else(|| sym(&lib, b"nvmlDeviceGetPciInfo_v2\0")),
                },
            )
        };
        // SAFETY: `nvmlInit_v2` takes no argument; it may be called from any
        // thread and is reference-counted against `nvmlShutdown`, which
        // `Drop` calls exactly once for this successful call.
        if unsafe { init() } != SUCCESS {
            return None;
        }
        Some(Self { f, _lib: lib })
    }

    /// The number of NVIDIA cards the driver manages.
    pub fn count(&self) -> u32 {
        let mut n: c_uint = 0;
        // SAFETY: `n` is a valid out-pointer for the duration of the call.
        let ok = unsafe { (self.f.count)(&mut n) } == SUCCESS;
        if ok { n.min(64) } else { 0 }
    }

    /// One reading of every card. Cards that cannot be addressed are left
    /// out; readings a card does not support are `None`.
    pub fn read(&self) -> Vec<Reading> {
        (0..self.count()).filter_map(|i| self.read_one(i)).collect()
    }

    fn read_one(&self, index: u32) -> Option<Reading> {
        let mut dev: Device = std::ptr::null_mut();
        // SAFETY: `index` is below the count NVML gave; `dev` is a valid
        // out-pointer. The handle stays valid until `nvmlShutdown`.
        if unsafe { (self.f.handle)(index, &mut dev) } != SUCCESS || dev.is_null() {
            return None;
        }
        let mut name = [0 as c_char; NAME_LEN];
        // SAFETY: the buffer holds `NAME_LEN` characters, the length passed;
        // NVML writes a NUL-terminated name of at most that length.
        let name =
            if unsafe { (self.f.name)(dev, name.as_mut_ptr(), NAME_LEN as c_uint) } == SUCCESS {
                text_of(&name)
            } else {
                String::new()
            };
        let u32_of = |f: Option<FnU32>| -> Option<u32> {
            let f = f?;
            let mut v: c_uint = 0;
            // SAFETY: `dev` is a valid handle and `v` a valid out-pointer.
            (unsafe { f(dev, &mut v) } == SUCCESS).then_some(v)
        };
        let u32_arg = |f: Option<FnU32Arg>, arg: c_uint| -> Option<u32> {
            let f = f?;
            let mut v: c_uint = 0;
            // SAFETY: `dev` is a valid handle, `arg` a value of the enum the
            // function takes (a sensor or a clock type), `v` an out-pointer.
            (unsafe { f(dev, arg, &mut v) } == SUCCESS).then_some(v)
        };
        let utilization = self.f.utilization.and_then(|f| {
            let mut u = Utilization::default();
            // SAFETY: `dev` is a valid handle and `u` a valid out-pointer of
            // the structure the function fills.
            (unsafe { f(dev, &mut u) } == SUCCESS).then_some((u.gpu, u.memory))
        });
        let memory_v2 = self.f.memory_v2.and_then(|f| {
            let mut m = MemoryV2 {
                version: MEMORY_V2,
                ..MemoryV2::default()
            };
            // SAFETY: as above, for `nvmlMemory_v2_t`, whose `version` field
            // names the layout; a driver that does not know it says so.
            (unsafe { f(dev, &mut m) } == SUCCESS).then_some((m.used, m.total))
        });
        let memory = memory_v2.or_else(|| {
            let f = self.f.memory?;
            let mut m = Memory::default();
            // SAFETY: as above, for `nvmlMemory_t`.
            (unsafe { f(dev, &mut m) } == SUCCESS).then_some((m.used, m.total))
        });
        let pci = self.f.pci.and_then(|f| {
            let mut p = PciInfo {
                bus_id_legacy: [0; 16],
                domain: 0,
                bus: 0,
                device: 0,
                pci_device_id: 0,
                pci_sub_system_id: 0,
                bus_id: [0; 32],
            };
            // SAFETY: as above, for `nvmlPciInfo_t` (the layout both
            // `_v2` and `_v3` fill).
            (unsafe { f(dev, &mut p) } == SUCCESS).then_some(PciAddr {
                domain: p.domain,
                bus: p.bus,
                device: p.device,
            })
        });
        let raw = Raw {
            temperature_c: u32_arg(self.f.temperature, SENSOR_GPU),
            power_mw: u32_of(self.f.power),
            power_limit_mw: u32_of(self.f.power_limit),
            fan_percent: u32_of(self.f.fan),
            clock_sm_mhz: u32_arg(self.f.clock, CLOCK_SM),
            clock_mem_mhz: u32_arg(self.f.clock, CLOCK_MEM),
            utilization,
            memory,
        };
        Some(reading(index, name, pci, &raw))
    }
}

impl Drop for Nvml {
    fn drop(&mut self) {
        // SAFETY: balances the successful `nvmlInit_v2` of `open_file`; no
        // handle obtained from this instance is used afterwards.
        unsafe { (self.f.shutdown)() };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_library_that_is_not_there_is_no_telemetry() {
        assert!(Nvml::open_file("qubiqoin-no-such-library-4f1c.dll").is_none());
        assert!(Nvml::open_file("").is_none());
        #[cfg(windows)]
        assert!(Nvml::open_file("C:\\no\\such\\dir\\nvml.dll").is_none());
    }

    #[test]
    fn a_library_without_the_functions_of_nvml_is_no_telemetry() {
        // A library every computer has, which has none of NVML's functions.
        #[cfg(windows)]
        let other = "kernel32.dll";
        #[cfg(not(windows))]
        let other = "libc.so.6";
        assert!(load(other).is_some(), "{other} loads");
        assert!(Nvml::open_file(other).is_none());
    }

    #[test]
    fn readings_out_of_any_plausible_range_are_dropped() {
        let pci = Some(PciAddr {
            domain: 0,
            bus: 1,
            device: 0,
        });
        let good = Raw {
            temperature_c: Some(63),
            power_mw: Some(200_950),
            power_limit_mw: Some(450_000),
            fan_percent: Some(37),
            clock_sm_mhz: Some(2655),
            clock_mem_mhz: Some(10_501),
            utilization: Some((99, 87)),
            memory: Some((3 << 30, 24 << 30)),
        };
        let r = reading(0, "NVIDIA GeForce RTX 4090".into(), pci, &good);
        assert_eq!(r.temperature_c, Some(63));
        assert_eq!(r.power_w, Some(200.95));
        assert_eq!(r.power_limit_w, Some(450.0));
        assert_eq!(r.fan_percent, Some(37));
        assert_eq!(
            (r.clock_sm_mhz, r.clock_mem_mhz),
            (Some(2655), Some(10_501))
        );
        assert_eq!(
            (r.utilization_gpu_percent, r.utilization_mem_percent),
            (Some(99), Some(87))
        );
        assert_eq!(
            (r.memory_used_mib, r.memory_total_mib),
            (Some(3072), Some(24_576))
        );
        assert_eq!(r.pci.unwrap().bus_id(), "00000000:01:00.0");

        let broken = Raw {
            temperature_c: Some(u32::MAX),
            power_mw: Some(0),
            power_limit_mw: Some(u32::MAX),
            fan_percent: Some(255),
            clock_sm_mhz: Some(0),
            clock_mem_mhz: Some(u32::MAX),
            utilization: Some((101, 100)),
            memory: Some((10, 5)),
        };
        let r = reading(1, String::new(), None, &broken);
        assert_eq!(r.temperature_c, None);
        assert_eq!((r.power_w, r.power_limit_w), (None, None));
        assert_eq!(r.fan_percent, None);
        assert_eq!((r.clock_sm_mhz, r.clock_mem_mhz), (None, None));
        assert_eq!(
            (r.utilization_gpu_percent, r.utilization_mem_percent),
            (None, Some(100))
        );
        assert_eq!((r.memory_used_mib, r.memory_total_mib), (None, None));
        // Nothing given at all: a reading with a name and nothing else.
        let r = reading(2, "x".into(), None, &Raw::default());
        assert_eq!(
            r,
            Reading {
                index: 2,
                name: "x".into(),
                ..Reading::default()
            }
        );
    }

    #[test]
    fn names_are_bounded_text() {
        let mut buf = [0 as c_char; NAME_LEN];
        for (i, b) in b"NVIDIA GeForce RTX 4090\0junk".iter().enumerate() {
            buf[i] = *b as c_char;
        }
        assert_eq!(text_of(&buf), "NVIDIA GeForce RTX 4090");
        // No terminator, control characters and bytes that are not UTF-8.
        let mut raw = [b'A' as c_char; NAME_LEN];
        raw[1] = 0x1b;
        raw[2] = 0xff_u8 as c_char;
        let t = text_of(&raw);
        assert!(!t.contains('\u{1b}'));
        assert!(t.chars().count() <= NAME_LEN);
        assert!(t.starts_with('A'));
        assert_eq!(text_of(&[0; 4]), "");
    }

    #[test]
    fn pci_addresses_print_as_nvidia_smi_does() {
        let a = PciAddr {
            domain: 0,
            bus: 0x41,
            device: 0x1f,
        };
        assert_eq!(a.bus_id(), "00000000:41:1f.0");
    }

    /// On a computer with an NVIDIA driver: the readings of every card,
    /// read-only. Without one: nothing, and no panic.
    #[test]
    fn whatever_is_installed_reading_never_fails() {
        let Some(n) = Nvml::open() else { return };
        for r in n.read() {
            assert!(r.temperature_c.is_none_or(|t| t <= 150));
            assert!(r.utilization_gpu_percent.is_none_or(|u| u <= 100));
        }
    }
}
