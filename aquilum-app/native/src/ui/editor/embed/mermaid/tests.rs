use masonry::core::BrushIndex;
use masonry::kurbo::Shape;
use masonry::parley::{AlignmentOptions, FontContext, Layout, LayoutContext, OverflowWrap, StyleProperty};

use super::model::{ArrowKind, Direction, LineStyle, NodeShape};
use super::{flowchart, graph_layout, mermaid};
use crate::ui::editor::embed::drawing::Item;
use crate::ui::editor::embed::{Font, Spec};

fn test_make(fcx: &mut FontContext, lcx: &mut LayoutContext<BrushIndex>, spec: &Spec) -> Layout<BrushIndex> {
    let mut builder = lcx.ranged_builder(fcx, spec.text, 1.0, true);
    let size = match spec.font {
        Font::Editor => 16.0,
        Font::Ui(px) | Font::Mono(px) => f32::from(px),
    };
    builder.push_default(StyleProperty::FontSize(size));
    builder.push_default(StyleProperty::Brush(spec.brush.clone()));
    builder.push_default(StyleProperty::OverflowWrap(OverflowWrap::Anywhere));
    let mut layout = builder.build(spec.text);
    layout.break_all_lines(spec.wrap.map(|w| w as f32));
    layout.align(spec.align, AlignmentOptions::default());
    layout
}

fn render_with_fonts(source: &str, available: f64) -> Option<super::Drawing> {
    let mut fcx = FontContext::new();
    let mut lcx = LayoutContext::new();
    mermaid(source, available, &mut |spec| test_make(&mut fcx, &mut lcx, spec))
}

#[test]
fn empty_or_comment_only_input_returns_none() {
    assert!(render_with_fonts("", 600.0).is_none());
    assert!(render_with_fonts("   \n%% only a comment\n%%{init: {'theme':'dark'}}%%\n", 600.0).is_none());
}

#[test]
fn parses_flowchart_shapes_edges_chains_and_styles() {
    let src = "\
flowchart LR
    A([Start]) --> B{Decision}
    B -->|Yes| C[(DB)]:::dbStyle
    B -.->|No| D((End))
    E & F ==> G
    classDef dbStyle fill:#bbf,stroke:#33f,stroke-width:2px
    style A fill:lightgreen";
    let lines: Vec<&str> = src.lines().collect();
    let g = flowchart::parse(&lines).unwrap();
    assert_eq!(g.direction, Direction::LeftRight);
    assert_eq!(g.nodes.len(), 7);
    assert_eq!(g.nodes[g.node_index("A").unwrap()].shape, NodeShape::Stadium);
    assert_eq!(g.nodes[g.node_index("B").unwrap()].shape, NodeShape::Diamond);
    assert_eq!(g.nodes[g.node_index("C").unwrap()].shape, NodeShape::Cylinder);
    assert_eq!(g.nodes[g.node_index("D").unwrap()].shape, NodeShape::Circle);
    assert!(g.nodes[g.node_index("C").unwrap()].style.fill.is_some());
    assert!(g.nodes[g.node_index("A").unwrap()].style.fill.is_some());
    assert_eq!(g.edges.len(), 5);
    assert_eq!(g.edges[1].label.as_deref(), Some("Yes"));
    assert_eq!(g.edges[2].style, LineStyle::Dotted);
    assert_eq!(g.edges[3].style, LineStyle::Thick);
    assert_eq!(g.edges[0].end_arrow, ArrowKind::Normal);
}

#[test]
fn layout_respects_direction_and_has_no_overlaps_or_nans() {
    let mut fcx = FontContext::new();
    let mut lcx = LayoutContext::new();
    for (dir_kw, is_horiz, is_rev) in [
        ("TD", false, false),
        ("BT", false, true),
        ("LR", true, false),
        ("RL", true, true),
    ] {
        let src = format!("graph {dir_kw}\n  A[Alpha] --> B[Beta]\n  B --> C[Gamma]");
        let lines: Vec<&str> = src.lines().collect();
        let g = flowchart::parse(&lines).unwrap();
        let placed = graph_layout::layout(&g, &mut |spec| test_make(&mut fcx, &mut lcx, spec));
        assert!(placed.size.width.is_finite() && placed.size.height.is_finite());
        let ra = placed.nodes[0].rect;
        let rb = placed.nodes[1].rect;
        let rc = placed.nodes[2].rect;
        if is_horiz {
            if is_rev {
                assert!(ra.x0 > rb.x0 && rb.x0 > rc.x0, "RL order failed");
            } else {
                assert!(ra.x0 < rb.x0 && rb.x0 < rc.x0, "LR order failed");
            }
        } else if is_rev {
            assert!(ra.y0 > rb.y0 && rb.y0 > rc.y0, "BT order failed");
        } else {
            assert!(ra.y0 < rb.y0 && rb.y0 < rc.y0, "TD order failed");
        }
    }
}

#[test]
fn cycles_and_self_loops_terminate_cleanly() {
    let src = "\
graph TD
    A --> B
    B --> C
    C --> A
    B --> B";
    let d = render_with_fonts(src, 600.0).expect("rendered cycle diagram");
    assert!(d.height > 60.0 && d.width() >= 600.0);
}

#[test]
fn subgraphs_and_all_diagram_types_render_without_error() {
    let cases = [
        "flowchart TD\n  subgraph Cluster\n    A[One] --> B[Two]\n  end\n  B --> C[Three]",
        "stateDiagram-v2\n  [*] --> Idle\n  Idle --> Running : start\n  Running --> [*]",
        "classDiagram\n  class Animal {\n    +String name\n    +speak()\n  }\n  Animal <|-- Dog : inherits",
        "erDiagram\n  CUSTOMER ||--o{ ORDER : places\n  ORDER {\n    int id PK\n  }",
        "sequenceDiagram\n  autonumber\n  actor U as User\n  participant S as Server\n  U->>+S: Request\n  Note right of S: Processing\n  alt ok\n    S-->>-U: 200 OK\n  else fail\n    S--xU: Error\n  end",
        "mindmap\n  root((Central))\n    Branch A\n      Leaf 1\n    Branch B\n      Leaf 2",
        "pie showData\n  title Budget\n  \"Ops\" : 40\n  \"R&D\" : 60",
    ];
    for case in cases {
        let d = render_with_fonts(case, 500.0).expect("diagram should render");
        assert!(d.height > 40.0, "expected non-empty height for:\n{case}");
        assert!(d.width() >= 500.0, "expected card width >= available for:\n{case}");
        assert!(
            !d.items.iter().any(|item| matches!(item, Item::Text(_, _, txt) if txt.starts_with("Unsupported"))),
            "unexpected error card for:\n{case}"
        );
    }
}

#[test]
fn unknown_diagram_renders_error_card() {
    let d = render_with_fonts("unknownDiagram\n  a -> b", 500.0).expect("error card");
    assert!(d.items.iter().any(|item| matches!(item, Item::Text(_, _, txt) if txt.contains("Unsupported"))));
}

#[test]
fn non_ascii_labels_and_unclosed_brackets_do_not_panic() {
    let d = render_with_fonts("graph TD\n  A[Начало пути] --> B[Конец]\n  C[незакрыто", 500.0).expect("renders");
    assert!(d.height > 40.0);
}

#[test]
fn horizontal_loop_back_edges_and_edge_labels_clear_all_nodes_and_fit_card() {
    let src = "\
flowchart LR
    M[Menú<br/>Opciones] --> H[Host / Join Lobby<br/>Héroe, Dificultad, Semilla]
    H --> M
    H --> F[Fase 1..6 32x22<br/>Zonas de Combate + Salas Laterales]
    F --> C[Cofre / Tienda / Forja<br/>Ascensiones + Reliquias]
    C --> J[Mini-Jefe / Jefe Final<br/>Patrones Telegrafiados]
    J -->|Portal| F
    J -->|Victoria F6| L[Loop Infinito o Regreso al Santuario<br/>Esencia + Historial + Logros]
    L --> M";
    let lines: Vec<&str> = src.lines().collect();
    let g = flowchart::parse(&lines).unwrap();
    let mut fcx = FontContext::new();
    let mut lcx = LayoutContext::new();
    let placed = graph_layout::layout(&g, &mut |spec| test_make(&mut fcx, &mut lcx, spec));

    let cofre = placed.nodes[g.node_index("C").unwrap()].rect;
    let jefe = placed.nodes[g.node_index("J").unwrap()].rect;
    let loop_node = placed.nodes[g.node_index("L").unwrap()].rect;

    let portal_edge = placed.edges.iter().find(|e| e.label.as_ref().is_some_and(|(_, t, _, _)| t == "Portal")).expect("Portal edge");
    let portal_pill = portal_edge.label.as_ref().unwrap().2;
    assert!(portal_pill.y0 > cofre.y1, "Portal pill {portal_pill:?} must sit below Cofre {cofre:?}");
    for node in &placed.nodes {
        assert!(portal_pill.intersect(node.rect).area() <= 0.0, "Portal pill overlaps node {:?}", node.rect);
    }

    let victoria_edge = placed.edges.iter().find(|e| e.label.as_ref().is_some_and(|(_, t, _, _)| t == "Victoria F6")).expect("Victoria F6 edge");
    let victoria_pill = victoria_edge.label.as_ref().unwrap().2;
    assert!(victoria_pill.intersect(jefe).area() <= 0.0, "Victoria pill {victoria_pill:?} overlaps Jefe {jefe:?}");
    assert!(victoria_pill.intersect(loop_node).area() <= 0.0, "Victoria pill {victoria_pill:?} overlaps Loop {loop_node:?}");

    let outer_back = &placed.edges[g.edges.len() - 1];
    assert!(outer_back.path.bounding_box().y1 > portal_edge.path.bounding_box().y1, "Outer back-edge should route below Portal channel");

    let d = render_with_fonts(src, 820.0).expect("rendered");
    assert!(d.scale <= 1.0 && d.scale >= 0.52, "unexpected scale {}", d.scale);
    assert!(d.height >= 150.0, "expected generous vertical height, got {}", d.height);
}
