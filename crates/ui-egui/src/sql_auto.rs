//! Opt-in periodic refresh of one saved SQL report, while its workbook stays open.
//!
//! Off by default and never read from a file. The state lives only in this application session
//! and is bound to the document it was enabled on: switching documents or closing the workbook
//! stops it. Each due tick runs the same `data.sqlRefresh` checks as a manual refresh (so a
//! modified result, protected target, missing source or untrusted query pauses the timer instead
//! of overwriting anything), never re-enters while another preview task is running, and extends
//! the next time from the tick that succeeded — missed intervals are not replayed.

use crate::SheetApp;
use crate::i18n::Language;
use serde_json::json;

/// The intervals the interface cycles through, in seconds.
pub(crate) const AUTO_INTERVALS: [f64; 3] = [300.0, 900.0, 3600.0];

/// One query's opt-in automatic refresh state. Not persisted anywhere.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SqlAutoRefresh {
    pub doc_uid: u64,
    pub name: String,
    pub interval_secs: f64,
    pub next_at_ms: f64,
    pub enabled: bool,
    pub paused_reason: Option<String>,
}

impl SqlAutoRefresh {
    /// Starts an enabled timer for `name` on its document; the first tick is one interval away.
    pub(crate) fn new(doc_uid: u64, name: String, interval_secs: f64, now_ms: f64) -> SqlAutoRefresh {
        let interval = if interval_secs > 0.0 { interval_secs } else { AUTO_INTERVALS[0] };
        SqlAutoRefresh { doc_uid, name, interval_secs: interval, next_at_ms: now_ms + interval * 1000.0, enabled: true, paused_reason: None }
    }

    /// Whether a tick should run at `now_ms` for the active document.
    pub(crate) fn due(&self, now_ms: f64, active_doc: Option<u64>) -> bool {
        self.enabled && self.paused_reason.is_none() && Some(self.doc_uid) == active_doc && now_ms >= self.next_at_ms
    }

    /// Moves to the next interval in the cycle and reschedules from `now_ms`.
    pub(crate) fn cycle_interval(&mut self, now_ms: f64) {
        let idx = AUTO_INTERVALS.iter().position(|s| (*s - self.interval_secs).abs() < 0.5).unwrap_or(0);
        self.interval_secs = AUTO_INTERVALS[(idx + 1) % AUTO_INTERVALS.len()];
        self.next_at_ms = now_ms + self.interval_secs * 1000.0;
    }

    /// Pauses a running timer (keeping the reason to show), or resumes a paused/idle one with a
    /// fresh interval starting now. Nothing is caught up on resume.
    pub(crate) fn toggle_enabled(&mut self, now_ms: f64) {
        if self.enabled {
            self.enabled = false;
        } else {
            self.enabled = true;
            self.paused_reason = None;
            self.next_at_ms = now_ms + self.interval_secs * 1000.0;
        }
    }

    /// Seconds until the next tick, never negative.
    pub(crate) fn seconds_left(&self, now_ms: f64) -> u64 {
        ((self.next_at_ms - now_ms).max(0.0) / 1000.0).ceil() as u64
    }
}

/// Runs one timer check. `now_ms` is passed in so tests drive a fake clock without sleeping.
pub(crate) fn tick_at(app: &mut SheetApp, now_ms: f64, lang: Language) {
    let Some(mut auto) = app.sql_auto.take() else { return };
    let active_doc = app.session.active().map(|d| d.uid);
    if Some(auto.doc_uid) != active_doc {
        // The document this timer was enabled on is no longer active: stop without touching anything.
        return;
    }
    if !auto.due(now_ms, active_doc) {
        app.sql_auto = Some(auto);
        return;
    }
    if app.sql_task.is_some() {
        auto.enabled = false;
        auto.paused_reason = Some(lang.tr("Another SQL preview is still running.").to_string());
        app.sql_auto = Some(auto);
        return;
    }
    match app.session.run("data.sqlRefresh", json!({"name": auto.name})) {
        Ok(v) => {
            let errors = v["errors"].as_array().cloned().unwrap_or_default();
            let skipped = v["skipped"].as_array().cloned().unwrap_or_default();
            if v["refreshed"].as_u64() == Some(1) && errors.is_empty() && skipped.is_empty() {
                auto.next_at_ms = now_ms + auto.interval_secs * 1000.0;
                let toast = lang.tr("Auto refreshed {name}").replace("{name}", &auto.name);
                app.toast = Some((toast, crate::now_ms()));
                app.sql_auto = Some(auto);
            } else {
                let reason = errors
                    .first()
                    .and_then(|e| e["error"].as_str())
                    .map(str::to_string)
                    .or_else(|| skipped.first().and_then(|e| e["reason"].as_str()).map(str::to_string))
                    .unwrap_or_else(|| lang.tr("The refresh did not run.").to_string());
                auto.enabled = false;
                auto.paused_reason = Some(reason.clone());
                let message = format!("{}\n{}", lang.tr("Auto refresh paused:"), reason);
                app.message = Some(("SQL".into(), message));
                app.sql_auto = Some(auto);
            }
        }
        Err(e) => {
            auto.enabled = false;
            auto.paused_reason = Some(e.clone());
            let message = format!("{}\n{}", lang.tr("Auto refresh paused:"), e);
            app.message = Some(("SQL".into(), message));
            app.sql_auto = Some(auto);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_timer_is_due_only_when_enabled_on_its_document_and_the_fake_clock_passes() {
        let mut auto = SqlAutoRefresh::new(7, "Q".into(), 300.0, 1_000.0);
        assert!(!auto.due(1_000.0, Some(7)), "not before one interval");
        assert!(auto.due(301_000.0, Some(7)), "300 s later the tick is due");
        assert!(!auto.due(301_000.0, Some(8)), "another workbook never runs this timer");
        assert!(!auto.due(301_000.0, None), "no workbook, no timer");
        auto.toggle_enabled(301_000.0);
        assert!(!auto.enabled);
        assert!(!auto.due(400_000.0, Some(7)), "paused timers do not run");
        auto.toggle_enabled(301_000.0);
        assert_eq!(auto.next_at_ms, 301_000.0 + 300_000.0, "resuming starts a fresh interval; missed ticks are not replayed");
        auto.cycle_interval(0.0);
        assert_eq!(auto.interval_secs, 900.0);
        auto.cycle_interval(0.0);
        assert_eq!(auto.interval_secs, 3600.0);
        auto.cycle_interval(0.0);
        assert_eq!(auto.interval_secs, 300.0);
        assert_eq!(auto.seconds_left(0.0), 300);
        assert_eq!(auto.seconds_left(9_999_999.0), 0);
    }

    #[cfg(feature = "sql-engine")]
    #[test]
    fn a_due_tick_refreshes_with_the_manual_rules_and_a_failure_pauses_the_timer() {
        let mut session = cella_engine::Session::new();
        session.new_workbook();
        session.execute("range.setValues", json!({"range": "A1:B2", "values": [["Name", "Amount"], ["a", 1]]})).unwrap();
        session.execute("cell.set", json!({"cell": "B2", "input": "2"})).unwrap();
        session.execute("data.sqlQuery", json!({"sql": "SELECT SUM(Amount) AS total FROM Sheet1", "name": "Total", "to": "Out"})).unwrap();
        let mut app = SheetApp::new(session, Default::default());
        let uid = app.session.active().map(|d| d.uid).unwrap_or(0);
        app.sql_auto = Some(SqlAutoRefresh::new(uid, "Total".into(), 300.0, 1_000.0));
        // Not due yet.
        tick_at(&mut app, 2_000.0, Language::En);
        assert!(app.sql_auto.as_ref().is_some_and(|a| a.enabled));
        // Source changes; a due tick runs the same refresh as a manual one and reschedules.
        app.session.execute("cell.set", json!({"cell": "B2", "input": "5"})).unwrap();
        tick_at(&mut app, 301_000.0, Language::En);
        let total = app.session.execute("cell.get", json!({"sheet": "Out", "cell": "A2"})).unwrap();
        assert_eq!(total["value"], json!(5.0), "the timer refreshed through the standard command: {total}");
        let auto = app.sql_auto.clone().expect("timer kept");
        assert!(auto.enabled && auto.paused_reason.is_none());
        assert_eq!(auto.next_at_ms, 301_000.0 + 300_000.0);
        // Break the source: the refresh refuses, writes nothing, and pauses with a reason.
        app.session.execute("cell.set", json!({"cell": "B1", "input": "Amt"})).unwrap();
        let before = app.session.execute("cell.get", json!({"sheet": "Out", "cell": "A2"})).unwrap()["value"].clone();
        tick_at(&mut app, 700_000.0, Language::En);
        let auto = app.sql_auto.clone().expect("timer kept paused");
        assert!(!auto.enabled, "a failed refresh pauses the timer");
        assert!(auto.paused_reason.is_some(), "the reason is kept for the user");
        let after = app.session.execute("cell.get", json!({"sheet": "Out", "cell": "A2"})).unwrap()["value"].clone();
        assert_eq!(after, before, "nothing was overwritten by the failed tick");
        // Switching documents drops the timer entirely.
        app.session.execute("file.new", json!({})).unwrap();
        tick_at(&mut app, 1_000_000.0, Language::En);
        assert!(app.sql_auto.is_none(), "the timer never runs on another document");
    }
}
