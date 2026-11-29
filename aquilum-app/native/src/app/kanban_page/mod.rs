pub mod actions;

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use aquilum_core::kanban::KanbanBoard;
use masonry::app::RenderRoot;
use masonry::core::{NewWidget, Widget};

use super::App;
use crate::i18n::t;
use crate::ui::editor::TextEditor;
use crate::ui::handle::Handle;
use crate::ui::kanban::{self, KanbanFilterIds, KanbanIds, KanbanPageView, KanbanPrompt, KanbanView, format_summary};
use crate::ui::search::Placeholder;
use crate::ui::widgets::{Label, Slot, TextButton};

const UNDO_LIMIT: usize = 100;

pub(in crate::app) use actions::KanbanCommand;

#[derive(Default)]
pub(in crate::app) struct KanbanState {
    pub ids: Option<KanbanIds>,
    pub filter: Option<KanbanFilterIds>,
    pub filter_query: String,
    pub hide_completed: bool,
    pub source_mode: HashSet<PathBuf>,
    pub prompt: Option<(Handle<TextEditor>, KanbanPrompt)>,
    undo_stack: Vec<String>,
    redo_stack: Vec<String>,
    active_path: Option<PathBuf>,
}

impl KanbanState {
    pub fn in_source_mode(&self, path: Option<&Path>) -> bool {
        path.is_some_and(|p| self.source_mode.contains(p))
    }

    pub fn can_undo(&self, redo: bool) -> bool {
        if redo {
            !self.redo_stack.is_empty()
        } else {
            !self.undo_stack.is_empty()
        }
    }

    fn clear_history(&mut self) {
        self.undo_stack.clear();
        self.redo_stack.clear();
    }
}

impl App {
    pub(in crate::app) fn is_kanban(&self) -> bool {
        self.fields().is_some_and(|fields| fields.is_kanban())
    }

    pub(in crate::app) fn kanban_active(&self) -> bool {
        self.kanban.ids.is_some()
    }

    pub(in crate::app) fn should_show_kanban(&self) -> bool {
        let path = self.note.as_ref().map(|n| n.path.as_path());
        self.is_kanban() && !self.kanban.in_source_mode(path)
    }

    pub(in crate::app) fn kanban_widget(&mut self) -> NewWidget<dyn Widget> {
        let path = self.note.as_ref().map(|n| n.path.clone());
        if self.kanban.active_path != path {
            self.kanban.active_path = path.clone();
            self.kanban.clear_history();
            self.kanban.filter_query.clear();
            self.kanban.hide_completed = false;
        }
        self.kanban.filter = None;
        self.kanban.prompt = None;

        let file_name = path
            .as_deref()
            .and_then(Path::file_name)
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let title = path
            .as_deref()
            .and_then(Path::file_stem)
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let board = KanbanBoard::parse(&self.text.to_string());
        let view = KanbanPageView {
            file_name: &file_name,
            title: &title,
            board,
            can_back: self.navigation.can_back(),
            can_forward: self.navigation.can_forward(),
            compact: self.compact(),
        };
        let (page, ids) = kanban::page(view);
        self.kanban.ids = Some(ids);
        page.erased()
    }

    pub(in crate::app) fn leave_kanban(&mut self) {
        self.kanban.ids = None;
        self.kanban.filter = None;
        self.kanban.filter_query.clear();
        self.kanban.hide_completed = false;
        self.kanban.prompt = None;
        self.kanban.active_path = None;
        self.kanban.clear_history();
    }

    pub(in crate::app) fn open_kanban_filter(&mut self, root: &mut RenderRoot) {
        let Some(ids) = &self.kanban.ids else { return };
        if self.kanban.filter.is_none() {
            let count = ids
                .board
                .get(root)
                .map(|b| kanban_filter_count(b.inner().board(), &self.kanban.filter_query, self.kanban.hide_completed))
                .unwrap_or_default();
            let (bar, filter_ids) = kanban::filter_bar(&self.kanban.filter_query, self.kanban.hide_completed, &count);
            ids.filter_slot.edit(root, |mut slot| Slot::set_child(&mut slot, bar));
            self.kanban.filter = Some(filter_ids);
        }
        let field = self.kanban.filter.as_ref().map(|f| f.field.id());
        root.focus_on(field);
    }

    pub(in crate::app) fn close_kanban_filter(&mut self, root: &mut RenderRoot) {
        self.kanban.filter = None;
        self.kanban.filter_query.clear();
        self.kanban.hide_completed = false;
        if let Some(ids) = &self.kanban.ids {
            ids.filter_slot.edit(root, |mut slot| Slot::clear(&mut slot));
            ids.board.edit(root, |mut v| KanbanView::set_filter(&mut v, String::new(), false));
            root.focus_on(Some(ids.board.id()));
        }
    }

    pub(in crate::app) fn set_kanban_filter(
        &mut self,
        root: &mut RenderRoot,
        query: String,
        hide_completed: bool,
        sync_field: bool,
    ) {
        let Some(ids) = &self.kanban.ids else { return };
        self.kanban.filter_query = query.clone();
        self.kanban.hide_completed = hide_completed;
        let board_id = ids.board;
        let filter_slot = ids.filter_slot;

        board_id.edit(root, |mut v| KanbanView::set_filter(&mut v, query.clone(), hide_completed));
        let count = board_id
            .get(root)
            .map(|b| kanban_filter_count(b.inner().board(), &query, hide_completed))
            .unwrap_or_default();

        if self.kanban.filter.is_none() && (!query.is_empty() || hide_completed) {
            let (bar, filter_ids) = kanban::filter_bar(&query, hide_completed, &count);
            filter_slot.edit(root, |mut slot| Slot::set_child(&mut slot, bar));
            self.kanban.filter = Some(filter_ids);
            return;
        }

        if let Some(filter) = &self.kanban.filter {
            if sync_field {
                filter.field.edit(root, |mut e| TextEditor::reset_text(&mut e, &query));
            }
            filter.placeholder.edit(root, |mut p| Placeholder::set_empty(&mut p, query.is_empty()));
            filter.hide_completed.edit(root, |mut b| TextButton::set_pressed(&mut b, hide_completed));
            filter.count.edit(root, |mut label| Label::set_text(&mut label, &count));
        }
    }

    pub(in crate::app) fn sync_kanban(&mut self, root: &mut RenderRoot) {
        if !self.should_show_kanban() {
            self.render_note(root);
            return;
        }
        let Some(ids) = &self.kanban.ids else { return };
        let board = KanbanBoard::parse(&self.text.to_string());
        let summary = format_summary(&board);
        let count = kanban_filter_count(&board, &self.kanban.filter_query, self.kanban.hide_completed);
        ids.board.edit(root, |mut view| KanbanView::set_board(&mut view, board));
        ids.summary.edit(root, |mut label| Label::set_text(&mut label, &summary));
        if let Some(filter) = &self.kanban.filter {
            filter.count.edit(root, |mut label| Label::set_text(&mut label, &count));
        }
    }

    pub(in crate::app) fn toggle_kanban_source(&mut self, root: &mut RenderRoot) {
        let Some(path) = self.note.as_ref().map(|n| n.path.clone()) else {
            return;
        };
        if !self.kanban.source_mode.remove(&path) {
            self.kanban.source_mode.insert(path);
        }
        self.render_note(root);
    }

    pub(in crate::app) fn create_kanban_in(&mut self, root: &mut RenderRoot, folder: &Path) -> bool {
        let folder = match self.tree.root() {
            Some(vault) if vault == folder => crate::vault_files::notes_dir(&self.workspace.core, vault),
            _ => folder.to_path_buf(),
        };
        let starter = KanbanBoard::starter(&[
            &t("kanban.colTodo"),
            &t("kanban.colInProgress"),
            &t("kanban.colDone"),
        ]);
        match crate::file_ops::create_note_with(&self.workspace.core, &folder, None, &starter) {
            Ok(path) => {
                self.tree.paths_changed(root, std::slice::from_ref(&path));
                self.tree.reveal(root, &path);
                let opened = self.open(root, path.clone());
                self.tree.start_rename(root, path);
                opened
            }
            Err(error) => {
                report!("kanban not created: {error}");
                false
            }
        }
    }

    pub(in crate::app) fn apply_kanban_edit(
        &mut self,
        root: &mut RenderRoot,
        record_undo: bool,
        edit: impl FnOnce(&mut KanbanBoard) -> bool,
    ) -> bool {
        let current = self.text.to_string();
        let mut board = KanbanBoard::parse(&current);
        if !edit(&mut board) {
            return false;
        }
        let next_str = board.to_markdown();
        if next_str == current {
            return false;
        }

        if record_undo {
            if self.kanban.undo_stack.len() >= UNDO_LIMIT {
                self.kanban.undo_stack.remove(0);
            }
            self.kanban.undo_stack.push(current);
            self.kanban.redo_stack.clear();
        }

        self.apply_kanban_text(root, &next_str, Some(board));
        true
    }

    pub(in crate::app) fn kanban_undo(&mut self, root: &mut RenderRoot, redo: bool) {
        let next = if redo {
            self.kanban.redo_stack.pop()
        } else {
            self.kanban.undo_stack.pop()
        };
        let Some(next_str) = next else { return };
        let current = self.text.to_string();
        if redo {
            self.kanban.undo_stack.push(current);
        } else {
            self.kanban.redo_stack.push(current);
        }
        self.apply_kanban_text(root, &next_str, None);
    }

    fn apply_kanban_text(&mut self, root: &mut RenderRoot, next_str: &str, parsed: Option<KanbanBoard>) {
        let next = crop::Rope::from(next_str);
        if let Some(note) = &mut self.note {
            let change = crate::rope::changed(&self.text, &next);
            note.touch(change.at..change.at + change.removed, change.inserted);
            note.edit();
        }
        self.text = next;

        if let Some(ids) = &self.kanban.ids {
            let board = parsed.unwrap_or_else(|| KanbanBoard::parse(next_str));
            let summary = format_summary(&board);
            let count = kanban_filter_count(&board, &self.kanban.filter_query, self.kanban.hide_completed);
            ids.board.edit(root, |mut view| KanbanView::set_board(&mut view, board));
            ids.summary.edit(root, |mut label| Label::set_text(&mut label, &summary));
            if let Some(filter) = &self.kanban.filter {
                filter.count.edit(root, |mut label| Label::set_text(&mut label, &count));
            }
        }
    }
}

fn kanban_filter_count(board: &KanbanBoard, query: &str, hide_completed: bool) -> String {
    if query.trim().is_empty() && !hide_completed {
        return String::new();
    }
    let shown: usize = board
        .columns
        .iter()
        .map(|col| col.cards.iter().filter(|card| card.matches_filter(query, hide_completed)).count())
        .sum();
    format!("{shown}/{}", board.total_cards())
}
