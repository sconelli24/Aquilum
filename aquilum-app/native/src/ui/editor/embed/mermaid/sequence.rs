use std::collections::HashMap;

use masonry::core::BrushIndex;
use masonry::kurbo::{BezPath, Circle, Line, Point, Rect, Shape, Stroke, Vec2};
use masonry::parley::Layout;

use super::centered_layout;
use super::model::clean_label;
use crate::ui::editor::embed::drawing::{Drawing, Item, Paint, Tone};
use crate::ui::editor::embed::{Font, Spec};
use crate::ui::editor::markdown;

const PAD: f64 = 24.0;
const PART_MIN_W: f64 = 96.0;
const PART_H: f64 = 38.0;
const ACTOR_HEAD_R: f64 = 9.0;
const ACTOR_H: f64 = 52.0;
const COL_GAP: f64 = 48.0;
const ROW_GAP: f64 = 18.0;
const SELF_W: f64 = 44.0;
const SELF_H: f64 = 26.0;
const ACT_W: f64 = 10.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum PartKind {
    Box,
    Actor,
}

struct Participant {
    label: String,
    kind: PartKind,
}

#[derive(Clone, Copy)]
enum MsgStyle {
    SolidArrow,
    DottedArrow,
    SolidLine,
    DottedLine,
    SolidCross,
    DottedCross,
    SolidOpen,
    DottedOpen,
}

enum Event {
    Message {
        from: usize,
        to: usize,
        text: String,
        style: MsgStyle,
        activate_to: bool,
        deactivate_from: bool,
    },
    Activate(usize, bool),
    Note {
        pos: NotePos,
        a: usize,
        b: usize,
        text: String,
    },
    BlockStart {
        kind: String,
        label: String,
    },
    BlockElse {
        label: String,
    },
    BlockEnd,
}

#[derive(Clone, Copy)]
enum NotePos {
    LeftOf,
    RightOf,
    Over,
}

struct Sequence {
    participants: Vec<Participant>,
    events: Vec<Event>,
    autonumber: bool,
}

pub(super) fn render(lines: &[&str], available: f64, make: &mut dyn FnMut(&Spec) -> Layout<BrushIndex>) -> Result<Drawing, String> {
    let seq = parse(lines)?;
    if seq.participants.is_empty() {
        return Ok(Drawing::card(available.max(1.0), 64.0, Vec::new()));
    }
    Ok(layout_and_draw(&seq, available, make))
}

fn parse(lines: &[&str]) -> Result<Sequence, String> {
    let mut participants: Vec<Participant> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    let mut events = Vec::new();
    let mut autonumber = false;

    let ensure = |id: &str, kind: PartKind, label: Option<String>, parts: &mut Vec<Participant>, idx_map: &mut HashMap<String, usize>| -> usize {
        if let Some(&i) = idx_map.get(id) {
            if let Some(lbl) = label {
                parts[i].label = lbl;
            }
            return i;
        }
        let i = parts.len();
        parts.push(Participant {
            label: label.unwrap_or_else(|| id.to_owned()),
            kind,
        });
        idx_map.insert(id.to_owned(), i);
        i
    };

    for (idx, raw) in lines.iter().enumerate() {
        let line = raw.split("%%").next().unwrap_or("").trim();
        if line.is_empty() || idx == 0 {
            continue;
        }
        let lower = line.to_ascii_lowercase();
        if lower == "autonumber" {
            autonumber = true;
            continue;
        }
        if lower.starts_with("participant ") || lower.starts_with("actor ") {
            let kind = if lower.starts_with("actor ") { PartKind::Actor } else { PartKind::Box };
            let rest = if kind == PartKind::Actor { &line[6..] } else { &line[12..] }.trim();
            let (id, label) = match split_as(rest) {
                Some((id, lbl)) => (id.trim().to_owned(), Some(clean_label(lbl))),
                None => (rest.to_owned(), None),
            };
            if !id.is_empty() {
                ensure(&id, kind, label, &mut participants, &mut index);
            }
            continue;
        }
        if lower.starts_with("activate ") {
            let id = line[9..].trim();
            if !id.is_empty() {
                let p = ensure(id, PartKind::Box, None, &mut participants, &mut index);
                events.push(Event::Activate(p, true));
            }
            continue;
        }
        if lower.starts_with("deactivate ") {
            let id = line[11..].trim();
            if !id.is_empty() {
                let p = ensure(id, PartKind::Box, None, &mut participants, &mut index);
                events.push(Event::Activate(p, false));
            }
            continue;
        }
        if lower.starts_with("note ") {
            if let Some((head, text)) = line[5..].split_once(':') {
                let head_l = head.trim().to_ascii_lowercase();
                let clean = clean_label(text);
                if let Some(rest) = head_l.strip_prefix("left of ") {
                    let orig = head.trim()[8..].trim();
                    let _ = rest;
                    let p = ensure(orig, PartKind::Box, None, &mut participants, &mut index);
                    events.push(Event::Note { pos: NotePos::LeftOf, a: p, b: p, text: clean });
                } else if let Some(rest) = head_l.strip_prefix("right of ") {
                    let orig = head.trim()[9..].trim();
                    let _ = rest;
                    let p = ensure(orig, PartKind::Box, None, &mut participants, &mut index);
                    events.push(Event::Note { pos: NotePos::RightOf, a: p, b: p, text: clean });
                } else if head_l.starts_with("over ") {
                    let targets = head.trim()[5..].trim();
                    let (a_str, b_str) = targets.split_once(',').unwrap_or((targets, targets));
                    let a = ensure(a_str.trim(), PartKind::Box, None, &mut participants, &mut index);
                    let b = ensure(b_str.trim(), PartKind::Box, None, &mut participants, &mut index);
                    events.push(Event::Note { pos: NotePos::Over, a, b, text: clean });
                }
            }
            continue;
        }
        if lower == "end" {
            events.push(Event::BlockEnd);
            continue;
        }
        if let Some((kw, rest)) = line.split_once(char::is_whitespace).or(Some((line, ""))) {
            let kw_l = kw.to_ascii_lowercase();
            if matches!(kw_l.as_str(), "loop" | "alt" | "opt" | "par" | "critical" | "break") {
                events.push(Event::BlockStart {
                    kind: kw_l,
                    label: clean_label(rest),
                });
                continue;
            }
            if matches!(kw_l.as_str(), "else" | "and" | "option") {
                events.push(Event::BlockElse {
                    label: clean_label(rest),
                });
                continue;
            }
        }
        if let Some(msg) = parse_message(line) {
            let from = ensure(&msg.from, PartKind::Box, None, &mut participants, &mut index);
            let to = ensure(&msg.to, PartKind::Box, None, &mut participants, &mut index);
            events.push(Event::Message {
                from,
                to,
                text: msg.text,
                style: msg.style,
                activate_to: msg.activate_to,
                deactivate_from: msg.deactivate_from,
            });
        }
    }

    Ok(Sequence { participants, events, autonumber })
}

fn split_as(s: &str) -> Option<(&str, &str)> {
    let lower = s.to_ascii_lowercase();
    let pos = lower.find(" as ")?;
    Some((&s[..pos], &s[pos + 4..]))
}

struct ParsedMessage {
    from: String,
    to: String,
    text: String,
    style: MsgStyle,
    activate_to: bool,
    deactivate_from: bool,
}

const MSG_OPS: &[(&str, MsgStyle)] = &[
    ("-->>", MsgStyle::DottedArrow),
    ("->>", MsgStyle::SolidArrow),
    ("--x", MsgStyle::DottedCross),
    ("-x", MsgStyle::SolidCross),
    ("--)", MsgStyle::DottedOpen),
    ("-)", MsgStyle::SolidOpen),
    ("-->", MsgStyle::DottedLine),
    ("->", MsgStyle::SolidLine),
];

fn parse_message(line: &str) -> Option<ParsedMessage> {
    let (expr, text) = match line.split_once(':') {
        Some((l, r)) => (l.trim(), clean_label(r)),
        None => (line.trim(), String::new()),
    };
    for &(op, style) in MSG_OPS {
        if let Some(pos) = expr.find(op) {
            let from = expr[..pos].trim();
            let mut to = expr[pos + op.len()..].trim();
            let mut activate_to = false;
            let mut deactivate_from = false;
            if let Some(rest) = to.strip_prefix('+') {
                activate_to = true;
                to = rest.trim();
            } else if let Some(rest) = to.strip_prefix('-') {
                deactivate_from = true;
                to = rest.trim();
            }
            if !from.is_empty() && !to.is_empty() {
                return Some(ParsedMessage {
                    from: from.to_owned(),
                    to: to.to_owned(),
                    text,
                    style,
                    activate_to,
                    deactivate_from,
                });
            }
        }
    }
    None
}

fn layout_and_draw(seq: &Sequence, available: f64, make: &mut dyn FnMut(&Spec) -> Layout<BrushIndex>) -> Drawing {
    let n = seq.participants.len();
    let has_actor = seq.participants.iter().any(|p| p.kind == PartKind::Actor);
    let head_h = if has_actor { ACTOR_H } else { PART_H };

    let part_layouts: Vec<Layout<BrushIndex>> = seq
        .participants
        .iter()
        .map(|p| centered_layout(&p.label, Font::Ui(13), markdown::TEXT, true, 160.0, make))
        .collect();
    let part_widths: Vec<f64> = part_layouts
        .iter()
        .map(|l| (f64::from(l.width()) + 28.0).max(PART_MIN_W))
        .collect();

    // Compute minimum center-to-center spacing between adjacent columns.
    let mut min_gap = vec![0.0_f64; n.saturating_sub(1)];
    for i in 0..n.saturating_sub(1) {
        min_gap[i] = part_widths[i] / 2.0 + part_widths[i + 1] / 2.0 + COL_GAP;
    }

    let mut msg_layouts: Vec<Option<(Layout<BrushIndex>, String)>> = Vec::with_capacity(seq.events.len());
    let mut seq_num = 0usize;
    for ev in &seq.events {
        match ev {
            Event::Message { from, to, text, .. } => {
                let display = if seq.autonumber {
                    seq_num += 1;
                    if text.is_empty() { format!("{seq_num}.") } else { format!("{seq_num}. {text}") }
                } else {
                    text.clone()
                };
                if display.is_empty() {
                    msg_layouts.push(None);
                } else {
                    let layout = centered_layout(&display, Font::Ui(12), markdown::TEXT, false, 220.0, make);
                    if from != to {
                        let lo = (*from).min(*to);
                        let hi = (*from).max(*to);
                        let needed = f64::from(layout.width()) + 36.0;
                        let span = (hi - lo) as f64;
                        let per_col = needed / span;
                        for g in &mut min_gap[lo..hi] {
                            *g = g.max(per_col);
                        }
                    }
                    msg_layouts.push(Some((layout, display)));
                }
            }
            Event::Note { text, .. } => {
                let layout = centered_layout(text, Font::Ui(12), markdown::TEXT, false, 180.0, make);
                msg_layouts.push(Some((layout, text.clone())));
            }
            _ => msg_layouts.push(None),
        }
    }

    let mut col_x = vec![0.0_f64; n];
    col_x[0] = PAD + part_widths[0] / 2.0;
    for i in 1..n {
        col_x[i] = col_x[i - 1] + min_gap[i - 1];
    }

    // Measure horizontal overhangs from side notes, wide Over notes, self-messages, and nested frames.
    let mut min_content_x = col_x[0] - part_widths[0] / 2.0 - 16.0;
    let mut max_content_x = col_x[n - 1] + part_widths[n - 1] / 2.0 + 16.0;
    let mut cur_depth = 0usize;
    let mut max_depth = 0usize;
    for (idx, ev) in seq.events.iter().enumerate() {
        match ev {
            Event::BlockStart { .. } => {
                cur_depth += 1;
                max_depth = max_depth.max(cur_depth);
            }
            Event::BlockEnd => {
                cur_depth = cur_depth.saturating_sub(1);
            }
            Event::Note { pos, a, b, .. } => {
                if let Some((layout, _)) = &msg_layouts[idx] {
                    let nw = (f64::from(layout.width()) + 20.0).max(64.0);
                    match pos {
                        NotePos::LeftOf => min_content_x = min_content_x.min(col_x[*a] - nw - 16.0),
                        NotePos::RightOf => max_content_x = max_content_x.max(col_x[*a] + 16.0 + nw),
                        NotePos::Over => {
                            let lo = col_x[(*a).min(*b)];
                            let hi = col_x[(*a).max(*b)];
                            let cx = (lo + hi) / 2.0;
                            let w = nw.max(hi - lo + 32.0);
                            min_content_x = min_content_x.min(cx - w / 2.0);
                            max_content_x = max_content_x.max(cx + w / 2.0);
                        }
                    }
                }
            }
            Event::Message { from, to, .. } if from == to => {
                let lbl_w = msg_layouts[idx].as_ref().map_or(0.0, |(l, _)| f64::from(l.width()) + 12.0);
                max_content_x = max_content_x.max(col_x[*from] + SELF_W.max(lbl_w));
            }
            _ => {}
        }
    }
    let frame_extra = max_depth as f64 * 10.0;
    min_content_x -= frame_extra;
    max_content_x += frame_extra;

    let left_shift = (PAD - min_content_x).max(0.0);
    for x in &mut col_x {
        *x += left_shift;
    }
    let natural_w = (max_content_x + left_shift + PAD).max(col_x[n - 1] + part_widths[n - 1] / 2.0 + PAD);

    // Track Y positions, activations, and fragment frames in natural coordinates first.
    let mut y = PAD + head_h + ROW_GAP;
    let mut items = Vec::new();
    let mut active_stacks: Vec<Vec<f64>> = vec![Vec::new(); n];
    let mut activation_rects: Vec<Rect> = Vec::new();
    let mut block_stack: Vec<(usize, String, String, f64, Vec<(f64, String)>)> = Vec::new();
    let mut finished_blocks: Vec<(usize, String, String, f64, f64, Vec<(f64, String)>)> = Vec::new();

    for (idx, ev) in seq.events.iter().enumerate() {
        match ev {
            Event::Activate(p, on) => {
                if *on {
                    active_stacks[*p].push(y);
                } else if let Some(start_y) = active_stacks[*p].pop() {
                    let depth = active_stacks[*p].len() as f64;
                    let ax = col_x[*p] - ACT_W / 2.0 + depth * 4.0;
                    activation_rects.push(Rect::new(ax, start_y, ax + ACT_W, y.max(start_y + 14.0)));
                }
            }
            Event::BlockStart { kind, label } => {
                y += 10.0;
                let depth = block_stack.len();
                block_stack.push((depth, kind.clone(), label.clone(), y, Vec::new()));
                y += 28.0;
            }
            Event::BlockElse { label } => {
                if let Some(top) = block_stack.last_mut() {
                    top.4.push((y, label.clone()));
                    y += 26.0;
                }
            }
            Event::BlockEnd => {
                if let Some((depth, kind, label, start_y, dividers)) = block_stack.pop() {
                    y += 8.0;
                    finished_blocks.push((depth, kind, label, start_y, y, dividers));
                    y += 12.0;
                }
            }
            Event::Note { pos, a, b, .. } => {
                let Some((layout, text)) = &msg_layouts[idx] else { continue };
                let nw = (f64::from(layout.width()) + 20.0).max(64.0);
                let nh = (f64::from(layout.height()) + 14.0).max(28.0);
                let rect = match pos {
                    NotePos::LeftOf => Rect::new(col_x[*a] - nw - 16.0, y, col_x[*a] - 16.0, y + nh),
                    NotePos::RightOf => Rect::new(col_x[*a] + 16.0, y, col_x[*a] + 16.0 + nw, y + nh),
                    NotePos::Over => {
                        let lo = col_x[(*a).min(*b)];
                        let hi = col_x[(*a).max(*b)];
                        let cx = (lo + hi) / 2.0;
                        let w = nw.max(hi - lo + 32.0);
                        Rect::new(cx - w / 2.0, y, cx + w / 2.0, y + nh)
                    }
                };
                items.push(Item::Shape {
                    path: rect.to_rounded_rect(5.0).to_path(0.1),
                    fill: Some(Paint::Tone(Tone::WarningSubtle)),
                    stroke: Some((Paint::Tone(Tone::Warning), Stroke::new(1.2))),
                });
                let tp = Point::new(
                    rect.center().x - f64::from(layout.width()) / 2.0,
                    rect.center().y - f64::from(layout.height()) / 2.0,
                );
                items.push(Item::Text(tp, layout.clone(), text.clone()));
                y += nh + ROW_GAP;
            }
            Event::Message { from, to, style, activate_to, deactivate_from, .. } => {
                let lbl = msg_layouts[idx].as_ref();
                let lbl_h = lbl.map_or(0.0, |(l, _)| f64::from(l.height()));
                if from == to {
                    let msg_y = y + lbl_h + 8.0;
                    let x = col_x[*from];
                    let mut path = BezPath::new();
                    path.move_to((x, msg_y));
                    path.line_to((x + SELF_W, msg_y));
                    path.line_to((x + SELF_W, msg_y + SELF_H));
                    path.line_to((x, msg_y + SELF_H));
                    draw_seq_line(&mut items, path, *style);
                    draw_seq_head(&mut items, Point::new(x, msg_y + SELF_H), Vec2::new(-1.0, 0.0), *style);
                    if let Some((layout, text)) = lbl {
                        items.push(Item::Text(Point::new(x + 8.0, y), layout.clone(), text.clone()));
                    }
                    y = msg_y + SELF_H + ROW_GAP;
                } else {
                    let msg_y = y + lbl_h + 6.0;
                    let x0 = col_x[*from];
                    let x1 = col_x[*to];
                    let dir = if x1 > x0 { Vec2::new(1.0, 0.0) } else { Vec2::new(-1.0, 0.0) };
                    let path = Line::new((x0, msg_y), (x1, msg_y)).to_path(0.1);
                    draw_seq_line(&mut items, path, *style);
                    draw_seq_head(&mut items, Point::new(x1, msg_y), dir, *style);
                    if let Some((layout, text)) = lbl {
                        let mid = (x0 + x1) / 2.0;
                        let tx = mid - f64::from(layout.width()) / 2.0;
                        items.push(Item::Text(Point::new(tx, y), layout.clone(), text.clone()));
                    }
                    if *activate_to {
                        active_stacks[*to].push(msg_y);
                    }
                    if *deactivate_from {
                        if let Some(start_y) = active_stacks[*from].pop() {
                            let depth = active_stacks[*from].len() as f64;
                            let ax = col_x[*from] - ACT_W / 2.0 + depth * 4.0;
                            activation_rects.push(Rect::new(ax, start_y, ax + ACT_W, msg_y.max(start_y + 12.0)));
                        }
                    }
                    y = msg_y + ROW_GAP;
                }
            }
        }
    }

    // Close any unclosed activations or blocks cleanly.
    for (p, stack) in active_stacks.into_iter().enumerate() {
        for (depth, start_y) in stack.into_iter().enumerate() {
            let ax = col_x[p] - ACT_W / 2.0 + depth as f64 * 4.0;
            activation_rects.push(Rect::new(ax, start_y, ax + ACT_W, y));
        }
    }
    while let Some((depth, kind, label, start_y, dividers)) = block_stack.pop() {
        finished_blocks.push((depth, kind, label, start_y, y, dividers));
    }

    let bottom_box_y = y + 6.0;
    let total_h = bottom_box_y + head_h + PAD;
    let (scale, card_w, card_h, dx, dy) = super::fit_card(available, natural_w, total_h, 120.0);
    let shift = Vec2::new(dx, dy);
    let aff = masonry::kurbo::Affine::translate(shift);

    // Build final draw list in Z-order: lifelines -> fragment boxes -> activations -> participants -> message items.
    let mut draw = Vec::new();

    // 1. Lifelines
    for i in 0..n {
        let top_y = PAD + head_h;
        let line = Line::new((col_x[i] + dx, top_y + dy), (col_x[i] + dx, bottom_box_y + dy)).to_path(0.1);
        draw.push(Item::Shape {
            path: line,
            fill: None,
            stroke: Some((Paint::Tone(Tone::Divider), Stroke::new(1.4).with_dashes(0.0, [5.0, 5.0]))),
        });
    }

    // 2. Fragment boxes (outermost first, inset by nesting depth)
    finished_blocks.sort_by_key(|b| b.0);
    let base_left = (col_x[0] - part_widths[0] / 2.0 - 14.0 - frame_extra).max(PAD * 0.5);
    let base_right = (col_x[n - 1] + part_widths[n - 1] / 2.0 + 14.0 + frame_extra).min(natural_w - PAD * 0.5);
    for (depth, kind, label, y0, y1, dividers) in finished_blocks {
        let inset = depth as f64 * 10.0;
        let rect = Rect::new(base_left + inset, y0, (base_right - inset).max(base_left + inset + 60.0), y1) + shift;
        draw.push(Item::Shape {
            path: rect.to_rounded_rect(6.0).to_path(0.1),
            fill: Some(Paint::Tone(Tone::SubgraphBg)),
            stroke: Some((Paint::Tone(Tone::SubgraphStroke), Stroke::new(1.2))),
        });
        let kind_layout = make(&Spec { bold: true, ..Spec::plain(&kind, Font::Ui(11), markdown::TEXT) });
        let kw = f64::from(kind_layout.width()) + 16.0;
        let tab = Rect::new(rect.x0, rect.y0, rect.x0 + kw, rect.y0 + 20.0);
        draw.push(Item::Shape {
            path: tab.to_rounded_rect(4.0).to_path(0.1),
            fill: Some(Paint::Tone(Tone::EdgeLabelBg)),
            stroke: Some((Paint::Tone(Tone::SubgraphStroke), Stroke::new(1.0))),
        });
        draw.push(Item::Text(Point::new(tab.x0 + 8.0, tab.y0 + 3.0), kind_layout, kind));
        if !label.is_empty() {
            let lbl_text = format!("[{label}]");
            let lbl_layout = make(&Spec::plain(&lbl_text, Font::Ui(11), markdown::SECONDARY));
            draw.push(Item::Text(Point::new(tab.x1 + 8.0, tab.y0 + 3.0), lbl_layout, lbl_text));
        }
        for (div_y, d_lbl) in dividers {
            let sy = div_y + dy;
            draw.push(Item::Shape {
                path: Line::new((rect.x0, sy), (rect.x1, sy)).to_path(0.1),
                fill: None,
                stroke: Some((Paint::Tone(Tone::SubgraphStroke), Stroke::new(1.0).with_dashes(0.0, [4.0, 4.0]))),
            });
            if !d_lbl.is_empty() {
                let txt = format!("[{d_lbl}]");
                let dl = make(&Spec::plain(&txt, Font::Ui(11), markdown::SECONDARY));
                draw.push(Item::Text(Point::new(rect.x0 + 8.0, sy + 4.0), dl, txt));
            }
        }
    }

    // 3. Activations
    for r in activation_rects {
        draw.push(Item::Shape {
            path: (r + shift).to_rounded_rect(2.0).to_path(0.1),
            fill: Some(Paint::Tone(Tone::AccentSubtle)),
            stroke: Some((Paint::Tone(Tone::NodeStroke), Stroke::new(1.2))),
        });
    }

    // 4. Participant headers & footers
    for (i, part) in seq.participants.iter().enumerate() {
        for base_y in [PAD, bottom_box_y] {
            draw_participant(&mut draw, part, &part_layouts[i], part_widths[i], col_x[i] + dx, base_y + dy, head_h);
        }
    }

    // 5. Messages and notes (shifted by dx, dy)
    for item in items {
        let shifted = match item {
            Item::Shape { mut path, fill, stroke } => {
                path.apply_affine(aff);
                Item::Shape { path, fill, stroke }
            }
            Item::Text(p, layout, text) => Item::Text(p + shift, layout, text),
            other => other,
        };
        draw.push(shifted);
    }

    let mut drawing = Drawing::card(available.max(1.0), card_h, draw);
    drawing.width = card_w;
    drawing.scale = scale;
    drawing
}

fn draw_participant(
    items: &mut Vec<Item>,
    part: &Participant,
    layout: &Layout<BrushIndex>,
    width: f64,
    cx: f64,
    y0: f64,
    h: f64,
) {
    match part.kind {
        PartKind::Box => {
            let rect = Rect::new(cx - width / 2.0, y0, cx + width / 2.0, y0 + h);
            items.push(Item::Shape {
                path: rect.to_rounded_rect(6.0).to_path(0.1),
                fill: Some(Paint::Tone(Tone::NodeBg)),
                stroke: Some((Paint::Tone(Tone::NodeStroke), Stroke::new(1.5))),
            });
            let tp = Point::new(
                rect.center().x - f64::from(layout.width()) / 2.0,
                rect.center().y - f64::from(layout.height()) / 2.0,
            );
            items.push(Item::Text(tp, layout.clone(), part.label.clone()));
        }
        PartKind::Actor => {
            let head = Circle::new((cx, y0 + ACTOR_HEAD_R + 1.0), ACTOR_HEAD_R).to_path(0.1);
            items.push(Item::Shape {
                path: head,
                fill: Some(Paint::Tone(Tone::NodeBg)),
                stroke: Some((Paint::Tone(Tone::NodeStroke), Stroke::new(1.5))),
            });
            let neck = y0 + ACTOR_HEAD_R * 2.0 + 1.0;
            let hip = neck + 11.0;
            let mut body = BezPath::new();
            body.move_to((cx, neck));
            body.line_to((cx, hip));
            body.move_to((cx - 10.0, neck + 5.0));
            body.line_to((cx + 10.0, neck + 5.0));
            body.move_to((cx, hip));
            body.line_to((cx - 8.0, hip + 9.0));
            body.move_to((cx, hip));
            body.line_to((cx + 8.0, hip + 9.0));
            items.push(Item::Shape {
                path: body,
                fill: None,
                stroke: Some((Paint::Tone(Tone::NodeStroke), Stroke::new(1.5))),
            });
            let tp = Point::new(cx - f64::from(layout.width()) / 2.0, hip + 11.0);
            items.push(Item::Text(tp, layout.clone(), part.label.clone()));
        }
    }
}

fn draw_seq_line(items: &mut Vec<Item>, path: BezPath, style: MsgStyle) {
    let dotted = matches!(
        style,
        MsgStyle::DottedArrow | MsgStyle::DottedLine | MsgStyle::DottedCross | MsgStyle::DottedOpen
    );
    let stroke = if dotted {
        Stroke::new(1.6).with_dashes(0.0, [5.0, 4.0])
    } else {
        Stroke::new(1.6)
    };
    items.push(Item::Shape {
        path,
        fill: None,
        stroke: Some((Paint::Tone(Tone::Edge), stroke)),
    });
}

fn draw_seq_head(items: &mut Vec<Item>, tip: Point, dir: Vec2, style: MsgStyle) {
    let p = Vec2::new(-dir.y, dir.x);
    match style {
        MsgStyle::SolidArrow | MsgStyle::DottedArrow => {
            let back = tip - dir * 9.0;
            let mut path = BezPath::new();
            path.move_to(tip);
            path.line_to(back + p * 4.5);
            path.line_to(back - p * 4.5);
            path.close_path();
            items.push(Item::Shape {
                path,
                fill: Some(Paint::Tone(Tone::Edge)),
                stroke: None,
            });
        }
        MsgStyle::SolidOpen | MsgStyle::DottedOpen | MsgStyle::SolidLine | MsgStyle::DottedLine => {
            if matches!(style, MsgStyle::SolidLine | MsgStyle::DottedLine) {
                return;
            }
            let back = tip - dir * 9.0;
            let mut path = BezPath::new();
            path.move_to(back + p * 4.5);
            path.line_to(tip);
            path.line_to(back - p * 4.5);
            items.push(Item::Shape {
                path,
                fill: None,
                stroke: Some((Paint::Tone(Tone::Edge), Stroke::new(1.6))),
            });
        }
        MsgStyle::SolidCross | MsgStyle::DottedCross => {
            let d1 = (dir + p).normalize() * 5.0;
            let d2 = (dir - p).normalize() * 5.0;
            let c = tip - dir * 5.0;
            let mut path = BezPath::new();
            path.move_to(c - d1);
            path.line_to(c + d1);
            path.move_to(c - d2);
            path.line_to(c + d2);
            items.push(Item::Shape {
                path,
                fill: None,
                stroke: Some((Paint::Tone(Tone::Edge), Stroke::new(1.8))),
            });
        }
    }
}
