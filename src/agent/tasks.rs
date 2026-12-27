use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Prefer µs for sub-ms tools (SymbolMap hits); ms/s for slower work.
fn format_elapsed(d: Duration) -> String {
    let us = d.as_micros();
    if us < 1_000 {
        format!("{us}µs")
    } else if us < 1_000_000 {
        let ms = us as f64 / 1_000.0;
        if ms < 10.0 {
            format!("{ms:.1}ms")
        } else {
            format!("{:.0}ms", ms)
        }
    } else {
        format!("{:.2}s", d.as_secs_f64())
    }
}

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskStatus {
    Running,
    Done,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone)]
pub struct TaskInfo {
    pub id: u64,
    pub label: String,
    pub status: TaskStatus,
    pub detail: String,
    pub started: Instant,
}

#[derive(Debug, Default, Clone)]
pub struct TaskBoard {
    inner: Arc<Mutex<Vec<TaskInfo>>>,
}

impl TaskBoard {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn start(&self, label: impl Into<String>) -> u64 {
        let id = NEXT_ID.fetch_add(1, Ordering::SeqCst);
        let info = TaskInfo {
            id,
            label: label.into(),
            status: TaskStatus::Running,
            detail: String::new(),
            started: Instant::now(),
        };
        if let Ok(mut g) = self.inner.lock() {
            g.push(info);

            if g.len() > 40 {
                let drain = g.len() - 40;
                g.drain(0..drain);
            }
        }
        id
    }

    pub fn finish(&self, id: u64, ok: bool, detail: impl Into<String>) {
        if let Ok(mut g) = self.inner.lock() {
            if let Some(t) = g.iter_mut().find(|t| t.id == id) {
                t.status = if ok {
                    TaskStatus::Done
                } else {
                    TaskStatus::Failed
                };
                t.detail = detail.into();
            }
        }
    }

    pub fn cancel_all_running(&self) {
        if let Ok(mut g) = self.inner.lock() {
            for t in g.iter_mut() {
                if t.status == TaskStatus::Running {
                    t.status = TaskStatus::Cancelled;
                    t.detail = "cancelled".into();
                }
            }
        }
    }

    pub fn running_count(&self) -> usize {
        self.inner
            .lock()
            .map(|g| g.iter().filter(|t| t.status == TaskStatus::Running).count())
            .unwrap_or(0)
    }

    pub fn summary(&self) -> String {
        let Ok(g) = self.inner.lock() else {
            return "tasks — unavailable".into();
        };
        if g.is_empty() {
            return "tasks — none".into();
        }
        let recent = g
            .iter()
            .rev()
            .take(8)
            .map(|t| {
                let st = match t.status {
                    TaskStatus::Running => "run",
                    TaskStatus::Done => "ok",
                    TaskStatus::Failed => "fail",
                    TaskStatus::Cancelled => "cancel",
                };
                let elapsed = format_elapsed(t.started.elapsed());
                format!("#{id}:{st}:{label}({elapsed})", id = t.id, label = t.label)
            })
            .collect::<Vec<_>>()
            .join("  ");
        format!(
            "tasks — {} running · {recent}",
            g.iter().filter(|t| t.status == TaskStatus::Running).count()
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_elapsed_uses_micros_under_one_ms() {
        assert_eq!(format_elapsed(Duration::from_micros(37)), "37µs");
        assert_eq!(format_elapsed(Duration::from_micros(1500)), "1.5ms");
        assert_eq!(format_elapsed(Duration::from_millis(40)), "40ms");
    }
}
