use std::collections::HashMap;

use masonry::peniko::Color;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(super) enum Direction {
    #[default]
    TopDown,
    BottomTop,
    LeftRight,
    RightLeft,
}

impl Direction {
    pub(super) fn from_str(s: &str) -> Option<Self> {
        match s.trim().to_ascii_uppercase().as_str() {
            "TD" | "TB" => Some(Self::TopDown),
            "BT" => Some(Self::BottomTop),
            "LR" => Some(Self::LeftRight),
            "RL" => Some(Self::RightLeft),
            _ => None,
        }
    }

    pub(super) fn is_horizontal(self) -> bool {
        matches!(self, Self::LeftRight | Self::RightLeft)
    }

    pub(super) fn is_reversed(self) -> bool {
        matches!(self, Self::BottomTop | Self::RightLeft)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(super) enum NodeShape {
    #[default]
    Rect,
    Rounded,
    Stadium,
    Subroutine,
    Cylinder,
    Circle,
    DoubleCircle,
    Diamond,
    Hexagon,
    Parallelogram,
    ParallelogramAlt,
    Trapezoid,
    TrapezoidAlt,
    Asymmetric,
    StartDot,
    EndDot,
    ClassBox,
    EntityBox,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct NodeStyle {
    pub(super) fill: Option<Color>,
    pub(super) stroke: Option<Color>,
    pub(super) stroke_width: Option<f64>,
    pub(super) color: Option<Color>,
    pub(super) dashed: bool,
}

impl NodeStyle {
    pub(super) fn merge_from(&mut self, other: &Self) {
        if other.fill.is_some() {
            self.fill = other.fill;
        }
        if other.stroke.is_some() {
            self.stroke = other.stroke;
        }
        if other.stroke_width.is_some() {
            self.stroke_width = other.stroke_width;
        }
        if other.color.is_some() {
            self.color = other.color;
        }
        if other.dashed {
            self.dashed = true;
        }
    }
}

#[derive(Clone, Debug)]
pub(super) struct Node {
    pub(super) label: String,
    pub(super) shape: NodeShape,
    pub(super) style: NodeStyle,
    pub(super) explicit_style: NodeStyle,
    pub(super) classes: Vec<String>,
    pub(super) sections: Vec<Vec<String>>,
    pub(super) explicitly_labeled: bool,
}

impl Node {
    fn new(id: String) -> Self {
        Self {
            label: id,
            shape: NodeShape::Rect,
            style: NodeStyle::default(),
            explicit_style: NodeStyle::default(),
            classes: Vec::new(),
            sections: Vec::new(),
            explicitly_labeled: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(super) enum LineStyle {
    #[default]
    Solid,
    Dotted,
    Thick,
    Invisible,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(super) enum ArrowKind {
    #[default]
    None,
    Normal,
    Circle,
    Cross,
    FilledDiamond,
    HollowDiamond,
    HollowTriangle,
    CrowOne,
    CrowZeroOne,
    CrowZeroMany,
    CrowOneMany,
}

#[derive(Clone, Debug)]
pub(super) struct Edge {
    pub(super) from: usize,
    pub(super) to: usize,
    pub(super) label: Option<String>,
    pub(super) start_label: Option<String>,
    pub(super) end_label: Option<String>,
    pub(super) style: LineStyle,
    pub(super) start_arrow: ArrowKind,
    pub(super) end_arrow: ArrowKind,
}

#[derive(Clone, Debug)]
pub(super) struct Subgraph {
    pub(super) id: String,
    pub(super) title: String,
    pub(super) parent: Option<usize>,
    pub(super) nodes: Vec<usize>,
    pub(super) direction: Option<Direction>,
}

#[derive(Clone, Debug, Default)]
pub(super) struct Graph {
    pub(super) direction: Direction,
    pub(super) nodes: Vec<Node>,
    pub(super) edges: Vec<Edge>,
    pub(super) subgraphs: Vec<Subgraph>,
    pub(super) class_defs: HashMap<String, NodeStyle>,
    index: HashMap<String, usize>,
}

impl Graph {
    pub(super) fn new(direction: Direction) -> Self {
        Self { direction, ..Default::default() }
    }

    pub(super) fn ensure_node(&mut self, id: &str) -> usize {
        if let Some(&idx) = self.index.get(id) {
            return idx;
        }
        let idx = self.nodes.len();
        self.nodes.push(Node::new(id.to_owned()));
        self.index.insert(id.to_owned(), idx);
        idx
    }

    #[cfg(test)]
    pub(super) fn node_index(&self, id: &str) -> Option<usize> {
        self.index.get(id).copied()
    }

    pub(super) fn set_node(&mut self, id: &str, label: Option<String>, shape: Option<NodeShape>) -> usize {
        let idx = self.ensure_node(id);
        if let Some(label) = label {
            self.nodes[idx].label = label;
            self.nodes[idx].explicitly_labeled = true;
        }
        if let Some(shape) = shape {
            self.nodes[idx].shape = shape;
        }
        idx
    }

    pub(super) fn resolve_styles(&mut self) {
        for node in &mut self.nodes {
            let mut merged = NodeStyle::default();
            for class in &node.classes {
                if let Some(def) = self.class_defs.get(class) {
                    merged.merge_from(def);
                }
            }
            merged.merge_from(&node.explicit_style);
            node.style = merged;
        }
    }
}

pub(super) fn clean_label(raw: &str) -> String {
    let trimmed = raw.trim();
    let unquoted = if (trimmed.starts_with('"') && trimmed.ends_with('"') && trimmed.len() >= 2)
        || (trimmed.starts_with('\'') && trimmed.ends_with('\'') && trimmed.len() >= 2)
    {
        &trimmed[1..trimmed.len() - 1]
    } else {
        trimmed
    };
    let mut out = unquoted
        .replace("<br/>", "\n")
        .replace("<br />", "\n")
        .replace("<BR/>", "\n")
        .replace("<BR />", "\n")
        .replace("<br>", "\n")
        .replace("<BR>", "\n")
        .replace("\\n", "\n")
        .replace("\\\"", "\"");
    // Unescape Mermaid entity codes lightly if present
    if out.contains("#quot;") {
        out = out.replace("#quot;", "\"");
    }
    if out.contains("#amp;") {
        out = out.replace("#amp;", "&");
    }
    out
}

pub(super) fn parse_style_attrs(attrs: &str) -> NodeStyle {
    let mut style = NodeStyle::default();
    for part in attrs.split(',') {
        let Some((k, v)) = part.split_once(':') else { continue };
        let key = k.trim().to_ascii_lowercase();
        let val = v.trim();
        match key.as_str() {
            "fill" => style.fill = parse_color(val),
            "stroke" => style.stroke = parse_color(val),
            "color" => style.color = parse_color(val),
            "stroke-width" => {
                let num = val.trim_end_matches("px").trim();
                if let Ok(w) = num.parse::<f64>() {
                    style.stroke_width = Some(w.clamp(0.5, 8.0));
                }
            }
            "stroke-dasharray" => {
                if !val.is_empty() && val != "0" && val != "none" {
                    style.dashed = true;
                }
            }
            _ => {}
        }
    }
    style
}

pub(super) fn parse_color(raw: &str) -> Option<Color> {
    let s = raw.trim().trim_end_matches(';').trim();
    if s.eq_ignore_ascii_case("none") || s.eq_ignore_ascii_case("transparent") {
        return Some(Color::TRANSPARENT);
    }
    if let Some(hex) = s.strip_prefix('#') {
        let byte = |a: usize, b: usize| u8::from_str_radix(&hex[a..b], 16).ok();
        return match hex.len() {
            3 => {
                let r = u8::from_str_radix(&hex[0..1], 16).ok()? * 17;
                let g = u8::from_str_radix(&hex[1..2], 16).ok()? * 17;
                let b = u8::from_str_radix(&hex[2..3], 16).ok()? * 17;
                Some(Color::from_rgba8(r, g, b, 255))
            }
            6 => Some(Color::from_rgba8(byte(0, 2)?, byte(2, 4)?, byte(4, 6)?, 255)),
            8 => Some(Color::from_rgba8(byte(0, 2)?, byte(2, 4)?, byte(4, 6)?, byte(6, 8)?)),
            _ => None,
        };
    }
    if let Some(inner) = s.strip_prefix("rgb(").and_then(|r| r.strip_suffix(')')) {
        let nums: Vec<u8> = inner.split(',').filter_map(|p| p.trim().parse::<f32>().ok()).map(|v| v.clamp(0.0, 255.0) as u8).collect();
        if nums.len() == 3 {
            return Some(Color::from_rgba8(nums[0], nums[1], nums[2], 255));
        }
    }
    if let Some(inner) = s.strip_prefix("rgba(").and_then(|r| r.strip_suffix(')')) {
        let parts: Vec<&str> = inner.split(',').collect();
        if parts.len() == 4 {
            let r = parts[0].trim().parse::<f32>().ok()?.clamp(0.0, 255.0) as u8;
            let g = parts[1].trim().parse::<f32>().ok()?.clamp(0.0, 255.0) as u8;
            let b = parts[2].trim().parse::<f32>().ok()?.clamp(0.0, 255.0) as u8;
            let a = (parts[3].trim().parse::<f32>().ok()?.clamp(0.0, 1.0) * 255.0).round() as u8;
            return Some(Color::from_rgba8(r, g, b, a));
        }
    }
    let rgb = match s.to_ascii_lowercase().as_str() {
        "black" => [0, 0, 0],
        "white" => [255, 255, 255],
        "red" => [239, 68, 68],
        "green" => [34, 197, 94],
        "blue" => [59, 130, 246],
        "yellow" => [250, 204, 21],
        "orange" => [249, 115, 22],
        "purple" => [168, 85, 247],
        "pink" => [236, 72, 153],
        "teal" => [20, 184, 166],
        "cyan" | "aqua" => [6, 182, 212],
        "gray" | "grey" => [156, 163, 175],
        "lightgray" | "lightgrey" => [229, 231, 235],
        "darkgray" | "darkgrey" => [75, 85, 99],
        "gold" => [245, 158, 11],
        "coral" => [255, 127, 80],
        "salmon" => [250, 128, 114],
        "indigo" => [99, 102, 241],
        "violet" => [139, 92, 246],
        "lime" => [132, 204, 22],
        "navy" => [30, 58, 138],
        "olive" => [132, 132, 0],
        "maroon" => [128, 0, 0],
        "silver" => [192, 192, 192],
        "brown" => [165, 42, 42],
        "tan" => [210, 180, 140],
        "beige" => [245, 245, 220],
        "lavender" => [230, 230, 250],
        "lightgreen" => [187, 247, 208],
        "lightblue" => [191, 219, 254],
        "lightyellow" => [254, 249, 195],
        "lightcoral" => [254, 202, 202],
        _ => return None,
    };
    Some(Color::from_rgba8(rgb[0], rgb[1], rgb[2], 255))
}
