//! Pure helpers for the SQL editor: statement boundaries for "run selection / run statement",
//! a conservative formatter, and completion candidates from the workbook's real tables.
//! All positions are character indices (what egui's text cursor uses); scanners never split on a
//! bare semicolon inside a string, quoted identifier, dollar-quoted body or comment.

use crate::i18n::Language;

/// A statement span in character indices; `start..end` is what actually runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct RunChoice {
    pub start: usize,
    pub end: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RunChoiceError {
    Empty,
    SelectionBlank,
    SelectionMulti,
    NoStatementAtCursor,
    Unterminated,
}

impl RunChoiceError {
    pub(crate) fn message(self, lang: Language) -> String {
        match self {
            RunChoiceError::Empty => lang.tr("There is no SQL to run.").to_string(),
            RunChoiceError::SelectionBlank => lang.tr("The selection contains no SQL statement.").to_string(),
            RunChoiceError::SelectionMulti => lang.tr("The selection covers more than one statement; select one statement to run.").to_string(),
            RunChoiceError::NoStatementAtCursor => lang.tr("There is no complete statement at the cursor.").to_string(),
            RunChoiceError::Unterminated => lang.tr("The SQL has an unterminated string, quote or comment.").to_string(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ScanState {
    Normal,
    SingleQuote,
    DoubleQuote,
    LineComment,
    BlockComment(usize),
    Dollar(usize),
}

/// Scans the text once, returning statement spans (character indices) and whether the scan was
/// well-formed. Comments and whitespace never start or extend a statement's own tokens; a
/// trailing semicolon belongs to its statement.
fn scan(sql: &str) -> Result<Vec<(usize, usize)>, RunChoiceError> {
    let chars: Vec<char> = sql.chars().collect();
    let n = chars.len();
    let mut statements = Vec::new();
    let mut state = ScanState::Normal;
    let mut stmt_start: Option<usize> = None;
    let mut last_sig_end: usize = 0;
    let mut i = 0usize;
    let significant = |state: ScanState, ch: char| -> bool { matches!(state, ScanState::Normal) && !ch.is_whitespace() };
    while i < n {
        let ch = chars[i];
        match state {
            ScanState::LineComment => {
                if ch == '\n' {
                    state = ScanState::Normal;
                }
                i += 1;
            }
            ScanState::BlockComment(level) => {
                if ch == '*' && chars.get(i + 1) == Some(&'/') {
                    if level <= 1 {
                        state = ScanState::Normal;
                    } else {
                        state = ScanState::BlockComment(level - 1);
                    }
                    i += 2;
                } else if ch == '/' && chars.get(i + 1) == Some(&'*') {
                    state = ScanState::BlockComment(level + 1);
                    i += 2;
                } else {
                    i += 1;
                }
            }
            ScanState::Dollar(tag_len) => {
                // Match the closing `$tag$` ending at this position: we stored its full length.
                if ch == '$' {
                    let start = i;
                    let mut end = i + 1;
                    // A dollar quote closes at `$` + optional word + `$`: compare the raw slice.
                    let mut k = end;
                    while k < n && (chars[k].is_alphanumeric() || chars[k] == '_') {
                        k += 1;
                    }
                    if k < n && chars[k] == '$' {
                        end = k + 1;
                    }
                    let opened_at = i.saturating_sub(0);
                    let _ = opened_at;
                    if end - start == tag_len {
                        state = ScanState::Normal;
                        i = end;
                    } else {
                        i += 1;
                    }
                } else {
                    i += 1;
                }
            }
            ScanState::SingleQuote => {
                if ch == '\'' {
                    if chars.get(i + 1) == Some(&'\'') {
                        i += 2;
                    } else {
                        state = ScanState::Normal;
                        i += 1;
                    }
                } else {
                    i += 1;
                }
                last_sig_end = i;
            }
            ScanState::DoubleQuote => {
                if ch == '"' {
                    if chars.get(i + 1) == Some(&'"') {
                        i += 2;
                    } else {
                        state = ScanState::Normal;
                        i += 1;
                    }
                } else {
                    i += 1;
                }
                last_sig_end = i;
            }
            ScanState::Normal => {
                if ch == '-' && chars.get(i + 1) == Some(&'-') {
                    state = ScanState::LineComment;
                    i += 2;
                } else if ch == '/' && chars.get(i + 1) == Some(&'*') {
                    state = ScanState::BlockComment(1);
                    i += 2;
                } else if ch == '\'' {
                    if stmt_start.is_none() {
                        stmt_start = Some(i);
                    }
                    state = ScanState::SingleQuote;
                    i += 1;
                } else if ch == '"' {
                    if stmt_start.is_none() {
                        stmt_start = Some(i);
                    }
                    state = ScanState::DoubleQuote;
                    i += 1;
                } else if ch == '$' {
                    // `$tag$...$tag$` or `$$...$$`.
                    let start = i;
                    let mut j = i + 1;
                    while j < n && (chars[j].is_alphanumeric() || chars[j] == '_') {
                        j += 1;
                    }
                    if j < n && chars[j] == '$' {
                        if stmt_start.is_none() {
                            stmt_start = Some(i);
                        }
                        let tag_len = j + 1 - start;
                        state = ScanState::Dollar(tag_len);
                        i = j + 1;
                    } else {
                        if stmt_start.is_none() {
                            stmt_start = Some(i);
                        }
                        i += 1;
                        last_sig_end = i;
                    }
                } else if ch == ';' {
                    if stmt_start.is_some() {
                        let s = stmt_start.take().unwrap_or(i);
                        statements.push((s, i + 1));
                        last_sig_end = i + 1;
                    }
                    i += 1;
                } else if ch.is_whitespace() {
                    i += 1;
                } else {
                    if stmt_start.is_none() {
                        stmt_start = Some(i);
                    }
                    if significant(ScanState::Normal, ch) {
                        last_sig_end = i + 1;
                    }
                    i += 1;
                }
            }
        }
    }
    match state {
        ScanState::Normal => {}
        ScanState::LineComment => {}
        _ => return Err(RunChoiceError::Unterminated),
    }
    if let Some(s) = stmt_start {
        statements.push((s, last_sig_end.max(s + 1)));
    }
    statements.retain(|(s, e)| e > s);
    Ok(statements)
}

/// Chooses the text to run: a non-empty selection (inside one statement), the statement under the
/// cursor, or the whole text when it holds a single statement. Positions are character indices.
pub(crate) fn choose_statement(sql: &str, selection: Option<(usize, usize)>, cursor: usize) -> Result<RunChoice, RunChoiceError> {
    let chars: Vec<char> = sql.chars().collect();
    let n = chars.len();
    let statements = scan(sql)?;
    if statements.is_empty() {
        return Err(RunChoiceError::Empty);
    }
    if let Some((a, b)) = selection
        && a != b
    {
        let mut s = a.min(b).min(n);
        let mut e = a.max(b).min(n);
        while s < e && chars[s].is_whitespace() {
            s += 1;
        }
        while e > s && chars[e - 1].is_whitespace() {
            e -= 1;
        }
        if s >= e {
            return Err(RunChoiceError::SelectionBlank);
        }
        let mut covered = 0usize;
        for &(ss, se) in &statements {
            // Overlap, or the statement starts within the selection.
            if ss < e && se > s || (ss >= s && ss < e) {
                covered += 1;
            }
        }
        if covered == 0 {
            return Err(RunChoiceError::SelectionBlank);
        }
        if covered > 1 {
            return Err(RunChoiceError::SelectionMulti);
        }
        return Ok(RunChoice { start: s, end: e });
    }
    if statements.len() == 1 {
        let (s, e) = statements[0];
        return Ok(RunChoice { start: s, end: e });
    }
    let cursor = cursor.min(n);
    if let Some(&(s, e)) = statements.iter().find(|&&(s, e)| cursor >= s && cursor <= e) {
        return Ok(RunChoice { start: s, end: e });
    }
    let previous = statements.iter().rev().find(|&&(_, e)| e <= cursor);
    match previous {
        Some(&(s, e)) => Ok(RunChoice { start: s, end: e }),
        None => Err(RunChoiceError::NoStatementAtCursor),
    }
}

/// The text of a character span.
pub(crate) fn text_of(sql: &str, span: RunChoice) -> String {
    sql.chars().skip(span.start).take(span.end.saturating_sub(span.start)).collect()
}

/// The line (1-based) a character index sits on, for error locations.
pub(crate) fn line_of(sql: &str, char_index: usize) -> usize {
    sql.chars().take(char_index).filter(|c| *c == '\n').count() + 1
}

/// Extracts the original-editor line and character position from a backend error message that
/// names `LINE n:` with a caret line, adjusting for the line the executed statement started on.
/// Returns the message with the line number adjusted and, when the caret could be read reliably,
/// `(line, char_index)` in the original editor text. Unknown formats leave the message untouched.
pub(crate) fn locate_error(message: &str, editor_sql: &str, start_line: usize) -> (String, Option<(usize, usize)>) {
    let Some(line_pos) = message.find("LINE ") else { return (message.to_string(), None) };
    let rest = &message[line_pos + 5..];
    let Some(colon) = rest.find(':') else { return (message.to_string(), None) };
    let Ok(line_no) = rest[..colon].trim().parse::<usize>() else { return (message.to_string(), None) };
    if line_no == 0 {
        return (message.to_string(), None);
    }
    let after_colon = line_pos + 5 + colon + 1;
    let original_line = line_no + start_line;
    let adjusted = format!("{}LINE {original_line}:{}", &message[..line_pos], &message[after_colon..]);
    // The caret line is the next line after the "LINE n: ..." line in the backend message.
    let Some(nl) = message[after_colon..].find('\n') else { return (adjusted, None) };
    let caret_line_start = after_colon + nl + 1;
    let caret_line = message[caret_line_start..].split('\n').next().unwrap_or_default();
    let Some(caret_col) = caret_line.find('^') else {
        // Still usable as a line location even without a caret column.
        let line_start = line_start_char(editor_sql, original_line);
        return (adjusted, line_start.map(|c| (original_line, c)));
    };
    let caret_chars = caret_line[..caret_col].chars().count();
    let Some(line_start) = line_start_char(editor_sql, original_line) else { return (adjusted, None) };
    (adjusted, Some((original_line, line_start + caret_chars)))
}

/// The character index where 1-based `line` starts in `sql`, if the line exists.
fn line_start_char(sql: &str, line: usize) -> Option<usize> {
    if line == 0 {
        return None;
    }
    let mut current = 1usize;
    let mut index = 0usize;
    for ch in sql.chars() {
        if current == line {
            return Some(index);
        }
        if ch == '\n' {
            current += 1;
        }
        index += 1;
    }
    if current == line { Some(index) } else { None }
}

// ---------------------------------------------------------------------------------- formatting

#[derive(Clone, Debug, PartialEq, Eq)]
enum Tok {
    Word(String),
    Quoted(String),
    Literal(String),
    Comment(String),
    Number(String),
    Punct(char),
    /// A multi-character operator such as `>=`, `!=`, `::`, `||` or `<=`.
    Op(String),
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Tokenizes SQL, keeping comments, quoted identifiers and literals verbatim.
fn tokenize(sql: &str) -> Result<Vec<Tok>, ()> {
    let chars: Vec<char> = sql.chars().collect();
    let n = chars.len();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < n {
        let ch = chars[i];
        if ch.is_whitespace() {
            i += 1;
        } else if ch == '-' && chars.get(i + 1) == Some(&'-') {
            let start = i;
            while i < n && chars[i] != '\n' {
                i += 1;
            }
            out.push(Tok::Comment(chars[start..i].iter().collect::<String>().trim_end().to_string()));
        } else if ch == '/' && chars.get(i + 1) == Some(&'*') {
            let start = i;
            let mut level = 1usize;
            i += 2;
            while i < n && level > 0 {
                if chars[i] == '/' && chars.get(i + 1) == Some(&'*') {
                    level += 1;
                    i += 2;
                } else if chars[i] == '*' && chars.get(i + 1) == Some(&'/') {
                    level -= 1;
                    i += 2;
                } else {
                    i += 1;
                }
            }
            if level > 0 {
                return Err(());
            }
            out.push(Tok::Comment(chars[start..i].iter().collect()));
        } else if ch == '\'' {
            let start = i;
            i += 1;
            loop {
                if i >= n {
                    return Err(());
                }
                if chars[i] == '\'' {
                    if chars.get(i + 1) == Some(&'\'') {
                        i += 2;
                    } else {
                        i += 1;
                        break;
                    }
                } else {
                    i += 1;
                }
            }
            out.push(Tok::Literal(chars[start..i].iter().collect()));
        } else if ch == '"' {
            let start = i;
            i += 1;
            loop {
                if i >= n {
                    return Err(());
                }
                if chars[i] == '"' {
                    if chars.get(i + 1) == Some(&'"') {
                        i += 2;
                    } else {
                        i += 1;
                        break;
                    }
                } else {
                    i += 1;
                }
            }
            out.push(Tok::Quoted(chars[start..i].iter().collect()));
        } else if ch == '$' {
            let start = i;
            let mut j = i + 1;
            while j < n && is_word_char(chars[j]) {
                j += 1;
            }
            if j < n && chars[j] == '$' {
                let tag: Vec<char> = chars[start..=j].to_vec();
                let mut k = j + 1;
                let mut closed = None;
                while k + tag.len() <= n {
                    if chars[k..k + tag.len()] == tag[..] {
                        closed = Some(k + tag.len());
                        break;
                    }
                    k += 1;
                }
                let Some(end) = closed else { return Err(()) };
                out.push(Tok::Literal(chars[start..end].iter().collect()));
                i = end;
            } else {
                out.push(Tok::Punct('$'));
                i += 1;
            }
        } else if is_word_char(ch) && !ch.is_numeric() {
            let start = i;
            while i < n && is_word_char(chars[i]) {
                i += 1;
            }
            out.push(Tok::Word(chars[start..i].iter().collect()));
        } else if ch.is_numeric() {
            let start = i;
            while i < n && (is_word_char(chars[i]) || chars[i] == '.') {
                i += 1;
            }
            out.push(Tok::Number(chars[start..i].iter().collect()));
        } else if (ch == ':' && chars.get(i + 1) == Some(&':'))
            || (ch == '<' && chars.get(i + 1) == Some(&'>'))
            || (ch == '!' && chars.get(i + 1) == Some(&'='))
            || (ch == '<' && chars.get(i + 1) == Some(&'='))
            || (ch == '>' && chars.get(i + 1) == Some(&'='))
            || (ch == '|' && chars.get(i + 1) == Some(&'|'))
        {
            out.push(Tok::Op(chars[i..i + 2].iter().collect()));
            i += 2;
        } else {
            out.push(Tok::Punct(ch));
            i += 1;
        }
    }
    Ok(out)
}

fn is_keyword(word: &str) -> bool {
    matches!(
        word.to_ascii_uppercase().as_str(),
        "SELECT"
            | "DISTINCT"
            | "ALL"
            | "FROM"
            | "WHERE"
            | "GROUP"
            | "BY"
            | "HAVING"
            | "ORDER"
            | "ASC"
            | "DESC"
            | "LIMIT"
            | "OFFSET"
            | "JOIN"
            | "LEFT"
            | "RIGHT"
            | "INNER"
            | "OUTER"
            | "FULL"
            | "CROSS"
            | "ON"
            | "AS"
            | "AND"
            | "OR"
            | "NOT"
            | "IS"
            | "NULL"
            | "IN"
            | "LIKE"
            | "BETWEEN"
            | "UNION"
            | "WITH"
            | "RECURSIVE"
            | "VALUES"
            | "CASE"
            | "WHEN"
            | "THEN"
            | "ELSE"
            | "END"
            | "TRUE"
            | "FALSE"
    )
}

fn is_clause(word: &str) -> bool {
    matches!(word.to_ascii_uppercase().as_str(), "SELECT" | "FROM" | "WHERE" | "GROUP" | "HAVING" | "ORDER" | "LIMIT" | "UNION" | "VALUES" | "WITH")
}

fn is_join_word(word: &str) -> bool {
    matches!(word.to_ascii_uppercase().as_str(), "JOIN" | "LEFT" | "RIGHT" | "INNER" | "OUTER" | "FULL" | "CROSS")
}

/// Formats a SQL text conservatively. Returns `None` when the text cannot be tokenized safely
/// (unterminated quote/comment, unbalanced parentheses); callers then leave the text alone.
/// Comments, literals, quoted identifiers and their case are kept verbatim; formatting the same
/// text twice yields the same string.
pub(crate) fn format_sql(sql: &str) -> Option<String> {
    let tokens = tokenize(sql).ok()?;
    // Balance check.
    let mut depth_check = 0i32;
    for tok in &tokens {
        match tok {
            Tok::Punct('(') => depth_check += 1,
            Tok::Punct(')') => {
                depth_check -= 1;
                if depth_check < 0 {
                    return None;
                }
            }
            _ => {}
        }
    }
    if depth_check != 0 {
        return None;
    }
    let mut out: Vec<String> = Vec::new();
    let mut line = String::new();
    let mut depth = 0usize;
    let mut subquery_stack: Vec<usize> = Vec::new(); // depth at which a subquery opened
    let mut select_depth: Option<usize> = None;
    let mut clause_depth: Option<usize> = None;
    let mut last_kind: Option<Tok> = None;
    let mut pending_keyword: Option<String> = None;
    let mut i = 0usize;
    let flush = |line: &mut String, out: &mut Vec<String>| {
        let trimmed = line.trim_end().to_string();
        if !trimmed.trim().is_empty() {
            out.push(trimmed);
        }
        line.clear();
    };
    let new_line = |line: &mut String, out: &mut Vec<String>, indent: usize| {
        flush(line, out);
        line.push_str(&"  ".repeat(indent));
    };
    // Need lookahead over comments for subquery detection after '('.
    let next_non_comment = |from: usize| -> Option<&Tok> { tokens[from..].iter().find(|t| !matches!(t, Tok::Comment(_))) };
    while i < tokens.len() {
        let tok = tokens[i].clone();
        let tok_kind = tok.clone();
        match tok {
            Tok::Comment(c) => {
                // Comments get their own line at the current indentation and never change tokens.
                new_line(&mut line, &mut out, depth);
                line.push_str(&c);
                flush(&mut line, &mut out);
                last_kind = None;
                i += 1;
                continue;
            }
            Tok::Punct(';') => {
                line.push(';');
                flush(&mut line, &mut out);
                depth = 0;
                subquery_stack.clear();
                select_depth = None;
                clause_depth = None;
                last_kind = None;
                i += 1;
                continue;
            }
            Tok::Punct('(') => {
                let sub = matches!(next_non_comment(i + 1), Some(Tok::Word(w)) if w.eq_ignore_ascii_case("SELECT") || w.eq_ignore_ascii_case("WITH"));
                let prev_word_keyword = matches!(&last_kind, Some(Tok::Word(w)) if is_keyword(w));
                let prev_is_word = matches!(last_kind, Some(Tok::Word(_)) | Some(Tok::Quoted(_)));
                let spaced_before = prev_word_keyword || !prev_is_word;
                if spaced_before && !line.trim().is_empty() && !line.ends_with(' ') {
                    line.push(' ');
                }
                line.push('(');
                depth += 1;
                if sub {
                    subquery_stack.push(depth);
                    new_line(&mut line, &mut out, depth);
                }
                last_kind = Some(Tok::Punct('('));
                i += 1;
                continue;
            }
            Tok::Punct(')') => {
                let closes_sub = subquery_stack.last().copied() == Some(depth);
                if closes_sub {
                    subquery_stack.pop();
                    new_line(&mut line, &mut out, depth.saturating_sub(1));
                }
                line.push(')');
                depth = depth.saturating_sub(1);
                if select_depth.is_some_and(|d| d > depth) {
                    select_depth = None;
                }
                if clause_depth.is_some_and(|d| d > depth) {
                    clause_depth = None;
                }
                last_kind = Some(Tok::Punct(')'));
                i += 1;
                continue;
            }
            Tok::Punct(',') => {
                let in_select_list = select_depth == Some(depth);
                if in_select_list {
                    line.push(',');
                    new_line(&mut line, &mut out, depth + 1);
                } else {
                    line.push_str(", ");
                }
                last_kind = Some(Tok::Punct(','));
                i += 1;
                continue;
            }
            Tok::Punct('.') => {
                line.push('.');
                last_kind = Some(Tok::Punct('.'));
                i += 1;
                continue;
            }
            Tok::Punct(p) if matches!(p, '=' | '<' | '>' | '+' | '-' | '*' | '/' | '%' | '|' | '&' | '^') => {
                if !line.ends_with(' ') && !line.is_empty() {
                    line.push(' ');
                }
                line.push(p);
                line.push(' ');
                last_kind = Some(Tok::Punct(p));
                i += 1;
                continue;
            }
            Tok::Op(op) => {
                if !line.ends_with(' ') && !line.is_empty() {
                    line.push(' ');
                }
                line.push_str(&op);
                line.push(' ');
                last_kind = Some(Tok::Op(op));
                i += 1;
                continue;
            }
            Tok::Punct(p) => {
                line.push(p);
                last_kind = Some(Tok::Punct(p));
                i += 1;
                continue;
            }
            Tok::Word(w) => {
                let upper = w.to_ascii_uppercase();
                let is_join_part = is_join_word(&w);
                let major = is_clause(&w) || is_join_part;
                // `ON` starts a join condition line; `AS` stays inline; `AND`/`OR` stay inline.
                let starts_line = if major {
                    true
                } else if upper == "ON" {
                    depth == clause_depth.unwrap_or(depth).max(depth) || clause_depth.is_some()
                } else {
                    false
                };
                if starts_line {
                    if !line.trim().is_empty() {
                        new_line(&mut line, &mut out, depth);
                    } else {
                        line.clear();
                        line.push_str(&"  ".repeat(depth));
                    }
                    // LEFT/RIGHT/INNER etc. on the same line as JOIN and ON; only JOIN breaks.
                    if is_join_part && upper != "JOIN" {
                        // Part of a join prefix; keep it inline before JOIN.
                        if !line.ends_with(' ') && !line.is_empty() {
                            line.push(' ');
                        }
                        line.push_str(&upper);
                        last_kind = Some(Tok::Word(upper));
                        i += 1;
                        continue;
                    }
                    if upper == "ON" {
                        // ON sits indented under FROM/JOIN.
                        if !line.trim().is_empty() {
                            new_line(&mut line, &mut out, depth + 1);
                        }
                    }
                    if upper == "GROUP" || upper == "ORDER" {
                        pending_keyword = Some(upper.clone());
                    }
                    if upper == "SELECT" {
                        select_depth = Some(depth);
                    }
                    if is_clause(&w) && upper != "SELECT" && upper != "WITH" && upper != "VALUES" && select_depth == Some(depth) {
                        select_depth = None;
                    }
                    if matches!(upper.as_str(), "FROM" | "WHERE" | "GROUP" | "HAVING" | "ORDER" | "LIMIT" | "JOIN") {
                        clause_depth = Some(depth);
                    }
                    line.push_str(&upper);
                    last_kind = Some(Tok::Word(upper));
                    i += 1;
                    continue;
                }
                let word = if is_keyword(&w) { upper.clone() } else { w };
                if pending_keyword.is_some() {
                    if !line.ends_with(' ') {
                        line.push(' ');
                    }
                    line.push_str(&word);
                    if word.eq_ignore_ascii_case("BY") {
                        pending_keyword = None;
                    }
                    last_kind = Some(Tok::Word(word));
                    i += 1;
                    continue;
                }
                // Spacing between adjacent words/values/punctuation.
                let needs_space = match &last_kind {
                    None => false,
                    Some(Tok::Punct('(')) => false,
                    Some(Tok::Punct('.')) => false,
                    Some(Tok::Punct(p))
                        if !matches!(p, ')') && !matches!(p, '=' | '<' | '>' | '+' | '-' | '*' | '/' | '~' | '%' | '|' | '&' | '^') =>
                    {
                        false
                    }
                    _ => !line.is_empty() && !line.ends_with(' '),
                };
                if needs_space {
                    line.push(' ');
                }
                line.push_str(&word);
                last_kind = Some(Tok::Word(word));
                i += 1;
                continue;
            }
            Tok::Quoted(q) | Tok::Literal(q) | Tok::Number(q) => {
                let needs_space = match &last_kind {
                    None => false,
                    Some(Tok::Punct('(')) | Some(Tok::Punct('.')) => false,
                    Some(Tok::Punct(p))
                        if !matches!(p, ')') && !matches!(p, '=' | '<' | '>' | '+' | '-' | '*' | '/' | '~' | '%' | '|' | '&' | '^') =>
                    {
                        false
                    }
                    _ => !line.is_empty() && !line.ends_with(' '),
                };
                if needs_space {
                    line.push(' ');
                }
                line.push_str(&q);
                last_kind = Some(match tok_kind {
                    Tok::Quoted(x) => Tok::Quoted(x),
                    Tok::Literal(x) => Tok::Literal(x),
                    _ => Tok::Number(q),
                });
                i += 1;
                continue;
            }
        }
    }
    flush(&mut line, &mut out);
    // Trim trailing whitespace on every line for idempotence.
    let text = out.iter().map(|l| l.trim_end()).collect::<Vec<_>>().join("\n");
    Some(text)
}

// ---------------------------------------------------------------------------------- completion

/// One completion candidate: what the list shows, the text inserted at the caret and a detail
/// (table/column origin, or "keyword"/"function").
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Candidate {
    pub label: String,
    pub insert: String,
    pub detail: String,
    pub rank: u8,
}

/// A snapshot of the workbook's tables as the completion popup needs them: real table names and
/// columns from `data.sqlTables` (plus optional sampled types).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct TableBrief {
    pub name: String,
    pub columns: Vec<(String, Option<String>)>,
}

/// A table or column name as SQL quotes it: bare when a plain keyword-free ASCII identifier,
/// double-quoted (embedded quotes doubled) otherwise. The same rule the engine uses.
pub(crate) fn quoted_identifier(name: &str) -> String {
    quote_ident(name)
}

fn quote_ident(name: &str) -> String {
    let plain = !name.is_empty()
        && name.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        && !is_keyword(name);
    if plain { name.to_string() } else { format!("\"{}\"", name.replace('"', "\"\"")) }
}

/// The word/quote context just before `end` (char index) when the caret sits in code (not inside a
/// string, comment or quoted identifier). Returns the state at the caret.
fn code_state_at(chars: &[char], end: usize) -> Option<ScanState> {
    let mut state = ScanState::Normal;
    let mut i = 0usize;
    let n = end.min(chars.len());
    while i < n {
        let ch = chars[i];
        match state {
            ScanState::LineComment => {
                if ch == '\n' {
                    state = ScanState::Normal;
                }
                i += 1;
            }
            ScanState::BlockComment(level) => {
                if ch == '*' && chars.get(i + 1) == Some(&'/') {
                    state = if level <= 1 { ScanState::Normal } else { ScanState::BlockComment(level - 1) };
                    i += 2;
                } else if ch == '/' && chars.get(i + 1) == Some(&'*') {
                    state = ScanState::BlockComment(level + 1);
                    i += 2;
                } else {
                    i += 1;
                }
            }
            ScanState::Dollar(tag_len) => {
                if ch == '$' {
                    let mut k = i + 1;
                    while k < n && (chars[k].is_alphanumeric() || chars[k] == '_') {
                        k += 1;
                    }
                    if k < n && chars[k] == '$' && k + 1 - i == tag_len {
                        state = ScanState::Normal;
                        i = k + 1;
                        continue;
                    }
                }
                i += 1;
            }
            ScanState::SingleQuote => {
                if ch == '\'' {
                    if chars.get(i + 1) == Some(&'\'') {
                        i += 2;
                    } else {
                        state = ScanState::Normal;
                        i += 1;
                    }
                } else {
                    i += 1;
                }
            }
            ScanState::DoubleQuote => {
                if ch == '"' {
                    if chars.get(i + 1) == Some(&'"') {
                        i += 2;
                    } else {
                        state = ScanState::Normal;
                        i += 1;
                    }
                } else {
                    i += 1;
                }
            }
            ScanState::Normal => {
                if ch == '-' && chars.get(i + 1) == Some(&'-') {
                    state = ScanState::LineComment;
                    i += 2;
                } else if ch == '/' && chars.get(i + 1) == Some(&'*') {
                    state = ScanState::BlockComment(1);
                    i += 2;
                } else if ch == '\'' {
                    state = ScanState::SingleQuote;
                    i += 1;
                } else if ch == '"' {
                    state = ScanState::DoubleQuote;
                    i += 1;
                } else if ch == '$' {
                    let mut k = i + 1;
                    while k < n && (chars[k].is_alphanumeric() || chars[k] == '_') {
                        k += 1;
                    }
                    if k < n && chars[k] == '$' {
                        state = ScanState::Dollar(k + 1 - i);
                        i = k + 1;
                    } else {
                        i += 1;
                    }
                } else {
                    i += 1;
                }
            }
        }
    }
    match state {
        ScanState::Normal => Some(ScanState::Normal),
        ScanState::DoubleQuote => Some(ScanState::DoubleQuote),
        other => Some(other),
    }
}

/// The identifier or prefix immediately before `end`, with its start index.
fn word_before(chars: &[char], end: usize) -> (usize, String) {
    let mut s = end.min(chars.len());
    while s > 0 && (is_word_char(chars[s - 1]) || chars[s - 1] == '$') {
        s -= 1;
    }
    (s, chars[s..end.min(chars.len())].iter().collect())
}

/// Table names and aliases a query reads, for expression completion and `alias.` fields. This is
/// deliberately modest: `FROM`/`JOIN` followed by an identifier or quoted identifier, then an
/// optional `AS` alias or bare alias, still belongs to the same query.
fn aliases_in_query(sql: &str) -> Vec<(String, String)> {
    let Ok(tokens) = tokenize(sql) else { return Vec::new() };
    let mut out: Vec<(String, String)> = Vec::new();
    let mut i = 0usize;
    let mut expect_table = false;
    while i < tokens.len() {
        match &tokens[i] {
            Tok::Word(w) if w.eq_ignore_ascii_case("FROM") || w.eq_ignore_ascii_case("JOIN") => {
                expect_table = true;
                i += 1;
            }
            Tok::Word(w) if expect_table => {
                let table = w.clone();
                let mut alias = w.clone();
                let mut j = i + 1;
                if matches!(tokens.get(j), Some(Tok::Word(a)) if a.eq_ignore_ascii_case("AS")) {
                    j += 1;
                }
                if let Some(Tok::Word(a)) = tokens.get(j)
                    && !is_keyword(a)
                    && !matches!(
                        a.to_ascii_uppercase().as_str(),
                        "ON" | "WHERE" | "JOIN" | "LEFT" | "RIGHT" | "INNER" | "OUTER" | "FULL" | "CROSS" | "GROUP" | "ORDER" | "LIMIT"
                    )
                {
                    alias = a.clone();
                }
                out.push((table, alias));
                expect_table = false;
                i += 1;
            }
            Tok::Quoted(q) if expect_table => {
                let table = q.trim_matches('"').replace("\"\"", "\"");
                let mut alias = table.clone();
                let mut j = i + 1;
                if matches!(tokens.get(j), Some(Tok::Word(a)) if a.eq_ignore_ascii_case("AS")) {
                    j += 1;
                }
                if let Some(Tok::Word(a)) = tokens.get(j)
                    && !is_keyword(a)
                    && !matches!(
                        a.to_ascii_uppercase().as_str(),
                        "ON" | "WHERE" | "JOIN" | "LEFT" | "RIGHT" | "INNER" | "OUTER" | "FULL" | "CROSS" | "GROUP" | "ORDER" | "LIMIT"
                    )
                {
                    alias = a.clone();
                }
                out.push((table, alias));
                expect_table = false;
                i += 1;
            }
            Tok::Punct(',') if expect_table => {
                // More tables in the same FROM list: keep expecting a table.
                i += 1;
            }
            _ => {
                expect_table = false;
                i += 1;
            }
        }
    }
    out
}

/// Completes at `cursor` (char index) from the real workbook tables, keywords and common
/// functions. Returns the character range the chosen insertion replaces and the ranked list.
pub(crate) fn completions(sql: &str, cursor: usize, tables: &[TableBrief]) -> (usize, Vec<Candidate>) {
    let chars: Vec<char> = sql.chars().collect();
    let cursor = cursor.min(chars.len());
    match code_state_at(&chars, cursor) {
        Some(ScanState::Normal) => {}
        _ => return (cursor, Vec::new()),
    }
    let (word_start, prefix) = word_before(&chars, cursor);
    // Qualified name `alias.` before the word.
    let mut qualifier: Option<String> = None;
    if word_start > 0 && chars.get(word_start - 1) == Some(&'.') {
        let dot = word_start - 1;
        let (q_start, qword) = word_before(&chars, dot);
        if qword.is_empty() {
            // Quoted identifier before the dot: read `"Name"` backwards roughly.
            if dot > 0 && chars[dot - 1] == '"' {
                let mut k = dot - 1;
                while k > 0 && chars[k - 1] != '"' {
                    k -= 1;
                }
                let q: String = chars[k.saturating_sub(1)..dot - 1].iter().collect();
                qualifier = Some((k, q)).map(|(_, q)| q);
            }
        } else if q_start <= dot {
            qualifier = Some(qword);
        }
    }
    let lower_prefix = prefix.to_ascii_lowercase();
    let matches_prefix = |name: &str| name.to_ascii_lowercase().starts_with(&lower_prefix);
    let mut out: Vec<Candidate> = Vec::new();
    if let Some(q) = qualifier {
        let aliases = aliases_in_query(sql);
        let table_name = aliases.iter().find(|(t, a)| a.eq_ignore_ascii_case(&q) || t.eq_ignore_ascii_case(&q)).map(|(t, _)| t.clone());
        let Some(table_name) = table_name.or_else(|| tables.iter().find(|t| t.name.eq_ignore_ascii_case(&q)).map(|t| t.name.clone())) else {
            return (word_start, Vec::new());
        };
        if let Some(table) = tables.iter().find(|t| t.name.eq_ignore_ascii_case(&table_name)) {
            let mut rank = 0u8;
            for (col, ty) in &table.columns {
                if matches_prefix(col) {
                    let detail = match ty {
                        Some(t) if !t.is_empty() => format!("{} · {}", table.name, t),
                        _ => table.name.clone(),
                    };
                    out.push(Candidate { label: col.clone(), insert: quote_ident(col), detail, rank });
                    rank = rank.saturating_add(1);
                }
            }
        }
        out.sort_by_key(|a| a.rank);
        out.truncate(80);
        return (word_start, out);
    }
    // Clause context: look at the last top-level keyword before the prefix, but take the
    // query's aliases from the whole statement (a SELECT-list caret is typed before FROM).
    let before: String = chars[..word_start].iter().collect();
    let aliases = aliases_in_query(sql);
    let expression_tables: Vec<String> = {
        let mut v: Vec<String> = aliases.iter().map(|(t, _)| t.clone()).collect();
        if v.is_empty() {
            v = tables.iter().map(|t| t.name.clone()).collect();
        }
        v
    };
    let last_clause = last_keyword(&before);
    let from_position = matches!(last_clause.as_deref(), Some("FROM") | Some("JOIN") | Some(","));
    if from_position && !matches!(last_clause.as_deref(), Some(",")) {
        let mut rank = 0u8;
        for table in tables {
            if matches_prefix(&table.name) {
                out.push(Candidate { label: table.name.clone(), insert: quote_ident(&table.name), detail: "table".into(), rank });
                rank = rank.saturating_add(1);
            }
        }
        if out.is_empty() || lower_prefix.is_empty() {
            for kw in ["SELECT", "FROM", "WHERE", "GROUP BY", "ORDER BY", "LIMIT", "JOIN"] {
                if matches_prefix(kw) {
                    out.push(Candidate { label: kw.into(), insert: kw.into(), detail: "keyword".into(), rank: 50 });
                }
            }
        }
        return (word_start, out);
    }
    let mut rank = 0u8;
    // Count matching columns across the query's tables: a name that exists in more than one
    // source is offered once per source with its qualifier, so choosing one is never a guess.
    let mut counts: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
    for tname in &expression_tables {
        if let Some(table) = tables.iter().find(|t| t.name.eq_ignore_ascii_case(tname)) {
            for (col, _) in &table.columns {
                if matches_prefix(col) {
                    *counts.entry(col.to_ascii_lowercase()).or_insert(0) += 1;
                }
            }
        }
    }
    for tname in &expression_tables {
        if let Some(table) = tables.iter().find(|t| t.name.eq_ignore_ascii_case(tname)) {
            let alias = aliases.iter().find(|(t, _)| t.eq_ignore_ascii_case(tname)).map(|(_, a)| a.clone()).unwrap_or_else(|| table.name.clone());
            for (col, ty) in &table.columns {
                if matches_prefix(col) {
                    let detail = match ty {
                        Some(t) if !t.is_empty() => format!("{} · {}", table.name, t),
                        _ => table.name.clone(),
                    };
                    let duplicate = counts.get(&col.to_ascii_lowercase()).copied().unwrap_or(0) > 1;
                    let (label, insert) = if duplicate {
                        (format!("{alias}.{col}"), format!("{}.{}", quote_ident(&alias), quote_ident(col)))
                    } else {
                        (col.clone(), quote_ident(col))
                    };
                    if !out.iter().any(|c| c.label.eq_ignore_ascii_case(&label)) {
                        out.push(Candidate { label, insert, detail, rank });
                        rank = rank.saturating_add(1);
                    }
                }
            }
        }
    }
    for kw in [
        "SELECT",
        "FROM",
        "WHERE",
        "GROUP BY",
        "HAVING",
        "ORDER BY",
        "LIMIT",
        "OFFSET",
        "JOIN",
        "LEFT JOIN",
        "INNER JOIN",
        "AS",
        "AND",
        "OR",
        "NOT",
        "NULL",
        "IS NULL",
        "DISTINCT",
        "UNION ALL",
        "SUM",
        "COUNT",
        "AVG",
        "MIN",
        "MAX",
        "COALESCE",
        "ROUND",
        "CAST",
    ] {
        if matches_prefix(kw) && !out.iter().any(|c| c.label.eq_ignore_ascii_case(kw)) {
            let detail = if kw.chars().all(|c| c.is_ascii_uppercase() || c == ' ')
                && !matches!(kw, "SUM" | "COUNT" | "AVG" | "MIN" | "MAX" | "COALESCE" | "ROUND" | "CAST")
            {
                "keyword"
            } else {
                "function"
            };
            out.push(Candidate { label: kw.into(), insert: kw.into(), detail: detail.into(), rank: 100 });
        }
    }
    out.sort_by(|a, b| a.rank.cmp(&b.rank).then_with(|| a.label.cmp(&b.label)));
    out.truncate(100);
    (word_start, out)
}

/// The last clause keyword at or before the end of `before`, outside strings and comments.
fn last_keyword(before: &str) -> Option<String> {
    let tokens = tokenize(before).ok()?;
    let mut last: Option<String> = None;
    let mut depth = 0usize;
    for tok in tokens {
        match tok {
            Tok::Punct('(') => depth += 1,
            Tok::Punct(')') => depth = depth.saturating_sub(1),
            Tok::Word(w) => {
                if depth == 0 || matches!(w.to_ascii_uppercase().as_str(), "JOIN" | "FROM" | "WHERE") {
                    let u = w.to_ascii_uppercase();
                    if matches!(
                        u.as_str(),
                        "SELECT" | "FROM" | "WHERE" | "JOIN" | "ON" | "GROUP" | "ORDER" | "HAVING" | "LIMIT" | "SET" | "VALUES" | "WITH" | "UNION"
                    ) {
                        last = Some(u);
                    }
                }
            }
            Tok::Punct(',') if depth == 0 => last = Some(",".into()),
            Tok::Punct(',') => {}
            _ => {}
        }
    }
    last
}

/// Applies a completion's insertion to the text, replacing `start..cursor`.
pub(crate) fn apply_completion(sql: &str, start: usize, cursor: usize, insert: &str) -> String {
    let chars: Vec<char> = sql.chars().collect();
    let start = start.min(chars.len());
    let end = cursor.min(chars.len());
    let mut out = String::new();
    out.extend(chars[..start].iter());
    out.push_str(insert);
    out.extend(chars[end..].iter());
    out
}

/// Tables from the `data.sqlTables` answer, keeping the columns and (when present) the sampled
/// type text.
pub(crate) fn tables_from_json(table_answer: &serde_json::Value) -> Vec<TableBrief> {
    let Some(items) = table_answer.get("tables").and_then(serde_json::Value::as_array) else { return Vec::new() };
    items
        .iter()
        .filter_map(|t| {
            if t.get("state").and_then(serde_json::Value::as_str) != Some("ready") {
                return None;
            }
            let name = t.get("name").and_then(serde_json::Value::as_str)?.to_string();
            let types: Vec<String> = t
                .get("types")
                .and_then(serde_json::Value::as_array)
                .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
                .unwrap_or_default();
            let columns = t
                .get("columns")
                .and_then(serde_json::Value::as_array)
                .map(|a| {
                    a.iter()
                        .enumerate()
                        .filter_map(|(i, c)| c.as_str().map(|s| (s.to_string(), types.get(i).filter(|ty| ty.as_str() != "empty").cloned())))
                        .collect()
                })
                .unwrap_or_default();
            Some(TableBrief { name, columns })
        })
        .collect()
}

/// A syntax class for the editor's highlighter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HighlightKind {
    Keyword,
    Literal,
    Comment,
    Quoted,
    Number,
}

/// Character ranges for syntax highlighting; unterminated input still highlights as far as it got.
pub(crate) fn highlight_spans(sql: &str) -> Vec<(usize, usize, HighlightKind)> {
    let chars: Vec<char> = sql.chars().collect();
    let mut out = Vec::new();
    let n = chars.len();
    let mut i = 0usize;
    while i < n {
        let ch = chars[i];
        if ch == '-' && chars.get(i + 1) == Some(&'-') {
            let start = i;
            while i < n && chars[i] != '\n' {
                i += 1;
            }
            out.push((start, i, HighlightKind::Comment));
        } else if ch == '/' && chars.get(i + 1) == Some(&'*') {
            let start = i;
            i += 2;
            let mut level = 1usize;
            while i < n && level > 0 {
                if chars[i] == '/' && chars.get(i + 1) == Some(&'*') {
                    level += 1;
                    i += 2;
                } else if chars[i] == '*' && chars.get(i + 1) == Some(&'/') {
                    level -= 1;
                    i += 2;
                } else {
                    i += 1;
                }
            }
            out.push((start, i, HighlightKind::Comment));
        } else if ch == '\'' {
            let start = i;
            i += 1;
            while i < n {
                if chars[i] == '\'' {
                    if chars.get(i + 1) == Some(&'\'') {
                        i += 2;
                    } else {
                        i += 1;
                        break;
                    }
                } else {
                    i += 1;
                }
            }
            out.push((start, i, HighlightKind::Literal));
        } else if ch == '"' {
            let start = i;
            i += 1;
            while i < n {
                if chars[i] == '"' {
                    if chars.get(i + 1) == Some(&'"') {
                        i += 2;
                    } else {
                        i += 1;
                        break;
                    }
                } else {
                    i += 1;
                }
            }
            out.push((start, i, HighlightKind::Quoted));
        } else if ch == '$' {
            let start = i;
            let mut j = i + 1;
            while j < n && is_word_char(chars[j]) {
                j += 1;
            }
            if j < n && chars[j] == '$' {
                let tag: Vec<char> = chars[start..=j].to_vec();
                let mut k = j + 1;
                let mut end = n;
                while k + tag.len() <= n {
                    if chars[k..k + tag.len()] == tag[..] {
                        end = k + tag.len();
                        break;
                    }
                    k += 1;
                }
                out.push((start, end, HighlightKind::Literal));
                i = end;
            } else {
                i += 1;
            }
        } else if is_word_char(ch) && !ch.is_numeric() {
            let start = i;
            while i < n && is_word_char(chars[i]) {
                i += 1;
            }
            let word: String = chars[start..i].iter().collect();
            if is_keyword(&word) {
                out.push((start, i, HighlightKind::Keyword));
            }
        } else if ch.is_numeric() {
            let start = i;
            while i < n && (is_word_char(chars[i]) || chars[i] == '.') {
                i += 1;
            }
            out.push((start, i, HighlightKind::Number));
        } else {
            i += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statement_spans_ignore_semicolons_in_strings_and_comments() {
        let sql = "SELECT 'A;B' AS \"说明\"; -- 这里的 ; 不是下一句\n/* 第二条 ; */ SELECT \"城市\",\n       \"不存在\" FROM \"订单\";";
        let spans = scan(sql).unwrap();
        assert_eq!(spans.len(), 2, "{spans:?}");
        let first = text_of(sql, RunChoice { start: spans[0].0, end: spans[0].1 });
        assert_eq!(first, "SELECT 'A;B' AS \"说明\";");
        let second = text_of(sql, RunChoice { start: spans[1].0, end: spans[1].1 });
        assert!(second.starts_with("SELECT \"城市\""), "{second}");
        assert!(second.ends_with("FROM \"订单\";"), "{second}");
    }

    #[test]
    fn choosing_runs_the_selection_or_the_statement_at_the_cursor() {
        let sql = "SELECT 1; -- note ;\nSELECT '二;三' FROM t; SELECT 4";
        let spans = scan(sql).unwrap();
        assert_eq!(spans.len(), 3);
        // Cursor in the second statement runs only the second statement, including its quoted ;.
        let cursor = sql.chars().position(|c| c == '二').unwrap();
        let c = choose_statement(sql, None, cursor).unwrap();
        assert_eq!(text_of(sql, c), "SELECT '二;三' FROM t;");
        // End-of-text whitespace after the last statement runs the last statement.
        let c = choose_statement(sql, None, sql.chars().count()).unwrap();
        assert_eq!(text_of(sql, c), "SELECT 4");
        // A selection inside one statement runs exactly the selection trimmed.
        let s = sql.chars().position(|c| c == '二').unwrap();
        let c = choose_statement(sql, Some((s, s + 1)), cursor).unwrap();
        assert_eq!(text_of(sql, c), "二");
        // A selection spanning two statements is refused.
        let s2 = sql.chars().position(|c| c == '1').unwrap();
        let e2 = sql.chars().position(|c| c == '4').unwrap();
        assert_eq!(choose_statement(sql, Some((s2, e2)), 0), Err(RunChoiceError::SelectionMulti));
        // A whitespace/comment-only selection is refused.
        let comment_at = sql.chars().position(|c| c == '-').unwrap();
        assert_eq!(choose_statement(sql, Some((comment_at, comment_at + 4)), 0), Err(RunChoiceError::SelectionBlank));
        // A single statement runs whole even with the cursor in trailing space.
        assert_eq!(text_of("  SELECT 1  ", choose_statement("  SELECT 1  ", None, 0).unwrap()), "SELECT 1");
        // Only comments hold no statement.
        assert_eq!(choose_statement("-- just a note\n/* still */", None, 2), Err(RunChoiceError::Empty));
    }

    #[test]
    fn formatting_is_stable_and_keeps_literals_identifiers_and_comments() {
        let sql = "select \"城市\",\"金额\",'A;B' as \"说明\" from \"订单\" where \"状态\"='已付' order by \"金额\" desc -- 保留\n";
        let once = format_sql(sql).expect("formats");
        assert!(once.contains("SELECT \"城市\",\n  \"金额\",\n  'A;B' AS \"说明\""), "{once}");
        assert!(once.contains("FROM \"订单\""), "{once}");
        assert!(once.contains("WHERE \"状态\" = '已付'"), "{once}");
        assert!(once.contains("-- 保留"), "{once}");
        let twice = format_sql(&once).expect("formats again");
        assert_eq!(once, twice, "formatting twice is the same text");

        // Subqueries and CTEs keep their structure and stay idempotent.
        let sql = "with x as (select 1 as a) select a from x join y on x.a=y.a";
        let once = format_sql(sql).unwrap();
        let twice = format_sql(&once).unwrap();
        assert_eq!(once, twice, "{once}");
        assert!(once.contains("WITH x AS ("), "{once}");
        assert!(once.contains("SELECT a"), "{once}");
        assert_eq!(
            format_sql("select * from t where a>=1 and b!=2 and c<=3").as_deref(),
            Some("SELECT *\nFROM t\nWHERE a >= 1 AND b != 2 AND c <= 3"),
            "operators stay intact"
        );
        // Unterminated strings or unbalanced parentheses are left alone.
        assert!(format_sql("SELECT 'oops").is_none());
        assert!(format_sql("SELECT (1").is_none());
    }

    #[test]
    fn completion_offers_real_tables_columns_and_keywords() {
        let tables = vec![
            TableBrief { name: "订单".into(), columns: vec![("城市".into(), Some("VARCHAR".into())), ("金额".into(), Some("BIGINT".into()))] },
            TableBrief { name: "My Data".into(), columns: vec![("colA".into(), None)] },
        ];
        // FROM position offers tables, quoted when needed.
        let sql = "SELECT * FROM ";
        let (start, list) = completions(sql, sql.chars().count(), &tables);
        assert_eq!(start, sql.chars().count());
        assert!(list.iter().any(|c| c.label == "订单" && c.insert == "\"订单\""), "{list:?}");
        assert!(list.iter().any(|c| c.label == "My Data" && c.insert == "\"My Data\""), "{list:?}");
        // Expression position offers columns from the query's tables; prefix filters.
        let sql = "SELECT 金 FROM \"订单\"";
        let cursor = sql.chars().position(|c| c == ' ').unwrap() + 1 + 1;
        let (start, list) = completions(sql, cursor, &tables);
        assert_eq!(start, cursor - 1);
        assert_eq!(list.first().map(|c| c.label.as_str()), Some("金额"), "{list:?}");
        // Qualified alias lists only that alias's fields; unknown alias offers nothing.
        let sql = "SELECT o. FROM \"订单\" AS o";
        let cursor = sql.chars().position(|c| c == '.').unwrap() + 1;
        let (_, list) = completions(sql, cursor, &tables);
        assert_eq!(list.iter().map(|c| c.label.as_str()).collect::<Vec<_>>(), vec!["城市", "金额"], "{list:?}");
        let sql = "SELECT p. FROM \"订单\" AS o";
        let cursor = sql.chars().position(|c| c == '.').unwrap() + 1;
        assert!(completions(sql, cursor, &tables).1.is_empty());
        // No popup inside strings or comments.
        let sql = "SELECT '订单";
        assert!(completions(sql, sql.chars().count(), &tables).1.is_empty());
        let sql = "-- 订单";
        assert!(completions(sql, sql.chars().count(), &tables).1.is_empty());
    }

    #[test]
    fn multi_table_columns_get_their_table_qualifier_and_types_show() {
        let tables = vec![
            TableBrief { name: "订单".into(), columns: vec![("订单号".into(), Some("text".into())), ("金额".into(), Some("number".into()))] },
            TableBrief { name: "回款".into(), columns: vec![("订单号".into(), Some("text".into())), ("实收".into(), Some("number".into()))] },
        ];
        let sql = "SELECT 订单号 FROM \"订单\" AS o JOIN \"回款\" AS p ON p.\"订单号\" = o.\"订单号\"";
        let cursor = sql.chars().position(|c| c == '号').unwrap() + 1;
        let (_, list) = completions(sql, cursor, &tables);
        let labels: Vec<&str> = list.iter().map(|c| c.label.as_str()).collect();
        assert!(labels.contains(&"o.订单号"), "{list:?}");
        assert!(labels.contains(&"p.订单号"), "{list:?}");
        let o = list.iter().find(|c| c.label == "o.订单号").unwrap();
        assert_eq!(o.insert, "o.\"订单号\"");
        assert!(o.detail.contains("text"), "{o:?}");
        // A column only in one table is still offered bare.
        let sql = "SELECT 实 FROM \"订单\" AS o JOIN \"回款\" AS p ON p.\"订单号\" = o.\"订单号\"";
        let cursor = sql.chars().position(|c| c == '实').unwrap() + 1;
        let (_, list) = completions(sql, cursor, &tables);
        assert_eq!(list.first().map(|c| (c.label.as_str(), c.insert.as_str())), Some(("实收", "\"实收\"")), "{list:?}");
    }

    #[test]
    fn table_briefs_carry_sampled_types_from_the_table_listing() {
        let listing = serde_json::json!({"tables": [
            {"name": "T", "state": "ready", "columns": ["a", "b", "c"], "types": ["number", "text", "empty"], "typesSampled": true},
            {"name": "看板", "state": "tooLarge"}
        ]});
        let briefs = tables_from_json(&listing);
        assert_eq!(briefs.len(), 1);
        assert_eq!(briefs[0].name, "T");
        assert_eq!(
            briefs[0].columns,
            vec![("a".to_string(), Some("number".to_string())), ("b".to_string(), Some("text".to_string())), ("c".to_string(), None),]
        );
        assert_eq!(quoted_identifier("My Data"), "\"My Data\"");
        assert_eq!(quoted_identifier("订单"), "\"订单\"");
        assert_eq!(quoted_identifier("plain"), "plain");
    }

    #[test]
    fn applying_a_completion_replaces_only_the_prefix_and_keeps_the_rest() {
        let sql = "SELECT 金 FROM \"订单\"";
        let start = 7;
        let cursor = 8;
        let out = apply_completion(sql, start, cursor, "\"金额\"");
        assert_eq!(out, "SELECT \"金额\" FROM \"订单\"");
    }

    #[test]
    fn new_editor_messages_have_chinese_translations() {
        for key in [
            "There is no SQL to run.",
            "The selection contains no SQL statement.",
            "The selection covers more than one statement; select one statement to run.",
            "There is no complete statement at the cursor.",
            "The SQL has an unterminated string, quote or comment.",
        ] {
            assert_ne!(Language::Zh.tr(key), key, "{key}");
        }
    }
}
