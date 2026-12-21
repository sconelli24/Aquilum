use super::model::{ArrowKind, Direction, Edge, Graph, LineStyle, NodeShape, clean_label};

pub(super) fn parse(lines: &[&str]) -> Result<Graph, String> {
    let mut graph = Graph::new(Direction::TopDown);
    let mut current_entity: Option<usize> = None;

    for (idx, raw) in lines.iter().enumerate() {
        let stripped = raw.split("%%").next().unwrap_or("").trim();
        if stripped.is_empty() || idx == 0 {
            continue;
        }
        if let Some(ent) = current_entity {
            if stripped == "}" {
                current_entity = None;
                continue;
            }
            if graph.nodes[ent].sections.is_empty() {
                graph.nodes[ent].sections.push(Vec::new());
            }
            graph.nodes[ent].sections[0].push(stripped.to_owned());
            continue;
        }

        if stripped.to_ascii_lowercase().starts_with("direction ") {
            if let Some(dir) = Direction::from_str(&stripped["direction".len()..]) {
                graph.direction = dir;
            }
            continue;
        }

        if let Some(name) = stripped.strip_suffix('{').map(str::trim) {
            if !name.is_empty() && !name.contains(char::is_whitespace) {
                let node = graph.set_node(name, Some(name.to_owned()), Some(NodeShape::EntityBox));
                current_entity = Some(node);
                continue;
            }
        }

        if let Some(rel) = parse_er_relation(stripped) {
            let from = ensure_entity(&mut graph, &rel.from);
            let to = ensure_entity(&mut graph, &rel.to);
            graph.edges.push(Edge {
                from,
                to,
                label: rel.label,
                start_label: None,
                end_label: None,
                style: rel.style,
                start_arrow: rel.start_arrow,
                end_arrow: rel.end_arrow,
            });
        }
    }

    graph.resolve_styles();
    Ok(graph)
}

fn ensure_entity(graph: &mut Graph, id: &str) -> usize {
    let idx = graph.ensure_node(id);
    graph.nodes[idx].shape = NodeShape::EntityBox;
    idx
}

struct ErRelation {
    from: String,
    to: String,
    style: LineStyle,
    start_arrow: ArrowKind,
    end_arrow: ArrowKind,
    label: Option<String>,
}

fn parse_er_relation(line: &str) -> Option<ErRelation> {
    let (expr, label) = match line.split_once(':') {
        Some((l, r)) => {
            let lbl = clean_label(r);
            (l.trim(), (!lbl.is_empty()).then_some(lbl))
        }
        None => (line.trim(), None),
    };

    let (from, rest) = split_entity_head(expr)?;
    let (start_arrow, style, end_arrow, after_op) = parse_crow_op(rest)?;
    let to = after_op.trim().trim_matches('"').to_owned();
    if to.is_empty() {
        return None;
    }
    Some(ErRelation {
        from,
        to,
        style,
        start_arrow,
        end_arrow,
        label,
    })
}

fn split_entity_head(s: &str) -> Option<(String, &str)> {
    let s = s.trim();
    if let Some(after) = s.strip_prefix('"') {
        let end = after.find('"')?;
        return Some((after[..end].to_owned(), after[end + 1..].trim_start()));
    }
    for (idx, ch) in s.char_indices() {
        if idx > 0 && (ch.is_whitespace() || parse_crow_op(&s[idx..]).is_some()) {
            return Some((s[..idx].to_owned(), s[idx..].trim_start()));
        }
    }
    None
}

fn parse_crow_op(s: &str) -> Option<(ArrowKind, LineStyle, ArrowKind, &str)> {
    let (left, rest) = take_crow(s)?;
    let (style, rest) = if let Some(r) = rest.strip_prefix("--") {
        (LineStyle::Solid, r)
    } else if let Some(r) = rest.strip_prefix("..") {
        (LineStyle::Dotted, r)
    } else {
        return None;
    };
    let (right, rest) = take_crow(rest)?;
    Some((left, style, right, rest))
}

fn take_crow(s: &str) -> Option<(ArrowKind, &str)> {
    const CARDS: &[(&str, ArrowKind)] = &[
        ("||", ArrowKind::CrowOne),
        ("|o", ArrowKind::CrowZeroOne),
        ("o|", ArrowKind::CrowZeroOne),
        ("}|", ArrowKind::CrowOneMany),
        ("|{", ArrowKind::CrowOneMany),
        ("}o", ArrowKind::CrowZeroMany),
        ("o{", ArrowKind::CrowZeroMany),
    ];
    for &(tok, kind) in CARDS {
        if let Some(rest) = s.strip_prefix(tok) {
            return Some((kind, rest));
        }
    }
    None
}
