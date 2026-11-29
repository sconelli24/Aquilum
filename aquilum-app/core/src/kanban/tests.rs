use super::{InlineSpan, KanbanBoard, parse_inline_links};

#[test]
fn parses_and_round_trips_obsidian_style_board() {
    let source = "\
---
kanban-plugin: board
---

## To Do
- [ ] Planificar semana [[Proyecto Alpha]]
  - [x] Revisar objetivos
  - [ ] Definir prioridades
- [ ] Leer [[Docs/Guia|la guía]]

## In Progress
- [ ] Implementar parser
\t- [ ] Escribir tests

## Done
- [x] Configurar repo

***

%% kanban:settings
```
{\"kanban-plugin\":\"board\"}
```
%%
";

    let board = KanbanBoard::parse(source);
    assert_eq!(board.columns.len(), 3);
    assert_eq!(board.columns[0].title, "To Do");
    assert_eq!(board.columns[0].cards.len(), 2);
    assert_eq!(board.columns[0].cards[0].title, "Planificar semana [[Proyecto Alpha]]");
    assert!(!board.columns[0].cards[0].done);
    assert_eq!(board.columns[0].cards[0].subtasks.len(), 2);
    assert!(board.columns[0].cards[0].subtasks[0].done);
    assert_eq!(board.columns[0].cards[0].subtasks[0].indent, "  ");
    assert_eq!(board.columns[1].cards[0].subtasks[0].indent, "\t");
    assert!(board.columns[2].cards[0].done);
    assert!(board.epilogue.contains("%% kanban:settings"));
    assert_eq!(board.total_cards(), 4);
    assert_eq!(board.done_cards(), 1);
    assert_eq!(board.to_markdown(), source);
}

#[test]
fn preserves_crlf_and_code_fences_with_h2() {
    let source = "---\r\ntype: kanban\r\n---\r\n\r\nIntro\r\n\r\n## Backlog\r\n- [ ] Tarea\r\n  ```md\r\n  ## No es columna\r\n  ```\r\n";
    let board = KanbanBoard::parse(source);
    assert_eq!(board.line_ending, "\r\n");
    assert_eq!(board.columns.len(), 1);
    assert_eq!(board.columns[0].cards[0].extra_lines.len(), 3);
    assert_eq!(board.to_markdown(), source);
}

#[test]
fn preserves_trailing_raw_text_in_columns() {
    let source = "---\ntype: kanban\n---\n\n## Notas\n- [ ] Primera\nTexto suelto en columna\n";
    let board = KanbanBoard::parse(source);
    assert_eq!(board.columns[0].cards.len(), 1);
    assert_eq!(board.columns[0].trailing_raw, vec!["Texto suelto en columna"]);
    assert_eq!(board.to_markdown(), source);
}

#[test]
fn mutations_update_columns_cards_and_subtasks() {
    let md = KanbanBoard::starter(&["Por hacer", "En progreso", "Hecho"]);
    let mut board = KanbanBoard::parse(&md);
    assert_eq!(board.columns.len(), 3);

    let c0 = board.add_card(0, "Revisar PR [[Backend]]".into()).unwrap();
    let s0 = board.add_subtask(0, c0, "Correr tests".into()).unwrap();
    assert!(board.toggle_subtask(0, c0, s0));
    assert_eq!(board.columns[0].cards[0].subtask_counts(), (1, 1));

    assert!(board.move_card(0, 0, 1, 0));
    assert_eq!(board.columns[0].cards.len(), 0);
    assert_eq!(board.columns[1].cards.len(), 1);

    assert!(board.toggle_card(1, 0));
    assert!(board.columns[1].cards[0].done);

    assert!(board.rename_column(1, "Haciendo".into()));
    assert_eq!(board.columns[1].title, "Haciendo");

    assert!(board.move_column(2, 0));
    assert_eq!(board.columns[0].title, "Hecho");

    assert!(board.edit_subtask(2, 0, 0, "Correr suite completa".into()));
    assert!(board.delete_subtask(2, 0, 0));
    assert!(board.columns[2].cards[0].subtasks.is_empty());

    assert!(board.edit_card(2, 0, "PR revisado".into()));
    assert!(board.delete_card(2, 0));
    assert!(board.delete_column(0));
    assert_eq!(board.columns.len(), 2);
}

#[test]
fn parses_inline_wikilinks_with_aliases_anchors_and_code_spans() {
    let spans = parse_inline_links("Ver [[Nota]], [[Carpeta/Plan#Lunes|Plan lunes]], `[[Ignorado]]` y \\[[Escapado]]");
    assert_eq!(
        spans,
        vec![
            InlineSpan::Text("Ver ".into()),
            InlineSpan::WikiLink {
                target: "Nota".into(),
                display: "Nota".into(),
            },
            InlineSpan::Text(", ".into()),
            InlineSpan::WikiLink {
                target: "Carpeta/Plan#Lunes".into(),
                display: "Plan lunes".into(),
            },
            InlineSpan::Text(", `[[Ignorado]]` y \\[[Escapado]]".into()),
        ]
    );
    assert_eq!(parse_inline_links("Sin links [[ ]]"), vec![InlineSpan::Text("Sin links [[ ]]".into())]);
}

#[test]
fn parses_inline_tags_and_ignores_numbers_anchors_and_code() {
    let spans = parse_inline_links("Fix #urgente en #trabajo/api-v2, `#ignorado`, #123 y [[Nota#Seccion]]");
    assert_eq!(
        spans,
        vec![
            InlineSpan::Text("Fix ".into()),
            InlineSpan::Tag("#urgente".into()),
            InlineSpan::Text(" en ".into()),
            InlineSpan::Tag("#trabajo/api-v2".into()),
            InlineSpan::Text(", `#ignorado`, #123 y ".into()),
            InlineSpan::WikiLink {
                target: "Nota#Seccion".into(),
                display: "Nota#Seccion".into(),
            },
        ]
    );
}

#[test]
fn filters_cards_by_text_tags_subtasks_and_completion() {
    let md = "\
---
type: kanban
---

## Semana
- [ ] Enviar informe #trabajo
  - [ ] Revisar métricas
- [x] Comprar café #personal
";
    let board = KanbanBoard::parse(md);
    let c0 = &board.columns[0].cards[0];
    let c1 = &board.columns[0].cards[1];

    assert!(c0.matches_filter("#trabajo informe", false));
    assert!(c0.matches_filter("métricas", false));
    assert!(!c0.matches_filter("#personal", false));
    assert!(c1.matches_filter("#personal", false));
    assert!(!c1.matches_filter("#personal", true));
    assert!(c0.matches_filter("", true));
}

#[test]
fn done_columns_persist_in_frontmatter_sync_on_rename_and_auto_complete_cards() {
    let md = KanbanBoard::starter(&["Por hacer", "En progreso", "Hecho"]);
    let mut board = KanbanBoard::parse(&md);

    assert!(board.toggle_done_column(2));
    assert!(board.is_done_column(2));
    assert!(!board.is_done_column(0));
    assert!(board.to_markdown().contains("kanban_done: Hecho"));

    // Renaming a done column keeps it marked as done
    assert!(board.rename_column(2, "Terminado".into()));
    assert!(board.is_done_column(2));
    assert!(board.to_markdown().contains("kanban_done: Terminado"));

    // Moving a card into a done column auto-checks it
    board.add_card(0, "Preparar demo".into());
    assert!(board.move_card_auto_done(0, 0, 2, 0));
    assert!(board.columns[2].cards[0].done);

    // Toggling off removes kanban_done line cleanly
    assert!(board.toggle_done_column(2));
    assert!(!board.is_done_column(2));
    assert!(!board.to_markdown().contains("kanban_done:"));
}
