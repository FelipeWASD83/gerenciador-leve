//! GPU and disk counters through PDH (Performance Data Helper).
//!
//! A single wildcard query covers every process, so the cost does not grow
//! with the number of processes the way one counter per PID would.

use std::collections::HashMap;
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Performance::{
    PDH_FMT_COUNTERVALUE, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY,
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
    PdhGetFormattedCounterValue, PdhOpenQueryW,
};
use windows::core::PCWSTR;

const PDH_MORE_DATA: u32 = 0x800007D2;

#[derive(Default, Clone)]
pub struct GpuSample {
    /// Utilization per PID (the busiest engine of that process), 0..100.
    pub proc_util: HashMap<u32, f32>,
    /// Dedicated video memory per PID, in bytes.
    pub proc_vram: HashMap<u32, u64>,
    /// Utilization of the busiest GPU engine on the system, 0..100.
    pub system_util: f32,
    /// Dedicated video memory in use on the most loaded adapter, in bytes.
    pub adapter_vram: u64,
    /// Disk throughput in bytes per second (all physical disks).
    pub disk_read: f64,
    pub disk_write: f64,
    /// True once the GPU counters returned real data.
    pub gpu_ok: bool,
}

pub struct Counters {
    query: PDH_HQUERY,
    engine: Option<PDH_HCOUNTER>,
    vram: Option<PDH_HCOUNTER>,
    adapter: Option<PDH_HCOUNTER>,
    disk_read: Option<PDH_HCOUNTER>,
    disk_write: Option<PDH_HCOUNTER>,
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

unsafe fn add(query: PDH_HQUERY, path: &str) -> Option<PDH_HCOUNTER> {
    let mut h = PDH_HCOUNTER::default();
    let w = wide(path);
    let r = unsafe { PdhAddEnglishCounterW(query, PCWSTR::from_raw(w.as_ptr()), 0, &mut h) };
    if r == ERROR_SUCCESS.0 { Some(h) } else { None }
}

impl Counters {
    pub fn new() -> Option<Counters> {
        unsafe {
            let mut query = PDH_HQUERY::default();
            if PdhOpenQueryW(PCWSTR::null(), 0, &mut query) != ERROR_SUCCESS.0 {
                return None;
            }
            let c = Counters {
                query,
                engine: add(query, r"\GPU Engine(*)\Utilization Percentage"),
                vram: add(query, r"\GPU Process Memory(*)\Dedicated Usage"),
                adapter: add(query, r"\GPU Adapter Memory(*)\Dedicated Usage"),
                disk_read: add(query, r"\PhysicalDisk(_Total)\Disk Read Bytes/sec"),
                disk_write: add(query, r"\PhysicalDisk(_Total)\Disk Write Bytes/sec"),
            };
            PdhCollectQueryData(query);
            Some(c)
        }
    }

    pub fn sample(&mut self) -> GpuSample {
        let mut out = GpuSample::default();
        unsafe {
            if PdhCollectQueryData(self.query) != ERROR_SUCCESS.0 {
                return out;
            }
            if let Some(h) = self.engine {
                let items = read_array(h);
                if !items.is_empty() {
                    out.gpu_ok = true;
                }
                // Sum per engine across processes; per process keep the busiest engine.
                let mut per_engine: HashMap<String, f32> = HashMap::new();
                for (name, v) in items {
                    let Some((pid, engine)) = split_instance(&name) else { continue };
                    let v = (v as f32).clamp(0.0, 100.0);
                    *per_engine.entry(engine.to_string()).or_insert(0.0) += v;
                    let e = out.proc_util.entry(pid).or_insert(0.0);
                    if v > *e {
                        *e = v;
                    }
                }
                out.system_util = per_engine.values().cloned().fold(0.0, f32::max).min(100.0);
            }
            if let Some(h) = self.vram {
                for (name, v) in read_array(h) {
                    if let Some((pid, _)) = split_instance(&name) {
                        *out.proc_vram.entry(pid).or_insert(0) += v as u64;
                    }
                }
            }
            if let Some(h) = self.adapter {
                out.adapter_vram = read_array(h).into_iter().map(|(_, v)| v as u64).max().unwrap_or(0);
            }
            out.disk_read = read_single(self.disk_read);
            out.disk_write = read_single(self.disk_write);
        }
        out
    }
}

impl Drop for Counters {
    fn drop(&mut self) {
        unsafe {
            PdhCloseQuery(self.query);
        }
    }
}

/// "pid_1234_luid_0x..._phys_0_eng_0_engtype_3D" -> (1234, "luid_0x..._phys_0_eng_0_engtype_3D")
fn split_instance(name: &str) -> Option<(u32, &str)> {
    let rest = name.strip_prefix("pid_")?;
    let (pid, engine) = rest.split_once('_')?;
    Some((pid.parse().ok()?, engine))
}

unsafe fn read_single(h: Option<PDH_HCOUNTER>) -> f64 {
    let Some(h) = h else { return 0.0 };
    let mut v = std::mem::MaybeUninit::<PDH_FMT_COUNTERVALUE>::uninit();
    unsafe {
        if PdhGetFormattedCounterValue(h, PDH_FMT_DOUBLE, None, v.as_mut_ptr()) == ERROR_SUCCESS.0 {
            v.assume_init().Anonymous.doubleValue
        } else {
            0.0
        }
    }
}

unsafe fn read_array(h: PDH_HCOUNTER) -> Vec<(String, f64)> {
    let mut size = 0u32;
    let mut count = 0u32;
    unsafe {
        let r = PdhGetFormattedCounterArrayW(h, PDH_FMT_DOUBLE, &mut size, &mut count, None);
        if r != PDH_MORE_DATA || size == 0 {
            return Vec::new();
        }
        // u64 backing keeps the buffer 8-byte aligned for the item structs.
        let mut buf = vec![0u64; (size as usize).div_ceil(8) + 1];
        let r = PdhGetFormattedCounterArrayW(
            h,
            PDH_FMT_DOUBLE,
            &mut size,
            &mut count,
            Some(buf.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W),
        );
        if r != ERROR_SUCCESS.0 {
            return Vec::new();
        }
        let items = std::slice::from_raw_parts(
            buf.as_ptr() as *const PDH_FMT_COUNTERVALUE_ITEM_W,
            count as usize,
        );
        let mut out = Vec::with_capacity(items.len());
        for it in items {
            // CStatus 0 = valid, 1 = new data; anything else is not usable yet.
            if it.FmtValue.CStatus > 1 {
                continue;
            }
            let name = it.szName.to_string().unwrap_or_default();
            out.push((name, it.FmtValue.Anonymous.doubleValue));
        }
        out
    }
}
