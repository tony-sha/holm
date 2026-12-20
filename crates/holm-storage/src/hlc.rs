use std::cmp::Ordering;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ulid::{Generator, Ulid};

/// Fixed zero-baseline HLC used by deterministic built-in seed revisions on every device.
pub const SEED_HLC: &str = "0000000000000000-0000-seed";

/// Total order over HLC strings: parsed `(ts_ms, counter, node_id)` tuples compare numerically,
/// otherwise falls back to plain byte order.
pub fn compare_hlc(a: &str, b: &str) -> Ordering {
    match (HlcClock::parse(a), HlcClock::parse(b)) {
        (Some(pa), Some(pb)) => pa.cmp(&pb),
        _ => a.cmp(b),
    }
}

/// Maximum 4-digit decimal counter before advancing logical millisecond.
const MAX_COUNTER: u16 = 9999;

/// Monotonic Hybrid Logical Clock (HLC) formatted for lexicographical ordering:
/// `"{ts_ms:016}-{counter:04}-{node_id}"`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HlcClock {
    last_ts_ms: u64,
    counter: u16,
    node_id: String,
}

impl HlcClock {
    /// Create a new HLC clock bound to a local node identifier.
    pub fn new(node_id: impl Into<String>) -> Self {
        let mut node_id = node_id.into();
        if node_id.trim().is_empty() {
            node_id = "local".to_string();
        }
        Self {
            last_ts_ms: 0,
            counter: 0,
            node_id,
        }
    }

    /// Return the configured node identifier.
    pub fn node_id(&self) -> &str {
        &self.node_id
    }

    /// Return the latest logical millisecond timestamp.
    pub fn last_ts_ms(&self) -> u64 {
        self.last_ts_ms
    }

    /// Return the latest logical counter within `last_ts_ms`.
    pub fn counter(&self) -> u16 {
        self.counter
    }

    /// Advance the HLC monotonically given physical wall-clock `now_ms` and return
    /// a lexicographically sortable string `"{ts_ms:016}-{counter:04}-{node_id}"`.
    pub fn tick(&mut self, now_ms: i64) -> String {
        let phys_ms = now_ms.max(0) as u64;
        if phys_ms > self.last_ts_ms {
            self.last_ts_ms = phys_ms;
            self.counter = 0;
        } else if self.counter >= MAX_COUNTER {
            self.last_ts_ms = self.last_ts_ms.saturating_add(1);
            self.counter = 0;
        } else {
            self.counter += 1;
        }
        self.format_current()
    }

    /// Observe an existing/remote HLC timestamp so future local ticks are strictly greater.
    pub fn observe(&mut self, hlc_str: &str) {
        if let Some((remote_ts, remote_counter, _)) = Self::parse(hlc_str) {
            if remote_ts > self.last_ts_ms {
                self.last_ts_ms = remote_ts;
                self.counter = remote_counter;
            } else if remote_ts == self.last_ts_ms && remote_counter > self.counter {
                self.counter = remote_counter;
            }
        }
    }

    /// Parse `"{ts_ms:016}-{counter:04}-{node_id}"` into `(ts_ms, counter, node_id)`.
    pub fn parse(hlc_str: &str) -> Option<(u64, u16, &str)> {
        let mut parts = hlc_str.splitn(3, '-');
        let ts_str = parts.next()?;
        let counter_str = parts.next()?;
        let node_id = parts.next()?;
        if ts_str.len() != 16 || counter_str.len() != 4 || node_id.is_empty() {
            return None;
        }
        let ts_ms = ts_str.parse::<u64>().ok()?;
        let counter = counter_str.parse::<u16>().ok()?;
        Some((ts_ms, counter, node_id))
    }

    fn format_current(&self) -> String {
        format!(
            "{:016}-{:04}-{}",
            self.last_ts_ms, self.counter, self.node_id
        )
    }
}

impl Default for HlcClock {
    fn default() -> Self {
        let suffix = Ulid::new().to_string();
        let short_node = suffix
            .get(suffix.len().saturating_sub(8)..)
            .unwrap_or("local")
            .to_lowercase();
        Self::new(format!("node_{short_node}"))
    }
}

/// Monotonic ULID generator anchored to caller-supplied `now_ms`.
#[derive(Default)]
pub(crate) struct MonotonicUlid {
    generator: Generator,
    last_ms: u64,
}

impl Clone for MonotonicUlid {
    fn clone(&self) -> Self {
        Self {
            generator: Generator::new(),
            last_ms: self.last_ms,
        }
    }
}

impl MonotonicUlid {
    pub(crate) fn next_for_ms(&mut self, now_ms: i64) -> String {
        let ts_ms = (now_ms.max(0) as u64).max(self.last_ms);
        self.last_ms = ts_ms;
        let dt = UNIX_EPOCH + Duration::from_millis(ts_ms);
        match self.generator.generate_from_datetime(dt) {
            Ok(id) => id.to_string(),
            Err(_) => {
                // Overflow within the same millisecond: advance 1ms and generate fresh ULID.
                self.last_ms = self.last_ms.saturating_add(1);
                let next_dt = UNIX_EPOCH + Duration::from_millis(self.last_ms);
                self.generator
                    .generate_from_datetime(next_dt)
                    .unwrap_or_else(|_| Ulid::from_datetime(SystemTime::now()))
                    .to_string()
            }
        }
    }
}
