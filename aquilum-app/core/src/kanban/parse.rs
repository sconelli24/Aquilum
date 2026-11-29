use crate::markdown::fence::Fence;
use crate::markdown::list;

use super::model::{Card, Column, KanbanBoard, Subtask};

fn is_frontmatter_fence(line: &str) -> bool {
    let trimmed = line.trim_end_matches([' ', '\t']);
    trimmed == "---"
}

fn is_frontmatter_close(line: &str) -> bool {
    let trimmed = line.trim_end_matches([' ', '\t']);
    trimmed == "---" || trimmed == "..."
}

fn is_column_heading(line: &str) -> Option<&str> {
    line.strip_prefix("## ").map(str::trim)
}

fn is_epilogue_marker(line: &str) -> bool {
    let trimmed = line.trim();
    trimmed == "***" || trimmed.starts_with("%% kanban:settings")
}

impl KanbanBoard {
    /// Parses a Markdown Kanban board while preserving frontmatter, epilogue/settings, extra lines, and line endings.
    pub fn parse(markdown: &str) -> Self {
        let line_ending = if markdown.contains("\r\n") { "\r\n" } else { "\n" };
        let lines: Vec<&str> = markdown.lines().collect();
        let mut preamble_lines: Vec<String> = Vec::new();
        let mut columns: Vec<Column> = Vec::new();
        let mut epilogue_lines: Vec<String> = Vec::new();

        let mut idx = 0;
        if lines.first().is_some_and(|line| is_frontmatter_fence(line)) {
            preamble_lines.push(lines[0].to_owned());
            idx = 1;
            while idx < lines.len() {
                let line = lines[idx];
                preamble_lines.push(line.to_owned());
                idx += 1;
                if is_frontmatter_close(line) {
                    break;
                }
            }
        }

        let mut fence: Option<Fence> = None;
        while idx < lines.len() {
            let line = lines[idx];
            let was_fenced = fence.is_some();
            fence = Fence::step(fence, line, usize::MAX);
            let outside_fence = !was_fenced && fence.is_none();

            if outside_fence && !columns.is_empty() && is_epilogue_marker(line) {
                epilogue_lines.extend(lines[idx..].iter().map(|s| (*s).to_owned()));
                break;
            }

            if outside_fence {
                if let Some(title) = is_column_heading(line) {
                    columns.push(Column {
                        title: title.to_owned(),
                        cards: Vec::new(),
                        trailing_raw: Vec::new(),
                    });
                    idx += 1;
                    continue;
                }
            }

            if let Some(column) = columns.last_mut() {
                let task_item = outside_fence
                    .then(|| list::item(line))
                    .flatten()
                    .and_then(|item| item.task.clone().map(|task| (item, task)));
                if let Some((item, task)) = task_item {
                    let title = line[item.content..].trim().to_owned();
                    if item.indent.bytes == 0 && column.trailing_raw.is_empty() {
                        column.cards.push(Card {
                            title,
                            done: task.done,
                            subtasks: Vec::new(),
                            extra_lines: Vec::new(),
                        });
                    } else if item.indent.bytes > 0 && column.trailing_raw.is_empty() {
                        if let Some(card) = column.cards.last_mut().filter(|c| c.extra_lines.is_empty()) {
                            card.subtasks.push(Subtask {
                                title,
                                done: task.done,
                                indent: line[..item.indent.bytes].to_owned(),
                            });
                        } else {
                            column.trailing_raw.push(line.to_owned());
                        }
                    } else {
                        column.trailing_raw.push(line.to_owned());
                    }
                } else if line.trim().is_empty() {
                    // Blank lines inside columns are normalized during serialization.
                } else if (!line[..line.len() - line.trim_start().len()].is_empty() || !outside_fence)
                    && column.trailing_raw.is_empty()
                {
                    if let Some(card) = column.cards.last_mut() {
                        card.extra_lines.push(line.to_owned());
                    } else {
                        column.trailing_raw.push(line.to_owned());
                    }
                } else {
                    column.trailing_raw.push(line.to_owned());
                }
            } else {
                preamble_lines.push(line.to_owned());
            }

            idx += 1;
        }

        while preamble_lines.last().is_some_and(|l| l.trim().is_empty()) {
            preamble_lines.pop();
        }
        while epilogue_lines.last().is_some_and(|l| l.trim().is_empty()) {
            epilogue_lines.pop();
        }

        Self {
            preamble: preamble_lines.join(line_ending),
            columns,
            epilogue: epilogue_lines.join(line_ending),
            line_ending,
        }
    }

    /// Serializes the board back to Markdown, keeping preamble, epilogue, subtasks, and raw lines intact.
    pub fn to_markdown(&self) -> String {
        let mut lines: Vec<String> = Vec::new();

        if !self.preamble.is_empty() {
            lines.extend(self.preamble.lines().map(str::to_owned));
        }

        for (index, column) in self.columns.iter().enumerate() {
            if index > 0 || !lines.is_empty() {
                lines.push(String::new());
            }
            lines.push(format!("## {}", column.title));
            for card in &column.cards {
                let mark = if card.done { 'x' } else { ' ' };
                lines.push(format!("- [{mark}] {}", card.title));
                for sub in &card.subtasks {
                    let sub_mark = if sub.done { 'x' } else { ' ' };
                    lines.push(format!("{}- [{sub_mark}] {}", sub.indent, sub.title));
                }
                for extra in &card.extra_lines {
                    lines.push(extra.clone());
                }
            }
            for raw in &column.trailing_raw {
                lines.push(raw.clone());
            }
        }

        if !self.epilogue.is_empty() {
            if !lines.is_empty() {
                lines.push(String::new());
            }
            lines.extend(self.epilogue.lines().map(str::to_owned));
        }

        if lines.is_empty() {
            return String::new();
        }

        let mut out = lines.join(self.line_ending);
        out.push_str(self.line_ending);
        out
    }
}
