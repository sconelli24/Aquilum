use super::model::{
    ArrowKind, Direction, Edge, Graph, LineStyle, NodeShape, clean_label, parse_style_attrs,
};

pub(super) fn parse(lines: &[&str]) -> Result<Graph, String> {
    let mut graph = Graph::new(Direction::TopDown);
    let mut statements = Vec::new();
    for (idx, raw) in lines.iter().enumerate() {
        let stripped = strip_comment(raw);
        let trimmed = stripped.trim();
        if trimmed.is_empty() {
            continue;
        }
        if idx == 0 {
            let (dir, rest) = parse_header(trimmed);
            graph.direction = dir;
            if !rest.is_empty() {
                split_semicolons(rest, &mut statements);
            }
            continue;
        }
        split_semicolons(trimmed, &mut statements);
    }

    let mut subgraph_stack: Vec<usize> = Vec::new();

    for stmt in statements {
        let s = stmt.trim();
        if s.is_empty() {
            continue;
        }
        let lower = s.to_ascii_lowercase();
        if lower == "end" {
            subgraph_stack.pop();
            continue;
        }
        if lower.starts_with("subgraph") && is_kw_boundary(&lower, "subgraph") {
            let rest = s["subgraph".len()..].trim();
            let (id, title) = parse_subgraph_header(rest, graph.subgraphs.len());
            let parent = subgraph_stack.last().copied();
            let idx = graph.subgraphs.len();
            graph.subgraphs.push(super::model::Subgraph {
                id,
                title,
                parent,
                nodes: Vec::new(),
                direction: None,
            });
            subgraph_stack.push(idx);
            continue;
        }
        if lower.starts_with("direction") && is_kw_boundary(&lower, "direction") {
            if let Some(dir) = Direction::from_str(&s["direction".len()..]) {
                if let Some(&sg) = subgraph_stack.last() {
                    graph.subgraphs[sg].direction = Some(dir);
                } else {
                    graph.direction = dir;
                }
            }
            continue;
        }
        if lower.starts_with("classdef") && is_kw_boundary(&lower, "classdef") {
            let rest = s["classdef".len()..].trim();
            if let Some((name, attrs)) = split_first_ws(rest) {
                graph.class_defs.insert(name.to_owned(), parse_style_attrs(attrs));
            }
            continue;
        }
        if lower.starts_with("class") && is_kw_boundary(&lower, "class") {
            let rest = s["class".len()..].trim();
            if let Some((targets, class_name)) = split_first_ws(rest) {
                let class_name = class_name.trim().to_owned();
                for target in targets.split(',') {
                    let id = target.trim();
                    if !id.is_empty() {
                        let idx = graph.ensure_node(id);
                        attach_subgraph(&mut graph, &subgraph_stack, idx);
                        if !graph.nodes[idx].classes.contains(&class_name) {
                            graph.nodes[idx].classes.push(class_name.clone());
                        }
                    }
                }
            }
            continue;
        }
        if lower.starts_with("style") && is_kw_boundary(&lower, "style") {
            let rest = s["style".len()..].trim();
            if let Some((target, attrs)) = split_first_ws(rest) {
                let style = parse_style_attrs(attrs);
                for id in target.split(',') {
                    let id = id.trim();
                    if !id.is_empty() {
                        let idx = graph.ensure_node(id);
                        attach_subgraph(&mut graph, &subgraph_stack, idx);
                        graph.nodes[idx].explicit_style.merge_from(&style);
                    }
                }
            }
            continue;
        }
        if lower.starts_with("linkstyle")
            || lower.starts_with("click")
            || lower.starts_with("acctitle")
            || lower.starts_with("accdescr")
        {
            continue;
        }

        parse_statement(s, &mut graph, &subgraph_stack)?;
    }

    graph.resolve_styles();
    Ok(graph)
}

fn is_kw_boundary(lower: &str, kw: &str) -> bool {
    lower.get(kw.len()..).is_none_or(|rest| rest.is_empty() || rest.starts_with(char::is_whitespace))
}

fn split_first_ws(s: &str) -> Option<(&str, &str)> {
    let idx = s.find(char::is_whitespace)?;
    Some((&s[..idx], s[idx..].trim_start()))
}

fn parse_header(line: &str) -> (Direction, &str) {
    let mut parts = line.splitn(2, char::is_whitespace);
    let _kw = parts.next().unwrap_or("");
    let rest = parts.next().unwrap_or("").trim();
    if let Some((first, tail)) = split_first_ws(rest) {
        if let Some(dir) = Direction::from_str(first.trim_end_matches(';')) {
            return (dir, tail);
        }
    }
    if let Some((first, tail)) = rest.split_once(';') {
        if let Some(dir) = Direction::from_str(first) {
            return (dir, tail);
        }
    }
    if let Some(dir) = Direction::from_str(rest) {
        return (dir, "");
    }
    (Direction::TopDown, rest)
}

fn parse_subgraph_header(rest: &str, index: usize) -> (String, String) {
    let trimmed = rest.trim();
    if trimmed.is_empty() {
        let id = format!("subgraph_{index}");
        return (id.clone(), id);
    }
    if let Some(bracket) = trimmed.find('[') {
        if trimmed.ends_with(']') {
            let id = trimmed[..bracket].trim();
            let title = clean_label(&trimmed[bracket + 1..trimmed.len() - 1]);
            let id = if id.is_empty() { format!("subgraph_{index}") } else { id.to_owned() };
            return (id, title);
        }
    }
    let clean = clean_label(trimmed);
    let id = if trimmed.starts_with('"') || trimmed.starts_with('\'') {
        format!("subgraph_{index}")
    } else {
        trimmed.split_whitespace().next().unwrap_or("sg").to_owned()
    };
    (id, clean)
}

fn strip_comment(line: &str) -> &str {
    let bytes = line.as_bytes();
    let mut in_quote = false;
    let mut i = 0;
    while i + 1 < bytes.len() {
        if bytes[i] == b'"' && (i == 0 || bytes[i - 1] != b'\\') {
            in_quote = !in_quote;
        } else if !in_quote && bytes[i] == b'%' && bytes[i + 1] == b'%' {
            return &line[..i];
        }
        i += 1;
    }
    line
}

fn split_semicolons<'a>(line: &'a str, out: &mut Vec<&'a str>) {
    let bytes = line.as_bytes();
    let mut in_quote = false;
    let mut in_pipe = false;
    let mut depth = 0usize;
    let mut start = 0;
    for (i, &b) in bytes.iter().enumerate() {
        if b == b'"' && (i == 0 || bytes[i - 1] != b'\\') {
            in_quote = !in_quote;
        } else if !in_quote {
            match b {
                b'|' if depth == 0 => in_pipe = !in_pipe,
                b'[' | b'(' | b'{' if !in_pipe => depth += 1,
                b']' | b')' | b'}' if !in_pipe => depth = depth.saturating_sub(1),
                b';' if depth == 0 && !in_pipe && !is_entity_semicolon(line, i) => {
                    let piece = line[start..i].trim();
                    if !piece.is_empty() {
                        out.push(piece);
                    }
                    start = i + 1;
                }
                _ => {}
            }
        }
    }
    let tail = line[start..].trim();
    if !tail.is_empty() {
        out.push(tail);
    }
}

fn is_entity_semicolon(line: &str, semi: usize) -> bool {
    let prefix = &line[..semi];
    let Some(marker) = prefix.rfind(['&', '#']) else { return false };
    let body = &prefix[marker + 1..];
    !body.is_empty() && body.len() <= 10 && body.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'#')
}

fn attach_subgraph(graph: &mut Graph, stack: &[usize], node: usize) {
    if let Some(&sg) = stack.last() {
        let already_in_descendant = graph.subgraphs.iter().any(|s| s.nodes.contains(&node));
        if !already_in_descendant {
            graph.subgraphs[sg].nodes.push(node);
        }
    }
}

#[derive(Clone, Debug)]
struct EdgeOp {
    style: LineStyle,
    start_arrow: ArrowKind,
    end_arrow: ArrowKind,
    label: Option<String>,
}

fn parse_statement(stmt: &str, graph: &mut Graph, stack: &[usize]) -> Result<(), String> {
    let mut pos = 0;
    let first_group = parse_node_group(stmt, &mut pos, graph, stack)?;
    if first_group.is_empty() {
        return Ok(());
    }
    let mut prev_group = first_group;
    loop {
        skip_ws(stmt, &mut pos);
        if pos >= stmt.len() {
            break;
        }
        let Some(op) = parse_edge_op(stmt, &mut pos) else {
            break;
        };
        skip_ws(stmt, &mut pos);
        let next_group = parse_node_group(stmt, &mut pos, graph, stack)?;
        if next_group.is_empty() {
            break;
        }
        for &u in &prev_group {
            for &v in &next_group {
                graph.edges.push(Edge {
                    from: u,
                    to: v,
                    label: op.label.clone(),
                    start_label: None,
                    end_label: None,
                    style: op.style,
                    start_arrow: op.start_arrow,
                    end_arrow: op.end_arrow,
                });
            }
        }
        prev_group = next_group;
    }
    Ok(())
}

fn skip_ws(s: &str, pos: &mut usize) {
    while *pos < s.len() {
        let ch = s[*pos..].chars().next().unwrap();
        if ch.is_whitespace() {
            *pos += ch.len_utf8();
        } else {
            break;
        }
    }
}

fn parse_node_group(s: &str, pos: &mut usize, graph: &mut Graph, stack: &[usize]) -> Result<Vec<usize>, String> {
    let mut nodes = Vec::new();
    loop {
        skip_ws(s, pos);
        if *pos >= s.len() {
            break;
        }
        let Some(node_idx) = parse_single_node(s, pos, graph, stack)? else {
            break;
        };
        nodes.push(node_idx);
        skip_ws(s, pos);
        if s[*pos..].starts_with('&') {
            *pos += 1;
            continue;
        }
        break;
    }
    Ok(nodes)
}

fn parse_single_node(s: &str, pos: &mut usize, graph: &mut Graph, stack: &[usize]) -> Result<Option<usize>, String> {
    skip_ws(s, pos);
    let rest = &s[*pos..];
    if rest.is_empty() || starts_like_edge(rest) {
        return Ok(None);
    }

    let id_start = *pos;
    let mut id_end = id_start;
    for (off, ch) in rest.char_indices() {
        let tail = &rest[off..];
        if tail.starts_with("--")
            || tail.starts_with("-.")
            || tail.starts_with("==")
            || tail.starts_with("~~")
        {
            break;
        }
        if is_id_char(ch) {
            id_end = id_start + off + ch.len_utf8();
        } else {
            break;
        }
    }
    if id_end == id_start {
        return Ok(None);
    }
    let id = &s[id_start..id_end];
    *pos = id_end;

    // Optional whitespace before shape delimiter? In Mermaid, shapes directly follow id (`A[label]`),
    // though spaces can precede `:::` or edge operators. Only parse shape if immediately following id.
    let mut label = None;
    let mut shape = None;
    let after_id = &s[*pos..];
    if let Some((parsed_shape, parsed_label, consumed)) = parse_node_shape(after_id) {
        shape = Some(parsed_shape);
        label = Some(parsed_label);
        *pos += consumed;
    }

    let idx = graph.set_node(id, label, shape);
    attach_subgraph(graph, stack, idx);

    // Optional :::className
    while s[*pos..].starts_with(":::") {
        *pos += 3;
        let class_rest = &s[*pos..];
        let mut class_len = 0;
        for (off, ch) in class_rest.char_indices() {
            if ch.is_alphanumeric() || ch == '_' || ch == '-' {
                class_len = off + ch.len_utf8();
            } else {
                break;
            }
        }
        if class_len > 0 {
            let class_name = class_rest[..class_len].to_owned();
            if !graph.nodes[idx].classes.contains(&class_name) {
                graph.nodes[idx].classes.push(class_name);
            }
            *pos += class_len;
        } else {
            break;
        }
    }

    Ok(Some(idx))
}

fn is_id_char(ch: char) -> bool {
    ch.is_alphanumeric() || matches!(ch, '_' | '-' | '.' | '$')
}

fn starts_like_edge(s: &str) -> bool {
    s.starts_with("--")
        || s.starts_with("-.")
        || s.starts_with("==")
        || s.starts_with("~~")
        || s.starts_with("<--")
        || s.starts_with("<-.")
        || s.starts_with("<==")
        || s.starts_with("o--")
        || s.starts_with("x--")
}

fn parse_node_shape(s: &str) -> Option<(NodeShape, String, usize)> {
    // Disambiguate `[/.../]` (Parallelogram) vs `[/...\]` (Trapezoid) by earliest closing delimiter.
    if let Some(after_open) = s.strip_prefix("[/") {
        let p = find_closing(after_open, None, "/]");
        let t = find_closing(after_open, None, "\\]");
        match (p, t) {
            (Some(pe), Some(te)) if te < pe => {
                return Some((NodeShape::Trapezoid, clean_label(&after_open[..te]), 2 + te + 2));
            }
            (Some(pe), _) => {
                return Some((NodeShape::Parallelogram, clean_label(&after_open[..pe]), 2 + pe + 2));
            }
            (None, Some(te)) => {
                return Some((NodeShape::Trapezoid, clean_label(&after_open[..te]), 2 + te + 2));
            }
            (None, None) => {}
        }
    }
    if let Some(after_open) = s.strip_prefix("[\\") {
        let p = find_closing(after_open, None, "\\]");
        let t = find_closing(after_open, None, "/]");
        match (p, t) {
            (Some(pe), Some(te)) if te < pe => {
                return Some((NodeShape::TrapezoidAlt, clean_label(&after_open[..te]), 2 + te + 2));
            }
            (Some(pe), _) => {
                return Some((NodeShape::ParallelogramAlt, clean_label(&after_open[..pe]), 2 + pe + 2));
            }
            (None, Some(te)) => {
                return Some((NodeShape::TrapezoidAlt, clean_label(&after_open[..te]), 2 + te + 2));
            }
            (None, None) => {}
        }
    }

    const DELIMS: &[(&str, &str, NodeShape)] = &[
        ("(((", ")))", NodeShape::DoubleCircle),
        ("((", "))", NodeShape::Circle),
        ("([", "])", NodeShape::Stadium),
        ("[[", "]]", NodeShape::Subroutine),
        ("[(", ")]", NodeShape::Cylinder),
        ("{{", "}}", NodeShape::Hexagon),
        ("[", "]", NodeShape::Rect),
        ("(", ")", NodeShape::Rounded),
        ("{", "}", NodeShape::Diamond),
        (">", "]", NodeShape::Asymmetric),
    ];
    for &(open, close, shape) in DELIMS {
        if let Some(after_open) = s.strip_prefix(open) {
            let nest = (open.len() == 1 && close.len() == 1 && open != ">" && open != close)
                .then(|| open.chars().next().unwrap());
            if let Some(end) = find_closing(after_open, nest, close) {
                let raw = &after_open[..end];
                return Some((shape, clean_label(raw), open.len() + end + close.len()));
            }
        }
    }
    None
}

fn find_closing(s: &str, nest_open: Option<char>, close: &str) -> Option<usize> {
    let mut in_quote = false;
    let mut prev_bs = false;
    let mut depth = 0usize;
    for (i, ch) in s.char_indices() {
        if ch == '"' && !prev_bs {
            in_quote = !in_quote;
            prev_bs = false;
            continue;
        }
        if !in_quote {
            if nest_open == Some(ch) {
                depth += 1;
            } else if s[i..].starts_with(close) {
                if depth == 0 {
                    return Some(i);
                }
                depth -= 1;
            }
        }
        prev_bs = ch == '\\';
    }
    None
}

fn parse_edge_op(s: &str, pos: &mut usize) -> Option<EdgeOp> {
    let rest = &s[*pos..];
    // 1. Check inline-labeled edges first: `-- text -->`, `-. text .->`, `== text ==>`
    if let Some((op, len)) = parse_inline_edge(rest) {
        *pos += len;
        return Some(op);
    }

    // 2. Check standard compact edge operators
    if let Some((op, len)) = parse_compact_edge(rest) {
        *pos += len;
        // Optional `|label|` immediately after compact operator (respecting quotes inside `|...|`)
        skip_ws(s, pos);
        let label = if s[*pos..].starts_with('|') {
            let inner = &s[*pos + 1..];
            if let Some(end) = find_closing(inner, None, "|") {
                let text = clean_label(&inner[..end]);
                *pos += 1 + end + 1;
                Some(text)
            } else {
                None
            }
        } else {
            op.label
        };
        return Some(EdgeOp { label, ..op });
    }
    None
}

fn parse_compact_edge(s: &str) -> Option<(EdgeOp, usize)> {
    // Invisible link ~~~
    if let Some(tildes) = take_run(s, '~') {
        if tildes >= 3 {
            return Some((
                EdgeOp {
                    style: LineStyle::Invisible,
                    start_arrow: ArrowKind::None,
                    end_arrow: ArrowKind::None,
                    label: None,
                },
                tildes,
            ));
        }
    }

    // Dotted: `<-.->`, `-.->`, `<-.-`, `-.-` (also variable dots/dashes like `-..->`)
    if s.starts_with("<-.") || s.starts_with("-.") {
        let mut i = 0;
        let start_arrow = if s.starts_with('<') {
            i += 1;
            ArrowKind::Normal
        } else {
            ArrowKind::None
        };
        while i < s.len() && matches!(s.as_bytes()[i], b'-' | b'.') {
            i += 1;
        }
        let end_arrow = if s[i..].starts_with('>') {
            i += 1;
            ArrowKind::Normal
        } else {
            ArrowKind::None
        };
        if i >= 3 {
            return Some((
                EdgeOp {
                    style: LineStyle::Dotted,
                    start_arrow,
                    end_arrow,
                    label: None,
                },
                i,
            ));
        }
    }

    // Thick: `<==>`, `==>`, `<==`, `===`
    if s.starts_with("<==") || s.starts_with("==") {
        let mut i = 0;
        let start_arrow = if s.starts_with('<') {
            i += 1;
            ArrowKind::Normal
        } else {
            ArrowKind::None
        };
        let eqs = take_run(&s[i..], '=').unwrap_or(0);
        i += eqs;
        let end_arrow = if s[i..].starts_with('>') {
            i += 1;
            ArrowKind::Normal
        } else {
            ArrowKind::None
        };
        if eqs >= 2 {
            return Some((
                EdgeOp {
                    style: LineStyle::Thick,
                    start_arrow,
                    end_arrow,
                    label: None,
                },
                i,
            ));
        }
    }

    // Solid: `<-->`, `o--o`, `x--x`, `--o`, `o--`, `--x`, `x--`, `-->`, `<--`, `---`
    let (start_arrow, offset) = if s.starts_with("<--") {
        (ArrowKind::Normal, 1)
    } else if s.starts_with("o--") {
        (ArrowKind::Circle, 1)
    } else if s.starts_with("x--") {
        (ArrowKind::Cross, 1)
    } else if s.starts_with("--") {
        (ArrowKind::None, 0)
    } else {
        return None;
    };

    let dashes = take_run(&s[offset..], '-').unwrap_or(0);
    if dashes < 2 {
        return None;
    }
    let mut end = offset + dashes;
    let end_arrow = if s[end..].starts_with('>') {
        end += 1;
        ArrowKind::Normal
    } else if s[end..].starts_with('o') && !s[end + 1..].starts_with(|c: char| c.is_alphanumeric()) {
        end += 1;
        ArrowKind::Circle
    } else if s[end..].starts_with('x') && !s[end + 1..].starts_with(|c: char| c.is_alphanumeric()) {
        end += 1;
        ArrowKind::Cross
    } else {
        ArrowKind::None
    };

    Some((
        EdgeOp {
            style: LineStyle::Solid,
            start_arrow,
            end_arrow,
            label: None,
        },
        end,
    ))
}

fn parse_inline_edge(s: &str) -> Option<(EdgeOp, usize)> {
    // `-- label -->` / `-- label ---` / `-- label --o` / `-- label --x`
    if let Some(after) = s.strip_prefix("--") {
        if !after.starts_with(['-', '>', 'o', 'x']) && after.starts_with(char::is_whitespace) {
            if let Some((text, end_len, end_arrow)) = find_inline_close(after, &["-->", "---", "--o", "--x"]) {
                return Some((
                    EdgeOp {
                        style: LineStyle::Solid,
                        start_arrow: ArrowKind::None,
                        end_arrow,
                        label: Some(clean_label(text)),
                    },
                    2 + end_len,
                ));
            }
        }
    }
    // `-. label .->` / `-. label .-`
    if let Some(after) = s.strip_prefix("-.") {
        if after.starts_with(char::is_whitespace) {
            if let Some((text, end_len, end_arrow)) = find_inline_close(after, &[".->", ".-"]) {
                return Some((
                    EdgeOp {
                        style: LineStyle::Dotted,
                        start_arrow: ArrowKind::None,
                        end_arrow,
                        label: Some(clean_label(text)),
                    },
                    2 + end_len,
                ));
            }
        }
    }
    // `== label ==>` / `== label ===`
    if let Some(after) = s.strip_prefix("==") {
        if after.starts_with(char::is_whitespace) {
            if let Some((text, end_len, end_arrow)) = find_inline_close(after, &["==>", "==="]) {
                return Some((
                    EdgeOp {
                        style: LineStyle::Thick,
                        start_arrow: ArrowKind::None,
                        end_arrow,
                        label: Some(clean_label(text)),
                    },
                    2 + end_len,
                ));
            }
        }
    }
    None
}

fn find_inline_close<'a>(s: &'a str, closers: &[&str]) -> Option<(&'a str, usize, ArrowKind)> {
    let mut best: Option<(usize, &str)> = None;
    for &closer in closers {
        if let Some(idx) = s.find(closer) {
            if best.is_none_or(|(b, _)| idx < b) {
                best = Some((idx, closer));
            }
        }
    }
    let (idx, closer) = best?;
    let text = s[..idx].trim();
    if text.is_empty() {
        return None;
    }
    let arrow = if closer.ends_with('>') {
        ArrowKind::Normal
    } else if closer.ends_with('o') {
        ArrowKind::Circle
    } else if closer.ends_with('x') {
        ArrowKind::Cross
    } else {
        ArrowKind::None
    };
    Some((text, idx + closer.len(), arrow))
}

fn take_run(s: &str, ch: char) -> Option<usize> {
    let n = s.bytes().take_while(|&b| b == ch as u8).count();
    (n > 0).then_some(n)
}
