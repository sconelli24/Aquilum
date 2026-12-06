use std::collections::{HashMap, HashSet, VecDeque};

use masonry::core::BrushIndex;
use masonry::kurbo::{BezPath, CubicBez, Line, ParamCurve, Point, QuadBez, Rect, Shape, Size, Vec2};
use masonry::parley::Layout;

use super::centered_layout;
use super::model::{ArrowKind, Edge, Graph, LineStyle, NodeShape};
use crate::ui::editor::embed::{Font, Spec};
use crate::ui::editor::markdown;

const PAD: f64 = 24.0;
const NODE_PAD_X: f64 = 16.0;
const NODE_PAD_Y: f64 = 10.0;
const MIN_NODE_W: f64 = 64.0;
const MIN_NODE_H: f64 = 36.0;
const MAX_LABEL_W: f64 = 200.0;
const LAYER_GAP: f64 = 52.0;
const NODE_GAP: f64 = 30.0;
const COMP_GAP: f64 = 44.0;
const SG_PAD_X: f64 = 18.0;
const SG_PAD_TOP: f64 = 34.0;
const SG_PAD_BOTTOM: f64 = 16.0;
const CLASS_ROW_PAD_Y: f64 = 4.0;
const CLASS_SEC_PAD_Y: f64 = 6.0;

pub(super) struct BoxRow {
    pub(super) layout: Layout<BrushIndex>,
    pub(super) text: String,
    pub(super) y: f64,
}

pub(super) struct PlacedNode {
    pub(super) id: usize,
    pub(super) rect: Rect,
    pub(super) label: Layout<BrushIndex>,
    pub(super) label_text: String,
    pub(super) label_pos: Point,
    pub(super) sections: Vec<Vec<BoxRow>>,
    pub(super) dividers: Vec<f64>,
}

pub(super) struct PlacedSubgraph {
    pub(super) title: String,
    pub(super) title_layout: Layout<BrushIndex>,
    pub(super) rect: Rect,
}

pub(super) struct PlacedEdge {
    pub(super) path: BezPath,
    pub(super) start: Point,
    pub(super) start_dir: Vec2,
    pub(super) end: Point,
    pub(super) end_dir: Vec2,
    pub(super) style: LineStyle,
    pub(super) start_arrow: ArrowKind,
    pub(super) end_arrow: ArrowKind,
    pub(super) label: Option<(Layout<BrushIndex>, String, Rect, Point)>,
    pub(super) start_label: Option<(Layout<BrushIndex>, String, Point)>,
    pub(super) end_label: Option<(Layout<BrushIndex>, String, Point)>,
}

pub(super) struct PlacedGraph {
    pub(super) size: Size,
    pub(super) nodes: Vec<PlacedNode>,
    pub(super) subgraphs: Vec<PlacedSubgraph>,
    pub(super) edges: Vec<PlacedEdge>,
}

struct MeasuredNode {
    w: f64,
    h: f64,
    label: Layout<BrushIndex>,
    label_text: String,
    sections: Vec<Vec<(Layout<BrushIndex>, String, f64)>>,
}

pub(super) fn layout(graph: &Graph, make: &mut dyn FnMut(&Spec) -> Layout<BrushIndex>) -> PlacedGraph {
    if graph.nodes.is_empty() {
        return PlacedGraph {
            size: Size::new(120.0, 64.0),
            nodes: Vec::new(),
            subgraphs: Vec::new(),
            edges: Vec::new(),
        };
    }

    let measured: Vec<MeasuredNode> = graph
        .nodes
        .iter()
        .map(|node| measure_node(node, make))
        .collect();

    let n = graph.nodes.len();
    let horizontal = graph.direction.is_horizontal();
    let reversed = graph.direction.is_reversed();

    // Canonical sizes in (cross, primary) coordinates.
    let canon_size = |i: usize| -> (f64, f64) {
        if horizontal {
            (measured[i].h, measured[i].w)
        } else {
            (measured[i].w, measured[i].h)
        }
    };

    // Map each node to its innermost subgraph (if any).
    let mut node_sg: Vec<Option<usize>> = vec![None; n];
    for (sg_idx, sg) in graph.subgraphs.iter().enumerate() {
        for &node in &sg.nodes {
            if node < n {
                node_sg[node] = Some(sg_idx);
            }
        }
    }

    // Build connected components (edges + subgraph membership).
    let components = connected_components(n, &graph.edges, &graph.subgraphs);

    // Layout each component independently in canonical (cross = X, primary = Y) space.
    let mut cross_pos = vec![0.0_f64; n];
    let mut primary_pos = vec![0.0_f64; n];
    let mut cursor_cross = 0.0_f64;
    let mut max_primary = 0.0_f64;

    for comp in components {
        let (cx, py, cw, ph) = layout_component(&comp, graph, &canon_size, &node_sg);
        for &node in &comp {
            cross_pos[node] = cursor_cross + cx[&node];
            primary_pos[node] = py[&node];
        }
        cursor_cross += cw + COMP_GAP;
        max_primary = max_primary.max(ph);
    }
    let total_cross = (cursor_cross - COMP_GAP).max(0.0);

    // Mirror along primary axis for BT / RL.
    if reversed {
        for i in 0..n {
            let (_, ph) = canon_size(i);
            primary_pos[i] = max_primary - primary_pos[i] - ph;
        }
    }

    // Map canonical (cross, primary) back to screen (x, y).
    let mut rects: Vec<Rect> = (0..n)
        .map(|i| {
            let (cw, ph) = canon_size(i);
            if horizontal {
                Rect::from_origin_size((primary_pos[i], cross_pos[i]), (ph, cw))
            } else {
                Rect::from_origin_size((cross_pos[i], primary_pos[i]), (cw, ph))
            }
        })
        .collect();

    // Compute nested subgraph bounding boxes and shift everything so padding is uniform.
    let mut placed_subgraphs = compute_subgraphs(graph, &mut rects, make);

    // Normalize bounding box to start at (PAD, PAD).
    let mut bounds = rects[0];
    for r in &rects[1..] {
        bounds = bounds.union(*r);
    }
    for sg in &placed_subgraphs {
        bounds = bounds.union(sg.rect);
    }
    let shift = Vec2::new(PAD - bounds.x0, PAD - bounds.y0);
    for r in &mut rects {
        *r = *r + shift;
    }
    for sg in &mut placed_subgraphs {
        sg.rect = sg.rect + shift;
    }

    let mut content_w = bounds.width() + PAD * 2.0;
    let mut content_h = bounds.height() + PAD * 2.0;

    // Route edges & position labels.
    let mut placed_edges = route_edges(graph, &rects, make);

    // Expand bounds if curved back-edges, self-loops, or edge labels stick outside node bounds.
    let mut extra_bounds = Rect::new(0.0, 0.0, content_w, content_h);
    for edge in &placed_edges {
        let bb = edge.path.bounding_box().inflate(12.0, 12.0);
        extra_bounds = extra_bounds.union(bb);
        if let Some((_, _, pill, _)) = &edge.label {
            extra_bounds = extra_bounds.union(pill.inflate(6.0, 6.0));
        }
    }
    if extra_bounds.x0 < 0.0 || extra_bounds.y0 < 0.0 {
        let fix = Vec2::new((-extra_bounds.x0).max(0.0), (-extra_bounds.y0).max(0.0));
        for r in &mut rects {
            *r = *r + fix;
        }
        for sg in &mut placed_subgraphs {
            sg.rect = sg.rect + fix;
        }
        for edge in &mut placed_edges {
            edge.path.apply_affine(masonry::kurbo::Affine::translate(fix));
            edge.start += fix;
            edge.end += fix;
            if let Some((_, _, pill, pos)) = &mut edge.label {
                *pill = *pill + fix;
                *pos += fix;
            }
            if let Some((_, _, pos)) = &mut edge.start_label {
                *pos += fix;
            }
            if let Some((_, _, pos)) = &mut edge.end_label {
                *pos += fix;
            }
        }
        extra_bounds = extra_bounds + fix;
    }
    content_w = extra_bounds.x1.max(content_w);
    content_h = extra_bounds.y1.max(content_h);

    let placed_nodes = build_placed_nodes(graph, measured, &rects);
    let _ = total_cross;

    PlacedGraph {
        size: Size::new(content_w, content_h),
        nodes: placed_nodes,
        subgraphs: placed_subgraphs,
        edges: placed_edges,
    }
}

fn measure_node(node: &super::model::Node, make: &mut dyn FnMut(&Spec) -> Layout<BrushIndex>) -> MeasuredNode {
    match node.shape {
        NodeShape::StartDot => {
            return MeasuredNode {
                w: 22.0,
                h: 22.0,
                label: make(&Spec::plain("", Font::Ui(12), markdown::TEXT)),
                label_text: String::new(),
                sections: Vec::new(),
            };
        }
        NodeShape::EndDot => {
            return MeasuredNode {
                w: 26.0,
                h: 26.0,
                label: make(&Spec::plain("", Font::Ui(12), markdown::TEXT)),
                label_text: String::new(),
                sections: Vec::new(),
            };
        }
        NodeShape::ClassBox | NodeShape::EntityBox => {
            let bold_header = true;
            let header = centered_layout(&node.label, Font::Ui(13), markdown::TEXT, bold_header, MAX_LABEL_W, make);
            let mut max_w = f64::from(header.width()) + NODE_PAD_X * 2.0;
            let mut total_h = f64::from(header.height()) + NODE_PAD_Y * 1.4;
            let mut sections = Vec::new();
            for sec in &node.sections {
                if sec.is_empty() {
                    continue;
                }
                let mut rows = Vec::new();
                total_h += CLASS_SEC_PAD_Y;
                for row in sec {
                    let row_layout = make(&Spec {
                        wrap: Some(MAX_LABEL_W + 40.0),
                        ..Spec::plain(row, Font::Mono(11), markdown::TEXT)
                    });
                    max_w = max_w.max(f64::from(row_layout.width()) + NODE_PAD_X * 2.0);
                    let rh = f64::from(row_layout.height()) + CLASS_ROW_PAD_Y;
                    total_h += rh;
                    rows.push((row_layout, row.clone(), rh));
                }
                total_h += CLASS_SEC_PAD_Y;
                sections.push(rows);
            }
            return MeasuredNode {
                w: max_w.max(110.0),
                h: total_h.max(MIN_NODE_H),
                label: header,
                label_text: node.label.clone(),
                sections,
            };
        }
        _ => {}
    }

    let label = centered_layout(&node.label, Font::Ui(13), markdown::TEXT, false, MAX_LABEL_W, make);
    let tw = f64::from(label.width());
    let th = f64::from(label.height());

    let (w, h) = match node.shape {
        NodeShape::Diamond => {
            let w = (tw + NODE_PAD_X * 2.4).max(56.0);
            let h = (th + NODE_PAD_Y * 2.4).max(52.0);
            // Diamond inscribed text box is half-width/half-height at corners, so expand proportionally.
            ((w * 1.38).max(76.0), (h * 1.38).max(60.0))
        }
        NodeShape::Circle | NodeShape::DoubleCircle => {
            let d = (tw.hypot(th) + NODE_PAD_X * 1.8).max(46.0);
            let extra = if node.shape == NodeShape::DoubleCircle { 10.0 } else { 0.0 };
            (d + extra, d + extra)
        }
        NodeShape::Hexagon => ((tw + NODE_PAD_X * 3.0).max(MIN_NODE_W + 16.0), (th + NODE_PAD_Y * 2.0).max(MIN_NODE_H)),
        NodeShape::Parallelogram | NodeShape::ParallelogramAlt | NodeShape::Trapezoid | NodeShape::TrapezoidAlt | NodeShape::Asymmetric => {
            ((tw + NODE_PAD_X * 2.8).max(MIN_NODE_W + 14.0), (th + NODE_PAD_Y * 2.0).max(MIN_NODE_H))
        }
        NodeShape::Cylinder => ((tw + NODE_PAD_X * 2.0).max(MIN_NODE_W), (th + NODE_PAD_Y * 2.8).max(MIN_NODE_H + 14.0)),
        NodeShape::Subroutine => ((tw + NODE_PAD_X * 2.6).max(MIN_NODE_W + 12.0), (th + NODE_PAD_Y * 2.0).max(MIN_NODE_H)),
        _ => ((tw + NODE_PAD_X * 2.0).max(MIN_NODE_W), (th + NODE_PAD_Y * 2.0).max(MIN_NODE_H)),
    };

    MeasuredNode {
        w,
        h,
        label,
        label_text: node.label.clone(),
        sections: Vec::new(),
    }
}

fn build_placed_nodes(graph: &Graph, measured: Vec<MeasuredNode>, rects: &[Rect]) -> Vec<PlacedNode> {
    measured
        .into_iter()
        .enumerate()
        .map(|(i, m)| {
            let rect = rects[i];
            let shape = graph.nodes[i].shape;
            if matches!(shape, NodeShape::ClassBox | NodeShape::EntityBox) && !m.sections.is_empty() {
                let header_h = f64::from(m.label.height()) + NODE_PAD_Y * 1.4;
                let label_pos = Point::new(
                    rect.center().x - f64::from(m.label.width()) / 2.0,
                    rect.y0 + (header_h - f64::from(m.label.height())) / 2.0,
                );
                let mut y = rect.y0 + header_h;
                let mut dividers = Vec::new();
                let mut sections = Vec::new();
                for sec in m.sections {
                    dividers.push(y);
                    y += CLASS_SEC_PAD_Y;
                    let mut rows = Vec::new();
                    for (row_layout, row_text, rh) in sec {
                        rows.push(BoxRow {
                            layout: row_layout,
                            text: row_text,
                            y: y + CLASS_ROW_PAD_Y * 0.5,
                        });
                        y += rh;
                    }
                    y += CLASS_SEC_PAD_Y;
                    sections.push(rows);
                }
                return PlacedNode {
                    id: i,
                    rect,
                    label: m.label,
                    label_text: m.label_text,
                    label_pos,
                    sections,
                    dividers,
                };
            }

            let y_bias = if shape == NodeShape::Cylinder { 3.0 } else { 0.0 };
            let x_bias = if shape == NodeShape::Asymmetric { 4.0 } else { 0.0 };
            let label_pos = Point::new(
                rect.center().x - f64::from(m.label.width()) / 2.0 + x_bias,
                rect.center().y - f64::from(m.label.height()) / 2.0 + y_bias,
            );
            PlacedNode {
                id: i,
                rect,
                label: m.label,
                label_text: m.label_text,
                label_pos,
                sections: Vec::new(),
                dividers: Vec::new(),
            }
        })
        .collect()
}

fn connected_components(n: usize, edges: &[Edge], subgraphs: &[super::model::Subgraph]) -> Vec<Vec<usize>> {
    let mut adj = vec![Vec::<usize>::new(); n];
    for e in edges {
        if e.from < n && e.to < n {
            adj[e.from].push(e.to);
            adj[e.to].push(e.from);
        }
    }
    for sg in subgraphs {
        for w in sg.nodes.windows(2) {
            adj[w[0]].push(w[1]);
            adj[w[1]].push(w[0]);
        }
    }
    let mut seen = vec![false; n];
    let mut comps = Vec::new();
    for start in 0..n {
        if seen[start] {
            continue;
        }
        let mut comp = Vec::new();
        let mut q = VecDeque::new();
        seen[start] = true;
        q.push_back(start);
        while let Some(u) = q.pop_front() {
            comp.push(u);
            for &v in &adj[u] {
                if !seen[v] {
                    seen[v] = true;
                    q.push_back(v);
                }
            }
        }
        comp.sort_unstable();
        comps.push(comp);
    }
    comps
}

fn layout_component(
    comp: &[usize],
    graph: &Graph,
    canon_size: &dyn Fn(usize) -> (f64, f64),
    node_sg: &[Option<usize>],
) -> (HashMap<usize, f64>, HashMap<usize, f64>, f64, f64) {
    let in_comp: HashSet<usize> = comp.iter().copied().collect();
    let mut adj: HashMap<usize, Vec<usize>> = comp.iter().map(|&u| (u, Vec::new())).collect();
    for e in &graph.edges {
        if e.from != e.to && in_comp.contains(&e.from) && in_comp.contains(&e.to) {
            adj.get_mut(&e.from).unwrap().push(e.to);
        }
    }

    // 1. Break cycles via DFS back-edge reversal for layering only.
    let mut state: HashMap<usize, u8> = comp.iter().map(|&u| (u, 0)).collect(); // 0=unvisited, 1=visiting, 2=done
    let mut dag_adj: HashMap<usize, Vec<usize>> = comp.iter().map(|&u| (u, Vec::new())).collect();
    for &start in comp {
        if state[&start] == 0 {
            dfs_acyclic(start, &adj, &mut state, &mut dag_adj);
        }
    }

    // 2. Assign layers by longest-path topological order.
    let mut indeg: HashMap<usize, usize> = comp.iter().map(|&u| (u, 0)).collect();
    for (&u, tos) in &dag_adj {
        let _ = u;
        for &v in tos {
            *indeg.get_mut(&v).unwrap() += 1;
        }
    }
    let mut q: VecDeque<usize> = comp.iter().copied().filter(|u| indeg[u] == 0).collect();
    let mut layer_of: HashMap<usize, usize> = comp.iter().map(|&u| (u, 0)).collect();
    let mut topo = Vec::with_capacity(comp.len());
    while let Some(u) = q.pop_front() {
        topo.push(u);
        let lu = layer_of[&u];
        for &v in &dag_adj[&u] {
            let entry = layer_of.get_mut(&v).unwrap();
            if *entry < lu + 1 {
                *entry = lu + 1;
            }
            let d = indeg.get_mut(&v).unwrap();
            *d -= 1;
            if *d == 0 {
                q.push_back(v);
            }
        }
    }
    let max_layer = layer_of.values().copied().max().unwrap_or(0);
    let mut layers: Vec<Vec<usize>> = vec![Vec::new(); max_layer + 1];
    for &u in comp {
        layers[layer_of[&u]].push(u);
    }

    // Build bidirectional neighbor map for barycenter sweeps.
    let mut preds: HashMap<usize, Vec<usize>> = comp.iter().map(|&u| (u, Vec::new())).collect();
    let mut succs: HashMap<usize, Vec<usize>> = comp.iter().map(|&u| (u, Vec::new())).collect();
    for (&u, tos) in &dag_adj {
        for &v in tos {
            succs.get_mut(&u).unwrap().push(v);
            preds.get_mut(&v).unwrap().push(u);
        }
    }

    // 3. Crossing minimization: 4 forward/backward barycenter sweeps.
    for _ in 0..4 {
        for l in 1..layers.len() {
            let prev_pos = positions_in(&layers[l - 1]);
            sort_layer_by_barycenter(&mut layers[l], &preds, &prev_pos, node_sg);
        }
        for l in (0..layers.len().saturating_sub(1)).rev() {
            let next_pos = positions_in(&layers[l + 1]);
            sort_layer_by_barycenter(&mut layers[l], &succs, &next_pos, node_sg);
        }
    }

    // 4. Initial cross & primary coordinate assignment (centered per layer).
    let mut layer_widths = Vec::with_capacity(layers.len());
    let mut layer_heights = Vec::with_capacity(layers.len());
    for layer in &layers {
        let w: f64 = layer.iter().map(|&u| canon_size(u).0).sum::<f64>()
            + (layer.len().saturating_sub(1)) as f64 * NODE_GAP;
        let h: f64 = layer.iter().map(|&u| canon_size(u).1).fold(0.0, f64::max);
        layer_widths.push(w);
        layer_heights.push(h);
    }
    let max_w = layer_widths.iter().copied().fold(0.0_f64, f64::max);

    let mut cx = HashMap::new();
    let mut py = HashMap::new();
    let mut cur_y = 0.0;
    for (l, layer) in layers.iter().enumerate() {
        let mut cur_x = (max_w - layer_widths[l]) / 2.0;
        let lh = layer_heights[l];
        for &u in layer {
            let (nw, nh) = canon_size(u);
            cx.insert(u, cur_x);
            py.insert(u, cur_y + (lh - nh) / 2.0);
            cur_x += nw + NODE_GAP;
        }
        cur_y += lh + LAYER_GAP;
    }
    let total_h = (cur_y - LAYER_GAP).max(0.0);

    // 5. Gentle barycenter alignment pass while respecting layer order & minimum gap.
    for _ in 0..2 {
        for layer in &layers {
            if layer.len() == 1 {
                let u = layer[0];
                let (nw, _) = canon_size(u);
                let mut sum = 0.0;
                let mut count = 0usize;
                for &p in preds[&u].iter().chain(succs[&u].iter()) {
                    sum += cx[&p] + canon_size(p).0 / 2.0;
                    count += 1;
                }
                if count > 0 {
                    let target = (sum / count as f64 - nw / 2.0).clamp(0.0, (max_w - nw).max(0.0));
                    cx.insert(u, target);
                }
            }
        }
    }

    // Normalize cross coords so minimum x is 0.
    let min_x = cx.values().copied().fold(f64::INFINITY, f64::min);
    let mut comp_w = 0.0_f64;
    for &u in comp {
        let x = cx[&u] - min_x;
        cx.insert(u, x);
        comp_w = comp_w.max(x + canon_size(u).0);
    }

    (cx, py, comp_w, total_h)
}

fn dfs_acyclic(
    u: usize,
    adj: &HashMap<usize, Vec<usize>>,
    state: &mut HashMap<usize, u8>,
    dag_adj: &mut HashMap<usize, Vec<usize>>,
) {
    state.insert(u, 1);
    for &v in &adj[&u] {
        match state[&v] {
            0 => {
                dag_adj.get_mut(&u).unwrap().push(v);
                dfs_acyclic(v, adj, state, dag_adj);
            }
            1 => {
                // Back-edge: reverse for layering.
                dag_adj.get_mut(&v).unwrap().push(u);
            }
            _ => {
                dag_adj.get_mut(&u).unwrap().push(v);
            }
        }
    }
    state.insert(u, 2);
}

fn positions_in(layer: &[usize]) -> HashMap<usize, f64> {
    layer.iter().enumerate().map(|(i, &u)| (u, i as f64)).collect()
}

fn sort_layer_by_barycenter(
    layer: &mut [usize],
    neighbors: &HashMap<usize, Vec<usize>>,
    neighbor_pos: &HashMap<usize, f64>,
    node_sg: &[Option<usize>],
) {
    let orig_pos = positions_in(layer);
    let bary = |u: usize| -> f64 {
        let mut sum = 0.0;
        let mut cnt = 0usize;
        for &nb in &neighbors[&u] {
            if let Some(&p) = neighbor_pos.get(&nb) {
                sum += p;
                cnt += 1;
            }
        }
        if cnt > 0 { sum / cnt as f64 } else { orig_pos[&u] }
    };

    // Group subgraph neighbors gently using average subgraph barycenter as primary key when in a subgraph.
    let mut sg_sum: HashMap<usize, (f64, usize)> = HashMap::new();
    for &u in layer.iter() {
        if let Some(sg) = node_sg[u] {
            let entry = sg_sum.entry(sg).or_insert((0.0, 0));
            entry.0 += bary(u);
            entry.1 += 1;
        }
    }

    layer.sort_by(|&a, &b| {
        let key = |u: usize| -> (f64, f64, usize) {
            let bu = bary(u);
            let group = match node_sg[u] {
                Some(sg) => {
                    let (s, c) = sg_sum[&sg];
                    s / c as f64
                }
                None => bu,
            };
            (group, bu, u)
        };
        key(a).partial_cmp(&key(b)).unwrap_or(std::cmp::Ordering::Equal)
    });
}

fn compute_subgraphs(
    graph: &Graph,
    rects: &mut [Rect],
    make: &mut dyn FnMut(&Spec) -> Layout<BrushIndex>,
) -> Vec<PlacedSubgraph> {
    if graph.subgraphs.is_empty() {
        return Vec::new();
    }
    // Depth of each subgraph (0 = outermost).
    let mut depths = vec![0usize; graph.subgraphs.len()];
    for i in 0..graph.subgraphs.len() {
        let mut d = 0;
        let mut cur = graph.subgraphs[i].parent;
        while let Some(p) = cur {
            d += 1;
            cur = graph.subgraphs[p].parent;
            if d > graph.subgraphs.len() {
                break;
            }
        }
        depths[i] = d;
    }

    // Bottom-up (deepest first) bounding box computation.
    let mut order: Vec<usize> = (0..graph.subgraphs.len()).collect();
    order.sort_by(|&a, &b| depths[b].cmp(&depths[a]).then_with(|| a.cmp(&b)));

    let mut sg_rects: Vec<Option<Rect>> = vec![None; graph.subgraphs.len()];
    let mut title_layouts: Vec<Option<Layout<BrushIndex>>> = (0..graph.subgraphs.len()).map(|_| None).collect();

    for &sg_idx in &order {
        let sg = &graph.subgraphs[sg_idx];
        let mut acc: Option<Rect> = None;
        for &node in &sg.nodes {
            if let Some(r) = rects.get(node) {
                acc = Some(acc.map_or(*r, |a| a.union(*r)));
            }
        }
        for (child_idx, child) in graph.subgraphs.iter().enumerate() {
            if child.parent == Some(sg_idx) {
                if let Some(cr) = sg_rects[child_idx] {
                    acc = Some(acc.map_or(cr, |a| a.union(cr)));
                }
            }
        }
        let title_layout = make(&Spec {
            bold: true,
            ..Spec::plain(&sg.title, Font::Ui(12), markdown::SECONDARY)
        });
        let title_w = f64::from(title_layout.width());
        title_layouts[sg_idx] = Some(title_layout);

        if let Some(inner) = acc {
            let width = inner.width().max(title_w + 12.0) + SG_PAD_X * 2.0;
            let cx = inner.center().x;
            sg_rects[sg_idx] = Some(Rect::new(
                cx - width / 2.0,
                inner.y0 - SG_PAD_TOP,
                cx + width / 2.0,
                inner.y1 + SG_PAD_BOTTOM,
            ));
        }
    }

    // Emit outermost first so painters draw parent background before nested children.
    let mut out = Vec::new();
    let mut paint_order: Vec<usize> = (0..graph.subgraphs.len()).collect();
    paint_order.sort_by_key(|&i| (depths[i], i));
    for sg_idx in paint_order {
        if let (Some(rect), Some(title_layout)) = (sg_rects[sg_idx], title_layouts[sg_idx].take()) {
            out.push(PlacedSubgraph {
                title: graph.subgraphs[sg_idx].title.clone(),
                title_layout,
                rect,
            });
        }
    }
    out
}

fn route_edges(
    graph: &Graph,
    rects: &[Rect],
    make: &mut dyn FnMut(&Spec) -> Layout<BrushIndex>,
) -> Vec<PlacedEdge> {
    // Group parallel / bidirectional edges between unordered node pairs.
    let mut pair_counts: HashMap<(usize, usize), usize> = HashMap::new();
    for e in &graph.edges {
        let key = (e.from.min(e.to), e.from.max(e.to));
        *pair_counts.entry(key).or_insert(0) += 1;
    }
    let mut pair_seen: HashMap<(usize, usize), usize> = HashMap::new();

    let mut out = Vec::with_capacity(graph.edges.len());
    for edge in &graph.edges {
        let key = (edge.from.min(edge.to), edge.from.max(edge.to));
        let total = pair_counts[&key];
        let idx = *pair_seen.entry(key).or_insert(0);
        *pair_seen.get_mut(&key).unwrap() += 1;

        if edge.from == edge.to {
            out.push(route_self_loop(edge, rects[edge.from], idx, make));
            continue;
        }

        let r_from = rects[edge.from];
        let r_to = rects[edge.to];
        let s_from = graph.nodes[edge.from].shape;
        let s_to = graph.nodes[edge.to].shape;

        let c_from = r_from.center();
        let c_to = r_to.center();
        let delta = c_to - c_from;
        let len = delta.hypot().max(1.0);
        let dir = delta / len;
        let perp = Vec2::new(-dir.y, dir.x);

        // Parallel offset + obstacle avoidance curve offset.
        let parallel_offset = if total > 1 {
            (idx as f64 - (total as f64 - 1.0) / 2.0) * 20.0
        } else {
            0.0
        };

        let mut start = intersect_shape(r_from, s_from, c_to + perp * parallel_offset);
        let mut end = intersect_shape(r_to, s_to, c_from + perp * parallel_offset);

        let line = Line::new(start, end);
        let blocked = rects.iter().enumerate().any(|(k, r)| {
            k != edge.from && k != edge.to && line_intersects_rect(line, r.inflate(-2.0, -2.0))
        });

        let curve_offset = if blocked && parallel_offset.abs() < 12.0 {
            let side = if graph.direction.is_horizontal() { -1.0 } else { 1.0 };
            34.0 * side + parallel_offset
        } else {
            parallel_offset
        };

        let mut path = BezPath::new();
        let (mid_pt, start_dir, end_dir) = if curve_offset.abs() < 0.5 {
            path.move_to(start);
            path.line_to(end);
            (start.lerp(end, 0.5), dir, dir)
        } else {
            let ctrl = start.lerp(end, 0.5) + perp * curve_offset;
            // Re-intersect boundaries toward control point for clean tangent entry/exit.
            start = intersect_shape(r_from, s_from, ctrl);
            end = intersect_shape(r_to, s_to, ctrl);
            path.move_to(start);
            path.quad_to(ctrl, end);
            let q = QuadBez::new(start, ctrl, end);
            let mid = q.eval(0.5);
            let sd = (ctrl - start).normalize();
            let ed = (end - ctrl).normalize();
            (mid, sd, ed)
        };

        let label = edge.label.as_deref().filter(|l| !l.is_empty()).map(|text| {
            let layout = centered_layout(text, Font::Ui(12), markdown::TEXT, false, 160.0, make);
            let lw = f64::from(layout.width());
            let lh = f64::from(layout.height());
            let pill = Rect::new(
                mid_pt.x - lw / 2.0 - 6.0,
                mid_pt.y - lh / 2.0 - 3.0,
                mid_pt.x + lw / 2.0 + 6.0,
                mid_pt.y + lh / 2.0 + 3.0,
            );
            let pos = Point::new(mid_pt.x - lw / 2.0, mid_pt.y - lh / 2.0);
            (layout, text.to_owned(), pill, pos)
        });

        let start_label = edge.start_label.as_deref().filter(|l| !l.is_empty()).map(|text| {
            let layout = make(&Spec::plain(text, Font::Ui(11), markdown::SECONDARY));
            let pos = start + start_dir * 12.0 + perp * 8.0
                - Vec2::new(f64::from(layout.width()) / 2.0, f64::from(layout.height()) / 2.0);
            (layout, text.to_owned(), pos)
        });
        let end_label = edge.end_label.as_deref().filter(|l| !l.is_empty()).map(|text| {
            let layout = make(&Spec::plain(text, Font::Ui(11), markdown::SECONDARY));
            let pos = end - end_dir * 14.0 + perp * 8.0
                - Vec2::new(f64::from(layout.width()) / 2.0, f64::from(layout.height()) / 2.0);
            (layout, text.to_owned(), pos)
        });

        out.push(PlacedEdge {
            path,
            start,
            start_dir,
            end,
            end_dir,
            style: edge.style,
            start_arrow: edge.start_arrow,
            end_arrow: edge.end_arrow,
            label,
            start_label,
            end_label,
        });
    }
    out
}

fn route_self_loop(
    edge: &Edge,
    rect: Rect,
    idx: usize,
    make: &mut dyn FnMut(&Spec) -> Layout<BrushIndex>,
) -> PlacedEdge {
    let spread = 28.0 + idx as f64 * 16.0;
    let start = Point::new(rect.x1, rect.center().y - rect.height() * 0.22);
    let end = Point::new(rect.x1, rect.center().y + rect.height() * 0.22);
    let c1 = Point::new(rect.x1 + spread, rect.y0 - 6.0);
    let c2 = Point::new(rect.x1 + spread, rect.y1 + 6.0);
    let mut path = BezPath::new();
    path.move_to(start);
    path.curve_to(c1, c2, end);
    let cubic = CubicBez::new(start, c1, c2, end);
    let mid = cubic.eval(0.5);
    let end_dir = Vec2::new(-1.0, 0.0);
    let start_dir = Vec2::new(1.0, 0.0);

    let label = edge.label.as_deref().filter(|l| !l.is_empty()).map(|text| {
        let layout = centered_layout(text, Font::Ui(12), markdown::TEXT, false, 140.0, make);
        let lw = f64::from(layout.width());
        let lh = f64::from(layout.height());
        let cx = mid.x + lw / 2.0 + 4.0;
        let cy = mid.y;
        let pill = Rect::new(cx - lw / 2.0 - 6.0, cy - lh / 2.0 - 3.0, cx + lw / 2.0 + 6.0, cy + lh / 2.0 + 3.0);
        let pos = Point::new(cx - lw / 2.0, cy - lh / 2.0);
        (layout, text.to_owned(), pill, pos)
    });

    PlacedEdge {
        path,
        start,
        start_dir,
        end,
        end_dir,
        style: edge.style,
        start_arrow: edge.start_arrow,
        end_arrow: edge.end_arrow,
        label,
        start_label: None,
        end_label: None,
    }
}

pub(super) fn shape_polygon(rect: Rect, shape: NodeShape) -> Option<Vec<Point>> {
    let c = rect.center();
    let (x0, y0, x1, y1) = (rect.x0, rect.y0, rect.x1, rect.y1);
    let w = rect.width();
    match shape {
        NodeShape::Diamond => Some(vec![
            Point::new(c.x, y0),
            Point::new(x1, c.y),
            Point::new(c.x, y1),
            Point::new(x0, c.y),
        ]),
        NodeShape::Hexagon => {
            let inset = (w * 0.14).clamp(10.0, 20.0);
            Some(vec![
                Point::new(x0 + inset, y0),
                Point::new(x1 - inset, y0),
                Point::new(x1, c.y),
                Point::new(x1 - inset, y1),
                Point::new(x0 + inset, y1),
                Point::new(x0, c.y),
            ])
        }
        NodeShape::Parallelogram => {
            let skew = (w * 0.14).clamp(10.0, 20.0);
            Some(vec![
                Point::new(x0 + skew, y0),
                Point::new(x1, y0),
                Point::new(x1 - skew, y1),
                Point::new(x0, y1),
            ])
        }
        NodeShape::ParallelogramAlt => {
            let skew = (w * 0.14).clamp(10.0, 20.0);
            Some(vec![
                Point::new(x0, y0),
                Point::new(x1 - skew, y0),
                Point::new(x1, y1),
                Point::new(x0 + skew, y1),
            ])
        }
        NodeShape::Trapezoid => {
            let inset = (w * 0.14).clamp(10.0, 20.0);
            Some(vec![
                Point::new(x0 + inset, y0),
                Point::new(x1 - inset, y0),
                Point::new(x1, y1),
                Point::new(x0, y1),
            ])
        }
        NodeShape::TrapezoidAlt => {
            let inset = (w * 0.14).clamp(10.0, 20.0);
            Some(vec![
                Point::new(x0, y0),
                Point::new(x1, y0),
                Point::new(x1 - inset, y1),
                Point::new(x0 + inset, y1),
            ])
        }
        NodeShape::Asymmetric => {
            let notch = (w * 0.13).clamp(10.0, 18.0);
            Some(vec![
                Point::new(x0, y0),
                Point::new(x1, y0),
                Point::new(x1, y1),
                Point::new(x0, y1),
                Point::new(x0 + notch, c.y),
            ])
        }
        _ => None,
    }
}

fn intersect_shape(rect: Rect, shape: NodeShape, target: Point) -> Point {
    let c = rect.center();
    let d = target - c;
    if d.hypot() < 1e-6 {
        return c;
    }
    match shape {
        NodeShape::Circle | NodeShape::DoubleCircle | NodeShape::StartDot | NodeShape::EndDot => {
            let rx = rect.width() / 2.0;
            let ry = rect.height() / 2.0;
            let scale = 1.0 / ((d.x / rx).powi(2) + (d.y / ry).powi(2)).sqrt().max(1e-6);
            c + d * scale
        }
        _ if shape_polygon(rect, shape).is_some() => {
            let poly = shape_polygon(rect, shape).unwrap();
            let mut best_t = f64::INFINITY;
            for i in 0..poly.len() {
                let a = poly[i];
                let b = poly[(i + 1) % poly.len()];
                if let Some(t) = ray_segment_t(c, d, a, b) {
                    if t < best_t {
                        best_t = t;
                    }
                }
            }
            if best_t.is_finite() {
                c + d * best_t
            } else {
                intersect_rect(rect, target)
            }
        }
        _ => intersect_rect(rect, target),
    }
}

fn intersect_rect(rect: Rect, target: Point) -> Point {
    let c = rect.center();
    let d = target - c;
    let hw = (rect.width() / 2.0).max(1.0);
    let hh = (rect.height() / 2.0).max(1.0);
    let tx = if d.x.abs() > 1e-6 { hw / d.x.abs() } else { f64::INFINITY };
    let ty = if d.y.abs() > 1e-6 { hh / d.y.abs() } else { f64::INFINITY };
    c + d * tx.min(ty)
}

fn ray_segment_t(origin: Point, dir: Vec2, a: Point, b: Point) -> Option<f64> {
    let ab = b - a;
    let denom = dir.cross(ab);
    if denom.abs() < 1e-9 {
        return None;
    }
    let ao = a - origin;
    let t = ao.cross(ab) / denom;
    let u = ao.cross(dir) / denom;
    (t >= 0.0 && (-1e-6..=1.0 + 1e-6).contains(&u)).then_some(t)
}

fn line_intersects_rect(line: Line, rect: Rect) -> bool {
    let edges = [
        (Point::new(rect.x0, rect.y0), Point::new(rect.x1, rect.y0)),
        (Point::new(rect.x1, rect.y0), Point::new(rect.x1, rect.y1)),
        (Point::new(rect.x1, rect.y1), Point::new(rect.x0, rect.y1)),
        (Point::new(rect.x0, rect.y1), Point::new(rect.x0, rect.y0)),
    ];
    let d = line.p1 - line.p0;
    edges.iter().any(|&(a, b)| {
        let ab = b - a;
        let denom = d.cross(ab);
        if denom.abs() < 1e-9 {
            return false;
        }
        let ao = a - line.p0;
        let t = ao.cross(ab) / denom;
        let u = ao.cross(d) / denom;
        (0.02..=0.98).contains(&t) && (0.0..=1.0).contains(&u)
    })
}
