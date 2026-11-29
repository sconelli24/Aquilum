use crate::search::wiki::target::split;

/// A Markdown-backed Kanban board (`## Column`, `- [ ] Card`, indented `- [ ] Subtask`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KanbanBoard {
    pub preamble: String,
    pub columns: Vec<Column>,
    pub epilogue: String,
    pub line_ending: &'static str,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Column {
    pub title: String,
    pub cards: Vec<Card>,
    pub trailing_raw: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Card {
    pub title: String,
    pub done: bool,
    pub subtasks: Vec<Subtask>,
    pub extra_lines: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Subtask {
    pub title: String,
    pub done: bool,
    pub indent: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InlineSpan {
    Text(String),
    WikiLink { target: String, display: String },
    Tag(String),
}

impl Default for KanbanBoard {
    fn default() -> Self {
        Self {
            preamble: String::new(),
            columns: Vec::new(),
            epilogue: String::new(),
            line_ending: "\n",
        }
    }
}

impl Card {
    pub fn new(title: String) -> Self {
        Self {
            title,
            done: false,
            subtasks: Vec::new(),
            extra_lines: Vec::new(),
        }
    }

    pub fn subtask_counts(&self) -> (usize, usize) {
        let done = self.subtasks.iter().filter(|s| s.done).count();
        (done, self.subtasks.len())
    }

    pub fn matches_filter(&self, query: &str, hide_completed: bool) -> bool {
        if hide_completed && self.done {
            return false;
        }
        let query = query.trim();
        if query.is_empty() {
            return true;
        }
        let title_lower = self.title.to_lowercase();
        let sub_lowers: Vec<String> = self.subtasks.iter().map(|s| s.title.to_lowercase()).collect();
        query.split_whitespace().all(|token| {
            let needle = token.to_lowercase();
            title_lower.contains(&needle) || sub_lowers.iter().any(|s| s.contains(&needle))
        })
    }
}

impl KanbanBoard {
    /// Generates starter Markdown for a new Kanban board note.
    pub fn starter(columns: &[&str]) -> String {
        let mut out = String::from("---\ntype: kanban\n---\n\n");
        for (index, title) in columns.iter().enumerate() {
            if index > 0 {
                out.push('\n');
            }
            out.push_str("## ");
            out.push_str(title.trim());
            out.push('\n');
        }
        out
    }

    pub fn total_cards(&self) -> usize {
        self.columns.iter().map(|c| c.cards.len()).sum()
    }

    pub fn done_cards(&self) -> usize {
        self.columns
            .iter()
            .flat_map(|c| c.cards.iter())
            .filter(|card| card.done)
            .count()
    }

    pub fn add_column(&mut self, title: String) -> usize {
        let title = title.trim().to_owned();
        self.columns.push(Column {
            title,
            cards: Vec::new(),
            trailing_raw: Vec::new(),
        });
        self.columns.len() - 1
    }

    pub fn rename_column(&mut self, col: usize, title: String) -> bool {
        let Some(column) = self.columns.get_mut(col) else {
            return false;
        };
        let title = title.trim().to_owned();
        if title.is_empty() || column.title == title {
            return false;
        }
        let prev = std::mem::replace(&mut column.title, title.clone());
        let mut done = self.done_columns();
        let mut updated = false;
        for entry in &mut done {
            if entry.eq_ignore_ascii_case(&prev) {
                *entry = title.clone();
                updated = true;
            }
        }
        if updated {
            self.set_done_columns(&done);
        }
        true
    }

    pub fn delete_column(&mut self, col: usize) -> bool {
        if col >= self.columns.len() {
            return false;
        }
        let removed = self.columns.remove(col);
        let mut done = self.done_columns();
        let before = done.len();
        done.retain(|name| !name.eq_ignore_ascii_case(&removed.title));
        if done.len() != before {
            self.set_done_columns(&done);
        }
        true
    }

    pub fn move_column(&mut self, from: usize, to: usize) -> bool {
        if from >= self.columns.len() || to >= self.columns.len() || from == to {
            return false;
        }
        let col = self.columns.remove(from);
        self.columns.insert(to, col);
        true
    }

    pub fn add_card(&mut self, col: usize, title: String) -> Option<usize> {
        let column = self.columns.get_mut(col)?;
        let title = title.trim().to_owned();
        if title.is_empty() {
            return None;
        }
        column.cards.push(Card::new(title));
        Some(column.cards.len() - 1)
    }

    pub fn edit_card(&mut self, col: usize, card: usize, title: String) -> bool {
        let Some(item) = self.columns.get_mut(col).and_then(|c| c.cards.get_mut(card)) else {
            return false;
        };
        let title = title.trim().to_owned();
        if title.is_empty() || item.title == title {
            return false;
        }
        item.title = title;
        true
    }

    pub fn toggle_card(&mut self, col: usize, card: usize) -> bool {
        let Some(item) = self.columns.get_mut(col).and_then(|c| c.cards.get_mut(card)) else {
            return false;
        };
        item.done = !item.done;
        true
    }

    pub fn delete_card(&mut self, col: usize, card: usize) -> bool {
        let Some(column) = self.columns.get_mut(col) else {
            return false;
        };
        if card >= column.cards.len() {
            return false;
        }
        column.cards.remove(card);
        true
    }

    pub fn move_card(&mut self, from_col: usize, from_idx: usize, to_col: usize, to_idx: usize) -> bool {
        if from_col >= self.columns.len() || to_col >= self.columns.len() {
            return false;
        }
        if from_idx >= self.columns[from_col].cards.len() {
            return false;
        }
        let target_len = if from_col == to_col {
            self.columns[to_col].cards.len().saturating_sub(1)
        } else {
            self.columns[to_col].cards.len()
        };
        let dest = to_idx.min(target_len);
        if from_col == to_col && from_idx == dest {
            return false;
        }
        let card = self.columns[from_col].cards.remove(from_idx);
        self.columns[to_col].cards.insert(dest, card);
        true
    }

    pub fn move_card_auto_done(&mut self, from_col: usize, from_idx: usize, to_col: usize, to_idx: usize) -> bool {
        if !self.move_card(from_col, from_idx, to_col, to_idx) {
            return false;
        }
        if from_col != to_col && self.is_done_column(to_col) {
            let len = self.columns[to_col].cards.len();
            if len > 0 {
                let dest = to_idx.min(len - 1);
                self.columns[to_col].cards[dest].done = true;
            }
        }
        true
    }

    pub fn done_columns(&self) -> Vec<String> {
        let mut lines = self.preamble.lines();
        if !lines.next().is_some_and(|l| l.trim_end_matches([' ', '\t']) == "---") {
            return Vec::new();
        }
        for line in lines {
            let trimmed = line.trim_end_matches([' ', '\t']);
            if trimmed == "---" || trimmed == "..." {
                break;
            }
            if let Some((key, value)) = line.split_once(':') {
                if key.trim().eq_ignore_ascii_case("kanban_done") {
                    return value
                        .split(',')
                        .map(|s| s.trim().to_owned())
                        .filter(|s| !s.is_empty())
                        .collect();
                }
            }
        }
        Vec::new()
    }

    pub fn is_done_column(&self, col: usize) -> bool {
        let Some(column) = self.columns.get(col) else {
            return false;
        };
        let target = column.title.trim();
        self.done_columns()
            .iter()
            .any(|name| name.eq_ignore_ascii_case(target))
    }

    pub fn toggle_done_column(&mut self, col: usize) -> bool {
        let Some(title) = self.columns.get(col).map(|c| c.title.trim().to_owned()) else {
            return false;
        };
        if title.is_empty() {
            return false;
        }
        let mut done = self.done_columns();
        if let Some(pos) = done.iter().position(|name| name.eq_ignore_ascii_case(&title)) {
            done.remove(pos);
        } else {
            done.push(title);
        }
        self.set_done_columns(&done);
        true
    }

    fn set_done_columns(&mut self, cols: &[String]) {
        let le = self.line_ending;
        let value = cols.join(", ");
        let mut lines: Vec<String> = self.preamble.lines().map(str::to_owned).collect();
        let has_fm = lines
            .first()
            .is_some_and(|l| l.trim_end_matches([' ', '\t']) == "---");
        if has_fm {
            let close_idx = lines
                .iter()
                .enumerate()
                .skip(1)
                .find(|(_, l)| {
                    let t = l.trim_end_matches([' ', '\t']);
                    t == "---" || t == "..."
                })
                .map(|(i, _)| i);
            if let Some(end_idx) = close_idx {
                let existing = (1..end_idx).find(|&i| {
                    lines[i]
                        .split_once(':')
                        .is_some_and(|(k, _)| k.trim().eq_ignore_ascii_case("kanban_done"))
                });
                if value.is_empty() {
                    if let Some(i) = existing {
                        lines.remove(i);
                    }
                } else {
                    let new_line = format!("kanban_done: {value}");
                    match existing {
                        Some(i) => lines[i] = new_line,
                        None => lines.insert(end_idx, new_line),
                    }
                }
                self.preamble = lines.join(le);
                return;
            }
        }
        if !value.is_empty() {
            let fm = format!("---{le}kanban_done: {value}{le}---");
            if self.preamble.trim().is_empty() {
                self.preamble = fm;
            } else {
                self.preamble = format!("{fm}{le}{le}{}", self.preamble);
            }
        }
    }

    pub fn add_subtask(&mut self, col: usize, card: usize, title: String) -> Option<usize> {
        let item = self.columns.get_mut(col)?.cards.get_mut(card)?;
        let title = title.trim().to_owned();
        if title.is_empty() {
            return None;
        }
        let indent = item
            .subtasks
            .last()
            .map(|s| s.indent.clone())
            .unwrap_or_else(|| "  ".to_owned());
        item.subtasks.push(Subtask {
            title,
            done: false,
            indent,
        });
        Some(item.subtasks.len() - 1)
    }

    pub fn edit_subtask(&mut self, col: usize, card: usize, sub: usize, title: String) -> bool {
        let Some(subtask) = self
            .columns
            .get_mut(col)
            .and_then(|c| c.cards.get_mut(card))
            .and_then(|card| card.subtasks.get_mut(sub))
        else {
            return false;
        };
        let title = title.trim().to_owned();
        if title.is_empty() || subtask.title == title {
            return false;
        }
        subtask.title = title;
        true
    }

    pub fn toggle_subtask(&mut self, col: usize, card: usize, sub: usize) -> bool {
        let Some(subtask) = self
            .columns
            .get_mut(col)
            .and_then(|c| c.cards.get_mut(card))
            .and_then(|card| card.subtasks.get_mut(sub))
        else {
            return false;
        };
        subtask.done = !subtask.done;
        true
    }

    pub fn delete_subtask(&mut self, col: usize, card: usize, sub: usize) -> bool {
        let Some(card) = self.columns.get_mut(col).and_then(|c| c.cards.get_mut(card)) else {
            return false;
        };
        if sub >= card.subtasks.len() {
            return false;
        }
        card.subtasks.remove(sub);
        true
    }
}

/// Splits card/subtask text into plain text, `[[wikilink]]`, and `#tag` spans,
/// ignoring inline code spans and escaped `\[[` or `\#`.
pub fn parse_inline_links(text: &str) -> Vec<InlineSpan> {
    let mut spans: Vec<InlineSpan> = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0;
    let mut text_start = 0;
    let mut code_ticks: Option<usize> = None;

    let push_text = |spans: &mut Vec<InlineSpan>, slice: &str| {
        if slice.is_empty() {
            return;
        }
        if let Some(InlineSpan::Text(last)) = spans.last_mut() {
            last.push_str(slice);
        } else {
            spans.push(InlineSpan::Text(slice.to_owned()));
        }
    };

    while i < bytes.len() {
        if bytes[i] == b'`' {
            let run = bytes[i..].iter().take_while(|&&b| b == b'`').count();
            match code_ticks {
                Some(open) if run == open => code_ticks = None,
                None => code_ticks = Some(run),
                _ => {}
            }
            i += run;
            continue;
        }
        if code_ticks.is_some() {
            i += 1;
            continue;
        }
        if bytes[i] == b'\\' && i + 1 < bytes.len() {
            i += 2;
            continue;
        }
        if i + 1 < bytes.len() && bytes[i] == b'[' && bytes[i + 1] == b'[' {
            let search = &text[i + 2..];
            if let Some(rel_end) = find_closing_brackets(search) {
                let inner = &search[..rel_end];
                let parsed = split(inner);
                if !parsed.note.is_empty() || parsed.anchor.is_some() {
                    push_text(&mut spans, &text[text_start..i]);
                    let target = match parsed.anchor {
                        Some(anchor) if !parsed.note.is_empty() => format!("{}#{anchor}", parsed.note),
                        Some(anchor) => format!("#{anchor}"),
                        None => parsed.note.to_owned(),
                    };
                    let display = parsed
                        .label
                        .map(str::to_owned)
                        .unwrap_or_else(|| target.clone());
                    spans.push(InlineSpan::WikiLink { target, display });
                    i = i + 2 + rel_end + 2;
                    text_start = i;
                    continue;
                }
            }
        }
        if bytes[i] == b'#' {
            let at_boundary = i == 0
                || text[..i]
                    .chars()
                    .next_back()
                    .is_some_and(char::is_whitespace);
            if at_boundary {
                if let Some(tag_len) = scan_tag_body(&text[i + 1..]) {
                    push_text(&mut spans, &text[text_start..i]);
                    spans.push(InlineSpan::Tag(text[i..i + 1 + tag_len].to_owned()));
                    i += 1 + tag_len;
                    text_start = i;
                    continue;
                }
            }
        }
        i += 1;
    }

    push_text(&mut spans, &text[text_start..]);
    spans
}

fn scan_tag_body(after_hash: &str) -> Option<usize> {
    let mut end = 0;
    let mut has_alpha = false;
    for (idx, ch) in after_hash.char_indices() {
        if ch.is_alphanumeric() || matches!(ch, '_' | '-' | '/') {
            if ch.is_alphabetic() {
                has_alpha = true;
            }
            end = idx + ch.len_utf8();
        } else {
            break;
        }
    }
    let body = after_hash[..end].trim_end_matches('/');
    if body.is_empty() || !has_alpha {
        None
    } else {
        Some(body.len())
    }
}

fn find_closing_brackets(after_open: &str) -> Option<usize> {
    let bytes = after_open.as_bytes();
    let mut i = 0;
    while i + 1 < bytes.len() {
        if bytes[i] == b'\n' || bytes[i] == b'\r' {
            return None;
        }
        if bytes[i] == b'\\' && i + 1 < bytes.len() {
            i += 2;
            continue;
        }
        if bytes[i] == b']' && bytes[i + 1] == b']' {
            return Some(i);
        }
        i += 1;
    }
    None
}
