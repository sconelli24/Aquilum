use std::collections::{HashMap, HashSet, VecDeque};

use masonry::core::BrushIndex;
use masonry::kurbo::{Affine, BezPath, CubicBez, Line, ParamCurve, ParamCurveDeriv, Point, QuadBez, Rect, Shape, Size, Vec2};
use masonry::parley::Layout;

use super::centered_layout;
use super::model::{ArrowKind, Direction, Edge, Graph, LineStyle, NodeShape};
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
const SG_ITEM_GAP: f64 = 44.0;
const DUMMY_WIDTH: f64 = 18.0;
const DUMMY_GAP: f64 = 18.0;
const COMP_GAP: f64 = 48.0;
const SG_PAD_X: f64 = 20.0;
const SG_PAD_TOP: f64 = 42.0;
const SG_PAD_BOTTOM: f64 = 18.0;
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
    pub(super) id: usize,
    pub(super) depth: usize,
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

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum ItemId {
    Node(usize),
    Subgraph(usize),
}

struct ContainerLayout {
    w: f64,
    h: f64,
    node_rects: HashMap<usize, Rect>,
    sg_rects: HashMap<usize, Rect>,
    waypoints: HashMap<usize, Vec<Point>>,
}

struct LiftedEdge {
    from: usize,
    to: usize,
    orig_idx: usize,
    label_w: f64,
    label_h: f64,
    crosses_sg: bool,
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
    let max_label_w = if horizontal { 210.0 } else { 300.0 };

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
                let layout = centered_layout(text, Font::Ui(12), markdown::TEXT, false, 260.0, make);
                (layout, text.to_owned())
            })
        })
        .collect();

    let n = graph.nodes.len();
    let sg_count = graph.subgraphs.len();

    // Map each node to its innermost containing subgraph.
    let mut node_sg: Vec<Option<usize>> = vec![None; n];
    for (sg_idx, sg) in graph.subgraphs.iter().enumerate() {
        for &node in &sg.nodes {
            if node < n {
                node_sg[node] = Some(sg_idx);
            }
        }
    }

    // Compute nesting depths for subgraphs.
    let mut sg_depths = vec![0usize; sg_count];
    for i in 0..sg_count {
        let mut d = 0;
        let mut cur = graph.subgraphs[i].parent;
        while let Some(p) = cur {
            d += 1;
            cur = graph.subgraphs[p].parent;
            if d > sg_count {
                break;
            }
        }
        sg_depths[i] = d;
    }

    // Determine which subgraphs have at least one descendant node (bottom-up).
    let mut sg_has_nodes = vec![false; sg_count];
    for sg_idx in 0..sg_count {
        if graph.subgraphs[sg_idx].nodes.iter().any(|&u| u < n) {
            sg_has_nodes[sg_idx] = true;
        }
    }
    let mut by_depth_desc: Vec<usize> = (0..sg_count).collect();
    by_depth_desc.sort_by(|&a, &b| sg_depths[b].cmp(&sg_depths[a]).then_with(|| a.cmp(&b)));
    for &sg_idx in &by_depth_desc {
        if sg_has_nodes[sg_idx] {
            if let Some(p) = graph.subgraphs[sg_idx].parent {
                sg_has_nodes[p] = true;
            }
        }
    }

    let mut sg_title_layouts: Vec<Option<Layout<BrushIndex>>> = graph
        .subgraphs
        .iter()
        .map(|sg| {
            Some(make(&Spec {
                bold: true,
                wrap: Some(360.0),
                ..Spec::plain(&sg.title, Font::Ui(12), markdown::SECONDARY)
            }))
        })
        .collect();

    let ctx = CompoundCtx {
        graph,
        measured: &measured,
        edge_labels: &edge_labels,
        node_sg: &node_sg,
        sg_has_nodes: &sg_has_nodes,
        sg_title_layouts: &sg_title_layouts,
    };

    let root = layout_container(&ctx, None, graph.direction);

    let mut rects: Vec<Rect> = (0..n)
        .map(|i| {
            root.node_rects
                .get(&i)
                .copied()
                .unwrap_or_else(|| Rect::from_origin_size((0.0, 0.0), (measured[i].w, measured[i].h)))
        })
        .collect();

    let mut paint_order: Vec<usize> = (0..sg_count).collect();
    paint_order.sort_by_key(|&i| (sg_depths[i], i));
    let mut placed_subgraphs = Vec::new();
    for sg_idx in paint_order {
        if let (Some(&rect), Some(title_layout)) = (root.sg_rects.get(&sg_idx), sg_title_layouts[sg_idx].take()) {
            placed_subgraphs.push(PlacedSubgraph {
                id: sg_idx,
                depth: sg_depths[sg_idx],
                title: graph.subgraphs[sg_idx].title.clone(),
                title_layout,
                rect,
            });
        }
    }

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
    let mut shifted_waypoints: HashMap<usize, Vec<Point>> = HashMap::new();
    for (edge_idx, pts) in root.waypoints {
        shifted_waypoints.insert(edge_idx, pts.into_iter().map(|p| p + shift).collect());
    }

    let mut placed_edges = route_edges(
        graph,
        &rects,
        &placed_subgraphs,
        &node_sg,
        &shifted_waypoints,
        edge_labels,
        make,
    );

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

struct CompoundCtx<'a> {
    graph: &'a Graph,
    measured: &'a [MeasuredNode],
    edge_labels: &'a [Option<(Layout<BrushIndex>, String)>],
    node_sg: &'a [Option<usize>],
    sg_has_nodes: &'a [bool],
    sg_title_layouts: &'a [Option<Layout<BrushIndex>>],
}

impl CompoundCtx<'_> {
    fn direct_child_of(&self, node: usize, container: Option<usize>) -> Option<ItemId> {
        let mut cur = self.node_sg[node];
        if cur == container {
            return Some(ItemId::Node(node));
        }
        let mut guard = 0;
        while let Some(sg) = cur {
            let parent = self.graph.subgraphs[sg].parent;
            if parent == container {
                return Some(ItemId::Subgraph(sg));
            }
            cur = parent;
            guard += 1;
            if guard > self.graph.subgraphs.len() + 1 {
                break;
            }
        }
        None
    }

    fn min_descendant_node(&self, item: ItemId) -> usize {
        match item {
            ItemId::Node(u) => u,
            ItemId::Subgraph(sg) => {
                let mut best = usize::MAX;
                for (u, _) in self.node_sg.iter().enumerate() {
                    if self.direct_child_of(u, self.graph.subgraphs[sg].parent) == Some(ItemId::Subgraph(sg)) {
                        best = best.min(u);
                    }
                }
                best
            }
        }
    }
}

fn layout_container(ctx: &CompoundCtx<'_>, container: Option<usize>, dir: Direction) -> ContainerLayout {
    let mut items: Vec<ItemId> = Vec::new();
    for (u, &sg) in ctx.node_sg.iter().enumerate() {
        if sg == container {
            items.push(ItemId::Node(u));
        }
    }
    for (sg_idx, sg) in ctx.graph.subgraphs.iter().enumerate() {
        if sg.parent == container && ctx.sg_has_nodes[sg_idx] {
            items.push(ItemId::Subgraph(sg_idx));
        }
    }
    items.sort_by_key(|&item| ctx.min_descendant_node(item));

    if items.is_empty() {
        return ContainerLayout {
            w: 0.0,
            h: 0.0,
            node_rects: HashMap::new(),
            sg_rects: HashMap::new(),
            waypoints: HashMap::new(),
        };
    }

    // Recursively lay out child subgraphs first so we know their exact outer bounds.
    let mut child_layouts: HashMap<usize, ContainerLayout> = HashMap::new();
    let mut item_sizes: Vec<(f64, f64)> = Vec::with_capacity(items.len());
    let mut item_is_sg: Vec<bool> = Vec::with_capacity(items.len());
    let mut item_index: HashMap<ItemId, usize> = HashMap::with_capacity(items.len());

    for (idx, &item) in items.iter().enumerate() {
        item_index.insert(item, idx);
        match item {
            ItemId::Node(u) => {
                item_sizes.push((ctx.measured[u].w, ctx.measured[u].h));
                item_is_sg.push(false);
            }
            ItemId::Subgraph(sg_idx) => {
                let child_dir = ctx.graph.subgraphs[sg_idx].direction.unwrap_or(dir);
                let mut sub = layout_container(ctx, Some(sg_idx), child_dir);
                let (title_w, title_h) = ctx.sg_title_layouts[sg_idx]
                    .as_ref()
                    .map_or((0.0, 0.0), |l| (f64::from(l.width()), f64::from(l.height())));
                let pad_top = (title_h + 24.0).max(SG_PAD_TOP);
                let outer_w = (sub.w + SG_PAD_X * 2.0).max(title_w + SG_PAD_X * 2.0);
                let outer_h = sub.h + pad_top + SG_PAD_BOTTOM;
                let inner_shift = Vec2::new((outer_w - sub.w) / 2.0, pad_top);
                for r in sub.node_rects.values_mut() {
                    *r = *r + inner_shift;
                }
                for r in sub.sg_rects.values_mut() {
                    *r = *r + inner_shift;
                }
                for pts in sub.waypoints.values_mut() {
                    for p in pts {
                        *p += inner_shift;
                    }
                }
                sub.sg_rects
                    .insert(sg_idx, Rect::from_origin_size((0.0, 0.0), (outer_w, outer_h)));
                sub.w = outer_w;
                sub.h = outer_h;
                item_sizes.push((outer_w, outer_h));
                item_is_sg.push(true);
                child_layouts.insert(sg_idx, sub);
            }
        }
    }

    // Lift graph edges whose endpoints belong to distinct direct children of this container.
    let mut lifted: Vec<LiftedEdge> = Vec::new();
    for (edge_idx, e) in ctx.graph.edges.iter().enumerate() {
        if e.from == e.to {
            continue;
        }
        let Some(a_item) = ctx.direct_child_of(e.from, container) else { continue };
        let Some(b_item) = ctx.direct_child_of(e.to, container) else { continue };
        if a_item == b_item {
            continue;
        }
        let Some(&a) = item_index.get(&a_item) else { continue };
        let Some(&b) = item_index.get(&b_item) else { continue };
        let (lw, lh) = ctx.edge_labels[edge_idx]
            .as_ref()
            .map_or((0.0, 0.0), |(l, _)| (f64::from(l.width()), f64::from(l.height())));
        let crosses_sg = item_is_sg[a] || item_is_sg[b];
        lifted.push(LiftedEdge {
            from: a,
            to: b,
            orig_idx: edge_idx,
            label_w: lw,
            label_h: lh,
            crosses_sg,
        });
    }

    let horizontal = dir.is_horizontal();
    let reversed = dir.is_reversed();
    let m = items.len();
    let canon_size = |i: usize| -> (f64, f64) {
        if horizontal {
            (item_sizes[i].1, item_sizes[i].0)
        } else {
            (item_sizes[i].0, item_sizes[i].1)
        }
    };

    let components = connected_components_items(m, &lifted);
    let mut cross_pos = vec![0.0_f64; m];
    let mut primary_pos = vec![0.0_f64; m];
    let mut cursor_cross = 0.0_f64;
    let mut max_primary = 0.0_f64;
    let mut container_waypoints: HashMap<usize, Vec<(f64, f64)>> = HashMap::new();

    for comp in components {
        let (cx, py, cw, ph, comp_wp) = layout_item_component(
            &comp,
            &lifted,
            &canon_size,
            &item_is_sg,
            horizontal,
        );
        for &u in &comp {
            cross_pos[u] = cursor_cross + cx[&u];
            primary_pos[u] = py[&u];
        }
        for (edge_idx, pts) in comp_wp {
            container_waypoints.insert(
                edge_idx,
                pts.into_iter().map(|(c, p)| (cursor_cross + c, p)).collect(),
            );
        }
        cursor_cross += cw + COMP_GAP;
        max_primary = max_primary.max(ph);
    }

    let total_cross = (cursor_cross - COMP_GAP).max(0.0);

    if reversed {
        for i in 0..m {
            let (_, ph) = canon_size(i);
            primary_pos[i] = max_primary - primary_pos[i] - ph;
        }
        for pts in container_waypoints.values_mut() {
            for (_, p) in pts {
                *p = max_primary - *p;
            }
        }
    }

    let mut out_nodes = HashMap::new();
    let mut out_sgs = HashMap::new();
    let mut out_waypoints: HashMap<usize, Vec<Point>> = HashMap::new();

    for (edge_idx, pts) in container_waypoints {
        let mapped: Vec<Point> = pts
            .into_iter()
            .map(|(c, p)| if horizontal { Point::new(p, c) } else { Point::new(c, p) })
            .collect();
        out_waypoints.insert(edge_idx, mapped);
    }

    for (idx, &item) in items.iter().enumerate() {
        let (cw, ph) = canon_size(idx);
        let origin = if horizontal {
            Point::new(primary_pos[idx], cross_pos[idx])
        } else {
            Point::new(cross_pos[idx], primary_pos[idx])
        };
        match item {
            ItemId::Node(u) => {
                let sz = if horizontal { (ph, cw) } else { (cw, ph) };
                out_nodes.insert(u, Rect::from_origin_size(origin, sz));
            }
            ItemId::Subgraph(sg_idx) => {
                if let Some(sub) = child_layouts.remove(&sg_idx) {
                    let shift = origin.to_vec2();
                    for (u, r) in sub.node_rects {
                        out_nodes.insert(u, r + shift);
                    }
                    for (s, r) in sub.sg_rects {
                        out_sgs.insert(s, r + shift);
                    }
                    for (e_idx, pts) in sub.waypoints {
                        out_waypoints.insert(e_idx, pts.into_iter().map(|p| p + shift).collect());
                    }
                }
            }
        }
    }

    let (w, h) = if horizontal {
        (max_primary, total_cross)
    } else {
        (total_cross, max_primary)
    };

    ContainerLayout {
        w,
        h,
        node_rects: out_nodes,
        sg_rects: out_sgs,
        waypoints: out_waypoints,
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
        // Exact inscribed-rectangle condition for a diamond: rw/W + rh/H <= 0.88 < 1.0.
        NodeShape::Diamond => {
            let rw = (tw + NODE_PAD_X * 1.8).max(52.0);
            let rh = (th + NODE_PAD_Y * 1.8).max(34.0);
            let k = (rw / rh).clamp(1.2, 2.2);
            let h = ((rw / k + rh) / 0.88).max(66.0);
            let w = (k * h).max(84.0);
            (w, h)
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

fn connected_components_items(n: usize, edges: &[LiftedEdge]) -> Vec<Vec<usize>> {
    let mut adj = vec![Vec::<usize>::new(); n];
    for e in edges {
        if e.from < n && e.to < n {
            adj[e.from].push(e.to);
            adj[e.to].push(e.from);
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

#[allow(clippy::type_complexity)]
fn layout_item_component(
    comp: &[usize],
    edges: &[LiftedEdge],
    canon_size: &dyn Fn(usize) -> (f64, f64),
    item_is_sg: &[bool],
    horizontal: bool,
) -> (HashMap<usize, f64>, HashMap<usize, f64>, f64, f64, HashMap<usize, Vec<(f64, f64)>>) {
    let in_comp: HashSet<usize> = comp.iter().copied().collect();
    let mut adj: HashMap<usize, Vec<usize>> = comp.iter().map(|&u| (u, Vec::new())).collect();
    let mut orig_indeg: HashMap<usize, usize> = comp.iter().map(|&u| (u, 0)).collect();
    let mut seen_pair: HashSet<(usize, usize)> = HashSet::new();
    for e in edges {
        if e.from != e.to && in_comp.contains(&e.from) && in_comp.contains(&e.to) {
            if seen_pair.insert((e.from, e.to)) {
                adj.get_mut(&e.from).unwrap().push(e.to);
                *orig_indeg.get_mut(&e.to).unwrap() += 1;
            }
        }
    }

    // Break cycles starting from root nodes (indegree == 0) first, then remaining nodes.
    let mut state: HashMap<usize, u8> = comp.iter().map(|&u| (u, 0)).collect();
    let mut dag_adj: HashMap<usize, Vec<usize>> = comp.iter().map(|&u| (u, Vec::new())).collect();
    let mut dag_seen: HashSet<(usize, usize)> = HashSet::new();
    for &start in comp {
        if orig_indeg[&start] == 0 && state[&start] == 0 {
            dfs_acyclic(start, &adj, &mut state, &mut dag_adj, &mut dag_seen);
        }
    }
    for &start in comp {
        if state[&start] == 0 {
            dfs_acyclic(start, &adj, &mut state, &mut dag_adj, &mut dag_seen);
        }
    }

    // Longest-path layer assignment via Kahn's algorithm.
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

    // Insert virtual dummy nodes for multi-layer forward edges (between non-subgraph items).
    let real_limit = comp.iter().copied().max().map_or(0, |v| v + 1);
    let mut next_dummy = real_limit;
    let mut dummy_chains: Vec<(usize, Vec<usize>)> = Vec::new();
    let mut preds: HashMap<usize, Vec<usize>> = comp.iter().map(|&u| (u, Vec::new())).collect();
    let mut succs: HashMap<usize, Vec<usize>> = comp.iter().map(|&u| (u, Vec::new())).collect();

    // Map (u, v) -> first non-subgraph orig edge index (if any) to record waypoints.
    let mut pair_orig: HashMap<(usize, usize), Vec<usize>> = HashMap::new();
    for e in edges {
        if !e.crosses_sg && e.from != e.to && in_comp.contains(&e.from) && in_comp.contains(&e.to) {
            pair_orig.entry((e.from, e.to)).or_default().push(e.orig_idx);
        }
    }

    for (&u, tos) in &dag_adj {
        let lu = layer_of[&u];
        for &v in tos {
            let lv = layer_of[&v];
            if lv > lu + 1 && !item_is_sg[u] && !item_is_sg[v] {
                let mut prev = u;
                let mut chain = Vec::with_capacity(lv - lu - 1);
                for l in (lu + 1)..lv {
                    let d = next_dummy;
                    next_dummy += 1;
                    layers[l].push(d);
                    preds.insert(d, vec![prev]);
                    succs.insert(d, Vec::new());
                    succs.get_mut(&prev).unwrap().push(d);
                    chain.push(d);
                    prev = d;
                }
                succs.get_mut(&prev).unwrap().push(v);
                preds.get_mut(&v).unwrap().push(prev);
                if let Some(orig_list) = pair_orig.get(&(u, v)) {
                    for &orig_idx in orig_list {
                        dummy_chains.push((orig_idx, chain.clone()));
                    }
                }
            } else {
                succs.get_mut(&u).unwrap().push(v);
                preds.get_mut(&v).unwrap().push(u);
            }
        }
    }

    // Crossing minimization: 6 sweeps of barycenter ordering.
    for _ in 0..6 {
        for l in 1..layers.len() {
            let prev_pos = positions_in(&layers[l - 1]);
            sort_layer_by_barycenter(&mut layers[l], &preds, &prev_pos);
        }
        for l in (0..layers.len().saturating_sub(1)).rev() {
            let next_pos = positions_in(&layers[l + 1]);
            sort_layer_by_barycenter(&mut layers[l], &succs, &next_pos);
        }
    }

    let is_dummy = |u: usize| u >= real_limit;
    let node_canon = |u: usize| -> (f64, f64) {
        if is_dummy(u) {
            (DUMMY_WIDTH, 0.0)
        } else {
            canon_size(u)
        }
    };
    let pair_gap = |a: usize, b: usize| -> f64 {
        if is_dummy(a) || is_dummy(b) {
            DUMMY_GAP
        } else if item_is_sg[a] || item_is_sg[b] {
            SG_ITEM_GAP
        } else {
            NODE_GAP
        }
    };

    // Dynamic per-layer gap so edge labels (and subgraph transitions) always have clear room.
    let mut layer_gaps = vec![BASE_LAYER_GAP; layers.len().saturating_sub(1)];
    for e in edges {
        if e.from != e.to && in_comp.contains(&e.from) && in_comp.contains(&e.to) {
            let lf = layer_of[&e.from];
            let lt = layer_of[&e.to];
            if lf.abs_diff(lt) == 1 {
                let l = lf.min(lt);
                if e.label_w > 0.0 || e.label_h > 0.0 {
                    let sg_bonus = if e.crosses_sg { 22.0 } else { 0.0 };
                    let needed = if horizontal {
                        e.label_w + 54.0 + sg_bonus
                    } else {
                        e.label_h + 44.0 + sg_bonus
                    };
                    layer_gaps[l] = layer_gaps[l].max(needed);
                } else if e.crosses_sg {
                    layer_gaps[l] = layer_gaps[l].max(56.0);
                }
            }
        }
    }

    let mut layer_widths = Vec::with_capacity(layers.len());
    let mut layer_heights = Vec::with_capacity(layers.len());
    for layer in &layers {
        let mut w = 0.0;
        let mut h = 0.0_f64;
        for (i, &u) in layer.iter().enumerate() {
            let (nw, nh) = node_canon(u);
            if i > 0 {
                w += pair_gap(layer[i - 1], u);
            }
            w += nw;
            h = h.max(nh);
        }
        layer_widths.push(w);
        layer_heights.push(h);
    }
    let max_w = layer_widths.iter().copied().fold(0.0_f64, f64::max);

    let mut cx: HashMap<usize, f64> = HashMap::new();
    let mut py: HashMap<usize, f64> = HashMap::new();
    let mut layer_center_y = Vec::with_capacity(layers.len());
    let mut cur_y = 0.0;
    for (l, layer) in layers.iter().enumerate() {
        let mut cur_x = (max_w - layer_widths[l]) / 2.0;
        let lh = layer_heights[l];
        layer_center_y.push(cur_y + lh / 2.0);
        for (i, &u) in layer.iter().enumerate() {
            if i > 0 {
                cur_x += pair_gap(layer[i - 1], u);
            }
            let (nw, nh) = node_canon(u);
            cx.insert(u, cur_x);
            py.insert(u, cur_y + (lh - nh) / 2.0);
            cur_x += nw;
        }
        cur_y += lh + layer_gaps.get(l).copied().unwrap_or(0.0);
    }
    let total_h = cur_y.max(0.0);

    // Gap-preserving iterative neighbor alignment (keeps layers balanced without overlaps).
    for pass in 0..4 {
        let indices: Vec<usize> = if pass % 2 == 0 {
            (0..layers.len()).collect()
        } else {
            (0..layers.len()).rev().collect()
        };
        for l in indices {
            let layer = &layers[l];
            if layer.is_empty() {
                continue;
            }
            let mut want = Vec::with_capacity(layer.len());
            for &u in layer {
                let (nw, _) = node_canon(u);
                let mut sum = 0.0;
                let mut cnt = 0usize;
                for &nb in preds[&u].iter().chain(succs[&u].iter()) {
                    sum += cx[&nb] + node_canon(nb).0 / 2.0;
                    cnt += 1;
                }
                let desired = if cnt > 0 {
                    sum / cnt as f64 - nw / 2.0
                } else {
                    cx[&u]
                };
                want.push(desired);
            }

            // Pull towards desired positions while strictly preserving order and minimum gaps.
            let mut next_x: Vec<f64> = layer.iter().map(|u| cx[u]).collect();
            for i in 0..layer.len() {
                let target = want[i];
                if i == 0 {
                    next_x[i] = target;
                } else {
                    let min_x = next_x[i - 1] + node_canon(layer[i - 1]).0 + pair_gap(layer[i - 1], layer[i]);
                    next_x[i] = target.max(min_x);
                }
            }
            // Right-to-left compaction so earlier nodes don't drift unnecessarily far left.
            for i in (0..layer.len().saturating_sub(1)).rev() {
                let max_x = next_x[i + 1] - pair_gap(layer[i], layer[i + 1]) - node_canon(layer[i]).0;
                if next_x[i] > max_x {
                    next_x[i] = max_x;
                } else if want[i] > next_x[i] {
                    next_x[i] = want[i].min(max_x);
                }
            }
            for (i, &u) in layer.iter().enumerate() {
                cx.insert(u, next_x[i]);
            }
        }
    }

    let min_x = cx.values().copied().fold(f64::INFINITY, f64::min);
    let mut comp_w = 0.0_f64;
    for (&u, x) in cx.iter_mut() {
        *x -= min_x;
        comp_w = comp_w.max(*x + node_canon(u).0);
    }

    let mut waypoints: HashMap<usize, Vec<(f64, f64)>> = HashMap::new();
    for (orig_idx, chain) in dummy_chains {
        let pts: Vec<(f64, f64)> = chain
            .into_iter()
            .map(|d| (cx[&d] + DUMMY_WIDTH / 2.0, py[&d]))
            .collect();
        waypoints.insert(orig_idx, pts);
    }

    // Keep only real items in returned maps.
    cx.retain(|&u, _| !is_dummy(u));
    py.retain(|&u, _| !is_dummy(u));

    (cx, py, comp_w, total_h, waypoints)
}

fn dfs_acyclic(
    u: usize,
    adj: &HashMap<usize, Vec<usize>>,
    state: &mut HashMap<usize, u8>,
    dag_adj: &mut HashMap<usize, Vec<usize>>,
    dag_seen: &mut HashSet<(usize, usize)>,
) {
    state.insert(u, 1);
    for &v in &adj[&u] {
        match state[&v] {
            0 => {
                if dag_seen.insert((u, v)) {
                    dag_adj.get_mut(&u).unwrap().push(v);
                }
                dfs_acyclic(v, adj, state, dag_adj, dag_seen);
            }
            1 => {
                if dag_seen.insert((v, u)) {
                    dag_adj.get_mut(&v).unwrap().push(u);
                }
            }
            _ => {
                if dag_seen.insert((u, v)) {
                    dag_adj.get_mut(&u).unwrap().push(v);
                }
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

    layer.sort_by(|&a, &b| {
        (bary(a), a)
            .partial_cmp(&(bary(b), b))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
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

fn subgraph_contains_node(graph: &Graph, node_sg: &[Option<usize>], sg_id: usize, node: usize) -> bool {
    let mut cur = node_sg[node];
    let mut guard = 0;
    while let Some(s) = cur {
        if s == sg_id {
            return true;
        }
        cur = graph.subgraphs[s].parent;
        guard += 1;
        if guard > graph.subgraphs.len() + 1 {
            break;
        }
    }
    false
}

#[allow(clippy::too_many_arguments)]
fn route_edges(
    graph: &Graph,
    rects: &[Rect],
    placed_subgraphs: &[PlacedSubgraph],
    node_sg: &[Option<usize>],
    waypoints: &HashMap<usize, Vec<Point>>,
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

    let mut graph_bbox = rects[0];
    for r in &rects[1..] {
        graph_bbox = graph_bbox.union(*r);
    }
    for sg in placed_subgraphs {
        graph_bbox = graph_bbox.union(sg.rect);
    }

    // First pass: classify each edge as self-loop, waypoint spline, direct, or external orthogonal channel.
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

        // If we have clear dummy waypoints for a forward multi-layer edge, verify they don't hit nodes.
        let clear_via_waypoints = !is_back && waypoints.get(&idx).is_some_and(|pts| {
            let mut poly = Vec::with_capacity(pts.len() + 2);
            poly.push(r_from.center());
            poly.extend_from_slice(pts);
            poly.push(r_to.center());
            poly.windows(2).all(|seg| {
                let l = Line::new(seg[0], seg[1]);
                !rects.iter().enumerate().any(|(k, r)| {
                    k != edge.from && k != edge.to && line_intersects_rect(l, r.inflate(4.0, 4.0))
                })
            })
        });

        let line = Line::new(r_from.center(), r_to.center());
        let blocked_by_node = rects.iter().enumerate().any(|(k, r)| {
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
        let blocked_by_unrelated_sg = placed_subgraphs.iter().any(|sg| {
            !subgraph_contains_node(graph, node_sg, sg.id, edge.from)
                && !subgraph_contains_node(graph, node_sg, sg.id, edge.to)
                && line_intersects_rect(line, sg.rect)
        });
        let blocked = !clear_via_waypoints && (blocked_by_node || blocked_by_unrelated_sg);

        let use_channel = blocked || (is_back && !has_partner);
        if use_channel {
            is_channel[idx] = true;
            let side = match (horizontal, is_back) {
                (true, true) => ChannelSide::Bottom,
                (true, false) => ChannelSide::Top,
                (false, true) => ChannelSide::Right,
                (false, false) => {
                    // For blocked vertical forward edges, route on whichever side is closer (tie -> Right).
                    let avg_x = (r_from.center().x + r_to.center().x) / 2.0;
                    if avg_x + 12.0 >= graph_bbox.center().x {
                        ChannelSide::Right
                    } else {
                        ChannelSide::Left
                    }
                }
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
    let mut edge_candidates: Vec<Vec<Point>> = vec![Vec::new(); graph.edges.len()];

    // Obstacles for channel clearance: nodes plus subgraphs that don't enclose BOTH endpoints.
    for req in channel_reqs {
        let edge = &graph.edges[req.edge_idx];
        let r_from = rects[edge.from];
        let r_to = rects[edge.to];
        let s_from = graph.nodes[edge.from].shape;
        let s_to = graph.nodes[edge.to].shape;
        let lbl = edge_labels[req.edge_idx].take();
        let (lbl_w, lbl_h) = lbl
            .as_ref()
            .map_or((0.0, 0.0), |(l, _)| (f64::from(l.width()) + 14.0, f64::from(l.height()) + 8.0));

        let sg_obstacles = placed_subgraphs.iter().filter(|sg| {
            !(subgraph_contains_node(graph, node_sg, sg.id, edge.from)
                && subgraph_contains_node(graph, node_sg, sg.id, edge.to))
        });

        let side_idx = req.side as usize;
        let mut path = BezPath::new();
        let (start, start_dir, end, end_dir, mid_pt);

        match req.side {
            ChannelSide::Bottom => {
                let half_h = if lbl.is_some() { lbl_h / 2.0 } else { 4.0 };
                let mut max_y = rects
                    .iter()
                    .filter(|r| r.x1 >= req.span_lo - 8.0 && r.x0 <= req.span_hi + 8.0)
                    .map(|r| r.y1)
                    .fold(r_from.y1.max(r_to.y1), f64::max);
                for sg in sg_obstacles {
                    if sg.rect.x1 >= req.span_lo - 8.0 && sg.rect.x0 <= req.span_hi + 8.0 {
                        max_y = max_y.max(sg.rect.y1);
                    }
                }
                let mut cy = max_y + LANE_BASE_GAP + half_h;
                for seg in &placed_by_side[side_idx] {
                    if seg.p1 >= req.span_lo - 12.0 && seg.p0 <= req.span_hi + 12.0 {
                        cy = cy.max(seg.coord + seg.half_label + half_h + LANE_STEP_GAP);
                    }
                }
                let sx_off = next_port_offset(edge.from, req.side, r_from.width());
                let ex_off = next_port_offset(edge.to, req.side, r_to.width());
                let sx = r_from.center().x + sx_off;
                let ex = r_to.center().x + ex_off;
                start = intersect_shape_from(r_from, s_from, Point::new(sx, r_from.center().y), Point::new(sx, cy));
                end = intersect_shape_from(r_to, s_to, Point::new(ex, r_to.center().y), Point::new(ex, cy));
                start_dir = Vec2::new(0.0, 1.0);
                end_dir = Vec2::new(0.0, -1.0);
                let p_start = start + start_dir * trim_len(edge.start_arrow);
                let p_end = end - end_dir * trim_len(edge.end_arrow);
                let rad = 14.0_f64
                    .min((cy - p_start.y).abs() * 0.45)
                    .min((cy - p_end.y).abs() * 0.45)
                    .min((p_end.x - p_start.x).abs() * 0.45);
                let dir_x = if p_end.x >= p_start.x { 1.0 } else { -1.0 };
                path.move_to(p_start);
                if (p_end.x - p_start.x).abs() < 2.0 || rad < 1.0 {
                    path.line_to((p_start.x, cy));
                    path.line_to((p_end.x, cy));
                    path.line_to(p_end);
                } else {
                    path.line_to((p_start.x, cy - rad));
                    path.quad_to((p_start.x, cy), (p_start.x + dir_x * rad, cy));
                    path.line_to((p_end.x - dir_x * rad, cy));
                    path.quad_to((p_end.x, cy), (p_end.x, cy - rad));
                    path.line_to(p_end);
                }
                mid_pt = Point::new((start.x + end.x) / 2.0, cy);
                edge_candidates[req.edge_idx] = vec![
                    mid_pt,
                    Point::new(mid_pt.x - 36.0, cy),
                    Point::new(mid_pt.x + 36.0, cy),
                ];
                placed_by_side[side_idx].push(PlacedSegment {
                    p0: req.span_lo.min(start.x).min(end.x),
                    p1: req.span_hi.max(start.x).max(end.x),
                    coord: cy,
                    half_label: half_h,
                });
            }
            ChannelSide::Top => {
                let half_h = if lbl.is_some() { lbl_h / 2.0 } else { 4.0 };
                let mut min_y = rects
                    .iter()
                    .filter(|r| r.x1 >= req.span_lo - 8.0 && r.x0 <= req.span_hi + 8.0)
                    .map(|r| r.y0)
                    .fold(r_from.y0.min(r_to.y0), f64::min);
                for sg in sg_obstacles {
                    if sg.rect.x1 >= req.span_lo - 8.0 && sg.rect.x0 <= req.span_hi + 8.0 {
                        min_y = min_y.min(sg.rect.y0);
                    }
                }
                let mut cy = min_y - LANE_BASE_GAP - half_h;
                for seg in &placed_by_side[side_idx] {
                    if seg.p1 >= req.span_lo - 12.0 && seg.p0 <= req.span_hi + 12.0 {
                        cy = cy.min(seg.coord - seg.half_label - half_h - LANE_STEP_GAP);
                    }
                }
                let sx_off = next_port_offset(edge.from, req.side, r_from.width());
                let ex_off = next_port_offset(edge.to, req.side, r_to.width());
                let sx = r_from.center().x + sx_off;
                let ex = r_to.center().x + ex_off;
                start = intersect_shape_from(r_from, s_from, Point::new(sx, r_from.center().y), Point::new(sx, cy));
                end = intersect_shape_from(r_to, s_to, Point::new(ex, r_to.center().y), Point::new(ex, cy));
                start_dir = Vec2::new(0.0, -1.0);
                end_dir = Vec2::new(0.0, 1.0);
                let p_start = start + start_dir * trim_len(edge.start_arrow);
                let p_end = end - end_dir * trim_len(edge.end_arrow);
                let rad = 14.0_f64
                    .min((p_start.y - cy).abs() * 0.45)
                    .min((p_end.y - cy).abs() * 0.45)
                    .min((p_end.x - p_start.x).abs() * 0.45);
                let dir_x = if p_end.x >= p_start.x { 1.0 } else { -1.0 };
                path.move_to(p_start);
                if (p_end.x - p_start.x).abs() < 2.0 || rad < 1.0 {
                    path.line_to((p_start.x, cy));
                    path.line_to((p_end.x, cy));
                    path.line_to(p_end);
                } else {
                    path.line_to((p_start.x, cy + rad));
                    path.quad_to((p_start.x, cy), (p_start.x + dir_x * rad, cy));
                    path.line_to((p_end.x - dir_x * rad, cy));
                    path.quad_to((p_end.x, cy), (p_end.x, cy + rad));
                    path.line_to(p_end);
                }
                mid_pt = Point::new((start.x + end.x) / 2.0, cy);
                edge_candidates[req.edge_idx] = vec![
                    mid_pt,
                    Point::new(mid_pt.x - 36.0, cy),
                    Point::new(mid_pt.x + 36.0, cy),
                ];
                placed_by_side[side_idx].push(PlacedSegment {
                    p0: req.span_lo.min(start.x).min(end.x),
                    p1: req.span_hi.max(start.x).max(end.x),
                    coord: cy,
                    half_label: half_h,
                });
            }
            ChannelSide::Right => {
                let half_w = if lbl.is_some() { lbl_w / 2.0 } else { 4.0 };
                let mut max_x = rects
                    .iter()
                    .filter(|r| r.y1 >= req.span_lo - 8.0 && r.y0 <= req.span_hi + 8.0)
                    .map(|r| r.x1)
                    .fold(r_from.x1.max(r_to.x1), f64::max);
                for sg in sg_obstacles {
                    if sg.rect.y1 >= req.span_lo - 8.0 && sg.rect.y0 <= req.span_hi + 8.0 {
                        max_x = max_x.max(sg.rect.x1);
                    }
                }
                let mut cx = max_x + LANE_BASE_GAP + half_w;
                for seg in &placed_by_side[side_idx] {
                    if seg.p1 >= req.span_lo - 12.0 && seg.p0 <= req.span_hi + 12.0 {
                        cx = cx.max(seg.coord + seg.half_label + half_w + LANE_STEP_GAP);
                    }
                }
                let sy_off = next_port_offset(edge.from, req.side, r_from.height());
                let ey_off = next_port_offset(edge.to, req.side, r_to.height());
                let sy = r_from.center().y + sy_off;
                let ey = r_to.center().y + ey_off;
                start = intersect_shape_from(r_from, s_from, Point::new(r_from.center().x, sy), Point::new(cx, sy));
                end = intersect_shape_from(r_to, s_to, Point::new(r_to.center().x, ey), Point::new(cx, ey));
                start_dir = Vec2::new(1.0, 0.0);
                end_dir = Vec2::new(-1.0, 0.0);
                let p_start = start + start_dir * trim_len(edge.start_arrow);
                let p_end = end - end_dir * trim_len(edge.end_arrow);
                let rad = 14.0_f64
                    .min((cx - p_start.x).abs() * 0.45)
                    .min((cx - p_end.x).abs() * 0.45)
                    .min((p_end.y - p_start.y).abs() * 0.45);
                let dir_y = if p_end.y >= p_start.y { 1.0 } else { -1.0 };
                path.move_to(p_start);
                if (p_end.y - p_start.y).abs() < 2.0 || rad < 1.0 {
                    path.line_to((cx, p_start.y));
                    path.line_to((cx, p_end.y));
                    path.line_to(p_end);
                } else {
                    path.line_to((cx - rad, p_start.y));
                    path.quad_to((cx, p_start.y), (cx, p_start.y + dir_y * rad));
                    path.line_to((cx, p_end.y - dir_y * rad));
                    path.quad_to((cx, p_end.y), (cx - rad, p_end.y));
                    path.line_to(p_end);
                }
                mid_pt = Point::new(cx, (start.y + end.y) / 2.0);
                edge_candidates[req.edge_idx] = vec![
                    mid_pt,
                    Point::new(cx, mid_pt.y - 36.0),
                    Point::new(cx, mid_pt.y + 36.0),
                ];
                placed_by_side[side_idx].push(PlacedSegment {
                    p0: req.span_lo.min(start.y).min(end.y),
                    p1: req.span_hi.max(start.y).max(end.y),
                    coord: cx,
                    half_label: half_w,
                });
            }
            ChannelSide::Left => {
                let half_w = if lbl.is_some() { lbl_w / 2.0 } else { 4.0 };
                let mut min_x = rects
                    .iter()
                    .filter(|r| r.y1 >= req.span_lo - 8.0 && r.y0 <= req.span_hi + 8.0)
                    .map(|r| r.x0)
                    .fold(r_from.x0.min(r_to.x0), f64::min);
                for sg in sg_obstacles {
                    if sg.rect.y1 >= req.span_lo - 8.0 && sg.rect.y0 <= req.span_hi + 8.0 {
                        min_x = min_x.min(sg.rect.x0);
                    }
                }
                let mut cx = min_x - LANE_BASE_GAP - half_w;
                for seg in &placed_by_side[side_idx] {
                    if seg.p1 >= req.span_lo - 12.0 && seg.p0 <= req.span_hi + 12.0 {
                        cx = cx.min(seg.coord - seg.half_label - half_w - LANE_STEP_GAP);
                    }
                }
                let sy_off = next_port_offset(edge.from, req.side, r_from.height());
                let ey_off = next_port_offset(edge.to, req.side, r_to.height());
                let sy = r_from.center().y + sy_off;
                let ey = r_to.center().y + ey_off;
                start = intersect_shape_from(r_from, s_from, Point::new(r_from.center().x, sy), Point::new(cx, sy));
                end = intersect_shape_from(r_to, s_to, Point::new(r_to.center().x, ey), Point::new(cx, ey));
                start_dir = Vec2::new(-1.0, 0.0);
                end_dir = Vec2::new(1.0, 0.0);
                let p_start = start + start_dir * trim_len(edge.start_arrow);
                let p_end = end - end_dir * trim_len(edge.end_arrow);
                let rad = 14.0_f64
                    .min((p_start.x - cx).abs() * 0.45)
                    .min((p_end.x - cx).abs() * 0.45)
                    .min((p_end.y - p_start.y).abs() * 0.45);
                let dir_y = if p_end.y >= p_start.y { 1.0 } else { -1.0 };
                path.move_to(p_start);
                if (p_end.y - p_start.y).abs() < 2.0 || rad < 1.0 {
                    path.line_to((cx, p_start.y));
                    path.line_to((cx, p_end.y));
                    path.line_to(p_end);
                } else {
                    path.line_to((cx + rad, p_start.y));
                    path.quad_to((cx, p_start.y), (cx, p_start.y + dir_y * rad));
                    path.line_to((cx, p_end.y - dir_y * rad));
                    path.quad_to((cx, p_end.y), (cx + rad, p_end.y));
                    path.line_to(p_end);
                }
                mid_pt = Point::new(cx, (start.y + end.y) / 2.0);
                edge_candidates[req.edge_idx] = vec![
                    mid_pt,
                    Point::new(cx, mid_pt.y - 36.0),
                    Point::new(cx, mid_pt.y + 36.0),
                ];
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

    // Precompute sorted face ports for direct edges so multiple edges exiting/entering a node fan cleanly.
    let mut direct_pair_counts: HashMap<(usize, usize), usize> = HashMap::new();
    let mut out_face_groups: HashMap<(usize, i8), Vec<(usize, f64)>> = HashMap::new();
    let mut in_face_groups: HashMap<(usize, i8), Vec<(usize, f64)>> = HashMap::new();

    for (idx, e) in graph.edges.iter().enumerate() {
        if !is_channel[idx] && e.from != e.to {
            let key = (e.from.min(e.to), e.from.max(e.to));
            *direct_pair_counts.entry(key).or_insert(0) += 1;
            let cf = rects[e.from].center();
            let ct = rects[e.to].center();
            let (face_out, face_in, sort_out, sort_in) = if horizontal {
                let s = if ct.x >= cf.x { 1 } else { -1 };
                (s, -s, ct.y, cf.y)
            } else {
                let s = if ct.y >= cf.y { 1 } else { -1 };
                (s, -s, ct.x, cf.x)
            };
            out_face_groups.entry((e.from, face_out)).or_default().push((idx, sort_out));
            in_face_groups.entry((e.to, face_in)).or_default().push((idx, sort_in));
        }
    }
    for group in out_face_groups.values_mut().chain(in_face_groups.values_mut()) {
        group.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal).then_with(|| a.0.cmp(&b.0)));
    }

    let face_offset = |groups: &HashMap<(usize, i8), Vec<(usize, f64)>>, node: usize, face: i8, edge_idx: usize, span: f64| -> f64 {
        let Some(list) = groups.get(&(node, face)) else { return 0.0 };
        let total = list.len();
        if total <= 1 {
            return 0.0;
        }
        let rank = list.iter().position(|&(i, _)| i == edge_idx).unwrap_or(0);
        let max_spread = (span * 0.44).min(64.0);
        let step = (max_spread / (total - 1) as f64).min(18.0);
        (rank as f64 - (total as f64 - 1.0) / 2.0) * step
    };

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

        // Multi-layer forward edge with clear dummy waypoints: smooth polyline/spline through waypoints.
        if total == 1 && let Some(wps) = waypoints.get(&idx).filter(|w| !w.is_empty()) {
            let start = intersect_shape_from(r_from, s_from, c_from, wps[0]);
            let end = intersect_shape_from(r_to, s_to, c_to, *wps.last().unwrap());
            let mut pts = Vec::with_capacity(wps.len() + 2);
            pts.push(start);
            pts.extend_from_slice(wps);
            pts.push(end);

            let start_dir = normalize_or(pts[1] - pts[0], Vec2::new(0.0, 1.0));
            let end_dir = normalize_or(pts[pts.len() - 1] - pts[pts.len() - 2], Vec2::new(0.0, 1.0));
            let mut draw_pts = pts.clone();
            let last_i = draw_pts.len() - 1;
            draw_pts[0] += start_dir * trim_len(edge.start_arrow);
            draw_pts[last_i] -= end_dir * trim_len(edge.end_arrow);

            let path = smooth_polyline(&draw_pts, 16.0);
            let mid_pt = pts[pts.len() / 2];
            edge_candidates[idx] = pts
                .windows(2)
                .map(|w| w[0].lerp(w[1], 0.5))
                .collect();
            let lbl = edge_labels[idx].take();
            let label = make_pill(lbl, mid_pt);
            let (start_label, end_label) = make_card_labels(edge, start, start_dir, end, end_dir, make);
            placed_slots[idx] = Some(PlacedEdge {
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
            continue;
        }

        // Parallel edges between the same pair: bowed quadratic curves with clear separation.
        if total > 1 {
            let dir = normalize_or(delta, Vec2::new(1.0, 0.0));
            let canon_dir = if edge.from < edge.to { dir } else { -dir };
            let perp = Vec2::new(-canon_dir.y, canon_dir.x);
            let max_cross = if horizontal {
                r_from.height().min(r_to.height()) * 0.34
            } else {
                r_from.width().min(r_to.width()) * 0.34
            };
            let track_offset = ((rank as f64 - (total as f64 - 1.0) / 2.0) * 20.0).clamp(-max_cross, max_cross);
            let shift_vec = perp * track_offset;
            let bow = (rank as f64 - (total as f64 - 1.0) / 2.0) * 14.0;
            let start = intersect_shape_from(r_from, s_from, c_from + shift_vec, c_to + shift_vec);
            let end = intersect_shape_from(r_to, s_to, c_to + shift_vec, c_from + shift_vec);
            let ctrl = start.lerp(end, 0.5) + perp * bow;
            let quad = QuadBez::new(start, ctrl, end);
            let start_dir = normalize_or(quad.deriv().eval(0.0).to_vec2(), dir);
            let end_dir = normalize_or(quad.deriv().eval(1.0).to_vec2(), dir);
            let p_start = start + start_dir * trim_len(edge.start_arrow);
            let p_end = end - end_dir * trim_len(edge.end_arrow);
            let mut path = BezPath::new();
            path.move_to(p_start);
            path.quad_to(ctrl, p_end);
            let mid_pt = quad.eval(0.5);
            edge_candidates[idx] = [0.50, 0.36, 0.64, 0.28, 0.72]
                .into_iter()
                .map(|t| quad.eval(t))
                .collect();
            let lbl = edge_labels[idx].take();
            let label = make_pill(lbl, mid_pt);
            let (start_label, end_label) = make_card_labels(edge, start, start_dir, end, end_dir, make);
            placed_slots[idx] = Some(PlacedEdge {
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
            continue;
        }

        // Single direct edge: smooth cubic Bézier exiting/entering primary faces with sorted ports.
        let use_vertical_curve = !horizontal && delta.y.abs() > 16.0;
        let use_horizontal_curve = horizontal && delta.x.abs() > 16.0;

        if use_vertical_curve {
            let sign = if delta.y >= 0.0 { 1.0 } else { -1.0 };
            let face_out = sign as i8;
            let face_in = -face_out;
            let sx_off = if matches!(s_from, NodeShape::Diamond | NodeShape::Circle | NodeShape::DoubleCircle) {
                0.0
            } else {
                face_offset(&out_face_groups, edge.from, face_out, idx, r_from.width())
            };
            let ex_off = if matches!(s_to, NodeShape::Diamond | NodeShape::Circle | NodeShape::DoubleCircle) {
                0.0
            } else {
                face_offset(&in_face_groups, edge.to, face_in, idx, r_to.width())
            };
            let sx = c_from.x + sx_off;
            let ex = c_to.x + ex_off;
            let start = intersect_shape_from(r_from, s_from, Point::new(sx, c_from.y), Point::new(sx, c_from.y + sign * 100.0));
            let end = intersect_shape_from(r_to, s_to, Point::new(ex, c_to.y), Point::new(ex, c_to.y - sign * 100.0));
            let mid_y = (start.y + end.y) * 0.5;
            let c1 = Point::new(start.x, mid_y);
            let c2 = Point::new(end.x, mid_y);
            let cubic = CubicBez::new(start, c1, c2, end);
            let start_dir = Vec2::new(0.0, sign);
            let end_dir = Vec2::new(0.0, sign);
            let p_start = start + start_dir * trim_len(edge.start_arrow);
            let p_end = end - end_dir * trim_len(edge.end_arrow);
            let mut path = BezPath::new();
            path.move_to(p_start);
            path.curve_to(c1, c2, p_end);
            let mid_pt = cubic.eval(0.5);
            edge_candidates[idx] = [0.50, 0.34, 0.66, 0.25, 0.75, 0.18, 0.82]
                .into_iter()
                .map(|t| cubic.eval(t))
                .collect();
            let lbl = edge_labels[idx].take();
            let label = make_pill(lbl, mid_pt);
            let (start_label, end_label) = make_card_labels(edge, start, start_dir, end, end_dir, make);
            placed_slots[idx] = Some(PlacedEdge {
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
        } else if use_horizontal_curve {
            let sign = if delta.x >= 0.0 { 1.0 } else { -1.0 };
            let face_out = sign as i8;
            let face_in = -face_out;
            let sy_off = if matches!(s_from, NodeShape::Diamond | NodeShape::Circle | NodeShape::DoubleCircle) {
                0.0
            } else {
                face_offset(&out_face_groups, edge.from, face_out, idx, r_from.height())
            };
            let ey_off = if matches!(s_to, NodeShape::Diamond | NodeShape::Circle | NodeShape::DoubleCircle) {
                0.0
            } else {
                face_offset(&in_face_groups, edge.to, face_in, idx, r_to.height())
            };
            let sy = c_from.y + sy_off;
            let ey = c_to.y + ey_off;
            let start = intersect_shape_from(r_from, s_from, Point::new(c_from.x, sy), Point::new(c_from.x + sign * 100.0, sy));
            let end = intersect_shape_from(r_to, s_to, Point::new(c_to.x, ey), Point::new(c_to.x - sign * 100.0, ey));
            let mid_x = (start.x + end.x) * 0.5;
            let c1 = Point::new(mid_x, start.y);
            let c2 = Point::new(mid_x, end.y);
            let cubic = CubicBez::new(start, c1, c2, end);
            let start_dir = Vec2::new(sign, 0.0);
            let end_dir = Vec2::new(sign, 0.0);
            let p_start = start + start_dir * trim_len(edge.start_arrow);
            let p_end = end - end_dir * trim_len(edge.end_arrow);
            let mut path = BezPath::new();
            path.move_to(p_start);
            path.curve_to(c1, c2, p_end);
            let mid_pt = cubic.eval(0.5);
            edge_candidates[idx] = [0.50, 0.34, 0.66, 0.25, 0.75]
                .into_iter()
                .map(|t| cubic.eval(t))
                .collect();
            let lbl = edge_labels[idx].take();
            let label = make_pill(lbl, mid_pt);
            let (start_label, end_label) = make_card_labels(edge, start, start_dir, end, end_dir, make);
            placed_slots[idx] = Some(PlacedEdge {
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
        } else {
            let start = intersect_shape_from(r_from, s_from, c_from, c_to);
            let end = intersect_shape_from(r_to, s_to, c_to, c_from);
            let edge_dir = normalize_or(end - start, Vec2::new(1.0, 0.0));
            let p_start = start + edge_dir * trim_len(edge.start_arrow);
            let p_end = end - edge_dir * trim_len(edge.end_arrow);
            let mut path = BezPath::new();
            path.move_to(p_start);
            path.line_to(p_end);
            let mid_pt = start.lerp(end, 0.5);
            edge_candidates[idx] = [0.50, 0.35, 0.65]
                .into_iter()
                .map(|t| start.lerp(end, t))
                .collect();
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
    }

    // Resolve edge label pill collisions against nodes, subgraph headers/borders, and other pills.
    let node_obstacles: Vec<Rect> = rects.iter().map(|r| r.inflate(3.0, 3.0)).collect();
    let sg_title_obstacles: Vec<Rect> = placed_subgraphs
        .iter()
        .map(|sg| {
            let tw = f64::from(sg.title_layout.width());
            let th = f64::from(sg.title_layout.height());
            Rect::new(sg.rect.x0 + 8.0, sg.rect.y0 + 4.0, sg.rect.x0 + 18.0 + tw, sg.rect.y0 + 12.0 + th)
                .inflate(3.0, 3.0)
        })
        .collect();
    let sg_top_borders: Vec<Rect> = placed_subgraphs
        .iter()
        .map(|sg| Rect::new(sg.rect.x0, sg.rect.y0 - 4.0, sg.rect.x1, sg.rect.y0 + 26.0))
        .collect();

    let mut placed_pills: Vec<Rect> = Vec::new();
    for (idx, slot) in placed_slots.iter_mut().enumerate() {
        let Some(pe) = slot.as_mut() else { continue };
        let Some((layout, _, pill, pos)) = pe.label.as_mut() else { continue };
        let lw = f64::from(layout.width());
        let lh = f64::from(layout.height());
        let candidates = &edge_candidates[idx];
        if !candidates.is_empty() {
            let mut best_pt = candidates[0];
            let mut best_cost = f64::INFINITY;
            for (ci, &pt) in candidates.iter().enumerate() {
                let cand = Rect::new(
                    pt.x - lw / 2.0 - 7.0,
                    pt.y - lh / 2.0 - 3.5,
                    pt.x + lw / 2.0 + 7.0,
                    pt.y + lh / 2.0 + 3.5,
                );
                let mut cost = ci as f64 * 0.5;
                for obs in &node_obstacles {
                    cost += overlap_area(cand, *obs) * 100.0;
                }
                for obs in &placed_pills {
                    cost += overlap_area(cand, obs.inflate(3.0, 3.0)) * 60.0;
                }
                for obs in &sg_title_obstacles {
                    cost += overlap_area(cand, *obs) * 45.0;
                }
                for obs in &sg_top_borders {
                    cost += overlap_area(cand, *obs) * 4.0;
                }
                if cost < best_cost {
                    best_cost = cost;
                    best_pt = pt;
                    if cost < 1.0 {
                        break;
                    }
                }
            }
            *pill = Rect::new(
                best_pt.x - lw / 2.0 - 7.0,
                best_pt.y - lh / 2.0 - 3.5,
                best_pt.x + lw / 2.0 + 7.0,
                best_pt.y + lh / 2.0 + 3.5,
            );
            *pos = Point::new(best_pt.x - lw / 2.0, best_pt.y - lh / 2.0);
        }
        placed_pills.push(*pill);
    }

    placed_slots.into_iter().flatten().collect()
}

fn overlap_area(a: Rect, b: Rect) -> f64 {
    let i = a.intersect(b);
    if i.x1 > i.x0 && i.y1 > i.y0 {
        i.width() * i.height()
    } else {
        0.0
    }
}

fn trim_len(kind: ArrowKind) -> f64 {
    match kind {
        ArrowKind::Normal => 7.5,
        ArrowKind::HollowTriangle => 10.5,
        ArrowKind::FilledDiamond | ArrowKind::HollowDiamond => 12.5,
        ArrowKind::Circle => 8.5,
        ArrowKind::None
        | ArrowKind::Cross
        | ArrowKind::CrowOne
        | ArrowKind::CrowZeroOne
        | ArrowKind::CrowOneMany
        | ArrowKind::CrowZeroMany => 0.0,
    }
}

fn normalize_or(v: Vec2, fallback: Vec2) -> Vec2 {
    let h = v.hypot();
    if h > 1e-6 { v / h } else { fallback }
}

fn smooth_polyline(pts: &[Point], max_rad: f64) -> BezPath {
    let mut path = BezPath::new();
    if pts.is_empty() {
        return path;
    }
    path.move_to(pts[0]);
    if pts.len() == 2 {
        path.line_to(pts[1]);
        return path;
    }
    for i in 1..pts.len() - 1 {
        let prev = pts[i - 1];
        let curr = pts[i];
        let next = pts[i + 1];
        let v1 = curr - prev;
        let v2 = next - curr;
        let l1 = v1.hypot();
        let l2 = v2.hypot();
        let rad = max_rad.min(l1 * 0.4).min(l2 * 0.4);
        if rad < 1.0 {
            path.line_to(curr);
        } else {
            let p_before = curr - (v1 / l1) * rad;
            let p_after = curr + (v2 / l2) * rad;
            path.line_to(p_before);
            path.quad_to(curr, p_after);
        }
    }
    path.line_to(*pts.last().unwrap());
    path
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
    let end_dir = Vec2::new(-1.0, 0.0);
    let start_dir = Vec2::new(1.0, 0.0);
    path.move_to(start + start_dir * trim_len(edge.start_arrow));
    path.curve_to(c1, c2, end - end_dir * trim_len(edge.end_arrow));
    let cubic = CubicBez::new(start, c1, c2, end);
    let mid = cubic.eval(0.5);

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
