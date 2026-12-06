use masonry::core::BrushIndex;
use masonry::kurbo::{BezPath, Point, Rect, Shape, Stroke};
use masonry::parley::Layout;

use super::centered_layout;
use super::model::clean_label;
use crate::ui::editor::embed::drawing::{Drawing, Item, Paint, Tone};
use crate::ui::editor::embed::{Font, Spec};
use crate::ui::editor::markdown;

const PAD: f64 = 24.0;
const H_GAP: f64 = 48.0;
const V_GAP: f64 = 16.0;
const NODE_PAD_X: f64 = 16.0;
const NODE_PAD_Y: f64 = 9.0;

#[derive(Clone, Copy)]
enum MindShape {
    Rounded,
    Rect,
    Circle,
    Pill,
}

struct MindNode {
    label: String,
    shape: MindShape,
    children: Vec<MindNode>,
}

struct MeasuredMind {
    label: String,
    shape: MindShape,
    layout: Layout<BrushIndex>,
    w: f64,
    h: f64,
    subtree_h: f64,
    children: Vec<MeasuredMind>,
}

const BRANCH_TONES: [(Tone, Tone); 6] = [
    (Tone::Info, Tone::InfoSubtle),
    (Tone::Success, Tone::SuccessSubtle),
    (Tone::Warning, Tone::WarningSubtle),
    (Tone::Idea, Tone::IdeaSubtle),
    (Tone::Accent, Tone::AccentSubtle),
    (Tone::Danger, Tone::DangerSubtle),
];

pub(super) fn render(lines: &[&str], available: f64, make: &mut dyn FnMut(&Spec) -> Layout<BrushIndex>) -> Result<Drawing, String> {
    let root = parse(lines)?;
    let mut measured = measure(root, 0, make);
    compute_subtree_heights(&mut measured);

    let mut max_x = 0.0_f64;
    let total_h = measured.subtree_h + PAD * 2.0;

    let mut edges = Vec::new();
    let mut nodes = Vec::new();
    place_node(&measured, PAD, PAD, None, 0, 0, &mut max_x, &mut edges, &mut nodes);

    let content_w = max_x + PAD;
    let (scale, card_w, card_h, dx, dy) = super::fit_card(available, content_w, total_h, 120.0);

    let mut items = Vec::with_capacity(edges.len() + nodes.len() * 2);
    for (mut path, tone) in edges {
        path.apply_affine(masonry::kurbo::Affine::translate((dx, dy)));
        items.push(Item::Shape {
            path,
            fill: None,
            stroke: Some((Paint::Tone(tone), Stroke::new(2.0))),
        });
    }
    for (rect, shape, stroke_tone, fill_tone, layout, text) in nodes {
        let rect = rect + masonry::kurbo::Vec2::new(dx, dy);
        let radius = match shape {
            MindShape::Rect => 4.0,
            MindShape::Rounded => 10.0,
            MindShape::Circle | MindShape::Pill => rect.height() / 2.0,
        };
        items.push(Item::Shape {
            path: rect.to_rounded_rect(radius).to_path(0.1),
            fill: Some(Paint::Tone(fill_tone)),
            stroke: Some((Paint::Tone(stroke_tone), Stroke::new(1.6))),
        });
        let tp = Point::new(
            rect.center().x - f64::from(layout.width()) / 2.0,
            rect.center().y - f64::from(layout.height()) / 2.0,
        );
        items.push(Item::Text(tp, layout, text));
    }

    let mut drawing = Drawing::card(available.max(1.0), card_h, items);
    drawing.width = card_w;
    drawing.scale = scale;
    Ok(drawing)
}

fn parse(lines: &[&str]) -> Result<MindNode, String> {
    let mut stack: Vec<(usize, MindNode)> = Vec::new();
    for (idx, raw) in lines.iter().enumerate() {
        let stripped = raw.split("%%").next().unwrap_or("");
        if stripped.trim().is_empty() || idx == 0 {
            continue;
        }
        if stripped.trim_start().starts_with("::icon(") || stripped.trim_start().starts_with(":::") {
            continue;
        }
        let indent = stripped
            .chars()
            .take_while(|c| c.is_whitespace())
            .map(|c| if c == '\t' { 4 } else { 1 })
            .sum::<usize>();
        let (label, shape) = parse_mind_label(stripped.trim());
        if label.is_empty() {
            continue;
        }
        let node = MindNode { label, shape, children: Vec::new() };
        while stack.len() > 1 && stack.last().unwrap().0 >= indent {
            let (_, child) = stack.pop().unwrap();
            stack.last_mut().unwrap().1.children.push(child);
        }
        if stack.len() == 1 && stack[0].0 >= indent && !stack[0].1.children.is_empty() {
            // Multiple roots aren't standard in mindmap; attach under first root.
            stack[0].1.children.push(node);
        } else {
            stack.push((indent, node));
        }
    }
    while stack.len() > 1 {
        let (_, child) = stack.pop().unwrap();
        stack.last_mut().unwrap().1.children.push(child);
    }
    stack
        .pop()
        .map(|(_, root)| root)
        .ok_or_else(|| "Empty mindmap".to_owned())
}

fn parse_mind_label(raw: &str) -> (String, MindShape) {
    let s = raw.split(":::").next().unwrap_or(raw).trim();
    // Strip optional root id prefix before delimiters like `root((Topic))`
    let after_id = if let Some(pos) = s.find(['(', '[', '{', ')']) {
        let prefix = &s[..pos];
        if !prefix.is_empty() && prefix.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '-') {
            &s[pos..]
        } else {
            s
        }
    } else {
        s
    };
    const DELIMS: &[(&str, &str, MindShape)] = &[
        ("((", "))", MindShape::Circle),
        ("(", ")", MindShape::Rounded),
        ("[", "]", MindShape::Rect),
        ("{{", "}}", MindShape::Rounded),
        (")", "(", MindShape::Pill),
    ];
    for &(open, close, shape) in DELIMS {
        if let Some(inner) = after_id.strip_prefix(open).and_then(|r| r.strip_suffix(close)) {
            return (clean_label(inner), shape);
        }
    }
    (clean_label(s), MindShape::Rounded)
}

fn measure(node: MindNode, depth: usize, make: &mut dyn FnMut(&Spec) -> Layout<BrushIndex>) -> MeasuredMind {
    let layout = centered_layout(&node.label, Font::Ui(13), markdown::TEXT, depth == 0, 180.0, make);
    let w = (f64::from(layout.width()) + NODE_PAD_X * 2.0).max(56.0);
    let h = (f64::from(layout.height()) + NODE_PAD_Y * 2.0).max(34.0);
    let children = node
        .children
        .into_iter()
        .map(|c| measure(c, depth + 1, make))
        .collect();
    MeasuredMind {
        label: node.label,
        shape: node.shape,
        layout,
        w,
        h,
        subtree_h: h,
        children,
    }
}

fn compute_subtree_heights(node: &mut MeasuredMind) {
    if node.children.is_empty() {
        node.subtree_h = node.h;
        return;
    }
    let mut sum = 0.0;
    for child in &mut node.children {
        compute_subtree_heights(child);
        sum += child.subtree_h;
    }
    sum += (node.children.len().saturating_sub(1)) as f64 * V_GAP;
    node.subtree_h = node.h.max(sum);
}

#[allow(clippy::too_many_arguments)]
fn place_node(
    node: &MeasuredMind,
    x: f64,
    y_top: f64,
    parent_right: Option<Point>,
    depth: usize,
    branch_idx: usize,
    max_x: &mut f64,
    edges: &mut Vec<(BezPath, Tone)>,
    nodes: &mut Vec<(Rect, MindShape, Tone, Tone, Layout<BrushIndex>, String)>,
) {
    let cy = y_top + node.subtree_h / 2.0;
    let rect = Rect::new(x, cy - node.h / 2.0, x + node.w, cy + node.h / 2.0);
    *max_x = max_x.max(rect.x1);

    let (stroke_tone, fill_tone) = if depth == 0 {
        (Tone::NodeStroke, Tone::AccentSubtle)
    } else {
        BRANCH_TONES[branch_idx % BRANCH_TONES.len()]
    };

    if let Some(p) = parent_right {
        let c_left = Point::new(rect.x0, rect.center().y);
        let mid_x = (p.x + c_left.x) / 2.0;
        let mut path = BezPath::new();
        path.move_to(p);
        path.curve_to(Point::new(mid_x, p.y), Point::new(mid_x, c_left.y), c_left);
        edges.push((path, stroke_tone));
    }

    nodes.push((rect, node.shape, stroke_tone, fill_tone, node.layout.clone(), node.label.clone()));

    let mut cur_y = y_top + (node.subtree_h - children_total_h(&node.children)) / 2.0;
    let p_right = Point::new(rect.x1, rect.center().y);
    for (i, child) in node.children.iter().enumerate() {
        let next_branch = if depth == 0 { i } else { branch_idx };
        place_node(child, rect.x1 + H_GAP, cur_y, Some(p_right), depth + 1, next_branch, max_x, edges, nodes);
        cur_y += child.subtree_h + V_GAP;
    }
}

fn children_total_h(children: &[MeasuredMind]) -> f64 {
    if children.is_empty() {
        return 0.0;
    }
    children.iter().map(|c| c.subtree_h).sum::<f64>() + (children.len() - 1) as f64 * V_GAP
}
