//! Native Kanban board widget and page chrome.
//!
//! Draws columns, cards, wikilink spans, and collapsible subtasks directly on a dedicated
//! [`KanbanView`] widget and mounts at most one inline [`PromptFrame`] editor for fast
//! in-place additions and renames.

mod input;
pub(crate) mod layout;
mod page;
mod paint;
#[cfg(test)]
mod tests;
mod widget;

use std::collections::HashSet;
use std::time::Instant;

use aquilum_core::kanban::KanbanBoard;
use masonry::core::{NewWidget, Widget, WidgetPod};
use masonry::kurbo::{Point, Rect, Size, Vec2};

pub use page::{KanbanFilterIds, KanbanIds, KanbanPageView, filter_bar, format_summary, page};
pub use widget::PromptFrame;

#[derive(Clone, Debug, PartialEq)]
pub enum KanbanAction {
    ToggleCard { col: usize, card: usize },
    ToggleSubtask { col: usize, card: usize, sub: usize },
    OpenLink { target: String, new_tab: bool },
    Prompt { target: KanbanPrompt, text: String },
    PromptClosed,
    Menu { at: Point, target: KanbanMenuTarget },
    DeleteSubtask { col: usize, card: usize, sub: usize },
    MoveCard { from_col: usize, from_idx: usize, to_col: usize, to_idx: usize },
    MoveColumn { from: usize, to: usize },
    FilterTag(String),
    Undo { redo: bool },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KanbanPrompt {
    AddColumn,
    RenameColumn(usize),
    AddCard(usize),
    EditCard(usize, usize),
    AddSubtask(usize, usize),
    EditSubtask(usize, usize, usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KanbanMenuTarget {
    Column(usize),
    Card(usize, usize),
    Subtask(usize, usize, usize),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum HoverTarget {
    ColumnMenu(usize),
    AddCard(usize),
    AddColumn,
    Card(usize, usize),
    CardCheckbox(usize, usize),
    CardMenu(usize, usize),
    CardLink(usize, usize, String),
    CardTag(usize, usize, String),
    SubtaskToggle(usize, usize),
    SubtaskAdd(usize, usize),
    SubtaskCheckbox(usize, usize, usize),
    SubtaskLink(usize, usize, usize, String),
    SubtaskTag(usize, usize, usize, String),
    SubtaskDelete(usize, usize, usize),
    HScrollThumb,
    VScrollThumb(usize),
}

#[derive(Clone, Copy, Debug)]
enum ScrollDrag {
    Horizontal { start_x: f64, start_offset: f64 },
    Vertical { col: usize, start_y: f64, start_offset: f64 },
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CardDropTarget {
    pub to_col: usize,
    pub insert_slot: usize,
    pub move_to_idx: usize,
    pub indicator_rect: Rect,
    pub is_empty_col: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ColumnDropTarget {
    pub insert_slot: usize,
    pub move_to_col: usize,
    pub indicator_rect: Rect,
}

#[derive(Clone, Debug)]
pub(crate) enum DragState {
    Card {
        from_col: usize,
        from_idx: usize,
        start: Point,
        current: Point,
        grab_offset: Vec2,
        slop: f64,
        active: bool,
        target: Option<CardDropTarget>,
    },
    Column {
        from_col: usize,
        start: Point,
        current: Point,
        grab_offset_x: f64,
        slop: f64,
        active: bool,
        target: Option<ColumnDropTarget>,
    },
}

impl DragState {
    pub(crate) fn is_active(&self) -> bool {
        match self {
            DragState::Card { active, .. } | DragState::Column { active, .. } => *active,
        }
    }
}

struct Asking {
    target: KanbanPrompt,
    pod: WidgetPod<dyn Widget>,
}

/// Interactive Kanban board widget rendered with Masonry and Vello.
pub struct KanbanView {
    board: KanbanBoard,
    size: Size,
    scroll_x: f64,
    col_scroll: Vec<f64>,
    collapsed_subtasks: HashSet<(usize, usize)>,
    hover: Option<HoverTarget>,
    pointer: Option<Point>,
    scroll_drag: Option<ScrollDrag>,
    drag: Option<DragState>,
    asking: Option<Asking>,
    layout_cache: Option<layout::BoardLayout>,
    filter_query: String,
    hide_completed: bool,
    theme_gen: usize,
    last_click: Option<(Instant, Point)>,
}

impl KanbanView {
    pub fn new(board: KanbanBoard) -> NewWidget<Self> {
        let col_scroll = vec![0.0; board.columns.len()];
        NewWidget::new(KanbanView {
            board,
            size: Size::ZERO,
            scroll_x: 0.0,
            col_scroll,
            collapsed_subtasks: HashSet::new(),
            hover: None,
            pointer: None,
            scroll_drag: None,
            drag: None,
            asking: None,
            layout_cache: None,
            filter_query: String::new(),
            hide_completed: false,
            theme_gen: crate::ui::theme::generation(),
            last_click: None,
        })
    }

    pub fn prompt_frame(editor: NewWidget<crate::ui::editor::TextEditor>) -> NewWidget<dyn Widget> {
        PromptFrame::new(editor.erased()).erased()
    }

    #[cfg(test)]
    pub(crate) fn visible_count(&self, col: usize) -> Option<usize> {
        self.layout_cache.as_ref()?.columns.get(col).map(|c| c.cards.len())
    }

    #[cfg(test)]
    pub(crate) fn visible_card_checkbox(&self, col: usize, pos: usize) -> Option<(usize, Point)> {
        let card = self.layout_cache.as_ref()?.columns.get(col)?.cards.get(pos)?;
        Some((card.card_idx, card.checkbox_rect.center()))
    }
}
