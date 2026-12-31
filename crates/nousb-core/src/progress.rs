use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

/// Read-only progress snapshot emitted by long-running core operations.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProgressEvent {
    pub phase: String,
    pub label: String,
    pub done: Option<u64>,
    pub total: Option<u64>,
    pub step: Option<u32>,
    pub total_steps: Option<u32>,
}

impl ProgressEvent {
    pub fn phase(phase: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            phase: phase.into(),
            label: label.into(),
            done: None,
            total: None,
            step: None,
            total_steps: None,
        }
    }

    pub fn step(
        phase: impl Into<String>,
        label: impl Into<String>,
        step: u32,
        total_steps: u32,
    ) -> Self {
        Self {
            phase: phase.into(),
            label: label.into(),
            done: None,
            total: None,
            step: Some(step),
            total_steps: Some(total_steps),
        }
    }

    pub fn bytes(
        phase: impl Into<String>,
        label: impl Into<String>,
        done: u64,
        total: u64,
        step: Option<u32>,
        total_steps: Option<u32>,
    ) -> Self {
        Self {
            phase: phase.into(),
            label: label.into(),
            done: Some(done),
            total: Some(total),
            step,
            total_steps,
        }
    }
}

/// Callback receiving read-only [`ProgressEvent`] updates.
pub type ProgressSink<'a> = &'a mut dyn FnMut(ProgressEvent);

/// Rate-limits byte-level progress events while always emitting start and end.
pub(crate) struct ProgressThrottle {
    interval: Duration,
    last_emit: Option<Instant>,
}

impl ProgressThrottle {
    pub(crate) fn new(interval: Duration) -> Self {
        Self {
            interval,
            last_emit: None,
        }
    }

    pub(crate) fn default_interval() -> Self {
        Self::new(Duration::from_millis(100))
    }

    pub(crate) fn should_emit(&mut self, done: u64, total: Option<u64>, force: bool) -> bool {
        let now = Instant::now();
        let is_complete = total.is_some_and(|t| done >= t);
        let due = self
            .last_emit
            .is_none_or(|last| now.duration_since(last) >= self.interval);
        if force || is_complete || due {
            self.last_emit = Some(now);
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn throttle_always_emits_first_forced_and_complete_events() {
        let mut throttle = ProgressThrottle::new(Duration::from_secs(60));
        assert!(throttle.should_emit(0, Some(100), true));
        assert!(!throttle.should_emit(10, Some(100), false));
        assert!(throttle.should_emit(100, Some(100), false));
        assert!(throttle.should_emit(50, None, true));
    }

    #[test]
    fn throttle_emits_again_after_interval_elapses() {
        let mut throttle = ProgressThrottle::new(Duration::from_millis(15));
        assert!(throttle.should_emit(0, Some(100), true));
        assert!(!throttle.should_emit(10, Some(100), false));
        std::thread::sleep(Duration::from_millis(25));
        assert!(throttle.should_emit(20, Some(100), false));
    }

    #[test]
    fn progress_event_round_trips_json() {
        let event = ProgressEvent::bytes("verifying", "Checking ISO", 512, 1024, Some(3), Some(9));
        let json = serde_json::to_string(&event).expect("serialize");
        let parsed: ProgressEvent = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(parsed, event);
    }
}
