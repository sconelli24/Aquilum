use super::*;
use crate::app::palette::{Item, entries};
use crate::ui::kanban::KanbanAction;

const BOARD: &str = "\
---
type: kanban
---

## Por hacer
- [ ] Revisar [[Objetivo]]
  - [ ] Subtarea 1

## Hecho
- [x] Inicializar tablero
";

#[test]
fn kanban_note_opens_in_board_view_and_supports_toggles_prompts_undo_links_and_source_mode() {
    let mut h = Harness::new();
    let target_note = h.write_note("Objetivo.md", "# Objetivo\n");
    let board_path = h.write_note("Semana.md", BOARD);
    h.app.tree.paths_changed(&mut h.root, &[target_note.clone(), board_path.clone()]);
    assert!(h.open(board_path.clone()));
    h.settle();

    assert!(h.app.kanban_active(), "kanban board view should be active");
    assert!(h.app.note_ids.is_none(), "markdown editor should not be mounted while in board view");
    assert!(entries(false, Some(true)).iter().any(|e| matches!(e.item, Item::ToggleKanban(true))));

    // Toggle card 0 in column 0
    let board_id = h.app.kanban.ids.as_ref().unwrap().board.id();
    let _ = h.app.on_action(&mut h.root, board_id, Box::new(KanbanAction::ToggleCard { col: 0, card: 0 }));
    h.settle();
    assert!(h.app.text.to_string().contains("- [x] Revisar [[Objetivo]]"));

    // Toggle subtask 0
    let _ = h.app.on_action(&mut h.root, board_id, Box::new(KanbanAction::ToggleSubtask { col: 0, card: 0, sub: 0 }));
    h.settle();
    assert!(h.app.text.to_string().contains("  - [x] Subtarea 1"));

    // Undo and Redo
    let _ = h.app.on_action(&mut h.root, board_id, Box::new(KanbanAction::Undo { redo: false }));
    h.settle();
    assert!(h.app.text.to_string().contains("  - [ ] Subtarea 1"));
    let _ = h.app.on_action(&mut h.root, board_id, Box::new(KanbanAction::Undo { redo: true }));
    h.settle();
    assert!(h.app.text.to_string().contains("  - [x] Subtarea 1"));

    // Add a card via inline prompt + Enter
    let _ = h.app.on_action(
        &mut h.root,
        board_id,
        Box::new(KanbanAction::Prompt {
            target: crate::ui::kanban::KanbanPrompt::AddCard(0),
            text: String::new(),
        }),
    );
    h.settle();
    assert!(h.app.kanban.prompt.is_some());
    h.type_text("Nueva tarea semanal");
    h.key(Key::Named(NamedKey::Enter), Modifiers::empty());
    h.settle();
    assert!(h.app.text.to_string().contains("- [ ] Nueva tarea semanal"));
    // Sequential prompt stays open; Escape closes it
    assert!(h.app.kanban.prompt.is_some());
    h.key(Key::Named(NamedKey::Escape), Modifiers::empty());
    h.settle();
    assert!(h.app.kanban.prompt.is_none());

    // Toggle to Markdown source mode and back
    h.app.toggle_kanban_source(&mut h.root);
    h.settle();
    assert!(!h.app.kanban_active(), "should be in markdown source mode");
    assert!(h.app.note_ids.is_some(), "markdown note editor should be mounted");
    assert!(entries(false, Some(false)).iter().any(|e| matches!(e.item, Item::ToggleKanban(false))));

    h.app.toggle_kanban_source(&mut h.root);
    h.settle();
    assert!(h.app.kanban_active(), "should switch back to kanban board view");

    // Clicking [[Objetivo]] opens Objetivo.md
    let board_id = h.app.kanban.ids.as_ref().unwrap().board.id();
    let _ = h.app.on_action(
        &mut h.root,
        board_id,
        Box::new(KanbanAction::OpenLink {
            target: "Objetivo".to_owned(),
            new_tab: false,
        }),
    );
    h.settle();
    assert_eq!(h.app.note.as_ref().map(|n| n.path.clone()), Some(target_note));
}

#[test]
fn clicking_inside_open_inline_card_prompt_keeps_focus_and_moves_caret() {
    let mut h = Harness::new();
    let board_path = h.write_note("Semana.md", BOARD);
    h.app.tree.paths_changed(&mut h.root, std::slice::from_ref(&board_path));
    assert!(h.open(board_path));
    h.settle();

    let board_id = h.app.kanban.ids.as_ref().unwrap().board.id();
    let _ = h.app.on_action(
        &mut h.root,
        board_id,
        Box::new(KanbanAction::Prompt {
            target: crate::ui::kanban::KanbanPrompt::EditCard(0, 0),
            text: "Revisar tarea".to_owned(),
        }),
    );
    h.settle();

    let editor_id = h.app.kanban.prompt.as_ref().expect("prompt open").0.id();
    assert_eq!(h.root.focused_widget(), Some(editor_id));

    let editor_rect = h.root.get_widget(editor_id).unwrap().ctx().bounding_box();
    // Click near the middle of the inline TextEditor to place the caret mid-word
    h.click(editor_rect.x0 + 28.0, editor_rect.center().y);
    assert!(h.app.kanban.prompt.is_some(), "clicking inside prompt must not dismiss it");
    assert_eq!(h.root.focused_widget(), Some(editor_id), "inline editor must keep focus");

    h.type_text("X");
    h.key(Key::Named(NamedKey::Enter), Modifiers::empty());
    h.settle();
    let updated = h.app.text.to_string();
    assert!(
        updated.contains("X") && updated.contains("tarea") && !updated.contains("Revisar"),
        "expected X inserted inside Revisar in {updated}"
    );
}

#[test]
fn dragging_cards_and_columns_reorders_board_and_escape_cancels() {
    let mut h = Harness::new();
    let board_path = h.write_note("Semana.md", BOARD);
    h.app.tree.paths_changed(&mut h.root, std::slice::from_ref(&board_path));
    assert!(h.open(board_path));
    h.settle();

    let board_rect = h.root.get_widget(h.app.kanban.ids.as_ref().unwrap().board.id()).unwrap().ctx().bounding_box();

    // Drag card 0 from column 0 ("Por hacer") into column 1 ("Hecho")
    let card_from = (board_rect.x0 + 180.0, board_rect.y0 + 95.0);
    let card_to = (board_rect.x0 + 480.0, board_rect.y0 + 95.0);
    h.drag_with(card_from, card_to, MOUSE);
    h.settle();

    let md_after_card = h.app.text.to_string();
    let done_pos = md_after_card.find("## Hecho").unwrap();
    let moved_pos = md_after_card.find("- [ ] Revisar [[Objetivo]]").unwrap();
    assert!(moved_pos > done_pos, "card should have moved into Hecho:\n{md_after_card}");

    // Undo via Ctrl+Z restores it to column 0
    h.key(Key::Character("z".into()), Modifiers::CONTROL);
    h.settle();
    let md_undone = h.app.text.to_string();
    assert!(md_undone.find("- [ ] Revisar [[Objetivo]]").unwrap() < md_undone.find("## Hecho").unwrap());

    // Drag column 0 header past column 1 to reorder columns
    let col_from = (board_rect.x0 + 140.0, board_rect.y0 + 36.0);
    let col_to = (board_rect.x0 + 560.0, board_rect.y0 + 36.0);
    h.drag_with(col_from, col_to, MOUSE);
    h.settle();

    let md_after_col = h.app.text.to_string();
    assert!(
        md_after_col.find("## Hecho").unwrap() < md_after_col.find("## Por hacer").unwrap(),
        "Hecho should now come before Por hacer:\n{md_after_col}"
    );

    // Start dragging column 0 again and cancel with Escape -> board unchanged
    let mut state = PointerState { ..pointer_at(col_from.0, col_from.1, 1.0) };
    state.buttons.insert(PointerButton::Primary);
    h.app.pointer_event(
        &mut h.root,
        PointerEvent::Down(PointerButtonEvent {
            pointer: MOUSE,
            button: Some(PointerButton::Primary),
            state: state.clone(),
        }),
    );
    state.position = masonry::dpi::PhysicalPosition::new(col_to.0, col_to.1);
    h.app.pointer_event(&mut h.root, moved(MOUSE, state.clone()));
    h.escape();
    state.buttons.remove(PointerButton::Primary);
    h.app.pointer_event(
        &mut h.root,
        PointerEvent::Up(PointerButtonEvent {
            pointer: MOUSE,
            button: Some(PointerButton::Primary),
            state,
        }),
    );
    h.settle();
    assert_eq!(h.app.text.to_string(), md_after_col, "Escape must cancel drag without mutating board");
}

#[test]
fn kanban_filter_bar_tags_and_hide_completed() {
    let md = "\
---
type: kanban
---

## Pendiente
- [x] Terminada #sprint
- [ ] Activa #sprint
- [ ] Otra #docs
";
    let mut h = Harness::new();
    let board_path = h.write_note("Tablero.md", md);
    h.app.tree.paths_changed(&mut h.root, std::slice::from_ref(&board_path));
    assert!(h.open(board_path));
    h.settle();

    // Ctrl+F opens Kanban filter bar
    h.app.open_find(&mut h.root);
    h.settle();
    assert!(h.app.kanban.filter.is_some());
    let filter_field_id = h.app.kanban.filter.as_ref().unwrap().field.id();
    assert_eq!(h.root.focused_widget(), Some(filter_field_id));

    // Clicking a #tag pill filters the board to that tag and syncs the filter bar
    let board_id = h.app.kanban.ids.as_ref().unwrap().board.id();
    let _ = h.app.on_action(&mut h.root, board_id, Box::new(KanbanAction::FilterTag("#sprint".to_owned())));
    h.settle();
    assert_eq!(h.app.kanban.filter_query, "#sprint");
    assert_eq!(
        h.app.kanban.filter.as_ref().unwrap().field.get(&h.root).unwrap().inner().text(),
        "#sprint"
    );

    // Toggle hide_completed button in filter bar -> only card index 1 remains visible
    let hide_id = h.app.kanban.filter.as_ref().unwrap().hide_completed.id();
    let _ = h.app.on_action(&mut h.root, hide_id, Box::new(crate::ui::widgets::Pressed));
    h.settle();
    assert!(h.app.kanban.hide_completed);
    let count_label = h.app.kanban.filter.as_ref().unwrap().count.get(&h.root).unwrap().inner().text().to_owned();
    assert_eq!(count_label, "1/3");

    // Clicking checkbox on the only visible card toggles card_idx 1 ("Activa #sprint") in Markdown
    let (visible_len, (card_idx, cb)) = {
        let board_ref = h.app.kanban.ids.as_ref().unwrap().board.get(&h.root).unwrap();
        let view = board_ref.inner();
        (view.visible_count(0).unwrap(), view.visible_card_checkbox(0, 0).unwrap())
    };
    assert_eq!(visible_len, 1);
    assert_eq!(card_idx, 1);
    let board_rect = h.root.get_widget(board_id).unwrap().ctx().bounding_box();
    h.click(board_rect.x0 + cb.x, board_rect.y0 + cb.y);
    assert!(h.app.text.to_string().contains("- [x] Activa #sprint"));

    // Closing filter restores all cards and clears query
    let close_id = h.app.kanban.filter.as_ref().unwrap().close;
    let _ = h.app.on_action(&mut h.root, close_id, Box::new(crate::ui::widgets::Pressed));
    h.settle();
    assert!(h.app.kanban.filter.is_none());
    assert!(h.app.kanban.filter_query.is_empty());
    assert!(!h.app.kanban.hide_completed);
}

#[test]
fn kanban_prompt_wikilink_autocomplete() {
    let mut h = Harness::new();
    let plan_note = h.write_note("Weekly Plan.md", "# Weekly Plan\n");
    let board_path = h.write_note("Semana.md", BOARD);
    h.app.tree.paths_changed(&mut h.root, &[plan_note, board_path.clone()]);
    assert!(h.open(board_path));
    h.settle();

    let board_id = h.app.kanban.ids.as_ref().unwrap().board.id();
    let _ = h.app.on_action(
        &mut h.root,
        board_id,
        Box::new(KanbanAction::Prompt {
            target: crate::ui::kanban::KanbanPrompt::AddCard(0),
            text: String::new(),
        }),
    );
    h.settle();
    assert!(h.app.kanban.prompt.is_some());

    h.type_text("Revisar [[We");
    for _ in 0..200 {
        h.app.on_core_events(&mut h.root);
        let _ = h.root.redraw();
        if h.app.suggest_layer.is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(h.app.suggest_layer.is_some(), "expected wikilink suggest popup inside Kanban prompt");

    // First Enter accepts the suggestion without closing the prompt
    h.key(Key::Named(NamedKey::Enter), Modifiers::empty());
    h.settle();
    let prompt_text = h.app.kanban.prompt.as_ref().expect("prompt still open").0.get(&h.root).unwrap().inner().text();
    assert_eq!(prompt_text, "Revisar [[Weekly Plan]]");

    // Second Enter submits the card
    h.key(Key::Named(NamedKey::Enter), Modifiers::empty());
    h.settle();
    assert!(h.app.text.to_string().contains("- [ ] Revisar [[Weekly Plan]]"));
}

#[test]
fn kanban_convert_card_to_note() {
    let md = "\
---
type: kanban
---

## Por hacer
- [ ] Disenar API #backend #urgente
  - [ ] Endpoints REST
  - [x] Esquema DB
";
    let mut h = Harness::new();
    let board_path = h.write_note("Semana.md", md);
    h.app.tree.paths_changed(&mut h.root, std::slice::from_ref(&board_path));
    assert!(h.open(board_path.clone()));
    h.settle();

    let outcome = h.app.run_kanban_command(&mut h.root, crate::app::kanban_page::KanbanCommand::ConvertToNote(0, 0));
    assert!(outcome, "converting card to note should switch to the newly created tab and change title");
    h.settle();

    let created_path = h.app.note.as_ref().map(|n| n.path.clone()).expect("active tab is the created note");
    assert_ne!(created_path, board_path);
    assert_eq!(created_path.file_stem().and_then(|s| s.to_str()), Some("Disenar API"));
    let note_content = std::fs::read_to_string(&created_path).expect("created note on disk");
    assert!(note_content.contains("# Disenar API"));
    assert!(note_content.contains("- [ ] Endpoints REST"));
    assert!(note_content.contains("- [x] Esquema DB"));

    let board_on_disk = std::fs::read_to_string(&board_path).expect("board saved");
    assert!(board_on_disk.contains("- [ ] [[Disenar API]] #backend #urgente"));
    assert!(!board_on_disk.contains("Endpoints REST"));
}

#[test]
fn kanban_done_column_auto_completes_moved_cards() {
    let mut h = Harness::new();
    let board_path = h.write_note("Semana.md", BOARD);
    h.app.tree.paths_changed(&mut h.root, std::slice::from_ref(&board_path));
    assert!(h.open(board_path));
    h.settle();

    let _ = h.app.run_kanban_command(&mut h.root, crate::app::kanban_page::KanbanCommand::ToggleDoneColumn(1));
    h.settle();
    assert!(h.app.text.to_string().contains("kanban_done: Hecho"));

    let board_id = h.app.kanban.ids.as_ref().unwrap().board.id();
    let _ = h.app.on_action(
        &mut h.root,
        board_id,
        Box::new(KanbanAction::MoveCard {
            from_col: 0,
            from_idx: 0,
            to_col: 1,
            to_idx: 1,
        }),
    );
    h.settle();

    let md = h.app.text.to_string();
    assert!(
        md.contains("- [x] Revisar [[Objetivo]]"),
        "card moved into done column should be auto-checked:\n{md}"
    );
}
