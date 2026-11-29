use aquilum_core::kanban::{InlineSpan, KanbanBoard, parse_inline_links};
use masonry::app::RenderRoot;
use masonry::core::{ErasedAction, NewWidget, WidgetId};
use masonry::kurbo::{Point, Rect};

use super::super::{App, Outcome, Popup};
use crate::i18n::{t, t_with};
use crate::ui::editor::{TextAction, TextEditor};
use crate::ui::handle::Handle;
use crate::ui::icons;
use crate::ui::kanban::{KanbanAction, KanbanMenuTarget, KanbanPrompt, KanbanView};
use crate::ui::menu::{Entry, Menu, MenuChoice};
use crate::ui::note::{TitleAction, TitleField};
use crate::ui::style;
use crate::ui::widgets::Pressed;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::app) enum KanbanCommand {
    RenameColumn(usize),
    AddCard(usize),
    ToggleDoneColumn(usize),
    MoveColumnLeft(usize),
    MoveColumnRight(usize),
    DeleteColumn(usize),
    EditCard(usize, usize),
    AddSubtask(usize, usize),
    ConvertToNote(usize, usize),
    MoveCardTo(usize, usize, usize),
    MoveCardUp(usize, usize),
    MoveCardDown(usize, usize),
    DeleteCard(usize, usize),
    EditSubtask(usize, usize, usize),
    DeleteSubtask(usize, usize, usize),
}

impl App {
    fn is_kanban_widget(&self, id: WidgetId) -> bool {
        if let Some(filter) = &self.kanban.filter
            && (id == filter.field.id() || id == filter.hide_completed.id() || id == filter.close)
        {
            return true;
        }
        let Some(ids) = &self.kanban.ids else {
            return self.kanban.prompt.as_ref().is_some_and(|(h, _)| h.id() == id);
        };
        id == ids.back
            || id == ids.forward
            || id == ids.filter_button
            || id == ids.add_column
            || id == ids.source_toggle
            || id == ids.more
            || id == ids.title.id()
            || id == ids.title_box.id()
            || id == ids.board.id()
            || self.kanban.prompt.as_ref().is_some_and(|(h, _)| h.id() == id)
    }

    pub(in crate::app) fn on_kanban_action(&mut self, root: &mut RenderRoot, id: WidgetId, action: &ErasedAction) -> Option<Outcome> {
        if !self.is_kanban_widget(id) {
            return None;
        }

        if let Some((field_id, hide_id, close_id)) = self
            .kanban
            .filter
            .as_ref()
            .map(|f| (f.field.id(), f.hide_completed.id(), f.close))
        {
            if id == field_id {
                match action.downcast_ref::<TextAction>() {
                    Some(TextAction::Changed(query)) => {
                        let query = query.clone();
                        self.set_kanban_filter(root, query, self.kanban.hide_completed, false);
                    }
                    Some(TextAction::Cancelled) => self.close_kanban_filter(root),
                    _ => {}
                }
                return Some(Outcome::default());
            }
            if id == hide_id && action.downcast_ref::<Pressed>().is_some() {
                let query = self.kanban.filter_query.clone();
                let hide = !self.kanban.hide_completed;
                self.set_kanban_filter(root, query, hide, false);
                return Some(Outcome::default());
            }
            if id == close_id && action.downcast_ref::<Pressed>().is_some() {
                self.close_kanban_filter(root);
                return Some(Outcome::default());
            }
        }

        if let Some((handle, target)) = self.kanban.prompt.clone().filter(|(h, _)| h.id() == id) {
            if let Some(text_action) = action.downcast_ref::<TextAction>() {
                match text_action {
                    TextAction::Entered(answer) => self.commit_kanban_prompt(root, handle, target, answer),
                    TextAction::Cancelled => self.close_kanban_prompt(root),
                    _ => {}
                }
                return Some(Outcome::default());
            }
        }

        let ids = self.kanban.ids.as_ref()?;
        if id == ids.board.id()
            && let Some(kanban_action) = action.downcast_ref::<KanbanAction>()
        {
            return Some(self.handle_kanban_action(root, kanban_action.clone()));
        }

        if id == ids.title.id() {
            match action.downcast_ref::<TextAction>() {
                Some(TextAction::Changed(text)) => {
                    let empty = text.is_empty();
                    ids.title_box.edit(root, |mut field| TitleField::set_empty(&mut field, empty));
                }
                Some(TextAction::Entered(text)) => {
                    let text = text.clone();
                    self.commit_title(root, &text);
                    if let Some(ids) = &self.kanban.ids {
                        root.focus_on(Some(ids.board.id()));
                    }
                }
                _ => {}
            }
            return Some(Outcome::default());
        }

        if id == ids.title_box.id() && action.downcast_ref::<TitleAction>().is_some() {
            let text = ids.title.get(root).map(|t| t.inner().text()).unwrap_or_default();
            self.commit_title(root, &text);
            return Some(Outcome::default());
        }

        if action.downcast_ref::<Pressed>().is_some() {
            if id == ids.back {
                return Some(self.navigate(root, -1));
            }
            if id == ids.forward {
                return Some(self.navigate(root, 1));
            }
            if id == ids.filter_button {
                if self.kanban.filter.is_some() {
                    self.close_kanban_filter(root);
                } else {
                    self.open_kanban_filter(root);
                }
                return Some(Outcome::default());
            }
            if id == ids.add_column {
                self.open_kanban_prompt(root, KanbanPrompt::AddColumn, "");
                return Some(Outcome::default());
            }
            if id == ids.source_toggle {
                self.toggle_kanban_source(root);
                return Some(Outcome::default());
            }
            if id == ids.more {
                let trigger = root.get_widget(id).map_or(Rect::ZERO, |w| w.ctx().bounding_box());
                self.open_note_actions_menu(root, trigger);
                return Some(Outcome::default());
            }
        }

        None
    }

    fn handle_kanban_action(&mut self, root: &mut RenderRoot, action: KanbanAction) -> Outcome {
        match action {
            KanbanAction::ToggleCard { col, card } => {
                self.apply_kanban_edit(root, true, |board| board.toggle_card(col, card));
            }
            KanbanAction::ToggleSubtask { col, card, sub } => {
                self.apply_kanban_edit(root, true, |board| board.toggle_subtask(col, card, sub));
            }
            KanbanAction::OpenLink { target, new_tab } => {
                let title = self.open_target(root, crate::links::Target::Wiki(target), new_tab);
                return Outcome { title, ..Outcome::default() };
            }
            KanbanAction::FilterTag(tag) => {
                let token = if tag.starts_with('#') { tag } else { format!("#{tag}") };
                let next = if self.kanban.filter_query.trim().eq_ignore_ascii_case(&token) {
                    String::new()
                } else {
                    token
                };
                self.set_kanban_filter(root, next, self.kanban.hide_completed, true);
            }
            KanbanAction::Prompt { target, text } => {
                self.open_kanban_prompt(root, target, &text);
            }
            KanbanAction::PromptClosed => {
                self.kanban.prompt = None;
                self.show_suggest(root, None);
            }
            KanbanAction::Menu { at, target } => {
                self.open_kanban_menu(root, at, target);
            }
            KanbanAction::DeleteSubtask { col, card, sub } => {
                self.apply_kanban_edit(root, true, |board| board.delete_subtask(col, card, sub));
            }
            KanbanAction::MoveCard {
                from_col,
                from_idx,
                to_col,
                to_idx,
            } => {
                self.apply_kanban_edit(root, true, |board| board.move_card_auto_done(from_col, from_idx, to_col, to_idx));
            }
            KanbanAction::MoveColumn { from, to } => {
                self.apply_kanban_edit(root, true, |board| board.move_column(from, to));
            }
            KanbanAction::Undo { redo } => {
                self.kanban_undo(root, redo);
            }
        }
        Outcome::default()
    }

    pub(in crate::app) fn open_kanban_prompt(&mut self, root: &mut RenderRoot, target: KanbanPrompt, initial: &str) {
        let Some(ids) = &self.kanban.ids else { return };
        let board_handle = ids.board;
        let suggest_links = matches!(
            target,
            KanbanPrompt::AddCard(_)
                | KanbanPrompt::EditCard(_, _)
                | KanbanPrompt::AddSubtask(_, _)
                | KanbanPrompt::EditSubtask(_, _, _)
        );
        let mut field = TextEditor::single_line(initial).styled(|| style::ui_text(20.0));
        if suggest_links {
            let path = self.note.as_ref().map(|n| n.path.clone());
            let resolver = self.resolver(path.as_deref());
            field = field.suggesting_links().with_resolver(resolver);
        }
        let editor = NewWidget::new(field).with_class(style::FIELD);
        let handle = Handle::of(&editor);
        let framed = KanbanView::prompt_frame(editor);
        board_handle.edit(root, |mut v| KanbanView::set_prompt(&mut v, target, framed));
        self.kanban.prompt = Some((handle, target));
        root.focus_on(Some(handle.id()));
        if !initial.is_empty() {
            handle.edit(root, |mut e| {
                let len = e.widget.len();
                TextEditor::select_byte_range(&mut e, 0, len);
            });
        }
    }

    pub(in crate::app) fn close_kanban_prompt(&mut self, root: &mut RenderRoot) {
        self.kanban.prompt = None;
        self.show_suggest(root, None);
        if let Some(ids) = &self.kanban.ids {
            ids.board.edit(root, |mut v| KanbanView::close_prompt(&mut v));
            root.focus_on(Some(ids.board.id()));
        }
    }

    fn commit_kanban_prompt(&mut self, root: &mut RenderRoot, _handle: Handle<TextEditor>, target: KanbanPrompt, answer: &str) {
        let trimmed = answer.trim();
        if trimmed.is_empty() {
            self.close_kanban_prompt(root);
            return;
        }
        let text = trimmed.to_owned();
        let sequential = matches!(target, KanbanPrompt::AddCard(_) | KanbanPrompt::AddSubtask(_, _));
        self.close_kanban_prompt(root);

        let changed = match target {
            KanbanPrompt::AddColumn => self.apply_kanban_edit(root, true, |board| {
                board.add_column(text);
                true
            }),
            KanbanPrompt::RenameColumn(col) => self.apply_kanban_edit(root, true, |board| board.rename_column(col, text)),
            KanbanPrompt::AddCard(col) => self.apply_kanban_edit(root, true, |board| board.add_card(col, text).is_some()),
            KanbanPrompt::EditCard(col, card) => self.apply_kanban_edit(root, true, |board| board.edit_card(col, card, text)),
            KanbanPrompt::AddSubtask(col, card) => self.apply_kanban_edit(root, true, |board| board.add_subtask(col, card, text).is_some()),
            KanbanPrompt::EditSubtask(col, card, sub) => self.apply_kanban_edit(root, true, |board| board.edit_subtask(col, card, sub, text)),
        };

        if changed && sequential {
            self.open_kanban_prompt(root, target, "");
        }
    }

    fn open_kanban_menu(&mut self, root: &mut RenderRoot, at: Point, target: KanbanMenuTarget) {
        let Some(ids) = &self.kanban.ids else { return };
        let Some(board) = ids.board.get(root).map(|b| b.inner().board().clone()) else {
            return;
        };

        let mut items: Vec<(KanbanCommand, String, icons::Icon, bool, bool)> = Vec::new();
        let title = match target {
            KanbanMenuTarget::Column(col) => {
                let total_cols = board.columns.len();
                let done_label = if board.is_done_column(col) {
                    t("kanban.autoCompleteColumnOff")
                } else {
                    t("kanban.autoCompleteColumn")
                };
                items.push((KanbanCommand::RenameColumn(col), t("kanban.renameColumn"), icons::PENCIL, false, false));
                items.push((KanbanCommand::AddCard(col), t("kanban.addCard"), icons::PLUS, false, false));
                items.push((KanbanCommand::ToggleDoneColumn(col), done_label, icons::CHECK, false, true));
                items.push((KanbanCommand::MoveColumnLeft(col), t("kanban.moveLeft"), icons::ARROW_LEFT, col == 0, true));
                items.push((KanbanCommand::MoveColumnRight(col), t("kanban.moveRight"), icons::ARROW_RIGHT, col + 1 >= total_cols, false));
                items.push((KanbanCommand::DeleteColumn(col), t("kanban.deleteColumn"), icons::TRASH, false, true));
                t("kanban.columnActions")
            }
            KanbanMenuTarget::Card(col, card) => {
                let col_len = board.columns.get(col).map_or(0, |c| c.cards.len());
                items.push((KanbanCommand::EditCard(col, card), t("kanban.editCard"), icons::PENCIL, false, false));
                items.push((KanbanCommand::AddSubtask(col, card), t("kanban.addSubtask"), icons::PLUS, false, false));
                items.push((KanbanCommand::ConvertToNote(col, card), t("kanban.convertToNote"), icons::FILE_TEXT, false, true));

                let mut first_move = true;
                for (dest_col, dest) in board.columns.iter().enumerate() {
                    if dest_col == col {
                        continue;
                    }
                    let label = t_with("kanban.moveTo", &[("column", &dest.title)]);
                    items.push((KanbanCommand::MoveCardTo(col, card, dest_col), label, icons::ARROW_RIGHT, false, first_move));
                    first_move = false;
                }
                if col_len > 1 {
                    items.push((KanbanCommand::MoveCardUp(col, card), t("kanban.moveUp"), icons::ARROW_UP, card == 0, true));
                    items.push((KanbanCommand::MoveCardDown(col, card), t("kanban.moveDown"), icons::ARROW_DOWN, card + 1 >= col_len, false));
                }
                items.push((KanbanCommand::DeleteCard(col, card), t("kanban.deleteCard"), icons::TRASH, false, true));
                t("kanban.cardActions")
            }
            KanbanMenuTarget::Subtask(col, card, sub) => {
                items.push((KanbanCommand::EditSubtask(col, card, sub), t("kanban.editSubtask"), icons::PENCIL, false, false));
                items.push((KanbanCommand::DeleteSubtask(col, card, sub), t("kanban.deleteSubtask"), icons::TRASH, false, true));
                t("kanban.subtaskActions")
            }
        };

        let entries: Vec<Entry<'_>> = items
            .iter()
            .map(|(_, label, icon, disabled, divided)| Entry {
                label,
                icon: Some(*icon),
                disabled: *disabled,
                divided: *divided,
            })
            .collect();
        let menu = Menu::entries(&title, &entries);
        let commands: Vec<KanbanCommand> = items.into_iter().map(|(cmd, ..)| cmd).collect();
        self.show_menu(root, menu, Rect::from_points(at, at), |layer| Popup::KanbanMenu { layer, commands });
    }

    pub(in crate::app) fn on_kanban_menu(&mut self, root: &mut RenderRoot, layer: WidgetId, commands: Vec<KanbanCommand>, action: &ErasedAction) -> Outcome {
        let Some(choice) = action.downcast_ref::<MenuChoice>() else {
            self.popup = Some(Popup::KanbanMenu { layer, commands });
            return Outcome::default();
        };
        let MenuChoice::Item(index) = choice else {
            return Outcome::default();
        };
        root.remove_layer(layer);
        let Some(&command) = commands.get(*index) else {
            return Outcome::default();
        };
        let title = self.run_kanban_command(root, command);
        Outcome { title, ..Outcome::default() }
    }

    pub(in crate::app) fn run_kanban_command(&mut self, root: &mut RenderRoot, command: KanbanCommand) -> bool {
        let current_board = self
            .kanban
            .ids
            .as_ref()
            .and_then(|ids| ids.board.get(root))
            .map(|b| b.inner().board().clone());
        match command {
            KanbanCommand::RenameColumn(col) => {
                let initial = current_board
                    .as_ref()
                    .and_then(|b| b.columns.get(col))
                    .map(|c| c.title.clone())
                    .unwrap_or_default();
                self.open_kanban_prompt(root, KanbanPrompt::RenameColumn(col), &initial);
                false
            }
            KanbanCommand::AddCard(col) => {
                self.open_kanban_prompt(root, KanbanPrompt::AddCard(col), "");
                false
            }
            KanbanCommand::ToggleDoneColumn(col) => {
                self.apply_kanban_edit(root, true, |b| b.toggle_done_column(col));
                false
            }
            KanbanCommand::MoveColumnLeft(col) => {
                if col > 0 {
                    self.apply_kanban_edit(root, true, |b| b.move_column(col, col - 1));
                }
                false
            }
            KanbanCommand::MoveColumnRight(col) => {
                self.apply_kanban_edit(root, true, |b| b.move_column(col, col + 1));
                false
            }
            KanbanCommand::DeleteColumn(col) => {
                self.apply_kanban_edit(root, true, |b| b.delete_column(col));
                false
            }
            KanbanCommand::EditCard(col, card) => {
                let initial = current_board
                    .as_ref()
                    .and_then(|b| b.columns.get(col))
                    .and_then(|c| c.cards.get(card))
                    .map(|c| c.title.clone())
                    .unwrap_or_default();
                self.open_kanban_prompt(root, KanbanPrompt::EditCard(col, card), &initial);
                false
            }
            KanbanCommand::AddSubtask(col, card) => {
                self.open_kanban_prompt(root, KanbanPrompt::AddSubtask(col, card), "");
                false
            }
            KanbanCommand::ConvertToNote(col, card) => self.convert_card_to_note(root, col, card),
            KanbanCommand::MoveCardTo(col, card, dest_col) => {
                self.apply_kanban_edit(root, true, |b| {
                    let to_idx = b.columns.get(dest_col).map_or(0, |c| c.cards.len());
                    b.move_card_auto_done(col, card, dest_col, to_idx)
                });
                false
            }
            KanbanCommand::MoveCardUp(col, card) => {
                if card > 0 {
                    self.apply_kanban_edit(root, true, |b| b.move_card(col, card, col, card - 1));
                }
                false
            }
            KanbanCommand::MoveCardDown(col, card) => {
                self.apply_kanban_edit(root, true, |b| b.move_card(col, card, col, card + 1));
                false
            }
            KanbanCommand::DeleteCard(col, card) => {
                self.apply_kanban_edit(root, true, |b| b.delete_card(col, card));
                false
            }
            KanbanCommand::EditSubtask(col, card, sub) => {
                let initial = current_board
                    .as_ref()
                    .and_then(|b| b.columns.get(col))
                    .and_then(|c| c.cards.get(card))
                    .and_then(|c| c.subtasks.get(sub))
                    .map(|s| s.title.clone())
                    .unwrap_or_default();
                self.open_kanban_prompt(root, KanbanPrompt::EditSubtask(col, card, sub), &initial);
                false
            }
            KanbanCommand::DeleteSubtask(col, card, sub) => {
                self.apply_kanban_edit(root, true, |b| b.delete_subtask(col, card, sub));
                false
            }
        }
    }

    fn convert_card_to_note(&mut self, root: &mut RenderRoot, col: usize, card_idx: usize) -> bool {
        let board = KanbanBoard::parse(&self.text.to_string());
        let Some(card) = board.columns.get(col).and_then(|c| c.cards.get(card_idx)) else {
            return false;
        };

        let mut parts = Vec::new();
        let mut tags = Vec::new();
        for span in parse_inline_links(&card.title) {
            match span {
                InlineSpan::Text(s) => parts.push(s),
                InlineSpan::WikiLink { display, .. } => parts.push(display),
                InlineSpan::Tag(tag) => tags.push(if tag.starts_with('#') { tag } else { format!("#{tag}") }),
            }
        }
        let raw_title = parts.concat().split_whitespace().collect::<Vec<_>>().join(" ");
        let note_title = if raw_title.is_empty() {
            card.title.trim().to_owned()
        } else {
            raw_title
        };
        if note_title.is_empty() {
            return false;
        }

        let mut content = format!("# {note_title}\n");
        if !card.subtasks.is_empty() {
            content.push('\n');
            for sub in &card.subtasks {
                let mark = if sub.done { "x" } else { " " };
                content.push_str(&format!("- [{mark}] {}\n", sub.title));
            }
        }

        let Some(folder) = self
            .note
            .as_ref()
            .and_then(|n| n.path.parent().map(std::path::Path::to_path_buf))
            .or_else(|| self.tree.root().map(|v| crate::vault_files::notes_dir(&self.workspace.core, v)))
        else {
            return false;
        };

        match crate::file_ops::create_note_with(&self.workspace.core, &folder, Some(&note_title), &content) {
            Ok(path) => {
                let stem = path
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or(note_title);
                let new_title = if tags.is_empty() {
                    format!("[[{stem}]]")
                } else {
                    format!("[[{stem}]] {}", tags.join(" "))
                };
                self.apply_kanban_edit(root, true, |b| {
                    let Some(c) = b.columns.get_mut(col).and_then(|col| col.cards.get_mut(card_idx)) else {
                        return false;
                    };
                    c.title = new_title;
                    c.subtasks.clear();
                    true
                });
                self.tree.paths_changed(root, std::slice::from_ref(&path));
                self.open_in(root, path, true)
            }
            Err(error) => {
                report!("card not converted: {error}");
                false
            }
        }
    }
}
