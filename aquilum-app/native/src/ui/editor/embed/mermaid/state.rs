use super::model::{
    ArrowKind, Direction, Edge, Graph, LineStyle, NodeShape, Subgraph, clean_label, parse_style_attrs,
};

pub(super) fn parse(lines: &[&str]) -> Result<Graph, String> {
    let mut graph = Graph::new(Direction::TopDown);
    let mut sg_stack: Vec<usize> = Vec::new();
    let mut in_note = false;

    for (idx, raw) in lines.iter().enumerate() {
        let stripped = raw.split("%%").next().unwrap_or("").trim();
        if stripped.is_empty() {
            continue;
        }
        if idx == 0 {
            continue;
        }
        let lower = stripped.to_ascii_lowercase();
        if in_note {
            if lower == "end note" {
                in_note = false;
            }
            continue;
        }
        if lower.starts_with("note ") && !stripped.contains(':') {
            in_note = true;
            continue;
        }
        if lower.starts_with("note ") {
            continue;
        }
        if stripped == "}" {
            sg_stack.pop();
            continue;
        }
        if lower.starts_with("direction ") {
            if let Some(dir) = Direction::from_str(&stripped["direction".len()..]) {
                if let Some(&sg) = sg_stack.last() {
                    graph.subgraphs[sg].direction = Some(dir);
                } else {
                    graph.direction = dir;
                }
            }
            continue;
        }
        if lower.starts_with("classdef ") {
            let rest = stripped["classdef".len()..].trim();
            if let Some((name, attrs)) = rest.split_once(char::is_whitespace) {
                graph.class_defs.insert(name.trim().to_owned(), parse_style_attrs(attrs));
            }
            continue;
        }
        if lower.starts_with("class ") {
            let rest = stripped["class".len()..].trim();
            if let Some((targets, cls)) = rest.split_once(char::is_whitespace) {
                for id in targets.split(',') {
                    let id = id.trim();
                    if !id.is_empty() {
                        let node = graph.ensure_node(id);
                        attach(&mut graph, &sg_stack, node);
                        graph.nodes[node].classes.push(cls.trim().to_owned());
                    }
                }
            }
            continue;
        }
        if lower.starts_with("state ") {
            let rest = stripped["state ".len()..].trim();
            if let Some(head) = rest.strip_suffix('{').map(str::trim) {
                let (id, title) = parse_state_decl(head);
                let parent = sg_stack.last().copied();
                let sg_idx = graph.subgraphs.len();
                graph.subgraphs.push(Subgraph {
                    id,
                    title,
                    parent,
                    nodes: Vec::new(),
                    direction: None,
                });
                sg_stack.push(sg_idx);
                continue;
            }
            let (id, title) = parse_state_decl(rest);
            let node = graph.set_node(&id, Some(title), Some(NodeShape::Rounded));
            attach(&mut graph, &sg_stack, node);
            continue;
        }

        if let Some((lhs, rhs)) = stripped.split_once("-->") {
            let lhs = lhs.trim();
            let (rhs, label) = match rhs.split_once(':') {
                Some((r, l)) => (r.trim(), Some(clean_label(l))),
                None => (rhs.trim(), None),
            };
            let from = resolve_state_node(&mut graph, &sg_stack, lhs, true);
            let to = resolve_state_node(&mut graph, &sg_stack, rhs, false);
            graph.edges.push(Edge {
                from,
                to,
                label,
                start_label: None,
                end_label: None,
                style: LineStyle::Solid,
                start_arrow: ArrowKind::None,
                end_arrow: ArrowKind::Normal,
            });
            continue;
        }

        if let Some((id, desc)) = stripped.split_once(':') {
            let id = id.trim();
            if !id.is_empty() && !id.contains(char::is_whitespace) {
                let node = graph.set_node(id, Some(clean_label(desc)), Some(NodeShape::Rounded));
                attach(&mut graph, &sg_stack, node);
            }
        }
    }

    for node in &mut graph.nodes {
        if node.shape == NodeShape::Rect {
            node.shape = NodeShape::Rounded;
        }
    }
    graph.resolve_styles();
    Ok(graph)
}

fn parse_state_decl(s: &str) -> (String, String) {
    let trimmed = s.trim();
    if let Some((left, right)) = split_as(trimmed) {
        return (right.trim().to_owned(), clean_label(left));
    }
    if let Some((id, rest)) = trimmed.split_once(':') {
        return (id.trim().to_owned(), clean_label(rest));
    }
    let clean = clean_label(trimmed);
    (clean.clone(), clean)
}

fn split_as(s: &str) -> Option<(&str, &str)> {
    let lower = s.to_ascii_lowercase();
    let pos = lower.find(" as ")?;
    Some((&s[..pos], &s[pos + 4..]))
}

fn resolve_state_node(graph: &mut Graph, stack: &[usize], raw: &str, is_source: bool) -> usize {
    let trimmed = raw.trim();
    let scope = stack.last().map_or("root", |&i| graph.subgraphs[i].id.as_str()).to_owned();
    if trimmed == "[*]" {
        let (id, shape) = if is_source {
            (format!("__start_{scope}"), NodeShape::StartDot)
        } else {
            (format!("__end_{scope}"), NodeShape::EndDot)
        };
        let idx = graph.set_node(&id, Some(String::new()), Some(shape));
        attach(graph, stack, idx);
        return idx;
    }
    let (id, shape) = match trimmed.split_once(":::") {
        Some((id, cls)) => {
            let idx = graph.set_node(id.trim(), None, Some(NodeShape::Rounded));
            graph.nodes[idx].classes.push(cls.trim().to_owned());
            attach(graph, stack, idx);
            return idx;
        }
        None => (trimmed, NodeShape::Rounded),
    };
    let idx = graph.set_node(id, None, Some(shape));
    attach(graph, stack, idx);
    idx
}

fn attach(graph: &mut Graph, stack: &[usize], node: usize) {
    if let Some(&sg) = stack.last() {
        let already = graph.subgraphs.iter().any(|s| s.nodes.contains(&node));
        if !already {
            graph.subgraphs[sg].nodes.push(node);
        }
    }
}
