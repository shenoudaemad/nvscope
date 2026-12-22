//! Minimal NVML bindings loaded at runtime. No compile-time link to the driver.
//! Only used for the optional "vram" command; every failure is reported, never faked.

#![allow(non_snake_case)]

use std::ffi::CStr;

#[repr(C)]
#[derive(Default)]
pub struct MemInfo {
    pub total: u64,
    pub free: u64,
    pub used: u64,
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct ProcInfo {
    pub pid: u32,
    pub usedGpuMemory: u64,
    pub gpuInstanceId: u32,
    pub computeInstanceId: u32,
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct PciInfo {
    pub busIdLegacy: [i8; 16],
    pub domain: u32,
    pub bus: u32,
    pub device: u32,
    pub pciDeviceId: u32,
    pub pciSubSystemId: u32,
    pub busId: [i8; 32],
}

type H = *mut std::ffi::c_void;

struct Nvml {
    init: unsafe extern "C" fn() -> i32,
    shutdown: unsafe extern "C" fn() -> i32,
    drv_ver: unsafe extern "C" fn(*mut i8, u32) -> i32,
    count: unsafe extern "C" fn(*mut u32) -> i32,
    handle: unsafe extern "C" fn(u32, *mut H) -> i32,
    name: unsafe extern "C" fn(H, *mut i8, u32) -> i32,
    mem: unsafe extern "C" fn(H, *mut MemInfo) -> i32,
    comp_procs: unsafe extern "C" fn(H, *mut u32, *mut ProcInfo) -> i32,
    gfx_procs: unsafe extern "C" fn(H, *mut u32, *mut ProcInfo) -> i32,
    throttle: unsafe extern "C" fn(H, *mut u64) -> i32,
    pci: unsafe extern "C" fn(H, *mut PciInfo) -> i32,
}

#[cfg(windows)]
fn open_lib() -> Option<*mut std::ffi::c_void> {
    extern "system" {
        fn LoadLibraryA(n: *const i8) -> *mut std::ffi::c_void;
    }
    let n = CStr::from_bytes_with_nul(b"nvml.dll\0").unwrap();
    let h = unsafe { LoadLibraryA(n.as_ptr()) };
    if h.is_null() { None } else { Some(h) }
}

#[cfg(windows)]
unsafe fn sym(lib: *mut std::ffi::c_void, name: &[u8]) -> Option<*mut std::ffi::c_void> {
    extern "system" {
        fn GetProcAddress(l: *mut std::ffi::c_void, n: *const i8) -> *mut std::ffi::c_void;
    }
    let c = CStr::from_bytes_with_nul(name).unwrap();
    let p = GetProcAddress(lib, c.as_ptr());
    if p.is_null() { None } else { Some(p) }
}

#[cfg(not(windows))]
fn open_lib() -> Option<*mut std::ffi::c_void> {
    extern "C" {
        fn dlopen(f: *const i8, flag: i32) -> *mut std::ffi::c_void;
    }
    for name in [b"libnvidia-ml.so.1\0".as_ref(), b"libnvidia-ml.so\0".as_ref()] {
        let c = CStr::from_bytes_with_nul(name).unwrap();
        let h = unsafe { dlopen(c.as_ptr(), 1) };
        if !h.is_null() { return Some(h); }
    }
    None
}

#[cfg(not(windows))]
unsafe fn sym(lib: *mut std::ffi::c_void, name: &[u8]) -> Option<*mut std::ffi::c_void> {
    extern "C" {
        fn dlsym(l: *mut std::ffi::c_void, n: *const i8) -> *mut std::ffi::c_void;
    }
    let c = CStr::from_bytes_with_nul(name).unwrap();
    let p = dlsym(lib, c.as_ptr());
    if p.is_null() { None } else { Some(p) }
}

unsafe fn load() -> Option<Nvml> {
    let lib = open_lib()?;
    macro_rules! s {
        ($n:literal) => {{
            let p = sym(lib, concat!($n, "\0").as_bytes())?;
            std::mem::transmute(p)
        }};
    }
    Some(Nvml {
        init: s!("nvmlInit_v2"),
        shutdown: s!("nvmlShutdown"),
        drv_ver: s!("nvmlSystemGetDriverVersion"),
        count: s!("nvmlDeviceGetCount_v2"),
        handle: s!("nvmlDeviceGetHandleByIndex_v2"),
        name: s!("nvmlDeviceGetName"),
        mem: s!("nvmlDeviceGetMemoryInfo"),
        comp_procs: s!("nvmlDeviceGetComputeRunningProcesses_v2"),
        gfx_procs: s!("nvmlDeviceGetGraphicsRunningProcesses_v2"),
        throttle: s!("nvmlDeviceGetCurrentClocksThrottleReasons"),
        pci: s!("nvmlDeviceGetPciInfo"),
    })
}

fn cbuf(n: usize) -> Vec<i8> { vec![0i8; n] }

pub fn driver_version() -> Option<String> {
    unsafe {
        let n = load()?;
        if (n.init)() != 0 { return None; }
        let mut b = cbuf(80);
        let rc = (n.drv_ver)(b.as_mut_ptr(), 80);
        (n.shutdown)();
        if rc != 0 { return None; }
        let s = CStr::from_ptr(b.as_ptr()).to_string_lossy().to_string();
        if s.is_empty() { None } else { Some(s) }
    }
}

fn throttle_names(bits: u64) -> Vec<&'static str> {
    const M: &[(u64, &str)] = &[
        (0x1, "gpu idle"),
        (0x2, "application clocks setting"),
        (0x4, "software power cap"),
        (0x8, "hardware slowdown (power/thermal)"),
        (0x10, "sync boost"),
        (0x20, "software thermal slowdown"),
        (0x40, "hardware thermal slowdown"),
        (0x80, "hardware power brake"),
        (0x100, "display clock setting"),
    ];
    let mut v = Vec::new();
    for (b, n) in M {
        if bits & b != 0 { v.push(*n); }
    }
    if v.is_empty() { v.push("none reported"); }
    v
}

pub fn vram_report() {
    unsafe {
        let n = match load() {
            Some(n) => n,
            None => {
                println!("NVML unavailable: no nvml.dll / libnvidia-ml.so.1 found on this machine.");
                println!("Per-process VRAM and throttle reasons need the NVIDIA driver installed; nothing is shown rather than guessed.");
                return;
            }
        };
        let rc = (n.init)();
        if rc != 0 {
            println!("NVML loaded but nvmlInit failed with code {} (no usable NVIDIA GPU / driver).", rc);
            println!("Per-process VRAM and throttle reasons stay disabled on this machine.");
            return;
        }
        let mut cnt = 0u32;
        if (n.count)(&mut cnt) != 0 || cnt == 0 {
            println!("NVML initialised but reported 0 devices.");
            (n.shutdown)();
            return;
        }
        let mut dv = cbuf(80);
        let _ = (n.drv_ver)(dv.as_mut_ptr(), 80);
        println!("driver: {}", CStr::from_ptr(dv.as_ptr()).to_string_lossy());
        for i in 0..cnt {
            let mut h: H = std::ptr::null_mut();
            if (n.handle)(i, &mut h) != 0 { continue; }
            let mut nb = cbuf(96);
            let _ = (n.name)(h, nb.as_mut_ptr(), 96);
            let mut m = MemInfo::default();
            let mem_ok = (n.mem)(h, &mut m) == 0;
            println!("\nGPU {}: {}", i, CStr::from_ptr(nb.as_ptr()).to_string_lossy());
            if mem_ok {
                println!("  VRAM {:.1} / {:.1} MiB used", m.used as f64 / 1048576.0, m.total as f64 / 1048576.0);
            }
            let mut tb = 0u64;
            if (n.throttle)(h, &mut tb) == 0 {
                println!("  throttle reasons: {}", throttle_names(tb).join(", "));
            }
            for (label, f) in [("compute", n.comp_procs), ("graphics", n.gfx_procs)] {
                let mut pc = 256u32;
                let mut buf = vec![ProcInfo::default(); 256];
                let rc = f(h, &mut pc, buf.as_mut_ptr());
                if rc != 0 { continue; }
                let pc = pc.min(256);
                let mut any = false;
                for p in buf.iter().take(pc as usize) {
                    if p.pid == 0 { continue; }
                    if !any { println!("  {} processes:", label); any = true; }
                    let mb = p.usedGpuMemory as f64 / 1048576.0;
                    let share = if mem_ok && m.total > 0 { 100.0 * p.usedGpuMemory as f64 / m.total as f64 } else { 0.0 };
                    println!("    pid {:>7}  {:>9.1} MiB  ({:.1}% of VRAM)", p.pid, mb, share);
                }
            }
        }
        (n.shutdown)();
    }
}


/// Device ids of the GPUs NVML can see, as 4-hex-digit strings, plus their names.
/// Empty when NVML is missing: the caller reports that rather than guessing.
pub fn devices() -> Vec<(String, String)> {
    let mut out = Vec::new();
    unsafe {
        let n = match load() { Some(n) => n, None => return out };
        if (n.init)() != 0 { return out; }
        let mut cnt = 0u32;
        if (n.count)(&mut cnt) != 0 { (n.shutdown)(); return out; }
        for i in 0..cnt {
            let mut h: H = std::ptr::null_mut();
            if (n.handle)(i, &mut h) != 0 { continue; }
            let mut nb = cbuf(96);
            let _ = (n.name)(h, nb.as_mut_ptr(), 96);
            let name = CStr::from_ptr(nb.as_ptr()).to_string_lossy().to_string();
            let mut p = PciInfo::default();
            if (n.pci)(h, &mut p) == 0 {
                let dev = ((p.pciDeviceId >> 16) & 0xffff) as u16;
                out.push((format!("{:04X}", dev), name));
            } else {
                out.push((String::new(), name));
            }
        }
        (n.shutdown)();
    }
    out
}
