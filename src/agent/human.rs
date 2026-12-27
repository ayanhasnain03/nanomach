use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Debug, Default)]
pub struct HumanPriority {
    armed: AtomicBool,
    interrupted: AtomicBool,
}

impl HumanPriority {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn arm(&self) {
        self.interrupted.store(false, Ordering::SeqCst);
        self.armed.store(true, Ordering::SeqCst);
    }

    pub fn disarm(&self) {
        self.armed.store(false, Ordering::SeqCst);
        self.interrupted.store(false, Ordering::SeqCst);
    }

    pub fn is_armed(&self) -> bool {
        self.armed.load(Ordering::SeqCst)
    }

    pub fn is_interrupted(&self) -> bool {
        self.interrupted.load(Ordering::SeqCst)
    }

    pub fn interrupt(&self) {
        if self.armed.load(Ordering::SeqCst) {
            self.interrupted.store(true, Ordering::SeqCst);
        }
    }

    pub fn note_current_mouse(&self) {}

    pub fn poll_mouse_drift(&self) -> bool {
        self.is_interrupted()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interrupt_sets_flag_when_armed() {
        let h = HumanPriority::new();
        h.arm();
        assert!(!h.is_interrupted());
        h.interrupt();
        assert!(h.is_interrupted());
        h.disarm();
        assert!(!h.is_armed());
    }

    #[test]
    fn interrupt_ignored_when_disarmed() {
        let h = HumanPriority::new();
        h.interrupt();
        assert!(!h.is_interrupted());
    }

    #[test]
    fn drift_poll_does_not_false_trigger() {
        let h = HumanPriority::new();
        h.arm();
        assert!(!h.poll_mouse_drift());
        assert!(!h.is_interrupted());
    }
}
