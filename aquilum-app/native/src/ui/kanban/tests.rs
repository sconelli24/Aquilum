use std::collections::HashSet;
use std::sync::Arc;

use aquilum_core::kanban::KanbanBoard;
use masonry::app::{RenderRoot, RenderRootOptions, WindowSizePolicy};
use masonry::core::BrushIndex;
use masonry::dpi::PhysicalSize;
use masonry::kurbo::{Point, Size};
use masonry::parley::{FontContext, LayoutContext};

use super::layout::{COLUMN_GAP, COLUMN_WIDTH, card_drop_target, column_drop_target, compute_board_layout};
use super::{HoverTarget, KanbanPageView, KanbanView, page};
use crate::render::Renderer;
use crate::ui::theme;

const SAMPLE_WEEKLY_BOARD: &str = "\
---
type: kanban
---

## Lunes
- [x] Revisar correo y planificar [[Semana 48]]
  - [x] Priorizar entregas
  - [x] Confirmar reunión
- [ ] Avanzar con [[Aquilum/Kanban|diseño del Kanban]] en Apus para mantener el flujo limpio y rápido

## Martes
- [ ] Implementar pruebas de interfaz y revisar contraste en tema oscuro

## Miércoles
- [ ] Revisar [[Backlog]]
  - [x] Limpiar pendientes viejos
  - [ ] Agendar demo

## Jueves

## Hecho
- [x] Definir formato Markdown compatible con Obsidian
";

#[test]
fn layout_places_columns_and_cards_without_overlap_and_reacts_to_collapse() {
    let board = KanbanBoard::parse(SAMPLE_WEEKLY_BOARD);
    let mut font_cx = FontContext::default();
    let mut layout_cx = LayoutContext::<BrushIndex>::default();
    let mut scroll_x = 0.0;
    let mut col_scroll = Vec::new();
    let collapsed = HashSet::new();

    let expanded = compute_board_layout(
        &board,
        Size::new(1280.0, 720.0),
        &mut scroll_x,
        &mut col_scroll,
        &collapsed,
        "",
        false,
        &mut font_cx,
        &mut layout_cx,
        "Sin tareas",
        "Sin coincidencias",
    );

    assert_eq!(expanded.columns.len(), 5);
    assert!(expanded.max_scroll_x > 0.0, "5 columns + add button should overflow 1280px horizontally");

    for pair in expanded.columns.windows(2) {
        let gap = pair[1].outer.x0 - pair[0].outer.x1;
        assert!((gap - COLUMN_GAP).abs() < 0.01);
        assert!((pair[0].outer.width() - COLUMN_WIDTH).abs() < 0.01);
    }

    let col0_cards = &expanded.columns[0].cards;
    assert_eq!(col0_cards.len(), 2);
    assert!(col0_cards[1].rect.y0 > col0_cards[0].rect.y1, "cards must not overlap");
    assert!(
        col0_cards[1].rect.height() > 44.0,
        "wrapped multi-line card should grow vertically: {}",
        col0_cards[1].rect.height()
    );
    assert!(expanded.columns[3].empty_layout.is_some());

    // Collapsing subtasks on card (0, 0) must shrink its height.
    let mut collapsed_set = HashSet::new();
    collapsed_set.insert((0, 0));
    let collapsed_layout = compute_board_layout(
        &board,
        Size::new(1280.0, 720.0),
        &mut scroll_x,
        &mut col_scroll,
        &collapsed_set,
        "",
        false,
        &mut font_cx,
        &mut layout_cx,
        "Sin tareas",
        "Sin coincidencias",
    );
    assert!(
        collapsed_layout.columns[0].cards[0].rect.height() < expanded.columns[0].cards[0].rect.height(),
        "collapsing subtasks should reduce card height"
    );
}

#[test]
fn hit_testing_distinguishes_checkbox_wikilink_menus_and_clipped_cards() {
    let mut md = String::from("---\ntype: kanban\n---\n\n## Columna\n");
    for i in 1..=20 {
        md.push_str(&format!("- [ ] Tarea {i} con [[Nota {i}]]\n"));
    }
    let board = KanbanBoard::parse(&md);
    let mut font_cx = FontContext::default();
    let mut layout_cx = LayoutContext::<BrushIndex>::default();
    let mut scroll_x = 0.0;
    let mut col_scroll = vec![0.0];
    let collapsed = HashSet::new();

    let layout = compute_board_layout(
        &board,
        Size::new(900.0, 380.0),
        &mut scroll_x,
        &mut col_scroll,
        &collapsed,
        "",
        false,
        &mut font_cx,
        &mut layout_cx,
        "Sin tareas",
        "Sin coincidencias",
    );

    let col = &layout.columns[0];
    assert!(col.max_scroll_y > 0.0);
    assert!(col.v_scroll_thumb.is_some());

    let first_card = &col.cards[0];
    assert_eq!(layout.hit_test(first_card.checkbox_rect.center()), Some(HoverTarget::CardCheckbox(0, 0)));
    assert_eq!(layout.hit_test(col.menu_rect.center()), Some(HoverTarget::ColumnMenu(0)));
    assert_eq!(layout.hit_test(col.add_card_rect.center()), Some(HoverTarget::AddCard(0)));
    assert_eq!(layout.hit_test(layout.add_column_rect.center()), Some(HoverTarget::AddColumn));

    let (target, link_rects) = &first_card.title.links[0];
    assert_eq!(target, "Nota 1");
    let link_pt = (link_rects[0] + first_card.title_origin.to_vec2()).center();
    assert_eq!(
        layout.hit_test(link_pt),
        Some(HoverTarget::CardLink(0, 0, "Nota 1".to_owned()))
    );

    // A card scrolled below the viewport must not be clickable.
    let offscreen_card = col.cards.last().unwrap();
    assert!(!col.cards_viewport.contains(offscreen_card.rect.center()));
    assert_ne!(
        layout.hit_test(offscreen_card.checkbox_rect.center()),
        Some(HoverTarget::CardCheckbox(0, 19))
    );
    // Point inside footer overlaps nothing from card 19, hits AddCard instead.
    assert_eq!(
        layout.hit_test(Point::new(col.add_card_rect.center().x, col.add_card_rect.center().y)),
        Some(HoverTarget::AddCard(0))
    );
}

#[test]
fn offscreen_renders_cleanly_in_light_and_dark_themes() {
    let _theme_lock = theme::test_lock();
    let board = KanbanBoard::parse(SAMPLE_WEEKLY_BOARD);
    for setting in ["light", "dark"] {
        theme::apply_setting(setting, setting == "dark", "");
        let (widget, _ids) = page(KanbanPageView {
            file_name: "Semana.md",
            title: "Semana",
            board: board.clone(),
            can_back: true,
            can_forward: false,
            compact: false,
        });
        let options = RenderRootOptions {
            default_properties: Arc::new(theme::default_properties()),
            use_system_fonts: true,
            size_policy: WindowSizePolicy::User,
            size: PhysicalSize::new(1120, 680),
            scale_factor: 1.0,
            test_font: None,
        };
        let mut root = RenderRoot::new(widget.erased(), |_| {}, options);
        theme::register_fonts(&mut root);
        let (layers, _) = root.redraw();
        let mut renderer = Renderer::new(0);
        renderer
            .render(&layers, 1120, 680, 1.0, theme::background())
            .expect("kanban offscreen render");
        let png = renderer.png();
        assert!(png.len() > 2_000, "rendered PNG for {setting} theme unexpectedly small: {} bytes", png.len());
    }
    theme::apply_setting("light", false, "");
}

#[test]
fn drop_targets_handle_same_column_cross_column_empty_column_and_column_reorder() {
    let board = KanbanBoard::parse(SAMPLE_WEEKLY_BOARD);
    let mut font_cx = FontContext::default();
    let mut layout_cx = LayoutContext::<BrushIndex>::default();
    let mut scroll_x = 0.0;
    let mut col_scroll = Vec::new();
    let collapsed = HashSet::new();

    let layout = compute_board_layout(
        &board,
        Size::new(1700.0, 720.0),
        &mut scroll_x,
        &mut col_scroll,
        &collapsed,
        "",
        false,
        &mut font_cx,
        &mut layout_cx,
        "Sin tareas",
        "Sin coincidencias",
    );

    let c0_card0 = layout.columns[0].cards[0].rect;
    let c0_card1 = layout.columns[0].cards[1].rect;

    // Dropping card (0, 0) right above itself or right below itself (before card 1) is a no-op
    assert!(card_drop_target(&layout, 0, 0, Point::new(c0_card0.center().x, c0_card0.y0 + 4.0)).is_none());
    assert!(card_drop_target(&layout, 0, 0, Point::new(c0_card1.center().x, c0_card1.y0 + 2.0)).is_none());

    // Dragging card (0, 0) past card (0, 1)'s midpoint moves it to index 1
    let move_down = card_drop_target(&layout, 0, 0, Point::new(c0_card1.center().x, c0_card1.y1 - 2.0)).unwrap();
    assert_eq!((move_down.to_col, move_down.move_to_idx), (0, 1));
    assert!(!move_down.is_empty_col);

    // Dragging card (0, 1) above card (0, 0)'s midpoint moves it to index 0
    let move_up = card_drop_target(&layout, 0, 1, Point::new(c0_card0.center().x, c0_card0.y0 + 2.0)).unwrap();
    assert_eq!((move_up.to_col, move_up.move_to_idx), (0, 0));

    // Dragging card (0, 0) into empty column 3 ("Jueves") shows empty-col drop zone
    let empty_col = &layout.columns[3];
    let drop_empty = card_drop_target(&layout, 0, 0, empty_col.cards_viewport.center()).unwrap();
    assert_eq!((drop_empty.to_col, drop_empty.move_to_idx), (3, 0));
    assert!(drop_empty.is_empty_col);

    // Column reorder: dragging col 0 onto col 0 or right edge before col 1 is no-op; past col 1 center moves to 1
    assert!(column_drop_target(&layout, 0, layout.columns[0].outer.center()).is_none());
    let col_move = column_drop_target(&layout, 0, Point::new(layout.columns[1].outer.x1 - 4.0, 30.0)).unwrap();
    assert_eq!(col_move.move_to_col, 1);

    let col_left = column_drop_target(&layout, 2, Point::new(layout.columns[0].outer.x0 + 4.0, 30.0)).unwrap();
    assert_eq!(col_left.move_to_col, 0);
}

#[test]
fn offscreen_renders_active_card_and_column_drag_overlays_in_light_and_dark() {
    use masonry::core::{PointerButton, PointerButtonEvent, PointerEvent, PointerState, PointerUpdate};
    use masonry::dpi::PhysicalPosition;

    let _theme_lock = theme::test_lock();
    let board = KanbanBoard::parse(SAMPLE_WEEKLY_BOARD);
    for setting in ["light", "dark"] {
        theme::apply_setting(setting, setting == "dark", "");
        let widget = KanbanView::new(board.clone());
        let options = RenderRootOptions {
            default_properties: Arc::new(theme::default_properties()),
            use_system_fonts: true,
            size_policy: WindowSizePolicy::User,
            size: PhysicalSize::new(1120, 680),
            scale_factor: 1.0,
            test_font: None,
        };
        let mut root = RenderRoot::new(widget.erased(), |_| {}, options);
        theme::register_fonts(&mut root);
        let _ = root.redraw();

        // Card drag from column 0 card 0 toward column 1
        let start = PhysicalPosition::new(160.0, 120.0);
        let end = PhysicalPosition::new(420.0, 95.0);
        let pointer = crate::test_dir::MOUSE;
        let mut down_state = PointerState::default();
        down_state.position = start;
        down_state.buttons.insert(PointerButton::Primary);
        root.handle_pointer_event(PointerEvent::Down(PointerButtonEvent {
            pointer,
            button: Some(PointerButton::Primary),
            state: down_state.clone(),
        }));
        down_state.position = end;
        root.handle_pointer_event(PointerEvent::Move(PointerUpdate {
            pointer,
            current: down_state.clone(),
            coalesced: Vec::new(),
            predicted: Vec::new(),
        }));
        let (layers, _) = root.redraw();
        let mut renderer = Renderer::new(0);
        renderer
            .render(&layers, 1120, 680, 1.0, theme::background())
            .expect("card drag offscreen render");
        assert!(renderer.png().len() > 2_000);

        down_state.buttons.remove(PointerButton::Primary);
        root.handle_pointer_event(PointerEvent::Up(PointerButtonEvent {
            pointer,
            button: Some(PointerButton::Primary),
            state: down_state,
        }));

        // Column drag from column 0 header toward column 2
        let col_start = PhysicalPosition::new(150.0, 34.0);
        let col_end = PhysicalPosition::new(680.0, 34.0);
        let mut col_state = PointerState::default();
        col_state.position = col_start;
        col_state.buttons.insert(PointerButton::Primary);
        root.handle_pointer_event(PointerEvent::Down(PointerButtonEvent {
            pointer,
            button: Some(PointerButton::Primary),
            state: col_state.clone(),
        }));
        col_state.position = col_end;
        root.handle_pointer_event(PointerEvent::Move(PointerUpdate {
            pointer,
            current: col_state,
            coalesced: Vec::new(),
            predicted: Vec::new(),
        }));
        let (layers, _) = root.redraw();
        renderer
            .render(&layers, 1120, 680, 1.0, theme::background())
            .expect("column drag offscreen render");
        assert!(renderer.png().len() > 2_000);
    }
    theme::apply_setting("light", false, "");
}

#[test]
fn wheel_scroll_during_card_drag_updates_drop_indicator_alignment() {
    use masonry::core::{PointerButton, PointerButtonEvent, PointerEvent, PointerScrollEvent, PointerState, PointerUpdate, ScrollDelta};
    use masonry::dpi::PhysicalPosition;

    let _theme_lock = theme::test_lock();
    let board = KanbanBoard::parse(SAMPLE_WEEKLY_BOARD);
    let widget = KanbanView::new(board);
    let view_id = widget.id();
    let options = RenderRootOptions {
        default_properties: Arc::new(theme::default_properties()),
        use_system_fonts: true,
        size_policy: WindowSizePolicy::User,
        size: PhysicalSize::new(1000, 680),
        scale_factor: 1.0,
        test_font: None,
    };
    let mut root = RenderRoot::new(widget.erased(), |_| {}, options);
    theme::register_fonts(&mut root);
    let _ = root.redraw();

    let pointer = crate::test_dir::MOUSE;
    let start = PhysicalPosition::new(160.0, 120.0);
    let hover_col1 = PhysicalPosition::new(420.0, 95.0);
    let mut state = PointerState::default();
    state.position = start;
    state.buttons.insert(PointerButton::Primary);
    root.handle_pointer_event(PointerEvent::Down(PointerButtonEvent {
        pointer,
        button: Some(PointerButton::Primary),
        state: state.clone(),
    }));
    state.position = hover_col1;
    root.handle_pointer_event(PointerEvent::Move(PointerUpdate {
        pointer,
        current: state.clone(),
        coalesced: Vec::new(),
        predicted: Vec::new(),
    }));

    // Scroll horizontally while holding the card down
    root.handle_pointer_event(PointerEvent::Scroll(PointerScrollEvent {
        pointer,
        delta: ScrollDelta::LineDelta(0.0, -3.0),
        state,
    }));

    let view = root.get_widget(view_id).unwrap().downcast::<KanbanView>().unwrap();
    let view_ref = view.inner();
    assert!(view_ref.scroll_x > 0.0, "board should have scrolled horizontally");
    let layout = view_ref.layout_cache.as_ref().unwrap();
    let super::DragState::Card { target: Some(target), .. } = view_ref.drag.as_ref().unwrap() else {
        panic!("expected active card drag with drop target");
    };
    let dest_col = &layout.columns[target.to_col];
    assert!(
        (target.indicator_rect.x0 - (dest_col.outer.x0 + super::layout::COL_PAD_X)).abs() < 0.01,
        "drop indicator x0 {} misaligned with column {} x0 {}",
        target.indicator_rect.x0,
        target.to_col,
        dest_col.outer.x0
    );
    assert!(
        dest_col.outer.contains(target.indicator_rect.center()),
        "drop indicator {:?} must stay inside destination column {:?}",
        target.indicator_rect,
        dest_col.outer
    );
}

#[test]
fn tag_pills_hit_test_on_card_and_subtask() {
    let md = "---\ntype: kanban\n---\n\n## Columna\n- [ ] Revisar #urgente mañana\n  - [ ] Subtarea #backend lista\n";
    let board = KanbanBoard::parse(md);
    let mut font_cx = FontContext::default();
    let mut layout_cx = LayoutContext::<BrushIndex>::default();
    let mut scroll_x = 0.0;
    let mut col_scroll = Vec::new();
    let collapsed = HashSet::new();

    let layout = compute_board_layout(
        &board,
        Size::new(1000.0, 600.0),
        &mut scroll_x,
        &mut col_scroll,
        &collapsed,
        "",
        false,
        &mut font_cx,
        &mut layout_cx,
        "Sin tareas",
        "Sin coincidencias",
    );

    let card = &layout.columns[0].cards[0];
    assert_eq!(card.title.tags.len(), 1);
    let (tag, tag_rects) = &card.title.tags[0];
    assert_eq!(tag, "#urgente");
    let tag_center = card.title_origin + tag_rects[0].center().to_vec2();
    assert_eq!(layout.hit_test(tag_center), Some(HoverTarget::CardTag(0, 0, "#urgente".to_owned())));

    let sub = &card.subtasks[0];
    assert_eq!(sub.text.tags.len(), 1);
    let (stag, srects) = &sub.text.tags[0];
    assert_eq!(stag, "#backend");
    let sub_tag_center = sub.text_origin + srects[0].center().to_vec2();
    assert_eq!(
        layout.hit_test(sub_tag_center),
        Some(HoverTarget::SubtaskTag(0, 0, 0, "#backend".to_owned()))
    );
}

#[test]
fn filtered_layout_preserves_card_idx_and_drop_targets() {
    let md = "\
---
type: kanban
---

## Backlog
- [x] Completada #sprint1
- [ ] Pendiente #sprint1
- [ ] Otra #sprint2

## Hecho
- [ ] En curso
";
    let board = KanbanBoard::parse(md);
    let mut font_cx = FontContext::default();
    let mut layout_cx = LayoutContext::<BrushIndex>::default();
    let mut scroll_x = 0.0;
    let mut col_scroll = Vec::new();
    let collapsed = HashSet::new();

    let layout = compute_board_layout(
        &board,
        Size::new(1100.0, 600.0),
        &mut scroll_x,
        &mut col_scroll,
        &collapsed,
        "#sprint1",
        true,
        &mut font_cx,
        &mut layout_cx,
        "Sin tareas",
        "Sin coincidencias",
    );

    // Column 0 should show only card index 1 ("Pendiente #sprint1"), with original card_idx preserved
    assert_eq!(layout.columns[0].total_cards, 3);
    assert_eq!(layout.columns[0].cards.len(), 1);
    assert_eq!(layout.columns[0].cards[0].card_idx, 1);
    assert_eq!(
        layout.hit_test(layout.columns[0].cards[0].checkbox_rect.center()),
        Some(HoverTarget::CardCheckbox(0, 1))
    );

    // Column 1 has no matching cards -> shows no-matches label rather than empty label
    assert!(layout.columns[1].cards.is_empty());
    assert!(layout.columns[1].empty_layout.is_some());

    // Dropping card (0, 1) onto column 1 targets index 1 (appends into column 1)
    let target = card_drop_target(&layout, 0, 1, Point::new(layout.columns[1].outer.center().x, 120.0)).unwrap();
    assert_eq!(target.to_col, 1);
    assert_eq!(target.move_to_idx, 1);
}

#[test]
fn renders_tags_and_done_badge_offscreen() {
    use crate::ui::theme;

    let _theme_lock = theme::test_lock();
    let md = "\
---
type: kanban
kanban_done: Hecho
---

## Por hacer
- [ ] Preparar release #urgente #app
  - [ ] Revisar [[Objetivo]] #qa

## Hecho
- [x] Cerrar sprint #v1
";
    let board = KanbanBoard::parse(md);
    for id in ["light", "dark", "catppuccin-mocha"] {
        theme::apply_setting(id, false, "");
        let widget = KanbanView::new(board.clone());
        let options = RenderRootOptions {
            default_properties: Arc::new(theme::default_properties()),
            use_system_fonts: true,
            size_policy: WindowSizePolicy::User,
            size: PhysicalSize::new(960, 600),
            scale_factor: 1.0,
            test_font: None,
        };
        let mut root = RenderRoot::new(widget.erased(), |_| {}, options);
        theme::register_fonts(&mut root);
        let (layers, _) = root.redraw();
        let mut renderer = Renderer::new(0);
        renderer
            .render(&layers, 960, 600, 1.0, theme::background())
            .unwrap_or_else(|e| panic!("failed to render tags + done badge for {id}: {e:?}"));
        assert!(renderer.png().len() > 2_000);
    }
    theme::apply_setting("light", false, "");
}
