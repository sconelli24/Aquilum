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
    assert!(d.scale <= 1.0 && d.scale >= 0.72, "unexpected scale {}", d.scale);
    assert!(d.height >= 150.0, "expected generous vertical height, got {}", d.height);
}

#[test]
fn nested_vpc_subgraphs_have_no_overlaps_and_clean_edge_labels() {
    let src = r#"flowchart TB
    Internet(("Internet"))
    VPN["Clientes VPN Remotos<br/>wg-vpn: 10.24.100.0/24<br/>Admins: .16/28 | Empleados: .128/25"]

    subgraph VPCA["VPC A: Operaciones (10.24.8.0/21) — Con IGW"]
        IGW["igw-operaciones"]
        subgraph Pub["subred-op-pub (10.24.8.0/24)"]
            GWOp["GW-Operaciones<br/>10.24.8.10 | EIP: 34.230.245.196<br/>wg-vpn: 10.24.100.1 | wg-s2s: 10.24.255.1"]
        end
        subgraph DMZ["subred-op-dmz (10.24.9.0/24)"]
            Rev["Proxy-Reverso (Nginx)<br/>10.24.9.10 :80"]
            Squid["Proxy-Squid<br/>10.24.9.20 :3128"]
        end
        subgraph Back["subred-op-back (10.24.10.0/24)"]
            W1["Web-Backend-1<br/>10.24.10.10 :80"]
            W2["Web-Backend-2<br/>10.24.10.11 :80"]
        end
    end

    subgraph VPCB["VPC B: Administración (172.24.8.0/21) — SIN IGW"]
        subgraph AdmGW["subred-adm-gw (172.24.8.0/24)"]
            GWAdm["GW-Administracion<br/>172.24.8.10 (Sin IP pública)<br/>wg-s2s: 10.24.255.2"]
        end
        subgraph AdmApps["subred-adm-apps (172.24.9.0/24)"]
            Gest["Web-Gestion<br/>172.24.9.10 :80"]
            VoIP["VoIP-Asterisk<br/>172.24.9.20 :5060/RTP"]
        end
        subgraph AdmDB["subred-adm-db (172.24.10.0/24)"]
            DB["DB-Server (MariaDB)<br/>172.24.10.10 :3306"]
        end
    end

    Internet <-->|"HTTP :80"| IGW
    VPN <-->|"WireGuard UDP :51820"| IGW
    IGW <--> GWOp
    GWOp -->|"DNAT :80"| Rev
    Rev --> W1
    Rev --> W2
    GWOp <--> Squid
    GWOp <==>|"WireGuard Site-to-Site (wg-s2s)<br/>Underlay: VPC Peering /32 solo UDP 51821"| GWAdm
    GWAdm <--> Gest
    GWAdm <--> VoIP
    GWAdm <--> DB"#;

    let lines: Vec<&str> = src.lines().collect();
    let g = flowchart::parse(&lines).unwrap();
    assert_eq!(g.nodes.len(), 12);
    assert_eq!(g.subgraphs.len(), 8);
    assert_eq!(g.edges.len(), 11);

    let mut fcx = FontContext::new();
    let mut lcx = LayoutContext::new();
    let placed = graph_layout::layout(&g, &mut |spec| test_make(&mut fcx, &mut lcx, spec));

    // No pair of nodes may overlap.
    for i in 0..placed.nodes.len() {
        for j in (i + 1)..placed.nodes.len() {
            let inter = placed.nodes[i].rect.intersect(placed.nodes[j].rect);
            assert!(
                inter.x1 <= inter.x0 || inter.y1 <= inter.y0,
                "nodes {i} and {j} overlap: {:?} vs {:?}",
                placed.nodes[i].rect,
                placed.nodes[j].rect
            );
        }
    }

    // Sibling subgraphs (same parent) must never overlap each other.
    for i in 0..placed.subgraphs.len() {
        for j in (i + 1)..placed.subgraphs.len() {
            let a = &placed.subgraphs[i];
            let b = &placed.subgraphs[j];
            if g.subgraphs[a.id].parent == g.subgraphs[b.id].parent {
                let inter = a.rect.intersect(b.rect);
                assert!(
                    inter.x1 <= inter.x0 || inter.y1 <= inter.y0,
                    "sibling subgraphs {:?} and {:?} overlap: {:?} vs {:?}",
                    a.title,
                    b.title,
                    a.rect,
                    b.rect
                );
            }
        }
    }

    // Every child subgraph must sit strictly inside its parent subgraph.
    for sg in &placed.subgraphs {
        if let Some(parent_id) = g.subgraphs[sg.id].parent {
            let parent = placed.subgraphs.iter().find(|s| s.id == parent_id).expect("parent placed");
            assert!(
                sg.rect.x0 >= parent.rect.x0 && sg.rect.x1 <= parent.rect.x1
                    && sg.rect.y0 >= parent.rect.y0 && sg.rect.y1 <= parent.rect.y1,
                "child subgraph {:?} {:?} escapes parent {:?} {:?}",
                sg.title,
                sg.rect,
                parent.title,
                parent.rect
            );
        }
        // Subgraph title must fit inside its box width.
        assert!(
            f64::from(sg.title_layout.width()) + 16.0 <= sg.rect.width(),
            "subgraph title {:?} overflows box width {}",
            sg.title,
            sg.rect.width()
        );
    }

    // No edge label pill may overlap any node rect or another edge label pill.
    let pills: Vec<_> = placed
        .edges
        .iter()
        .filter_map(|e| e.label.as_ref().map(|(_, t, r, _)| (t.as_str(), *r)))
        .collect();
    assert_eq!(pills.len(), 4);
    for &(txt, pill) in &pills {
        for node in &placed.nodes {
            let inter = pill.intersect(node.rect);
            assert!(
                inter.x1 <= inter.x0 || inter.y1 <= inter.y0,
                "edge pill {txt:?} {pill:?} overlaps node {:?} {:?}",
                node.label_text,
                node.rect
            );
        }
    }
    for i in 0..pills.len() {
        for j in (i + 1)..pills.len() {
            let inter = pills[i].1.intersect(pills[j].1);
            assert!(
                inter.x1 <= inter.x0 || inter.y1 <= inter.y0,
                "edge pills {:?} and {:?} overlap: {:?} vs {:?}",
                pills[i].0,
                pills[j].0,
                pills[i].1,
                pills[j].1
            );
        }
    }

    let d = render_with_fonts(src, 820.0).expect("rendered vpc diagram");
    assert!(d.scale >= 0.72, "scale should stay readable, got {}", d.scale);

    if let Ok(out) = std::env::var("AQ_OUT") {
        let _guard = crate::ui::theme::test_lock();
        let md = format!("```mermaid\n{src}\n```");
        let w = 960u32;
        let h = 1400u32;
        let dir = std::path::Path::new(&out);
        let _ = std::fs::create_dir_all(dir);
        for (name, mode, dark_id) in [
            ("vpc-mermaid-light.png", "light", "dark"),
            ("vpc-mermaid-dark.png", "dark", "dark"),
            ("vpc-mermaid-studio-midnight.png", "dark", "studio-midnight"),
        ] {
            crate::ui::theme::set_choice(crate::ui::theme::Choice {
                light: "light".into(),
                dark: dark_id.into(),
                ..Default::default()
            });
            crate::ui::theme::apply_setting(mode, mode == "dark", "#1471eb");
            let mut root = crate::ui::editor::tests::support::unfocused(
                crate::ui::editor::TextEditor::new(&md).markdown(),
                w,
                h,
            );
            let (layers, _) = root.redraw();
            let mut renderer = crate::render::Renderer::new(2);
            renderer.render(&layers, w as u16, h as u16, 1.0, crate::ui::theme::background()).unwrap();
            std::fs::write(dir.join(name), renderer.png()).unwrap();
        }
        crate::ui::theme::apply_setting("light", false, "#1471eb");
    }
}

#[test]
fn parses_unspaced_flowchart_edges_nested_parens_and_trapezoids() {
    let src = "\
flowchart TD
    A-->B
    B-.->C
    C---D
    E(Proxy (Nginx)) --> F[/Trap\\] --> G[/Para/]
    H -->|\"a | b &amp; c\"| I";
    let lines: Vec<&str> = src.lines().collect();
    let g = flowchart::parse(&lines).unwrap();
    assert_eq!(g.nodes.len(), 9);
    assert_eq!(g.edges.len(), 6);
    assert_eq!(g.nodes[g.node_index("E").unwrap()].label, "Proxy (Nginx)");
    assert_eq!(g.nodes[g.node_index("F").unwrap()].shape, NodeShape::Trapezoid);
    assert_eq!(g.nodes[g.node_index("G").unwrap()].shape, NodeShape::Parallelogram);
    assert_eq!(g.edges[5].label.as_deref(), Some("a | b &amp; c"));
}

#[test]
fn parses_lowercase_er_entities_and_pie_header_title() {
    let er_src = "erDiagram\n  customer ||--o{ order : places\n  order-item }o--|| product : references";
    let er_lines: Vec<&str> = er_src.lines().collect();
    let g = super::er::parse(&er_lines).unwrap();
    assert_eq!(g.nodes.len(), 4);
    assert_eq!(g.edges.len(), 2);

    let pie_src = "pie title Распределение\n  \"Код\" : 45\n  \"Тесты\" : 55";
    let d = render_with_fonts(pie_src, 600.0).expect("pie rendered");
    assert!(
        d.items.iter().any(|item| matches!(item, Item::Text(_, _, t) if t == "Распределение")),
        "pie header title was dropped"
    );
}

#[test]
fn subgraph_direction_override_and_diamond_text_fit() {
    let src = "\
flowchart TD
    Start --> A
    subgraph Row
        direction LR
        A[First] --> B{Very Long Decision<br/>With Two Lines}
    end
    B --> End";
    let lines: Vec<&str> = src.lines().collect();
    let g = flowchart::parse(&lines).unwrap();
    let mut fcx = FontContext::new();
    let mut lcx = LayoutContext::new();
    let placed = graph_layout::layout(&g, &mut |spec| test_make(&mut fcx, &mut lcx, spec));

    let ra = placed.nodes[g.node_index("A").unwrap()].rect;
    let rb = placed.nodes[g.node_index("B").unwrap()].rect;
    assert!(ra.x1 < rb.x0, "subgraph direction LR should lay out A left of B: {ra:?} vs {rb:?}");

    // Diamond inscribed-rectangle condition: tw/W + th/H < 1.0
    let nb = &placed.nodes[g.node_index("B").unwrap()];
    let tw = f64::from(nb.label.width());
    let th = f64::from(nb.label.height());
    let ratio = tw / nb.rect.width() + th / nb.rect.height();
    assert!(ratio < 0.95, "diamond text overflows diamond edges: ratio = {ratio}");
}

#[test]
fn subgraph_and_nested_subnet_frames_stay_visible_across_all_themes() {
    use crate::ui::editor::embed::drawing::{Tone, color};
    let _guard = crate::ui::theme::test_lock();
    for builtin in &crate::ui::tokens::THEMES {
        let mode = if builtin.dark { "dark" } else { "light" };
        crate::ui::theme::set_choice(crate::ui::theme::Choice {
            light: if builtin.dark { "light".into() } else { builtin.id.into() },
            dark: if builtin.dark { builtin.id.into() } else { "dark".into() },
            ..Default::default()
        });
        crate::ui::theme::apply_setting(mode, builtin.dark, "#1471eb");
        let outer = color(Tone::SubgraphStroke);
        let nested = color(Tone::SubgraphNestedStroke);
        let nested_bg = color(Tone::SubgraphNestedBg);
        assert!(
            outer.components[3] >= 0.25,
            "theme {} outer subgraph stroke too faint: alpha={}",
            builtin.id,
            outer.components[3]
        );
        assert!(
            nested.components[3] >= 0.35,
            "theme {} nested subgraph stroke too faint: alpha={}",
            builtin.id,
            nested.components[3]
        );
        assert!(
            nested_bg.components[3] >= 0.05,
            "theme {} nested subgraph fill too faint: alpha={}",
            builtin.id,
            nested_bg.components[3]
        );
    }
    crate::ui::theme::apply_setting("light", false, "#1471eb");
}
