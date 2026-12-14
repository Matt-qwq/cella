//! How far a save or an open has got, shared with whoever is drawing the progress bar.
//!
//! The unit is a worksheet row: a save adds the rows it is going to write before it writes them and
//! counts them off as it goes, so a card can fill a track instead of sweeping it. The counters are
//! plain atomics — the writer builds sheets on several threads, and one `fetch_add` per thousand
//! rows costs nothing beside building the row.

use std::sync::atomic::{AtomicU64, Ordering};

/// A counter a worker bumps and the interface reads. Clone the `Arc` to share it; nothing here
/// locks, so reading it from the paint path cannot stall the writer.
#[derive(Debug, Default)]
pub struct Progress {
    total: AtomicU64,
    done: AtomicU64,
}

impl Progress {
    pub fn new() -> Self {
        Self::default()
    }

    /// The work still to come, in rows: added as each part is planned.
    pub fn add_total(&self, rows: u64) {
        self.total.fetch_add(rows, Ordering::Relaxed);
    }

    /// Work finished, in rows.
    pub fn step(&self, rows: u64) {
        self.done.fetch_add(rows, Ordering::Relaxed);
    }

    /// `0.0..=1.0`, or `None` before anything has been planned: a bar with no length is the
    /// sweeping one, and it is better than a bar that claims 0 % of an unknown job.
    pub fn fraction(&self) -> Option<f32> {
        let total = self.total.load(Ordering::Relaxed);
        if total == 0 {
            return None;
        }
        let done = self.done.load(Ordering::Relaxed).min(total);
        Some(done as f32 / total as f32)
    }

    /// Everything planned is done: a write that ends early (a sheet with nothing in it) still
    /// finishes the bar rather than leaving it at 87 %.
    pub fn finish(&self) {
        let total = self.total.load(Ordering::Relaxed);
        self.done.store(total, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_progress_with_no_work_has_no_fraction() {
        let p = Progress::new();
        assert_eq!(p.fraction(), None);
    }

    #[test]
    fn steps_are_clamped_and_finish_reaches_one() {
        let p = Progress::new();
        p.add_total(10);
        p.step(4);
        assert_eq!(p.fraction(), Some(0.4));
        p.step(99);
        assert_eq!(p.fraction(), Some(1.0));
        let q = Progress::new();
        q.add_total(10);
        q.step(3);
        q.finish();
        assert_eq!(q.fraction(), Some(1.0));
    }
}
