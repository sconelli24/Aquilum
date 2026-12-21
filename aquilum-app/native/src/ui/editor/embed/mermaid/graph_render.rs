use masonry::kurbo::{Affine, BezPath, Circle, Ellipse, Line, Point, Shape, Stroke, Vec2};

use super::fit_card;
use super::graph_layout::{PlacedGraph, PlacedNode, shape_polygon};
use super::model::{ArrowKind, Graph, LineStyle, NodeShape};
use crate::ui::editor::embed::drawing::{Drawing, Item, Paint, Tone};

const TOL: f64 = 0.1;

pub(super) fn render(graph: &Graph, placed: PlacedGraph, available: f64) -> Drawing {
    let min_h = if graph.edges.is_empty() { 80.0 } else { 150.0 };
    let (scale, card_w, card_h, dx, dy) = fit_card(available, placed.size.width, placed.size.height, min_h);
    let shift = Vec2::new(dx, dy);
    let aff = Affine::translate(shift);

    let mut items = Vec::new();

    // 1. Subgraph containers (outermost first; nested subgraphs use distinct accent-tinted dashed frames)
    for sg in &placed.subgraphs {
        let rect = sg.rect + shift;
        let nested = sg.depth % 2 == 1;
        let radius = if sg.depth == 0 { 10.0 } else { 8.0 };
        let path = rect.to_rounded_rect(radius).to_path(TOL);
        let (fill_tone, stroke_tone, stroke) = if nested {
            (
                Tone::SubgraphNestedBg,
                Tone::SubgraphNestedStroke,
                Stroke::new(1.5).with_dashes(0.0, [6.0, 4.0]),
            )
        } else if sg.depth == 0 {
            (Tone::SubgraphBg, Tone::SubgraphStroke, Stroke::new(1.5))
        } else {
            (
                Tone::SubgraphBg,
                Tone::SubgraphStroke,
                Stroke::new(1.4).with_dashes(0.0, [6.0, 4.0]),
            )
        };
        items.push(Item::Shape {
            path,
            fill: Some(Paint::Tone(fill_tone)),
            stroke: Some((Paint::Tone(stroke_tone), stroke)),
        });
    }

    // 2. Edge strokes (drawn behind nodes and subgraph title pills)
    for edge in &placed.edges {
        if edge.style == LineStyle::Invisible {
            continue;
        }
        let mut path = edge.path.clone();
        path.apply_affine(aff);
        let stroke = match edge.style {
            LineStyle::Solid => Stroke::new(1.8),
            LineStyle::Dotted => Stroke::new(1.8).with_dashes(0.0, [5.0, 4.0]),
            LineStyle::Thick => Stroke::new(3.0),
            LineStyle::Invisible => unreachable!(),
        };
        items.push(Item::Shape {
            path,
            fill: None,
            stroke: Some((Paint::Tone(Tone::Edge), stroke)),
        });
    }

    // 2.5. Subgraph titles (drawn above edges so crossing connectors never strike through labels)
    for sg in &placed.subgraphs {
        let rect = sg.rect + shift;
        let title_pos = Point::new(rect.x0 + 12.0, rect.y0 + 8.0);
        let tw = f64::from(sg.title_layout.width());
        let th = f64::from(sg.title_layout.height());
        let badge = masonry::kurbo::Rect::new(
            title_pos.x - 4.0,
            title_pos.y - 2.0,
            title_pos.x + tw + 4.0,
            title_pos.y + th + 2.0,
        )
        .to_rounded_rect(4.0)
        .to_path(TOL);
        items.push(Item::Shape {
            path: badge,
            fill: Some(Paint::Tone(Tone::EdgeLabelBg)),
            stroke: None,
        });
        items.push(Item::Text(title_pos, sg.title_layout.clone(), sg.title.clone()));
    }

    // 3. Nodes
    for pnode in &placed.nodes {
        draw_node(&mut items, &graph.nodes[pnode.id], pnode, shift);
    }

    // 4. Arrowheads & markers (drawn on top of node borders so tips are never clipped)
    for edge in &placed.edges {
        if edge.style == LineStyle::Invisible {
            continue;
        }
        draw_marker(&mut items, edge.end + shift, edge.end_dir, edge.end_arrow);
        draw_marker(&mut items, edge.start + shift, -edge.start_dir, edge.start_arrow);
    }

    // 5. Edge label pills & text (always on top for maximum legibility)
    for edge in &placed.edges {
        if edge.style == LineStyle::Invisible {
            continue;
        }
        if let Some((layout, text, pill, pos)) = &edge.label {
            let pill_rect = (*pill + shift).to_rounded_rect(5.0).to_path(TOL);
            items.push(Item::Shape {
                path: pill_rect,
                fill: Some(Paint::Tone(Tone::EdgeLabelBg)),
                stroke: Some((Paint::Tone(Tone::Divider), Stroke::new(1.0))),
            });
            items.push(Item::Text(*pos + shift, layout.clone(), text.clone()));
        }
        if let Some((layout, text, pos)) = &edge.start_label {
            items.push(Item::Text(*pos + shift, layout.clone(), text.clone()));
        }
        if let Some((layout, text, pos)) = &edge.end_label {
            items.push(Item::Text(*pos + shift, layout.clone(), text.clone()));
        }
    }

    let mut drawing = Drawing::card(available.max(1.0), card_h, items);
    drawing.width = card_w;
    drawing.scale = scale;
    drawing
}

fn draw_node(items: &mut Vec<Item>, node: &super::model::Node, pnode: &PlacedNode, shift: Vec2) {
    let rect = pnode.rect + shift;
    let fill = node.style.fill.map(Paint::Color).unwrap_or(Paint::Tone(Tone::NodeBg));
    let stroke_paint = node.style.stroke.map(Paint::Color).unwrap_or(Paint::Tone(Tone::NodeStroke));
    let stroke_w = node.style.stroke_width.unwrap_or(1.6);
    let mut stroke = Stroke::new(stroke_w);
    if node.style.dashed {
        stroke = stroke.with_dashes(0.0, [5.0, 4.0]);
    }

    match node.shape {
        NodeShape::StartDot => {
            let r = rect.width().min(rect.height()) / 2.0;
            let path = Circle::new(rect.center(), r).to_path(TOL);
            items.push(Item::Shape {
                path,
                fill: Some(Paint::Tone(Tone::Edge)),
                stroke: None,
            });
            return;
        }
        NodeShape::EndDot => {
            let r = rect.width().min(rect.height()) / 2.0;
            let outer = Circle::new(rect.center(), r).to_path(TOL);
            items.push(Item::Shape {
                path: outer,
                fill: Some(Paint::Tone(Tone::NodeBg)),
                stroke: Some((Paint::Tone(Tone::Edge), Stroke::new(1.8))),
            });
            let inner = Circle::new(rect.center(), (r - 4.5).max(3.0)).to_path(TOL);
            items.push(Item::Shape {
                path: inner,
                fill: Some(Paint::Tone(Tone::Edge)),
                stroke: None,
            });
            return;
        }
        NodeShape::Circle => {
            let r = rect.width().min(rect.height()) / 2.0;
            let path = Circle::new(rect.center(), r).to_path(TOL);
            items.push(Item::Shape {
                path,
                fill: Some(fill),
                stroke: Some((stroke_paint, stroke)),
            });
        }
        NodeShape::DoubleCircle => {
            let r = rect.width().min(rect.height()) / 2.0;
            items.push(Item::Shape {
                path: Circle::new(rect.center(), r).to_path(TOL),
                fill: Some(fill),
                stroke: Some((stroke_paint, stroke.clone())),
            });
            items.push(Item::Shape {
                path: Circle::new(rect.center(), (r - 5.0).max(4.0)).to_path(TOL),
                fill: None,
                stroke: Some((stroke_paint, stroke)),
            });
        }
        NodeShape::Rounded => {
            items.push(Item::Shape {
                path: rect.to_rounded_rect(8.0).to_path(TOL),
                fill: Some(fill),
                stroke: Some((stroke_paint, stroke)),
            });
        }
        NodeShape::Stadium => {
            let r = rect.height() / 2.0;
            items.push(Item::Shape {
                path: rect.to_rounded_rect(r).to_path(TOL),
                fill: Some(fill),
                stroke: Some((stroke_paint, stroke)),
            });
        }
        NodeShape::Subroutine => {
            items.push(Item::Shape {
                path: rect.to_rounded_rect(4.0).to_path(TOL),
                fill: Some(fill),
                stroke: Some((stroke_paint, stroke.clone())),
            });
            let mut bars = BezPath::new();
            bars.move_to((rect.x0 + 8.0, rect.y0));
            bars.line_to((rect.x0 + 8.0, rect.y1));
            bars.move_to((rect.x1 - 8.0, rect.y0));
            bars.line_to((rect.x1 - 8.0, rect.y1));
            items.push(Item::Shape {
                path: bars,
                fill: None,
                stroke: Some((stroke_paint, stroke)),
            });
        }
        NodeShape::Cylinder => {
            let rx = rect.width() / 2.0;
            let ry = 7.0;
            let top_y = rect.y0 + ry;
            let bot_y = rect.y1 - ry;
            // Body path
            let mut body = BezPath::new();
            body.move_to((rect.x0, top_y));
            body.line_to((rect.x0, bot_y));
            let bottom_arc = Ellipse::new((rect.center().x, bot_y), (rx, ry), 0.0);
            // Approximate bottom half arc with curve_to
            let k = 0.5522847498;
            body.curve_to(
                (rect.x0, bot_y + ry * k),
                (rect.center().x - rx * k, rect.y1),
                (rect.center().x, rect.y1),
            );
            body.curve_to(
                (rect.center().x + rx * k, rect.y1),
                (rect.x1, bot_y + ry * k),
                (rect.x1, bot_y),
            );
            body.line_to((rect.x1, top_y));
            body.curve_to(
                (rect.x1, top_y - ry * k),
                (rect.center().x + rx * k, rect.y0),
                (rect.center().x, rect.y0),
            );
            body.curve_to(
                (rect.center().x - rx * k, rect.y0),
                (rect.x0, top_y - ry * k),
                (rect.x0, top_y),
            );
            body.close_path();
            items.push(Item::Shape {
                path: body,
                fill: Some(fill),
                stroke: Some((stroke_paint, stroke.clone())),
            });
            let _ = bottom_arc;
            // Top cap inner curve
            let mut cap = BezPath::new();
            cap.move_to((rect.x0, top_y));
            cap.curve_to(
                (rect.x0, top_y + ry * k),
                (rect.center().x - rx * k, top_y + ry),
                (rect.center().x, top_y + ry),
            );
            cap.curve_to(
                (rect.center().x + rx * k, top_y + ry),
                (rect.x1, top_y + ry * k),
                (rect.x1, top_y),
            );
            items.push(Item::Shape {
                path: cap,
                fill: None,
                stroke: Some((stroke_paint, stroke)),
            });
        }
        NodeShape::Diamond
        | NodeShape::Hexagon
        | NodeShape::Parallelogram
        | NodeShape::ParallelogramAlt
        | NodeShape::Trapezoid
        | NodeShape::TrapezoidAlt
        | NodeShape::Asymmetric => {
            let pts = shape_polygon(rect, node.shape).unwrap();
            let mut path = BezPath::new();
            path.move_to(pts[0]);
            for &p in &pts[1..] {
                path.line_to(p);
            }
            path.close_path();
            items.push(Item::Shape {
                path,
                fill: Some(fill),
                stroke: Some((stroke_paint, stroke)),
            });
        }
        NodeShape::ClassBox | NodeShape::EntityBox => {
            items.push(Item::Shape {
                path: rect.to_rounded_rect(6.0).to_path(TOL),
                fill: Some(fill),
                stroke: Some((stroke_paint, stroke)),
            });
            for &div_y in &pnode.dividers {
                let line = Line::new((rect.x0, div_y + shift.y), (rect.x1, div_y + shift.y)).to_path(TOL);
                items.push(Item::Shape {
                    path: line,
                    fill: None,
                    stroke: Some((stroke_paint, Stroke::new(1.0))),
                });
            }
        }
        NodeShape::Rect => {
            items.push(Item::Shape {
                path: rect.to_rounded_rect(4.0).to_path(TOL),
                fill: Some(fill),
                stroke: Some((stroke_paint, stroke)),
            });
        }
    }

    if !pnode.label_text.is_empty() {
        let pos = pnode.label_pos + shift;
        match node.style.color {
            Some(c) => items.push(Item::ColoredText(pos, pnode.label.clone(), pnode.label_text.clone(), c)),
            None => items.push(Item::Text(pos, pnode.label.clone(), pnode.label_text.clone())),
        }
    }

    for sec in &pnode.sections {
        for row in sec {
            let pos = Point::new(rect.x0 + 12.0, row.y + shift.y);
            match node.style.color {
                Some(c) => items.push(Item::ColoredText(pos, row.layout.clone(), row.text.clone(), c)),
                None => items.push(Item::Text(pos, row.layout.clone(), row.text.clone())),
            }
        }
    }
}

fn draw_marker(items: &mut Vec<Item>, tip: Point, dir: Vec2, kind: ArrowKind) {
    if kind == ArrowKind::None {
        return;
    }
    let len = dir.hypot();
    if len < 1e-6 {
        return;
    }
    let u = dir / len;
    let p = Vec2::new(-u.y, u.x);

    match kind {
        ArrowKind::None => {}
        ArrowKind::Normal => {
            let back = tip - u * 11.0;
            let notch = tip - u * 8.5;
            let mut path = BezPath::new();
            path.move_to(tip);
            path.line_to(back + p * 5.2);
            path.line_to(notch);
            path.line_to(back - p * 5.2);
            path.close_path();
            items.push(Item::Shape {
                path,
                fill: Some(Paint::Tone(Tone::Edge)),
                stroke: None,
            });
        }
        ArrowKind::HollowTriangle => {
            let back = tip - u * 11.0;
            let mut path = BezPath::new();
            path.move_to(tip);
            path.line_to(back + p * 5.5);
            path.line_to(back - p * 5.5);
            path.close_path();
            items.push(Item::Shape {
                path,
                fill: Some(Paint::Tone(Tone::NodeBg)),
                stroke: Some((Paint::Tone(Tone::Edge), Stroke::new(1.5))),
            });
        }
        ArrowKind::FilledDiamond | ArrowKind::HollowDiamond => {
            let mid = tip - u * 6.5;
            let tail = tip - u * 13.0;
            let mut path = BezPath::new();
            path.move_to(tip);
            path.line_to(mid + p * 4.5);
            path.line_to(tail);
            path.line_to(mid - p * 4.5);
            path.close_path();
            let fill = if kind == ArrowKind::FilledDiamond {
                Paint::Tone(Tone::Edge)
            } else {
                Paint::Tone(Tone::NodeBg)
            };
            items.push(Item::Shape {
                path,
                fill: Some(fill),
                stroke: Some((Paint::Tone(Tone::Edge), Stroke::new(1.4))),
            });
        }
        ArrowKind::Circle => {
            let c = tip - u * 4.5;
            items.push(Item::Shape {
                path: Circle::new(c, 4.0).to_path(TOL),
                fill: Some(Paint::Tone(Tone::NodeBg)),
                stroke: Some((Paint::Tone(Tone::Edge), Stroke::new(1.6))),
            });
        }
        ArrowKind::Cross => {
            let c = tip - u * 6.0;
            let d1 = (u + p).normalize() * 4.5;
            let d2 = (u - p).normalize() * 4.5;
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
        ArrowKind::CrowOne => {
            let mut path = BezPath::new();
            for off in [5.0, 9.0] {
                let c = tip - u * off;
                path.move_to(c - p * 5.0);
                path.line_to(c + p * 5.0);
            }
            items.push(Item::Shape {
                path,
                fill: None,
                stroke: Some((Paint::Tone(Tone::Edge), Stroke::new(1.5))),
            });
        }
        ArrowKind::CrowZeroOne => {
            let bar = tip - u * 5.0;
            let mut path = BezPath::new();
            path.move_to(bar - p * 5.0);
            path.line_to(bar + p * 5.0);
            items.push(Item::Shape {
                path,
                fill: None,
                stroke: Some((Paint::Tone(Tone::Edge), Stroke::new(1.5))),
            });
            let c = tip - u * 11.0;
            items.push(Item::Shape {
                path: Circle::new(c, 3.5).to_path(TOL),
                fill: Some(Paint::Tone(Tone::NodeBg)),
                stroke: Some((Paint::Tone(Tone::Edge), Stroke::new(1.5))),
            });
        }
        ArrowKind::CrowOneMany | ArrowKind::CrowZeroMany => {
            let fork_base = tip - u * 9.0;
            let mut path = BezPath::new();
            path.move_to(fork_base);
            path.line_to(tip + p * 5.5);
            path.move_to(fork_base);
            path.line_to(tip - p * 5.5);
            if kind == ArrowKind::CrowOneMany {
                path.move_to(fork_base - p * 5.0);
                path.line_to(fork_base + p * 5.0);
            }
            items.push(Item::Shape {
                path,
                fill: None,
                stroke: Some((Paint::Tone(Tone::Edge), Stroke::new(1.5))),
            });
            if kind == ArrowKind::CrowZeroMany {
                let c = tip - u * 13.5;
                items.push(Item::Shape {
                    path: Circle::new(c, 3.5).to_path(TOL),
                    fill: Some(Paint::Tone(Tone::NodeBg)),
                    stroke: Some((Paint::Tone(Tone::Edge), Stroke::new(1.5))),
                });
            }
        }
    }
}
