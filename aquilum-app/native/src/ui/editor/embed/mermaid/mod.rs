mod class;
mod er;
mod flowchart;
mod graph_layout;
mod graph_render;
mod mindmap;
mod model;
mod pie;
mod sequence;
mod state;
#[cfg(test)]
mod tests;

use masonry::core::BrushIndex;
use masonry::kurbo::Point;
use masonry::parley::{Alignment, Layout};

use super::drawing::{Drawing, Item};
use super::panel::PAD;
use super::{Font, Spec};
use crate::ui::editor::markdown;

pub fn mermaid(source: &str, available: f64, make: &mut dyn FnMut(&Spec) -> Layout<BrushIndex>) -> Option<Drawing> {
    let lines = preprocess(source);
    let line_refs: Vec<&str> = lines.iter().map(String::as_str).collect();
    let header = line_refs.first().copied()?.trim();
    let kind = header.split(|c: char| c.is_whitespace() || c == ';').next().unwrap_or("");
    let kind_lower = kind.to_ascii_lowercase();

    let res = match kind_lower.as_str() {
        "graph" | "flowchart" => flowchart::parse(&line_refs).map(|g| {
            let placed = graph_layout::layout(&g, make);
            graph_render::render(&g, placed, available)
        }),
        "statediagram" | "statediagram-v2" => state::parse(&line_refs).map(|g| {
            let placed = graph_layout::layout(&g, make);
            graph_render::render(&g, placed, available)
        }),
        "classdiagram" => class::parse(&line_refs).map(|g| {
            let placed = graph_layout::layout(&g, make);
            graph_render::render(&g, placed, available)
        }),
        "erdiagram" => er::parse(&line_refs).map(|g| {
            let placed = graph_layout::layout(&g, make);
            graph_render::render(&g, placed, available)
        }),
        "sequencediagram" => sequence::render(&line_refs, available, make),
        "mindmap" => mindmap::render(&line_refs, available, make),
        "pie" => pie::render(&line_refs, available, make),
        _ => Err(format!("Unsupported Mermaid diagram type: \"{kind}\"")),
    };

    Some(res.unwrap_or_else(|err| error_card(&err, available, make)))
}

const MIN_FIT_SCALE: f64 = 0.52;
const SCROLLBAR_RESERVE: f64 = 20.0;

pub(super) fn fit_card(available: f64, content_w: f64, content_h: f64, min_height: f64) -> (f64, f64, f64, f64, f64) {
    let view = available.max(1.0);
    let cw = content_w.max(1.0);
    let ch = content_h.max(1.0);
    let scale = (view / cw).clamp(MIN_FIT_SCALE, 1.0);
    let scaled_w = cw * scale;
    let scaled_h = ch * scale;
    let needs_scroll = scaled_w > view + 0.5;
    let card_w = scaled_w.max(view);
    let base_h = scaled_h.max(min_height);
    let card_h = base_h + if needs_scroll { SCROLLBAR_RESERVE } else { 0.0 };
    let dx = ((card_w / scale - cw) / 2.0).max(0.0);
    let dy = if !needs_scroll && scaled_h < min_height {
        (min_height / scale - ch) / 2.0
    } else {
        0.0
    };
    (scale, card_w, card_h, dx, dy)
}

pub(super) fn centered_layout(
    text: &str,
    font: Font,
    brush: BrushIndex,
    bold: bool,
    max_wrap: f64,
    make: &mut dyn FnMut(&Spec) -> Layout<BrushIndex>,
) -> Layout<BrushIndex> {
    let wrapped = make(&Spec {
        bold,
        wrap: Some(max_wrap),
        align: Alignment::Center,
        ..Spec::plain(text, font, brush.clone())
    });
    let w = f64::from(wrapped.width());
    if wrapped.lines().count() <= 1 && w < max_wrap - 1.0 {
        return make(&Spec {
            bold,
            wrap: None,
            align: Alignment::Center,
            ..Spec::plain(text, font, brush.clone())
        });
    }
    make(&Spec {
        bold,
        wrap: Some(w.ceil().max(1.0)),
        align: Alignment::Center,
        ..Spec::plain(text, font, brush)
    })
}

fn error_card(message: &str, available: f64, make: &mut dyn FnMut(&Spec) -> Layout<BrushIndex>) -> Drawing {
    let inner = (available - PAD * 2.0).max(1.0);
    let layout = make(&Spec {
        wrap: Some(inner),
        ..Spec::plain(message, Font::Editor, markdown::DANGER)
    });
    let height = f64::from(layout.height()) + PAD * 2.0;
    Drawing::card(available.max(1.0), height, vec![Item::Text(Point::new(PAD, PAD), layout, message.to_owned())])
}

fn preprocess(source: &str) -> Vec<String> {
    let mut raw_lines: Vec<&str> = source.lines().collect();

    // Strip leading YAML frontmatter (`--- ... ---`).
    let first_non_empty = raw_lines.iter().position(|l| !l.trim().is_empty());
    if let Some(start) = first_non_empty {
        if raw_lines[start].trim() == "---" {
            if let Some(end_rel) = raw_lines[start + 1..].iter().position(|l| l.trim() == "---") {
                raw_lines = raw_lines[start + 1 + end_rel + 1..].to_vec();
            }
        }
    }

    // Strip %%{...}%% directives (single or multi-line) and pure %% comment lines.
    let mut out = Vec::new();
    let mut in_directive = false;
    for line in raw_lines {
        let mut s = line.to_owned();
        loop {
            if in_directive {
                if let Some(end) = s.find("}%%") {
                    s = s[end + 3..].to_owned();
                    in_directive = false;
                    continue;
                }
                s.clear();
                break;
            }
            if let Some(start) = s.find("%%{") {
                let after = &s[start + 3..];
                if let Some(end) = after.find("}%%") {
                    let prefix = &s[..start];
                    let suffix = &after[end + 3..];
                    s = format!("{prefix}{suffix}");
                    continue;
                }
                s.truncate(start);
                in_directive = true;
                break;
            }
            break;
        }
        let trimmed = s.trim();
        if trimmed.is_empty() || trimmed.starts_with("%%") {
            continue;
        }
        out.push(s);
    }
    out
}
