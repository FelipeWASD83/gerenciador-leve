//! Background sampler: collects processes and system counters off the UI thread.

use crate::gpu::{Counters, GpuSample};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};
use sysinfo::{Gpus, Networks, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

#[derive(Clone)]
pub struct ProcRow {
    pub pid: u32,
    pub parent: Option<u32>,
    pub name: Arc<str>,
    pub exe: Arc<str>,
    pub cmd: Arc<str>,
    /// 0..100, already divided by the number of logical cores.
    pub cpu: f32,
    pub mem: u64,
    pub disk_read: f64,
    pub disk_write: f64,
    pub disk_read_total: u64,
    pub disk_write_total: u64,
    pub gpu: f32,
    pub vram: u64,
    pub run_time: u64,
}

#[derive(Clone, Default)]
pub struct GpuInfo {
    pub name: String,
    pub vram_used: u64,
    pub vram_total: u64,
    pub util: f32,
    pub available: bool,
}

#[derive(Clone, Default)]
pub struct Snapshot {
    pub rows: Vec<ProcRow>,
    pub cpu: f32,
    pub cores: usize,
    pub mem_used: u64,
    pub mem_total: u64,
    pub gpu: GpuInfo,
    pub disk_read: f64,
    pub disk_write: f64,
    pub net_down: f64,
    pub net_up: f64,
}

pub enum Cmd {
    SetInterval(u64),
    Pause(bool),
    RefreshNow,
}

struct Cached {
    start: u64,
    name: Arc<str>,
    exe: Arc<str>,
    cmd: Arc<str>,
}

pub fn spawn(
    interval_ms: u64,
    tx: Sender<Snapshot>,
    repaint: impl Fn() + Send + 'static,
) -> Sender<Cmd> {
    let (ctx_tx, rx) = channel::<Cmd>();
    std::thread::Builder::new()
        .name("sampler".into())
        .spawn(move || run(interval_ms, rx, tx, repaint))
        .expect("sampler thread");
    ctx_tx
}

fn run(
    mut interval_ms: u64,
    rx: Receiver<Cmd>,
    tx: Sender<Snapshot>,
    repaint: impl Fn(),
) {
    let Ok(mut sys) = System::new() else { return };
    let mut networks = Networks::new_with_refreshed_list().ok();
    let mut gpus = Gpus::new_with_refreshed_list().ok();
    let mut counters = Counters::new();
    let mut cache: HashMap<u32, Cached> = HashMap::new();
    let mut paused = false;
    let mut last = Instant::now();

    let kind = ProcessRefreshKind::nothing()
        .with_cpu()
        .with_memory()
        .with_disk_usage()
        .with_exe(UpdateKind::OnlyIfNotSet)
        .with_cmd(UpdateKind::OnlyIfNotSet);

    // Prime the CPU deltas; the first real sample comes right after.
    sys.refresh_cpu_usage();
    sys.refresh_processes_specifics(ProcessesToUpdate::All, true, kind);
    std::thread::sleep(Duration::from_millis(300));

    let mut gpu_static: (String, u64) = (String::new(), 0);
    let mut gpu_ticks = 0u32;
    let mut force = true;
    loop {
        if !paused || force {
            let now = Instant::now();
            let secs = now.duration_since(last).as_secs_f64().max(0.05);
            last = now;

            sys.refresh_cpu_usage();
            sys.refresh_memory();
            sys.refresh_processes_specifics(ProcessesToUpdate::All, true, kind);

            let cores = sys.cpus().len().max(1);
            let gpu_sample: GpuSample = counters.as_mut().map(|c| c.sample()).unwrap_or_default();

            let (mut down, mut up) = (0.0, 0.0);
            if let Some(n) = networks.as_mut() {
                n.refresh(true);
                for (_, data) in n.iter() {
                    down += data.received() as f64;
                    up += data.transmitted() as f64;
                }
            }

            let mut gpu = GpuInfo {
                util: gpu_sample.system_util,
                available: gpu_sample.gpu_ok,
                ..Default::default()
            };
            // Name and total VRAM never change: ask the driver a few times (the first
            // reads can come back empty), then keep the answer and release the handles.
            if let Some(g) = gpus.as_mut() {
                g.refresh(false);
                gpu_ticks += 1;
                if let Some(best) = g.iter().max_by_key(|x| x.total_memory().unwrap_or(0)) {
                    if let Some(m) = best.model() {
                        gpu_static.0 = m.to_string();
                    }
                    gpu_static.1 = best.total_memory().unwrap_or(0);
                }
                if (!gpu_static.0.is_empty() && gpu_static.1 > 0) || gpu_ticks >= 6 {
                    gpus = None;
                }
            }
            gpu.name = gpu_static.0.clone();
            gpu.vram_total = gpu_static.1;
            gpu.vram_used = gpu_sample.adapter_vram;

            let mut rows = Vec::with_capacity(sys.processes().len());
            cache.retain(|pid, _| sys.process(sysinfo::Pid::from_u32(*pid)).is_some());
            for (pid, p) in sys.processes() {
                let pid = pid.as_u32();
                if pid == 0 {
                    continue;
                }
                let start = p.start_time();
                let entry = cache.get(&pid).filter(|c| c.start == start);
                let (name, exe, cmd) = match entry {
                    Some(c) if !c.exe.is_empty() || p.exe().is_none() => {
                        (c.name.clone(), c.exe.clone(), c.cmd.clone())
                    }
                    _ => {
                        let name: Arc<str> = p.name().to_string_lossy().as_ref().into();
                        let exe: Arc<str> = p
                            .exe()
                            .map(|e| e.to_string_lossy().into_owned())
                            .unwrap_or_default()
                            .into();
                        let cmd: Arc<str> = p
                            .cmd()
                            .iter()
                            .map(|s| s.to_string_lossy())
                            .collect::<Vec<_>>()
                            .join(" ")
                            .into();
                        cache.insert(
                            pid,
                            Cached {
                                start,
                                name: name.clone(),
                                exe: exe.clone(),
                                cmd: cmd.clone(),
                            },
                        );
                        (name, exe, cmd)
                    }
                };
                let du = p.disk_usage();
                rows.push(ProcRow {
                    pid,
                    parent: p.parent().map(|x| x.as_u32()),
                    name,
                    exe,
                    cmd,
                    cpu: (p.cpu_usage() / cores as f32).clamp(0.0, 100.0),
                    mem: p.memory(),
                    disk_read: du.read_bytes as f64 / secs,
                    disk_write: du.written_bytes as f64 / secs,
                    disk_read_total: du.total_read_bytes,
                    disk_write_total: du.total_written_bytes,
                    gpu: gpu_sample.proc_util.get(&pid).copied().unwrap_or(0.0),
                    vram: gpu_sample.proc_vram.get(&pid).copied().unwrap_or(0),
                    run_time: p.run_time(),
                });
            }

            let snap = Snapshot {
                rows,
                cpu: sys.global_cpu_usage(),
                cores,
                mem_used: sys.used_memory(),
                mem_total: sys.total_memory(),
                gpu,
                disk_read: gpu_sample.disk_read,
                disk_write: gpu_sample.disk_write,
                net_down: down / secs,
                net_up: up / secs,
            };
            if tx.send(snap).is_err() {
                return;
            }
            repaint();
            force = false;
        }

        match rx.recv_timeout(Duration::from_millis(interval_ms)) {
            Ok(Cmd::SetInterval(ms)) => interval_ms = ms.clamp(250, 10_000),
            Ok(Cmd::Pause(p)) => {
                paused = p;
                if !p {
                    force = true;
                    last = Instant::now() - Duration::from_millis(interval_ms);
                }
            }
            Ok(Cmd::RefreshNow) => force = true,
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}
