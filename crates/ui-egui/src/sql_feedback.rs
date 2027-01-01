//! One reading of a SQL refresh answer for every UI entry point: the SQL window, the Queries &
//! Connections pane, the grid's Refresh Query menu row, the Data tab's Refresh All button and the
//! keyboard shortcut. A result can hold failures in `errors` (or nested `sql.errors` inside
//! `data.refreshAll`) while still being `Ok`; every caller must say so, never "1 refreshed".

use serde_json::Value as Json;

use crate::SheetApp;
use crate::i18n::Language;

/// What a refresh answer means to the user: a toast for a clean success, or a message with a
/// per-query summary and details (shown in a dismissible, copyable message box).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RefreshFeedback {
    /// A one-line success toast (only for a clean refresh).
    pub toast: Option<String>,
    /// The full summary and per-query lines when anything failed, was skipped, or (for a direct
    /// SQL refresh) there was nothing to refresh.
    pub message: Option<String>,
    /// Whether the answer contained any SQL work at all (a `refreshAll` with no SQL queries has
    /// none; the pane keeps its ordinary toast then).
    pub had_sql: bool,
    /// Whether the message reports a failure or skip the user must see (not a clean success).
    pub problem: bool,
}

/// Reads a `data.sqlRefresh` answer or a `data.refreshAll` answer (its `sql` part). `refresh_all`
/// tells the two apart, because a clean refresh-all answer belongs to the whole batch.
pub fn refresh_feedback(lang: Language, response: &Json, refresh_all: bool) -> RefreshFeedback {
    let source = if refresh_all { response.get("sql").unwrap_or(&Json::Null) } else { response };
    if source.is_null() {
        return RefreshFeedback::default();
    }
    // Inside refreshAll, a sqlRefresh that failed outright arrives as {"error": "..."}.
    if let Some(err) = source.get("error").and_then(Json::as_str) {
        let message = lang.tr("SQL refresh failed: {error}").replace("{error}", err);
        return RefreshFeedback { toast: None, message: Some(message), had_sql: true, problem: true };
    }
    let ok = source.get("refreshed").and_then(Json::as_u64).unwrap_or(0) as usize;
    let queries = source.get("queries").and_then(Json::as_u64).unwrap_or(0) as usize;
    let errors: Vec<Json> = source.get("errors").and_then(Json::as_array).cloned().unwrap_or_default();
    let skipped: Vec<Json> = source.get("skipped").and_then(Json::as_array).cloned().unwrap_or_default();
    let had_sql = queries > 0 || ok > 0 || !errors.is_empty() || !skipped.is_empty();
    if !had_sql {
        let feedback = if refresh_all {
            RefreshFeedback::default()
        } else {
            RefreshFeedback { toast: None, message: Some(lang.tr("No saved SQL queries to refresh.").to_string()), had_sql: false, problem: false }
        };
        return feedback;
    }
    let failed = errors.len();
    let skip = skipped.len();
    if failed == 0 && skip == 0 {
        return RefreshFeedback {
            toast: Some(lang.tr("Refreshed {n} SQL queries").replace("{n}", &ok.to_string())),
            message: None,
            had_sql: true,
            problem: false,
        };
    }
    let summary = if failed > 0 && skip > 0 {
        lang.tr("Refreshed {ok} SQL queries; {failed} failed; {skipped} skipped.")
            .replace("{ok}", &ok.to_string())
            .replace("{failed}", &failed.to_string())
            .replace("{skipped}", &skip.to_string())
    } else if failed > 0 {
        lang.tr("Refreshed {ok} SQL queries; {failed} failed.").replace("{ok}", &ok.to_string()).replace("{failed}", &failed.to_string())
    } else {
        lang.tr("Refreshed {ok} SQL queries; {skipped} skipped.").replace("{ok}", &ok.to_string()).replace("{skipped}", &skip.to_string())
    };
    let mut lines = vec![summary];
    for item in &errors {
        lines.push(describe_failure(lang, item));
    }
    for item in &skipped {
        lines.push(describe_failure(lang, item));
    }
    RefreshFeedback { toast: None, message: Some(lines.join("\n")), had_sql: true, problem: true }
}

/// One failed or skipped query as a sentence. Unknown codes fall back to the engine's own reason,
/// so a new failure never disappears.
pub fn describe_failure(lang: Language, item: &Json) -> String {
    let name = item.get("query").or_else(|| item.get("name")).and_then(Json::as_str).unwrap_or_default();
    let code = item.get("code").and_then(Json::as_str).unwrap_or_default();
    let conflict = item.get("conflict");
    let sheet = item.get("sheet").and_then(Json::as_str).or_else(|| conflict.and_then(|c| c.get("sheet")).and_then(Json::as_str)).unwrap_or_default();
    let range = conflict.and_then(|c| c.get("range")).and_then(Json::as_str).unwrap_or_default();
    let error = item.get("error").and_then(Json::as_str).unwrap_or_default();
    let template = match code {
        "needsAuthorization" => "{name}: the query came with the file and needs authorization before refreshing.",
        "targetMissing" => "{name}: result sheet “{sheet}” does not exist. Choose a new location.",
        "sheetRecreated" => "{name}: result sheet “{sheet}” was recreated; nothing was overwritten.",
        "outputModified" => "{name}: the previous result on “{sheet}” was changed by hand ({range}); nothing was overwritten.",
        "targetNotEmpty" => "{name}: the new result would overwrite occupied cells on “{sheet}” ({range}); nothing was overwritten.",
        "protected" => "{name}: a locked cell on protected sheet “{sheet}” blocks the refresh ({range}).",
        "mergedCells" => "{name}: merged cells on “{sheet}” block the refresh ({range}).",
        "arrayOverlap" => "{name}: an array on “{sheet}” blocks the refresh ({range}).",
        "overwritesSource" => "{name}: the result would overlap its own source range on “{sheet}” ({range}).",
        "overlapsOtherQuery" => "{name}: the result would overlap another saved query on “{sheet}” ({range}).",
        "definitionOnly" => "{name}: the query is saved as a definition only and has no result area to refresh.",
        "definitionChanged" => "{name}: the query definition changed since its result was written; write it again.",
        "doesNotFit" => "{name}: the result does not fit on the sheet at the saved target.",
        "noResult" => "{name}: the query has no recorded result area; write it again.",
        "badTarget" => "{name}: the saved target is not usable.",
        "queryFailed" => "{name}: {error}. The previous result was kept.",
        _ => "{name}: {error}",
    };
    lang.tr(template)
        .replace("{name}", if name.is_empty() { "?" } else { name })
        .replace("{sheet}", sheet)
        .replace("{range}", if range.is_empty() { "?" } else { range })
        .replace("{error}", error)
}

/// Shows the feedback for a refresh answer: a toast for a clean success, a modal message with the
/// details when anything failed or was skipped. Returns the feedback for callers that also show
/// their own toast (Refresh All in the pane).
pub fn apply_refresh_outcome(app: &mut SheetApp, lang: Language, outcome: Result<Json, String>, refresh_all: bool) -> RefreshFeedback {
    match outcome {
        Ok(value) => {
            let feedback = refresh_feedback(lang, &value, refresh_all);
            if let Some(toast) = &feedback.toast {
                app.toast = Some((toast.clone(), crate::now_ms()));
            }
            if let Some(message) = &feedback.message {
                app.message = Some(("SQL".into(), message.clone()));
            }
            feedback
        }
        Err(e) => {
            app.message = Some(("SQL".into(), crate::clean_error(&e)));
            RefreshFeedback { toast: None, message: None, had_sql: true, problem: true }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn mixed() -> Json {
        json!({
            "refreshed": 1, "queries": 2, "attempted": 2,
            "errors": [{"query": "已付明细", "sheet": "已付订单", "code": "queryFailed",
                "error": "Binder Error: Referenced column \"状态\" not found"}],
            "skipped": [],
            "results": []
        })
    }

    #[test]
    fn a_mixed_refresh_reports_each_side_and_keeps_the_reason() {
        let fb = refresh_feedback(Language::Zh, &mixed(), false);
        let message = fb.message.clone().expect("failures produce a message");
        assert!(fb.problem);
        assert!(message.contains("刷新成功 1 项，失败 1 项。"), "{message}");
        assert!(message.contains("已付明细"), "{message}");
        assert!(message.contains("状态"), "{message}");
        assert!(message.contains("已保留上次结果"), "{message}");
        let en = refresh_feedback(Language::En, &mixed(), false);
        let message = en.message.unwrap_or_default();
        assert!(message.contains("Refreshed 1 SQL queries; 1 failed."), "{message}");
        assert!(message.contains("The previous result was kept."), "{message}");
    }

    #[test]
    fn a_missing_target_says_so_without_claiming_a_kept_result() {
        let r = json!({"refreshed": 0, "queries": 1, "attempted": 1,
            "errors": [{"query": "已付明细", "sheet": "已付订单", "code": "targetMissing", "error": "result sheet \"已付订单\" no longer exists"}],
            "skipped": [], "results": []});
        let fb = refresh_feedback(Language::Zh, &r, false);
        let message = fb.message.unwrap_or_default();
        assert!(message.contains("结果表“已付订单”不存在，请重新指定位置。"), "{message}");
        assert!(!message.contains("已保留上次结果"), "there is no result left to keep: {message}");
    }

    #[test]
    fn a_clean_refresh_is_a_toast_and_no_message() {
        let r = json!({"refreshed": 2, "queries": 2, "attempted": 2, "errors": [], "skipped": [], "results": []});
        let fb = refresh_feedback(Language::Zh, &r, false);
        assert_eq!(fb.toast.as_deref(), Some("刷新成功 2 项"));
        assert!(fb.message.is_none());
        assert!(!fb.problem);
    }

    #[test]
    fn a_batch_skips_untrusted_queries_and_says_so() {
        let r = json!({"refreshed": 1, "queries": 2, "attempted": 1, "errors": [],
            "skipped": [{"name": "本月合计", "sheet": "月报", "code": "needsAuthorization"}],
            "results": []});
        let fb = refresh_feedback(Language::Zh, &r, false);
        let message = fb.message.unwrap_or_default();
        assert!(message.contains("跳过 1 项"), "{message}");
        assert!(message.contains("本月合计"), "{message}");
        assert!(message.contains("需要授权"), "{message}");
    }

    #[test]
    fn refresh_all_reads_the_nested_sql_part() {
        let r = json!({
            "refreshed": 0, "errors": [], "skipped": [], "queries": [],
            "sql": {"refreshed": 0, "queries": 0, "attempted": 0, "errors": [], "skipped": [], "results": []}
        });
        let fb = refresh_feedback(Language::En, &r, true);
        assert!(!fb.had_sql, "no SQL queries means the pane keeps its ordinary answer");
        assert!(fb.toast.is_none() && fb.message.is_none());

        let r = json!({
            "refreshed": 0, "errors": [], "skipped": [], "queries": [],
            "sql": {"refreshed": 0, "queries": 1, "attempted": 1,
                "errors": [{"query": "Q", "sheet": "S", "code": "queryFailed", "error": "bad SQL"}],
                "skipped": [], "results": []}
        });
        let fb = refresh_feedback(Language::En, &r, true);
        assert!(fb.problem);
        assert!(fb.message.unwrap_or_default().contains("Q: bad SQL. The previous result was kept."));
    }

    #[test]
    fn an_unknown_code_still_shows_the_backend_reason() {
        let fb = describe_failure(Language::En, &json!({"name": "Q", "code": "somethingNew", "error": "details here"}));
        assert_eq!(fb, "Q: details here");
    }

    #[test]
    fn new_templates_have_chinese_translations() {
        for key in [
            "Refreshed {n} SQL queries",
            "No saved SQL queries to refresh.",
            "Refreshed {ok} SQL queries; {failed} failed.",
            "{name}: result sheet “{sheet}” does not exist. Choose a new location.",
            "{name}: {error}. The previous result was kept.",
            "SQL refresh failed: {error}",
        ] {
            assert_ne!(Language::Zh.tr(key), key, "{key} has no Simplified Chinese");
        }
    }
}
