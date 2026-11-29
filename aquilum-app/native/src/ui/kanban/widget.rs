use aquilum_core::kanban::KanbanBoard;
use masonry::accesskit::{Node, Role};
use masonry::core::{
    AccessCtx, ChildrenIds, CursorIcon, EventCtx, LayoutCtx, MeasureCtx, NewWidget, PaintCtx, PointerEvent, PropertiesMut, PropertiesRef, QueryCtx, RegisterCtx,
    TextEvent, Update, UpdateCtx, Widget, WidgetMut, WidgetPod,
};
use masonry::imaging::Painter;
use masonry::kurbo::{Axis, Point, RoundedRect, Size, Stroke};
use masonry::layout::{LenReq, Length};

use super::layout::{column_header_drag_at, compute_board_layout};
use super::{Asking, DragState, HoverTarget, KanbanAction, KanbanPrompt, KanbanView};
use crate::i18n::t;
use crate::ui::theme;

const PROMPT_RADIUS: f64 = 6.0;
const PROMPT_PAD_X: f64 = 8.0;
const PROMPT_PAD_Y: f64 = 5.0;
const EDGE_ZONE_X: f64 = 56.0;
const EDGE_ZONE_Y: f64 = 48.0;
const EDGE_SPEED_X: f64 = 640.0;
const EDGE_SPEED_Y: f64 = 480.0;

/// Crisp bordered frame for an in-place [`TextEditor`] prompt on the board.
pub struct PromptFrame {
    child: WidgetPod<dyn Widget>,
}

impl PromptFrame {
    pub fn new(child: NewWidget<dyn Widget>) -> NewWidget<Self> {
        NewWidget::new(PromptFrame { child: child.to_pod() })
    }
}

impl Widget for PromptFrame {
    type Action = masonry::core::NoAction;

    fn on_pointer_event(&mut self, ctx: &mut EventCtx<'_>, _props: &mut PropertiesMut<'_>, event: &PointerEvent) {
        if matches!(
            event,
            PointerEvent::Down(_) | PointerEvent::Up(_) | PointerEvent::Move(_) | PointerEvent::Scroll(_)
        ) {
            ctx.set_handled();
        }
    }

    fn register_children(&mut self, ctx: &mut RegisterCtx<'_>) {
        ctx.register_child(&mut self.child);
    }

    fn measure(&mut self, ctx: &mut MeasureCtx<'_>, _props: &PropertiesRef<'_>, axis: Axis, _len_req: LenReq, _cross: Option<Length>) -> Length {
        ctx.context_size().length(axis).unwrap_or(Length::ZERO)
    }

    fn layout(&mut self, ctx: &mut LayoutCtx<'_>, _props: &PropertiesRef<'_>, size: Size) {
        let inner = Size::new((size.width - PROMPT_PAD_X * 2.0).max(1.0), (size.height - PROMPT_PAD_Y * 2.0).max(1.0));
        ctx.run_layout(&mut self.child, inner);
        ctx.place_child(&mut self.child, Point::new(PROMPT_PAD_X, PROMPT_PAD_Y));
    }

    fn paint(&mut self, ctx: &mut PaintCtx<'_>, _props: &PropertiesRef<'_>, painter: &mut Painter<'_>) {
        let tm = theme::current();
        let shape = RoundedRect::from_rect(ctx.content_box(), PROMPT_RADIUS);
        painter.fill(shape, tm.editor_bg).draw();
        painter.stroke(shape, &Stroke::new(2.0), tm.border_focus).draw();
    }

    fn accessibility_role(&self) -> Role {
        Role::Group
    }

    fn accessibility(&mut self, _ctx: &mut AccessCtx<'_>, _props: &PropertiesRef<'_>, _node: &mut Node) {}

    fn children_ids(&self) -> ChildrenIds {
        ChildrenIds::from_slice(&[self.child.id()])
    }
}

impl KanbanView {
    pub fn board(&self) -> &KanbanBoard {
        &self.board
    }

    pub fn set_board(this: &mut WidgetMut<'_, Self>, board: KanbanBoard) {
        let widget = &mut *this.widget;
        widget.board = board;
        widget.col_scroll.resize(widget.board.columns.len(), 0.0);
        widget.collapsed_subtasks.retain(|&(c, i)| {
            widget
                .board
                .columns
                .get(c)
                .and_then(|col| col.cards.get(i))
                .is_some()
        });
        widget.layout_cache = None;
        widget.hover = None;
        widget.drag = None;
        this.ctx.request_layout();
        this.ctx.request_paint_only();
        this.ctx.request_post_paint();
    }

    pub fn set_filter(this: &mut WidgetMut<'_, Self>, query: String, hide_completed: bool) {
        let widget = &mut *this.widget;
        if widget.filter_query == query && widget.hide_completed == hide_completed {
            return;
        }
        widget.filter_query = query;
        widget.hide_completed = hide_completed;
        widget.layout_cache = None;
        widget.hover = None;
        widget.drag = None;
        this.ctx.request_layout();
        this.ctx.request_paint_only();
        this.ctx.request_post_paint();
    }

    pub fn set_prompt(this: &mut WidgetMut<'_, Self>, target: KanbanPrompt, editor: NewWidget<dyn Widget>) {
        if let Some(old) = this.widget.asking.take() {
            this.ctx.remove_child(old.pod);
        }
        this.widget.asking = Some(Asking { target, pod: editor.to_pod() });
        this.ctx.children_changed();
        this.ctx.request_layout();
    }

    pub fn close_prompt(this: &mut WidgetMut<'_, Self>) {
        if let Some(old) = this.widget.asking.take() {
            this.ctx.remove_child(old.pod);
            this.ctx.children_changed();
            this.ctx.request_layout();
        }
    }

    pub(super) fn ensure_layout(&mut self, ctx: &mut EventCtx<'_>) {
        let current_gen = theme::generation();
        if self.theme_gen != current_gen {
            self.theme_gen = current_gen;
            self.layout_cache = None;
        }
        if self.layout_cache.is_none() {
            let empty_label = t("kanban.emptyColumn");
            let no_matches_label = t("kanban.noMatches");
            let (font_cx, layout_cx) = ctx.text_contexts();
            self.layout_cache = Some(compute_board_layout(
                &self.board,
                self.size,
                &mut self.scroll_x,
                &mut self.col_scroll,
                &self.collapsed_subtasks,
                &self.filter_query,
                self.hide_completed,
                font_cx,
                layout_cx,
                &empty_label,
                &no_matches_label,
            ));
        }
    }

    pub(super) fn edge_scroll_velocity(&self) -> (f64, Option<(usize, f64)>) {
        let Some(drag) = &self.drag else {
            return (0.0, None);
        };
        if !drag.is_active() {
            return (0.0, None);
        }
        let Some(layout) = &self.layout_cache else {
            return (0.0, None);
        };
        let (pointer, is_card) = match drag {
            DragState::Card { current, .. } => (*current, true),
            DragState::Column { current, .. } => (*current, false),
        };

        let mut vx = 0.0;
        if layout.max_scroll_x > 0.5 && self.size.width > EDGE_ZONE_X * 2.0 {
            if pointer.x < EDGE_ZONE_X && self.scroll_x > 0.1 {
                let t = ((EDGE_ZONE_X - pointer.x) / EDGE_ZONE_X).clamp(0.0, 1.0);
                vx = -EDGE_SPEED_X * t;
            } else if pointer.x > self.size.width - EDGE_ZONE_X && self.scroll_x < layout.max_scroll_x - 0.1 {
                let t = ((pointer.x - (self.size.width - EDGE_ZONE_X)) / EDGE_ZONE_X).clamp(0.0, 1.0);
                vx = EDGE_SPEED_X * t;
            }
        }

        let mut vy = None;
        if is_card {
            for (c_idx, col) in layout.columns.iter().enumerate() {
                if pointer.x < col.outer.x0 || pointer.x > col.outer.x1 || col.max_scroll_y <= 0.5 {
                    continue;
                }
                let vp = col.cards_viewport;
                let cur = self.col_scroll.get(c_idx).copied().unwrap_or(0.0);
                if pointer.y < vp.y0 + EDGE_ZONE_Y && cur > 0.1 {
                    let t = ((vp.y0 + EDGE_ZONE_Y - pointer.y) / EDGE_ZONE_Y).clamp(0.0, 1.0);
                    vy = Some((c_idx, -EDGE_SPEED_Y * t));
                } else if pointer.y > vp.y1 - EDGE_ZONE_Y && cur < col.max_scroll_y - 0.1 {
                    let t = ((pointer.y - (vp.y1 - EDGE_ZONE_Y)) / EDGE_ZONE_Y).clamp(0.0, 1.0);
                    vy = Some((c_idx, EDGE_SPEED_Y * t));
                }
                break;
            }
        }

        (vx, vy)
    }
}

impl Widget for KanbanView {
    type Action = KanbanAction;

    fn on_pointer_event(&mut self, ctx: &mut EventCtx<'_>, _props: &mut PropertiesMut<'_>, event: &PointerEvent) {
        self.pointer(ctx, event);
    }

    fn on_text_event(&mut self, ctx: &mut EventCtx<'_>, _props: &mut PropertiesMut<'_>, event: &TextEvent) {
        if let TextEvent::Keyboard(key) = event {
            self.key(ctx, key);
        }
    }

    fn on_anim_frame(&mut self, ctx: &mut UpdateCtx<'_>, _props: &mut PropertiesMut<'_>, interval: u64) {
        let (vx, vy) = self.edge_scroll_velocity();
        if vx == 0.0 && vy.is_none() {
            return;
        }
        let dt = (interval as f64 / 1e9).min(0.05);
        let mut changed = false;

        if vx != 0.0
            && let Some(max_x) = self.layout_cache.as_ref().map(|l| l.max_scroll_x)
        {
            let next = (self.scroll_x + vx * dt).clamp(0.0, max_x);
            if (next - self.scroll_x).abs() > 0.05 {
                self.scroll_x = next;
                changed = true;
            }
        }

        if let Some((col, speed_y)) = vy
            && let Some(max_y) = self.layout_cache.as_ref().and_then(|l| l.columns.get(col)).map(|c| c.max_scroll_y)
            && let Some(slot) = self.col_scroll.get_mut(col)
        {
            let next = (*slot + speed_y * dt).clamp(0.0, max_y);
            if (next - *slot).abs() > 0.05 {
                *slot = next;
                changed = true;
            }
        }

        if changed {
            let empty_label = t("kanban.emptyColumn");
            let no_matches_label = t("kanban.noMatches");
            {
                let (font_cx, layout_cx) = ctx.text_contexts();
                self.layout_cache = Some(compute_board_layout(
                    &self.board,
                    self.size,
                    &mut self.scroll_x,
                    &mut self.col_scroll,
                    &self.collapsed_subtasks,
                    &self.filter_query,
                    self.hide_completed,
                    font_cx,
                    layout_cx,
                    &empty_label,
                    &no_matches_label,
                ));
            }
            self.refresh_drag_target();
            ctx.request_anim_frame();
            ctx.request_paint_only();
            ctx.request_post_paint();
        }
    }

    fn update(&mut self, ctx: &mut UpdateCtx<'_>, _props: &mut PropertiesMut<'_>, event: &Update) {
        if let Update::FontsChanged = event {
            self.layout_cache = None;
            ctx.request_layout();
            ctx.request_paint_only();
        }
    }

    fn register_children(&mut self, ctx: &mut RegisterCtx<'_>) {
        if let Some(asking) = &mut self.asking {
            ctx.register_child(&mut asking.pod);
        }
    }

    fn measure(&mut self, ctx: &mut MeasureCtx<'_>, _props: &PropertiesRef<'_>, axis: Axis, _len_req: LenReq, _cross: Option<Length>) -> Length {
        ctx.context_size().length(axis).unwrap_or(Length::ZERO)
    }

    fn layout(&mut self, ctx: &mut LayoutCtx<'_>, _props: &PropertiesRef<'_>, size: Size) {
        self.size = size;
        ctx.set_clip_path(size.to_rect());
        let empty_label = t("kanban.emptyColumn");
        let no_matches_label = t("kanban.noMatches");
        {
            let (font_cx, layout_cx) = ctx.text_contexts();
            self.layout_cache = Some(compute_board_layout(
                &self.board,
                size,
                &mut self.scroll_x,
                &mut self.col_scroll,
                &self.collapsed_subtasks,
                &self.filter_query,
                self.hide_completed,
                font_cx,
                layout_cx,
                &empty_label,
                &no_matches_label,
            ));
        }
        if let Some(asking) = &mut self.asking
            && let Some(rect) = self.layout_cache.as_ref().and_then(|l| l.prompt_rect(&asking.target, size))
        {
            ctx.run_layout(&mut asking.pod, rect.size());
            ctx.place_child(&mut asking.pod, rect.origin());
        }
    }

    fn paint(&mut self, ctx: &mut PaintCtx<'_>, _props: &PropertiesRef<'_>, painter: &mut Painter<'_>) {
        self.paint_board(ctx, painter);
    }

    fn post_paint(&mut self, ctx: &mut PaintCtx<'_>, _props: &PropertiesRef<'_>, painter: &mut Painter<'_>) {
        self.paint_drag_overlay(ctx, painter);
    }

    fn get_cursor(&self, _ctx: &QueryCtx<'_>, pos: Point) -> CursorIcon {
        if self.drag.as_ref().is_some_and(DragState::is_active) {
            return CursorIcon::Grabbing;
        }
        let Some(layout) = &self.layout_cache else {
            return CursorIcon::Default;
        };
        let hit = layout.hit_test(pos);
        match hit {
            Some(
                HoverTarget::ColumnMenu(_)
                | HoverTarget::AddCard(_)
                | HoverTarget::AddColumn
                | HoverTarget::CardCheckbox(_, _)
                | HoverTarget::CardMenu(_, _)
                | HoverTarget::CardLink(_, _, _)
                | HoverTarget::CardTag(_, _, _)
                | HoverTarget::SubtaskToggle(_, _)
                | HoverTarget::SubtaskAdd(_, _)
                | HoverTarget::SubtaskCheckbox(_, _, _)
                | HoverTarget::SubtaskLink(_, _, _, _)
                | HoverTarget::SubtaskTag(_, _, _, _)
                | HoverTarget::SubtaskDelete(_, _, _)
                | HoverTarget::HScrollThumb
                | HoverTarget::VScrollThumb(_),
            ) => CursorIcon::Pointer,
            _ if column_header_drag_at(layout, pos).is_some() => CursorIcon::Grab,
            _ => CursorIcon::Default,
        }
    }

    fn accepts_focus(&self) -> bool {
        true
    }

    fn accessibility_role(&self) -> Role {
        Role::Region
    }

    fn accessibility(&mut self, _ctx: &mut AccessCtx<'_>, _props: &PropertiesRef<'_>, node: &mut Node) {
        node.set_label(t("kanban.title"));
    }

    fn children_ids(&self) -> ChildrenIds {
        let ids: Vec<_> = self.asking.iter().map(|a| a.pod.id()).collect();
        ChildrenIds::from_slice(&ids)
    }
}
