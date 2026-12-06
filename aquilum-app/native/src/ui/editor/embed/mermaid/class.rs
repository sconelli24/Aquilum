use super::model::{ArrowKind, Direction, Edge, Graph, LineStyle, NodeShape, Subgraph, clean_label};

pub(super) fn parse(lines: &[&str]) -> Result<Graph, String> {
    let mut graph = Graph::new(Direction::TopDown);
    let mut current_class: Option<usize> = None;
    let mut current_ns: Option<usize> = None;

    for (idx, raw) in lines.iter().enumerate() {
        let stripped = raw.split("%%").next().unwrap_or("").trim();
        if stripped.is_empty() || idx == 0 {
            continue;
        }
        let lower = stripped.to_ascii_lowercase();

        if let Some(class_idx) = current_class {
            if stripped == "}" {
                current_class = None;
                continue;
            }
            push_member(&mut graph, class_idx, stripped);
            continue;
        }

        if stripped == "}" {
            current_ns = None;
            continue;
        }

        if lower.starts_with("direction ") {
            if let Some(dir) = Direction::from_str(&stripped["direction".len()..]) {
                graph.direction = dir;
            }
            continue;
        }

        if lower.starts_with("namespace ") && stripped.ends_with('{') {
            let name = stripped["namespace".len()..stripped.len() - 1].trim().to_owned();
            let sg_idx = graph.subgraphs.len();
            graph.subgraphs.push(Subgraph {
                id: name.clone(),
                title: name,
                parent: None,
                nodes: Vec::new(),
                direction: None,
            });
            current_ns = Some(sg_idx);
            continue;
        }

        if lower.starts_with("class ") {
            let rest = stripped["class".len()..].trim();
            let opens = rest.ends_with('{');
            let header = if opens { rest[..rest.len() - 1].trim() } else { rest };
            let (id, display) = parse_class_header(header);
            let node_idx = graph.set_node(&id, Some(display), Some(NodeShape::ClassBox));
            attach_ns(&mut graph, current_ns, node_idx);
            if opens {
                current_class = Some(node_idx);
            }
            continue;
        }

        if lower.starts_with("note ") || lower.starts_with("link ") || lower.starts_with("click ") {
            continue;
        }

        if let Some(rel) = parse_relation(stripped) {
            let from = ensure_class_node(&mut graph, &rel.from, current_ns);
            let to = ensure_class_node(&mut graph, &rel.to, current_ns);
            graph.edges.push(Edge {
                from,
                to,
                label: rel.label,
                start_label: rel.start_card,
                end_label: rel.end_card,
                style: rel.style,
                start_arrow: rel.start_arrow,
                end_arrow: rel.end_arrow,
            });
            continue;
        }

        if let Some((lhs, rhs)) = stripped.split_once(':') {
            let id = lhs.trim();
            let member = rhs.trim();
            if !id.is_empty() && !id.contains(char::is_whitespace) && !member.is_empty() {
                let node_idx = ensure_class_node(&mut graph, id, current_ns);
                push_member(&mut graph, node_idx, member);
            }
        }
    }

    graph.resolve_styles();
    Ok(graph)
}

fn ensure_class_node(graph: &mut Graph, id: &str, ns: Option<usize>) -> usize {
    let idx = graph.ensure_node(id);
    graph.nodes[idx].shape = NodeShape::ClassBox;
    attach_ns(graph, ns, idx);
    idx
}

fn attach_ns(graph: &mut Graph, ns: Option<usize>, node: usize) {
    if let Some(sg) = ns {
        if !graph.subgraphs[sg].nodes.contains(&node) {
            graph.subgraphs[sg].nodes.push(node);
        }
    }
}

fn parse_class_header(header: &str) -> (String, String) {
    if let Some(pos) = header.find('[') {
        if header.ends_with(']') {
            let id = header[..pos].trim().to_owned();
            let label = clean_label(&header[pos + 1..header.len() - 1]);
            return (id, label);
        }
    }
    let clean = header.split('~').next().unwrap_or(header).trim();
    (clean.to_owned(), header.trim().to_owned())
}

fn push_member(graph: &mut Graph, idx: usize, member: &str) {
    let node = &mut graph.nodes[idx];
    if member.starts_with("<<") && member.ends_with(">>") {
        if !node.label.starts_with("<<") {
            node.label = format!("{member}\n{}", node.label);
        }
        return;
    }
    if node.sections.is_empty() {
        node.sections.push(Vec::new());
        node.sections.push(Vec::new());
    }
    if member.contains('(') {
        node.sections[1].push(member.to_owned());
    } else {
        node.sections[0].push(member.to_owned());
    }
}

struct ParsedRelation {
    from: String,
    to: String,
    start_card: Option<String>,
    end_card: Option<String>,
    style: LineStyle,
    start_arrow: ArrowKind,
    end_arrow: ArrowKind,
    label: Option<String>,
}

const OPS: &[(&str, LineStyle, ArrowKind, ArrowKind)] = &[
    ("<|--", LineStyle::Solid, ArrowKind::HollowTriangle, ArrowKind::None),
    ("--|>", LineStyle::Solid, ArrowKind::None, ArrowKind::HollowTriangle),
    ("<|..", LineStyle::Dotted, ArrowKind::HollowTriangle, ArrowKind::None),
    ("..|>", LineStyle::Dotted, ArrowKind::None, ArrowKind::HollowTriangle),
    ("*--", LineStyle::Solid, ArrowKind::FilledDiamond, ArrowKind::None),
    ("--*", LineStyle::Solid, ArrowKind::None, ArrowKind::FilledDiamond),
    ("o--", LineStyle::Solid, ArrowKind::HollowDiamond, ArrowKind::None),
    ("--o", LineStyle::Solid, ArrowKind::None, ArrowKind::HollowDiamond),
    ("<--", LineStyle::Solid, ArrowKind::Normal, ArrowKind::None),
    ("-->", LineStyle::Solid, ArrowKind::None, ArrowKind::Normal),
    ("<..", LineStyle::Dotted, ArrowKind::Normal, ArrowKind::None),
    ("..>", LineStyle::Dotted, ArrowKind::None, ArrowKind::Normal),
    ("--", LineStyle::Solid, ArrowKind::None, ArrowKind::None),
    ("..", LineStyle::Dotted, ArrowKind::None, ArrowKind::None),
];

fn parse_relation(line: &str) -> Option<ParsedRelation> {
    let (expr, label) = match line.split_once(':') {
        Some((l, r)) => {
            let lbl = clean_label(r);
            (l.trim(), (!lbl.is_empty()).then_some(lbl))
        }
        None => (line.trim(), None),
    };

    for &(op, style, start_arrow, end_arrow) in OPS {
        if let Some(pos) = expr.find(op) {
            let left = expr[..pos].trim();
            let right = expr[pos + op.len()..].trim();
            let (from, start_card) = split_left_card(left)?;
            let (end_card, to) = split_right_card(right)?;
            return Some(ParsedRelation {
                from,
                to,
                start_card,
                end_card,
                style,
                start_arrow,
                end_arrow,
                label,
            });
        }
    }
    None
}

fn split_left_card(s: &str) -> Option<(String, Option<String>)> {
    if s.ends_with('"') {
        let without_end = &s[..s.len() - 1];
        if let Some(q) = without_end.rfind('"') {
            let id = without_end[..q].trim();
            let card = without_end[q + 1..].trim();
            if !id.is_empty() {
                return Some((id.to_owned(), Some(card.to_owned())));
            }
        }
    }
    let id = s.split_whitespace().next()?;
    Some((id.to_owned(), None))
}

fn split_right_card(s: &str) -> Option<(Option<String>, String)> {
    if let Some(after) = s.strip_prefix('"') {
        if let Some(q) = after.find('"') {
            let card = after[..q].trim();
            let id = after[q + 1..].trim();
            if !id.is_empty() {
                return Some((Some(card.to_owned()), id.to_owned()));
            }
        }
    }
    let id = s.split_whitespace().next()?;
    Some((None, id.to_owned()))
}
