use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;
use sysinfo::{Pid, ProcessesToUpdate, System};

use crate::types::ResourceSample;

pub struct ResourceMonitor {
    stop: Arc<AtomicBool>,
    peak_ram: Arc<AtomicU64>,
    last_cpu: Arc<parking_lot::Mutex<f32>>,
    handle: Option<thread::JoinHandle<()>>,
}

impl ResourceMonitor {
    pub fn start() -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let peak_ram = Arc::new(AtomicU64::new(0));
        let last_cpu = Arc::new(parking_lot::Mutex::new(0.0f32));
        let stop_c = Arc::clone(&stop);
        let peak_c = Arc::clone(&peak_ram);
        let cpu_c = Arc::clone(&last_cpu);

        let handle = thread::spawn(move || {
            let mut sys = System::new();
            let pid = Pid::from_u32(std::process::id());
            while !stop_c.load(Ordering::Relaxed) {
                sys.refresh_cpu_all();
                sys.refresh_memory();
                sys.refresh_processes(ProcessesToUpdate::Some(&[pid]), true);
                if let Some(proc) = sys.process(pid) {
                    let ram = proc.memory();
                    peak_c.fetch_max(ram, Ordering::Relaxed);
                    *cpu_c.lock() = proc.cpu_usage();
                }
                thread::sleep(Duration::from_millis(200));
            }
        });

        Self {
            stop,
            peak_ram,
            last_cpu,
            handle: Some(handle),
        }
    }

    pub fn sample(&self, worker_count: usize) -> ResourceSample {
        ResourceSample {
            cpu_percent: *self.last_cpu.lock(),
            ram_bytes: current_process_memory(),
            peak_ram_bytes: self.peak_ram.load(Ordering::Relaxed),
            worker_count,
        }
    }

    pub fn peak_ram(&self) -> u64 {
        self.peak_ram.load(Ordering::Relaxed)
    }

    pub fn stop(mut self) -> ResourceSample {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
        ResourceSample {
            cpu_percent: *self.last_cpu.lock(),
            ram_bytes: current_process_memory(),
            peak_ram_bytes: self.peak_ram.load(Ordering::Relaxed),
            worker_count: 0,
        }
    }
}

fn current_process_memory() -> u64 {
    let mut sys = System::new();
    let pid = Pid::from_u32(std::process::id());
    sys.refresh_processes(ProcessesToUpdate::Some(&[pid]), true);
    sys.process(pid).map(|p| p.memory()).unwrap_or(0)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnvCapture {
    pub os: String,
    pub arch: String,
    pub cpu_cores: usize,
    pub total_memory_bytes: u64,
    pub rustc_version: String,
    pub hostname: String,
    pub timestamp: String,
}

impl EnvCapture {
    pub fn capture() -> Self {
        let mut sys = System::new_all();
        sys.refresh_all();
        Self {
            os: std::env::consts::OS.to_string(),
            arch: std::env::consts::ARCH.to_string(),
            cpu_cores: num_cpus::get(),
            total_memory_bytes: sys.total_memory(),
            rustc_version: rustc_version_string(),
            hostname: System::host_name().unwrap_or_else(|| "unknown".into()),
            timestamp: chrono::Utc::now().to_rfc3339(),
        }
    }
}

fn rustc_version_string() -> String {
    std::process::Command::new("rustc")
        .arg("--version")
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|| "unknown".into())
}
