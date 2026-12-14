mod etw;
mod gpu;
mod meta;
mod ports;
mod power;
mod process;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Instant;

use gpui::RenderImage;

pub use etw::NetProto;
pub use ports::SocketEntry;
pub use power::{PowerHistory, PowerLevel, PowerTrend, PowerUsage, TREND_BUCKETS};
pub use process::{ProcessStatus, is_efficiency_mode};

use etw::{EtwSession, EtwSnapshot, PortKey};
use gpu::{GpuSample, GpuTracker};
use meta::MetaResolver;
use ports::PortScanner;
use power::PowerTracker;
use process::{ProcKey, ProcessWalker, RawProcess};

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct FileTime {
    low: u32,
    high: u32,
}

impl FileTime {
    fn to_u64(self) -> u64 {
        ((self.high as u64) << 32) | (self.low as u64)
    }
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetSystemTimes(
        idle_time: *mut FileTime,
        kernel_time: *mut FileTime,
        user_time: *mut FileTime,
    ) -> i32;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SampleColumns {
    pub status: bool,
    pub memory: bool,
    pub disk: bool,
    pub network: bool,
    pub gpu: bool,
    pub power: bool,
    pub cmdline: bool,
    pub ports: bool,
}

#[derive(Clone, Debug)]
pub struct ProcessPort {
    pub socket: SocketEntry,
    pub bps: u64,
}

#[derive(Clone)]
pub struct ProcessSample {
    pub pid: u32,
    pub ppid: u32,
    pub create_time: i64,
    pub name: String,
    pub exe_name: String,
    pub status: ProcessStatus,
    pub exe_path: Option<String>,
    pub publisher: Option<String>,
    pub command_line: Option<String>,
    pub icon: Option<Arc<RenderImage>>,
    pub cpu_pct: f32,
    pub memory_bytes: u64,
    pub disk_bps: u64,
    pub net_bps: u64,
    pub gpu_pct: f32,
    pub gpu_engine: Option<String>,
    pub power_usage: PowerUsage,
    pub power_trend: PowerTrend,
    pub power_trend_score: f32,
    pub power_history: PowerHistory,
    pub ports: Vec<ProcessPort>,
}

#[derive(Clone, Copy, Default)]
struct PrevProc {
    cpu_100ns: u64,
    disk_bytes: u64,
    net_bytes: u64,
}

pub struct Sampler {
    walker: ProcessWalker,
    meta: MetaResolver,
    gpu: Option<GpuTracker>,
    etw: EtwSession,
    ports: PortScanner,
    power: PowerTracker,

    prev_procs: HashMap<ProcKey, PrevProc>,
    prev_port_bytes: HashMap<PortKey, u64>,
    prev_sys_100ns: Option<u64>,
    last_tick: Option<Instant>,

    raw_buf: Vec<RawProcess>,
    alive_buf: HashSet<ProcKey>,
    gpu_buf: HashMap<u32, GpuSample>,
    etw_buf: EtwSnapshot,
    ports_buf: HashMap<u32, Vec<SocketEntry>>,
}

impl Default for Sampler {
    fn default() -> Self {
        Self::new()
    }
}

impl Sampler {
    pub fn new() -> Self {
        Self {
            walker: ProcessWalker::new(),
            meta: MetaResolver::new(),
            gpu: GpuTracker::new(),
            etw: EtwSession::new(),
            ports: PortScanner::new(),
            power: PowerTracker::new(),
            prev_procs: HashMap::new(),
            prev_port_bytes: HashMap::new(),
            prev_sys_100ns: None,
            last_tick: None,
            raw_buf: Vec::with_capacity(512),
            alive_buf: HashSet::with_capacity(512),
            gpu_buf: HashMap::new(),
            etw_buf: EtwSnapshot::default(),
            ports_buf: HashMap::new(),
        }
    }

    pub fn sample_into(&mut self, cols: SampleColumns, out: &mut Vec<ProcessSample>) {
        out.clear();

        let now = Instant::now();
        let dt_secs = self
            .last_tick
            .replace(now)
            .map(|prev| now.duration_since(prev).as_secs_f64().max(0.05))
            .unwrap_or(1.0);

        if !self.walker.snapshot(cols.status, &mut self.raw_buf) {
            return;
        }

        let sys_total_100ns = query_sys_total_100ns();
        let sys_delta = match (sys_total_100ns, self.prev_sys_100ns) {
            (Some(cur), Some(prev)) if cur > prev => Some((cur - prev) as f64),
            _ => None,
        };
        self.prev_sys_100ns = sys_total_100ns;

        let want_etw = cols.disk || cols.network || cols.ports || cols.power;
        self.etw.ensure_running(want_etw);
        let etw_active = self.etw.is_active();
        if etw_active {
            self.etw.snapshot(&mut self.etw_buf);
        }

        if cols.gpu || cols.power {
            if let Some(gpu) = self.gpu.as_mut() {
                gpu.sample(&mut self.gpu_buf);
            }
        } else {
            self.gpu_buf.clear();
        }

        if cols.ports {
            self.ports.sample(&mut self.ports_buf);
        } else {
            self.ports_buf.clear();
        }

        self.alive_buf.clear();
        out.reserve(self.raw_buf.len());

        for raw in &self.raw_buf {
            let pid = raw.key.pid;
            self.alive_buf.insert(raw.key);

            let disk_total = if etw_active {
                self.etw_buf.disk_bytes.get(&pid).copied().unwrap_or(0)
            } else {
                raw.io_transfer_bytes
            };
            let net_total =
                if etw_active { self.etw_buf.net_bytes.get(&pid).copied().unwrap_or(0) } else { 0 };

            let (cpu_pct, disk_bps, net_bps) = match self.prev_procs.get(&raw.key).copied() {
                Some(prev) => {
                    let cpu = sys_delta
                        .map(|den| {
                            let num = raw.cpu_time_100ns.saturating_sub(prev.cpu_100ns) as f64;
                            ((num / den) * 100.0).clamp(0.0, 100.0) as f32
                        })
                        .unwrap_or(0.0);
                    let disk = (disk_total.saturating_sub(prev.disk_bytes) as f64 / dt_secs).round()
                        as u64;
                    let net =
                        (net_total.saturating_sub(prev.net_bytes) as f64 / dt_secs).round() as u64;
                    (cpu, disk, net)
                }
                None => (0.0, 0, 0),
            };

            self.prev_procs.insert(
                raw.key,
                PrevProc {
                    cpu_100ns: raw.cpu_time_100ns,
                    disk_bytes: disk_total,
                    net_bytes: net_total,
                },
            );

            let gpu_pct = self.gpu_buf.get(&pid).map(|g| g.pct).unwrap_or(0.0);
            let gpu_engine =
                if cols.gpu { self.gpu_buf.get(&pid).and_then(|g| g.engine.clone()) } else { None };

            let (power_usage, power_trend, power_trend_score, power_history) = if cols.power {
                let p = self.power.update(raw.key, cpu_pct, disk_bps, gpu_pct, dt_secs as f32);
                (p.usage, p.trend, p.trend_score, p.history)
            } else {
                (PowerLevel::VeryLow, PowerLevel::VeryLow, 0.0, PowerHistory::default())
            };

            let ports = if cols.ports {
                self.ports_buf
                    .get(&pid)
                    .map(|list| {
                        list.iter()
                            .map(|&socket| {
                                let pk = PortKey {
                                    pid,
                                    proto: socket.proto,
                                    local_port: socket.local_port,
                                };
                                let cur = if etw_active {
                                    self.etw_buf.port_bytes.get(&pk).copied().unwrap_or(0)
                                } else {
                                    0
                                };
                                let bps = self
                                    .prev_port_bytes
                                    .get(&pk)
                                    .map(|&prev| {
                                        (cur.saturating_sub(prev) as f64 / dt_secs).round() as u64
                                    })
                                    .unwrap_or(0);
                                ProcessPort { socket, bps }
                            })
                            .collect()
                    })
                    .unwrap_or_default()
            } else {
                Vec::new()
            };

            let resolved = self.meta.resolve(raw.key, &raw.name, cols.cmdline);

            out.push(ProcessSample {
                pid,
                ppid: raw.ppid,
                create_time: raw.key.create_time,
                name: resolved.app.display_name.clone(),
                exe_name: raw.name.clone(),
                status: raw.status,
                exe_path: resolved.exe_path.map(str::to_owned),
                publisher: resolved.app.publisher.clone(),
                command_line: resolved.command_line.map(str::to_owned),
                icon: resolved.app.icon.clone(),
                cpu_pct,
                memory_bytes: if cols.memory { raw.private_working_set_bytes } else { 0 },
                disk_bps: if cols.disk { disk_bps } else { 0 },
                net_bps: if cols.network { net_bps } else { 0 },
                gpu_pct: if cols.gpu { gpu_pct } else { 0.0 },
                gpu_engine,
                power_usage,
                power_trend,
                power_trend_score,
                power_history,
                ports,
            });
        }

        if etw_active && cols.ports {
            self.prev_port_bytes.clone_from(&self.etw_buf.port_bytes);
        } else {
            self.prev_port_bytes.clear();
        }

        self.prev_procs.retain(|k, _| self.alive_buf.contains(k));
        self.meta.retain_alive(&self.alive_buf);
        self.power.retain_alive(&self.alive_buf);
    }
}

fn query_sys_total_100ns() -> Option<u64> {
    let mut idle = FileTime::default();
    let mut kernel = FileTime::default();
    let mut user = FileTime::default();
    let ok = unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) };
    (ok != 0).then_some(kernel.to_u64() + user.to_u64())
}
