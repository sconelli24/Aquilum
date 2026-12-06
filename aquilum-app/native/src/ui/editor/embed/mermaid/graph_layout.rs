use std::collections::{HashMap, HashSet, VecDeque};

use masonry::core::BrushIndex;
use masonry::kurbo::{Affine, BezPath, CubicBez, Line, ParamCurve, Point, Rect, Shape, Size, Vec2};
use masonry::parley::Layout;

use super::centered_layout;
use super::model::{ArrowKind, Edge, Graph, LineStyle, NodeShape};
use crate::ui::editor::embed::{Font, Spec};
use crate::ui::editor::markdown;

const PAD_X: f64 = 28.0;
const PAD_Y: f64 = 34.0;
const NODE_PAD_X: f64 = 16.0;
const NODE_PAD_Y: f64 = 11.0;
const MIN_NODE_W: f64 = 68.0;
const MIN_NODE_H: f64 = 38.0;
const BASE_LAYER_GAP: f64 = 64.0;
const NODE_GAP: f64 = 36.0;
const COMP_GAP: f64 = 48.0;
const SG_PAD_X: f64 = 18.0;
const SG_PAD_TOP: f64 = 34.0;
const SG_PAD_BOTTOM: f64 = 16.0;
const CLASS_ROW_PAD_Y: f64 = 4.0;
const CLASS_SEC_PAD_Y: f64 = 6.0;
const LANE_BASE_GAP: f64 = 40.0;
const LANE_STEP_GAP: f64 = 26.0;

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

    let horizontal = graph.direction.is_horizontal();
    let reversed = graph.direction.is_reversed();
    let max_label_w = if horizontal { 155.0 } else { 190.0 };

    let measured: Vec<MeasuredNode> = graph
        .nodes
        .iter()
        .map(|node| measure_node(node, max_label_w, make))
        .collect();

    let edge_labels: Vec<Option<(Layout<BrushIndex>, String)>> = graph
        .edges
        .iter()
        .map(|edge| {
            edge.label.as_deref().filter(|l| !l.is_empty()).map(|text| {
                let layout = centered_layout(text, Font::Ui(12), markdown::TEXT, false, 150.0, make);
                (layout, text.to_owned())
            })
        })
        .collect();

    let n = graph.nodes.len();

    let canon_size = |i: usize| -> (f64, f64) {
        if horizontal {
            (measured[i].h, measured[i].w)
        } else {
            (measured[i].w, measured[i].h)
        }
    };

    let mut node_sg: Vec<Option<usize>> = vec![None; n];
    for (sg_idx, sg) in graph.subgraphs.iter().enumerate() {
        for &node in &sg.nodes {
            if node < n {
                node_sg[node] = Some(sg_idx);
            }
        }
    }

    let components = connected_components(n, &graph.edges, &graph.subgraphs);

    let mut cross_pos = vec![0.0_f64; n];
    let mut primary_pos = vec![0.0_f64; n];
    let mut cursor_cross = 0.0_f64;
    let mut max_primary = 0.0_f64;

    for comp in components {
        let (cx, py, cw, ph) = layout_component(&comp, graph, &edge_labels, &canon_size, &node_sg);
        for &node in &comp {
            cross_pos[node] = cursor_cross + cx[&node];
            primary_pos[node] = py[&node];
        }
        cursor_cross += cw + COMP_GAP;
        max_primary = max_primary.max(ph);
    }

    if reversed {
        for i in 0..n {
            let (_, ph) = canon_size(i);
            primary_pos[i] = max_primary - primary_pos[i] - ph;
        }
    }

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

    let mut placed_subgraphs = compute_subgraphs(graph, &mut rects, make);

    let mut bounds = rects[0];
    for r in &rects[1..] {
        bounds = bounds.union(*r);
    }
    for sg in &placed_subgraphs {
        bounds = bounds.union(sg.rect);
    }
    let shift = Vec2::new(PAD_X - bounds.x0, PAD_Y - bounds.y0);
    for r in &mut rects {
        *r = *r + shift;
    }
    for sg in &mut placed_subgraphs {
        sg.rect = sg.rect + shift;
    }

    let mut placed_edges = route_edges(graph, &rects, edge_labels, make);

    let mut full_bounds = rects[0];
    for r in &rects[1..] {
        full_bounds = full_bounds.union(*r);
    }
    for sg in &placed_subgraphs {
        full_bounds = full_bounds.union(sg.rect);
    }
    for edge in &placed_edges {
        full_bounds = full_bounds.union(edge.path.bounding_box().inflate(10.0, 10.0));
        if let Some((_, _, pill, _)) = &edge.label {
            full_bounds = full_bounds.union(pill.inflate(4.0, 4.0));
        }
    }

    let fix = Vec2::new(PAD_X - full_bounds.x0, PAD_Y - full_bounds.y0);
    for r in &mut rects {
        *r = *r + fix;
    }
    for sg in &mut placed_subgraphs {
        sg.rect = sg.rect + fix;
    }
    for edge in &mut placed_edges {
        edge.path.apply_affine(Affine::translate(fix));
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

    let content_w = full_bounds.width() + PAD_X * 2.0;
    let content_h = full_bounds.height() + PAD_Y * 2.0;
    let placed_nodes = build_placed_nodes(graph, measured, &rects);

    PlacedGraph {
        size: Size::new(content_w, content_h),
        nodes: placed_nodes,
        subgraphs: placed_subgraphs,
        edges: placed_edges,
    }
}

fn measure_node(
    node: &super::model::Node,
    max_label_w: f64,
    make: &mut dyn FnMut(&Spec) -> Layout<BrushIndex>,
) -> MeasuredNode {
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
            let header = centered_layout(&node.label, Font::Ui(14), markdown::TEXT, true, max_label_w, make);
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
                        wrap: Some(max_label_w + 48.0),
                        ..Spec::plain(row, Font::Mono(12), markdown::TEXT)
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
                w: max_w.max(116.0),
                h: total_h.max(MIN_NODE_H),
                label: header,
                label_text: node.label.clone(),
                sections,
            };
        }
        _ => {}
    }

    let label = centered_layout(&node.label, Font::Ui(14), markdown::TEXT, false, max_label_w, make);
    let tw = f64::from(label.width());
    let th = f64::from(label.height());

    let (w, h) = match node.shape {
        NodeShape::Diamond => {
            let w = (tw + NODE_PAD_X * 2.4).max(58.0);
            let h = (th + NODE_PAD_Y * 2.4).max(54.0);
            ((w * 1.38).max(78.0), (h * 1.38).max(62.0))
        }
        NodeShape::Circle | NodeShape::DoubleCircle => {
            let d = (tw.hypot(th) + NODE_PAD_X * 1.8).max(48.0);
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
    edge_labels: &[Option<(Layout<BrushIndex>, String)>],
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

    let mut state: HashMap<usize, u8> = comp.iter().map(|&u| (u, 0)).collect();
    let mut dag_adj: HashMap<usize, Vec<usize>> = comp.iter().map(|&u| (u, Vec::new())).collect();
    for &start in comp {
        if state[&start] == 0 {
            dfs_acyclic(start, &adj, &mut state, &mut dag_adj);
        }
    }

    let mut indeg: HashMap<usize, usize> = comp.iter().map(|&u| (u, 0)).collect();
    for tos in dag_adj.values() {
        for &v in tos {
            *indeg.get_mut(&v).unwrap() += 1;
        }
    }
    let mut q: VecDeque<usize> = comp.iter().copied().filter(|u| indeg[u] == 0).collect();
    let mut layer_of: HashMap<usize, usize> = comp.iter().map(|&u| (u, 0)).collect();
    while let Some(u) = q.pop_front() {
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

    let mut preds: HashMap<usize, Vec<usize>> = comp.iter().map(|&u| (u, Vec::new())).collect();
    let mut succs: HashMap<usize, Vec<usize>> = comp.iter().map(|&u| (u, Vec::new())).collect();
    for (&u, tos) in &dag_adj {
        for &v in tos {
            succs.get_mut(&u).unwrap().push(v);
            preds.get_mut(&v).unwrap().push(u);
        }
    }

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

    // Dynamic per-layer gap so edge labels between adjacent layers never get clipped.
    let horizontal = graph.direction.is_horizontal();
    let mut layer_gaps = vec![BASE_LAYER_GAP; layers.len().saturating_sub(1)];
    for (edge_idx, e) in graph.edges.iter().enumerate() {
        if e.from != e.to && in_comp.contains(&e.from) && in_comp.contains(&e.to) {
            let lf = layer_of[&e.from];
            let lt = layer_of[&e.to];
            if lf.abs_diff(lt) == 1 {
                if let Some((layout, _)) = &edge_labels[edge_idx] {
                    let l = lf.min(lt);
                    let needed = if horizontal {
                        f64::from(layout.width()) + 52.0
                    } else {
                        f64::from(layout.height()) + 42.0
                    };
                    layer_gaps[l] = layer_gaps[l].max(needed);
                }
            }
        }
    }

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
        cur_y += lh + layer_gaps.get(l).copied().unwrap_or(0.0);
    }
    let total_h = cur_y.max(0.0);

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

#[derive(Clone, Copy, PartialEq, Eq)]
enum ChannelSide {
    Bottom,
    Top,
    Right,
    Left,
}

struct ChannelReq {
    edge_idx: usize,
    side: ChannelSide,
    span_lo: f64,
    span_hi: f64,
}

struct PlacedSegment {
    p0: f64,
    p1: f64,
    coord: f64,
    half_label: f64,
}

fn route_edges(
    graph: &Graph,
    rects: &[Rect],
    mut edge_labels: Vec<Option<(Layout<BrushIndex>, String)>>,
    make: &mut dyn FnMut(&Spec) -> Layout<BrushIndex>,
) -> Vec<PlacedEdge> {
    let horizontal = graph.direction.is_horizontal();
    let reversed = graph.direction.is_reversed();

    let mut pair_counts: HashMap<(usize, usize), usize> = HashMap::new();
    for e in &graph.edges {
        let key = (e.from.min(e.to), e.from.max(e.to));
        *pair_counts.entry(key).or_insert(0) += 1;
    }

    // First pass: classify each edge as self-loop, direct/parallel, or external orthogonal channel.
    let mut is_channel = vec![false; graph.edges.len()];
    let mut channel_reqs: Vec<ChannelReq> = Vec::new();

    for (idx, edge) in graph.edges.iter().enumerate() {
        if edge.from == edge.to {
            continue;
        }
        let r_from = rects[edge.from];
        let r_to = rects[edge.to];
        let key = (edge.from.min(edge.to), edge.from.max(edge.to));
        let has_partner = pair_counts[&key] > 1;

        let (p_from, p_to) = if horizontal {
            (r_from.center().x, r_to.center().x)
        } else {
            (r_from.center().y, r_to.center().y)
        };
        let is_back = if reversed { p_from < p_to - 1.0 } else { p_from > p_to + 1.0 };

        let (span_lo, span_hi) = if horizontal {
            (r_from.x0.min(r_to.x0), r_from.x1.max(r_to.x1))
        } else {
            (r_from.y0.min(r_to.y0), r_from.y1.max(r_to.y1))
        };

        let line = Line::new(r_from.center(), r_to.center());
        let blocked = rects.iter().enumerate().any(|(k, r)| {
            if k == edge.from || k == edge.to {
                return false;
            }
            if line_intersects_rect(line, r.inflate(4.0, 4.0)) {
                return true;
            }
            let c = if horizontal { r.center().x } else { r.center().y };
            let (lo_c, hi_c) = (p_from.min(p_to), p_from.max(p_to));
            is_back && c > lo_c + 4.0 && c < hi_c - 4.0
        });

        let use_channel = blocked || (is_back && !has_partner);
        if use_channel {
            is_channel[idx] = true;
            let side = match (horizontal, is_back) {
                (true, true) => ChannelSide::Bottom,
                (true, false) => ChannelSide::Top,
                (false, true) => ChannelSide::Right,
                (false, false) => ChannelSide::Left,
            };
            channel_reqs.push(ChannelReq {
                edge_idx: idx,
                side,
                span_lo,
                span_hi,
            });
        }
    }

    let mut port_totals: HashMap<(usize, u8), usize> = HashMap::new();
    for req in &channel_reqs {
        let e = &graph.edges[req.edge_idx];
        let s = req.side as u8;
        *port_totals.entry((e.from, s)).or_insert(0) += 1;
        *port_totals.entry((e.to, s)).or_insert(0) += 1;
    }
    let mut port_seen: HashMap<(usize, u8), usize> = HashMap::new();
    let mut next_port_offset = |node: usize, side: ChannelSide, node_span: f64| -> f64 {
        let key = (node, side as u8);
        let total = port_totals.get(&key).copied().unwrap_or(1);
        let rank = *port_seen.entry(key).or_insert(0);
        *port_seen.get_mut(&key).unwrap() += 1;
        if total <= 1 {
            return 0.0;
        }
        let max_spread = (node_span * 0.55).max(16.0);
        let step = (max_spread / (total - 1) as f64).min(18.0);
        (rank as f64 - (total as f64 - 1.0) / 2.0) * step
    };

    channel_reqs.sort_by(|a, b| {
        (a.span_hi - a.span_lo)
            .partial_cmp(&(b.span_hi - b.span_lo))
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.edge_idx.cmp(&b.edge_idx))
    });

    let mut placed_slots: Vec<Option<PlacedEdge>> = (0..graph.edges.len()).map(|_| None).collect();
    let mut placed_by_side: [Vec<PlacedSegment>; 4] = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];

    for req in channel_reqs {
        let edge = &graph.edges[req.edge_idx];
        let r_from = rects[edge.from];
        let r_to = rects[edge.to];
        let lbl = edge_labels[req.edge_idx].take();
        let (lbl_w, lbl_h) = lbl
            .as_ref()
            .map_or((0.0, 0.0), |(l, _)| (f64::from(l.width()) + 14.0, f64::from(l.height()) + 8.0));

        let side_idx = req.side as usize;
        let mut path = BezPath::new();
        let (start, start_dir, end, end_dir, mid_pt);

        match req.side {
            ChannelSide::Bottom => {
                let half_h = if lbl.is_some() { lbl_h / 2.0 } else { 4.0 };
                let max_y = rects
                    .iter()
                    .filter(|r| r.x1 >= req.span_lo - 8.0 && r.x0 <= req.span_hi + 8.0)
                    .map(|r| r.y1)
                    .fold(r_from.y1.max(r_to.y1), f64::max);
                let mut cy = max_y + LANE_BASE_GAP + half_h;
                for seg in &placed_by_side[side_idx] {
                    if seg.p1 >= req.span_lo - 12.0 && seg.p0 <= req.span_hi + 12.0 {
                        cy = cy.max(seg.coord + seg.half_label + half_h + LANE_STEP_GAP);
                    }
                }
                let sx_off = next_port_offset(edge.from, req.side, r_from.width());
                let ex_off = next_port_offset(edge.to, req.side, r_to.width());
                start = Point::new(r_from.center().x + sx_off, r_from.y1);
                end = Point::new(r_to.center().x + ex_off, r_to.y1);
                let rad = 14.0_f64.min((cy - start.y).abs() * 0.45).min((cy - end.y).abs() * 0.45).min((end.x - start.x).abs() * 0.45);
                let dir_x = if end.x >= start.x { 1.0 } else { -1.0 };
                path.move_to(start);
                if (end.x - start.x).abs() < 2.0 || rad < 1.0 {
                    path.line_to((start.x, cy));
                    path.line_to((end.x, cy));
                    path.line_to(end);
                } else {
                    path.line_to((start.x, cy - rad));
                    path.quad_to((start.x, cy), (start.x + dir_x * rad, cy));
                    path.line_to((end.x - dir_x * rad, cy));
                    path.quad_to((end.x, cy), (end.x, cy - rad));
                    path.line_to(end);
                }
                start_dir = Vec2::new(0.0, 1.0);
                end_dir = Vec2::new(0.0, -1.0);
                mid_pt = Point::new((start.x + end.x) / 2.0, cy);
                placed_by_side[side_idx].push(PlacedSegment {
                    p0: req.span_lo.min(start.x).min(end.x),
                    p1: req.span_hi.max(start.x).max(end.x),
                    coord: cy,
                    half_label: half_h,
                });
            }
            ChannelSide::Top => {
                let half_h = if lbl.is_some() { lbl_h / 2.0 } else { 4.0 };
                let min_y = rects
                    .iter()
                    .filter(|r| r.x1 >= req.span_lo - 8.0 && r.x0 <= req.span_hi + 8.0)
                    .map(|r| r.y0)
                    .fold(r_from.y0.min(r_to.y0), f64::min);
                let mut cy = min_y - LANE_BASE_GAP - half_h;
                for seg in &placed_by_side[side_idx] {
                    if seg.p1 >= req.span_lo - 12.0 && seg.p0 <= req.span_hi + 12.0 {
                        cy = cy.min(seg.coord - seg.half_label - half_h - LANE_STEP_GAP);
                    }
                }
                let sx_off = next_port_offset(edge.from, req.side, r_from.width());
                let ex_off = next_port_offset(edge.to, req.side, r_to.width());
                start = Point::new(r_from.center().x + sx_off, r_from.y0);
                end = Point::new(r_to.center().x + ex_off, r_to.y0);
                let rad = 14.0_f64.min((start.y - cy).abs() * 0.45).min((end.y - cy).abs() * 0.45).min((end.x - start.x).abs() * 0.45);
                let dir_x = if end.x >= start.x { 1.0 } else { -1.0 };
                path.move_to(start);
                if (end.x - start.x).abs() < 2.0 || rad < 1.0 {
                    path.line_to((start.x, cy));
                    path.line_to((end.x, cy));
                    path.line_to(end);
                } else {
                    path.line_to((start.x, cy + rad));
                    path.quad_to((start.x, cy), (start.x + dir_x * rad, cy));
                    path.line_to((end.x - dir_x * rad, cy));
                    path.quad_to((end.x, cy), (end.x, cy + rad));
                    path.line_to(end);
                }
                start_dir = Vec2::new(0.0, -1.0);
                end_dir = Vec2::new(0.0, 1.0);
                mid_pt = Point::new((start.x + end.x) / 2.0, cy);
                placed_by_side[side_idx].push(PlacedSegment {
                    p0: req.span_lo.min(start.x).min(end.x),
                    p1: req.span_hi.max(start.x).max(end.x),
                    coord: cy,
                    half_label: half_h,
                });
            }
            ChannelSide::Right => {
                let half_w = if lbl.is_some() { lbl_w / 2.0 } else { 4.0 };
                let max_x = rects
                    .iter()
                    .filter(|r| r.y1 >= req.span_lo - 8.0 && r.y0 <= req.span_hi + 8.0)
                    .map(|r| r.x1)
                    .fold(r_from.x1.max(r_to.x1), f64::max);
                let mut cx = max_x + LANE_BASE_GAP + half_w;
                for seg in &placed_by_side[side_idx] {
                    if seg.p1 >= req.span_lo - 12.0 && seg.p0 <= req.span_hi + 12.0 {
                        cx = cx.max(seg.coord + seg.half_label + half_w + LANE_STEP_GAP);
                    }
                }
                let sy_off = next_port_offset(edge.from, req.side, r_from.height());
                let ey_off = next_port_offset(edge.to, req.side, r_to.height());
                start = Point::new(r_from.x1, r_from.center().y + sy_off);
                end = Point::new(r_to.x1, r_to.center().y + ey_off);
                let rad = 14.0_f64.min((cx - start.x).abs() * 0.45).min((cx - end.x).abs() * 0.45).min((end.y - start.y).abs() * 0.45);
                let dir_y = if end.y >= start.y { 1.0 } else { -1.0 };
                path.move_to(start);
                if (end.y - start.y).abs() < 2.0 || rad < 1.0 {
                    path.line_to((cx, start.y));
                    path.line_to((cx, end.y));
                    path.line_to(end);
                } else {
                    path.line_to((cx - rad, start.y));
                    path.quad_to((cx, start.y), (cx, start.y + dir_y * rad));
                    path.line_to((cx, end.y - dir_y * rad));
                    path.quad_to((cx, end.y), (cx - rad, end.y));
                    path.line_to(end);
                }
                start_dir = Vec2::new(1.0, 0.0);
                end_dir = Vec2::new(-1.0, 0.0);
                mid_pt = Point::new(cx, (start.y + end.y) / 2.0);
                placed_by_side[side_idx].push(PlacedSegment {
                    p0: req.span_lo.min(start.y).min(end.y),
                    p1: req.span_hi.max(start.y).max(end.y),
                    coord: cx,
                    half_label: half_w,
                });
            }
            ChannelSide::Left => {
                let half_w = if lbl.is_some() { lbl_w / 2.0 } else { 4.0 };
                let min_x = rects
                    .iter()
                    .filter(|r| r.y1 >= req.span_lo - 8.0 && r.y0 <= req.span_hi + 8.0)
                    .map(|r| r.x0)
                    .fold(r_from.x0.min(r_to.x0), f64::min);
                let mut cx = min_x - LANE_BASE_GAP - half_w;
                for seg in &placed_by_side[side_idx] {
                    if seg.p1 >= req.span_lo - 12.0 && seg.p0 <= req.span_hi + 12.0 {
                        cx = cx.min(seg.coord - seg.half_label - half_w - LANE_STEP_GAP);
                    }
                }
                let sy_off = next_port_offset(edge.from, req.side, r_from.height());
                let ey_off = next_port_offset(edge.to, req.side, r_to.height());
                start = Point::new(r_from.x0, r_from.center().y + sy_off);
                end = Point::new(r_to.x0, r_to.center().y + ey_off);
                let rad = 14.0_f64.min((start.x - cx).abs() * 0.45).min((end.x - cx).abs() * 0.45).min((end.y - start.y).abs() * 0.45);
                let dir_y = if end.y >= start.y { 1.0 } else { -1.0 };
                path.move_to(start);
                if (end.y - start.y).abs() < 2.0 || rad < 1.0 {
                    path.line_to((cx, start.y));
                    path.line_to((cx, end.y));
                    path.line_to(end);
                } else {
                    path.line_to((cx + rad, start.y));
                    path.quad_to((cx, start.y), (cx, start.y + dir_y * rad));
                    path.line_to((cx, end.y - dir_y * rad));
                    path.quad_to((cx, end.y), (cx + rad, end.y));
                    path.line_to(end);
                }
                start_dir = Vec2::new(-1.0, 0.0);
                end_dir = Vec2::new(1.0, 0.0);
                mid_pt = Point::new(cx, (start.y + end.y) / 2.0);
                placed_by_side[side_idx].push(PlacedSegment {
                    p0: req.span_lo.min(start.y).min(end.y),
                    p1: req.span_hi.max(start.y).max(end.y),
                    coord: cx,
                    half_label: half_w,
                });
            }
        }

        let label = make_pill(lbl, mid_pt);
        let (start_label, end_label) = make_card_labels(edge, start, start_dir, end, end_dir, make);
        placed_slots[req.edge_idx] = Some(PlacedEdge {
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

    let mut direct_pair_counts: HashMap<(usize, usize), usize> = HashMap::new();
    for (idx, e) in graph.edges.iter().enumerate() {
        if !is_channel[idx] && e.from != e.to {
            let key = (e.from.min(e.to), e.from.max(e.to));
            *direct_pair_counts.entry(key).or_insert(0) += 1;
        }
    }
    let mut direct_pair_seen: HashMap<(usize, usize), usize> = HashMap::new();
    let mut self_seen: HashMap<usize, usize> = HashMap::new();

    for (idx, edge) in graph.edges.iter().enumerate() {
        if is_channel[idx] {
            continue;
        }
        if edge.from == edge.to {
            let count = *self_seen.entry(edge.from).or_insert(0);
            *self_seen.get_mut(&edge.from).unwrap() += 1;
            let lbl = edge_labels[idx].take();
            placed_slots[idx] = Some(route_self_loop(edge, rects[edge.from], count, lbl));
            continue;
        }

        let r_from = rects[edge.from];
        let r_to = rects[edge.to];
        let s_from = graph.nodes[edge.from].shape;
        let s_to = graph.nodes[edge.to].shape;

        let key = (edge.from.min(edge.to), edge.from.max(edge.to));
        let total = direct_pair_counts[&key];
        let rank = *direct_pair_seen.entry(key).or_insert(0);
        *direct_pair_seen.get_mut(&key).unwrap() += 1;

        let c_from = r_from.center();
        let c_to = r_to.center();
        let delta = c_to - c_from;
        let dir = delta / delta.hypot().max(1.0);
        let canon_dir = if edge.from < edge.to { dir } else { -dir };
        let perp = Vec2::new(-canon_dir.y, canon_dir.x);

        let track_offset = if total > 1 {
            let max_cross = if horizontal {
                r_from.height().min(r_to.height()) * 0.30
            } else {
                r_from.width().min(r_to.width()) * 0.30
            };
            let raw = (rank as f64 - (total as f64 - 1.0) / 2.0) * 18.0;
            raw.clamp(-max_cross, max_cross)
        } else {
            0.0
        };

        let shift_vec = perp * track_offset;
        let start = intersect_shape_from(r_from, s_from, c_from + shift_vec, c_to + shift_vec);
        let end = intersect_shape_from(r_to, s_to, c_to + shift_vec, c_from + shift_vec);

        let mut path = BezPath::new();
        path.move_to(start);
        path.line_to(end);

        let edge_dir = (end - start) / (end - start).hypot().max(1.0);
        let mid_pt = start.lerp(end, 0.5);
        let lbl = edge_labels[idx].take();
        let label = make_pill(lbl, mid_pt);
        let (start_label, end_label) = make_card_labels(edge, start, edge_dir, end, edge_dir, make);

        placed_slots[idx] = Some(PlacedEdge {
            path,
            start,
            start_dir: edge_dir,
            end,
            end_dir: edge_dir,
            style: edge.style,
            start_arrow: edge.start_arrow,
            end_arrow: edge.end_arrow,
            label,
            start_label,
            end_label,
        });
    }

    placed_slots.into_iter().flatten().collect()
}

fn make_pill(
    lbl: Option<(Layout<BrushIndex>, String)>,
    mid_pt: Point,
) -> Option<(Layout<BrushIndex>, String, Rect, Point)> {
    lbl.map(|(layout, text)| {
        let lw = f64::from(layout.width());
        let lh = f64::from(layout.height());
        let pill = Rect::new(
            mid_pt.x - lw / 2.0 - 7.0,
            mid_pt.y - lh / 2.0 - 3.5,
            mid_pt.x + lw / 2.0 + 7.0,
            mid_pt.y + lh / 2.0 + 3.5,
        );
        let pos = Point::new(mid_pt.x - lw / 2.0, mid_pt.y - lh / 2.0);
        (layout, text, pill, pos)
    })
}

fn make_card_labels(
    edge: &Edge,
    start: Point,
    start_dir: Vec2,
    end: Point,
    end_dir: Vec2,
    make: &mut dyn FnMut(&Spec) -> Layout<BrushIndex>,
) -> (
    Option<(Layout<BrushIndex>, String, Point)>,
    Option<(Layout<BrushIndex>, String, Point)>,
) {
    let p_start = Vec2::new(-start_dir.y, start_dir.x);
    let p_end = Vec2::new(-end_dir.y, end_dir.x);
    let start_label = edge.start_label.as_deref().filter(|l| !l.is_empty()).map(|text| {
        let layout = make(&Spec::plain(text, Font::Ui(11), markdown::SECONDARY));
        let pos = start + start_dir * 12.0 + p_start * 8.0
            - Vec2::new(f64::from(layout.width()) / 2.0, f64::from(layout.height()) / 2.0);
        (layout, text.to_owned(), pos)
    });
    let end_label = edge.end_label.as_deref().filter(|l| !l.is_empty()).map(|text| {
        let layout = make(&Spec::plain(text, Font::Ui(11), markdown::SECONDARY));
        let pos = end - end_dir * 14.0 + p_end * 8.0
            - Vec2::new(f64::from(layout.width()) / 2.0, f64::from(layout.height()) / 2.0);
        (layout, text.to_owned(), pos)
    });
    (start_label, end_label)
}

fn route_self_loop(
    edge: &Edge,
    rect: Rect,
    idx: usize,
    lbl: Option<(Layout<BrushIndex>, String)>,
) -> PlacedEdge {
    let spread = 30.0 + idx as f64 * 18.0;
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

    let label = lbl.map(|(layout, text)| {
        let lw = f64::from(layout.width());
        let lh = f64::from(layout.height());
        let cx = mid.x + lw / 2.0 + 6.0;
        let cy = mid.y;
        let pill = Rect::new(cx - lw / 2.0 - 7.0, cy - lh / 2.0 - 3.5, cx + lw / 2.0 + 7.0, cy + lh / 2.0 + 3.5);
        let pos = Point::new(cx - lw / 2.0, cy - lh / 2.0);
        (layout, text, pill, pos)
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

fn intersect_shape_from(rect: Rect, shape: NodeShape, origin: Point, target: Point) -> Point {
    let origin = Point::new(
        origin.x.clamp(rect.x0 + 2.0, rect.x1 - 2.0),
        origin.y.clamp(rect.y0 + 2.0, rect.y1 - 2.0),
    );
    let d = target - origin;
    if d.hypot() < 1e-6 {
        return origin;
    }
    match shape {
        NodeShape::Circle | NodeShape::DoubleCircle | NodeShape::StartDot | NodeShape::EndDot => {
            let c = rect.center();
            let rx = (rect.width() / 2.0).max(1.0);
            let ry = (rect.height() / 2.0).max(1.0);
            let o = origin - c;
            let a = (d.x / rx).powi(2) + (d.y / ry).powi(2);
            let b = 2.0 * ((o.x * d.x) / (rx * rx) + (o.y * d.y) / (ry * ry));
            let cc = (o.x / rx).powi(2) + (o.y / ry).powi(2) - 1.0;
            let disc = (b * b - 4.0 * a * cc).max(0.0).sqrt();
            let t = ((-b + disc) / (2.0 * a)).max(0.0);
            origin + d * t
        }
        _ if shape_polygon(rect, shape).is_some() => {
            let poly = shape_polygon(rect, shape).unwrap();
            let mut best_t = f64::INFINITY;
            for i in 0..poly.len() {
                let a = poly[i];
                let b = poly[(i + 1) % poly.len()];
                if let Some(t) = ray_segment_t(origin, d, a, b) {
                    if t < best_t {
                        best_t = t;
                    }
                }
            }
            if best_t.is_finite() {
                origin + d * best_t
            } else {
                intersect_rect_from(rect, origin, d)
            }
        }
        _ => intersect_rect_from(rect, origin, d),
    }
}

fn intersect_rect_from(rect: Rect, origin: Point, d: Vec2) -> Point {
    let tx = if d.x > 1e-6 {
        (rect.x1 - origin.x) / d.x
    } else if d.x < -1e-6 {
        (rect.x0 - origin.x) / d.x
    } else {
        f64::INFINITY
    };
    let ty = if d.y > 1e-6 {
        (rect.y1 - origin.y) / d.y
    } else if d.y < -1e-6 {
        (rect.y0 - origin.y) / d.y
    } else {
        f64::INFINITY
    };
    origin + d * tx.min(ty).max(0.0)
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
