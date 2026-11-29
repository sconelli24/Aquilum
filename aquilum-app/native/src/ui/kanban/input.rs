use std::time::{Duration, Instant};

use masonry::core::keyboard::{Key, KeyState, NamedKey};
use masonry::core::{EventCtx, KeyboardEvent, PointerEvent, PointerScrollEvent, ScrollDelta};
use masonry::kurbo::Point;

use super::layout::{
    card_drag_at, card_drop_target, card_for_double_click, column_drop_target, column_header_drag_at,
    menu_target_at,
};
use super::{DragState, HoverTarget, KanbanAction, KanbanPrompt, KanbanView, ScrollDrag};
use crate::ui::keymap::{self, pointer};

const DOUBLE_CLICK_TIME: Duration = Duration::from_millis(450);
const DOUBLE_CLICK_DIST: f64 = 6.0;

impl KanbanView {
    pub(super) fn inside_prompt(&self, local: Point) -> bool {
        let Some(asking) = &self.asking else {
            return false;
        };
        self.layout_cache
            .as_ref()
            .and_then(|l| l.prompt_rect(&asking.target, self.size))
            .is_some_and(|r| r.contains(local))
    }

    pub(super) fn refresh_drag_target(&mut self) {
        let Some(layout) = &self.layout_cache else {
            return;
        };
        match &mut self.drag {
            Some(DragState::Card {
                from_col,
                from_idx,
                current,
                active: true,
                target,
                ..
            }) => {
                *target = card_drop_target(layout, *from_col, *from_idx, *current);
            }
            Some(DragState::Column {
                from_col,
                current,
                active: true,
                target,
                ..
            }) => {
                *target = column_drop_target(layout, *from_col, *current);
            }
            _ => {}
        }
    }

    pub(super) fn dismiss_prompt(&mut self, ctx: &mut EventCtx<'_>) {
        if let Some(asking) = self.asking.take() {
            ctx.remove_child(asking.pod);
            ctx.children_changed();
            ctx.submit_action::<KanbanAction>(KanbanAction::PromptClosed);
        }
    }

    pub(super) fn pointer(&mut self, ctx: &mut EventCtx<'_>, event: &PointerEvent) {
        self.ensure_layout(ctx);

        match event {
            PointerEvent::Move(update) => {
                let local = ctx.local_position(update.current.position);
                self.pointer = Some(local);
                if self.drag_scroll(local) {
                    self.layout_cache = None;
                    ctx.request_paint_only();
                    ctx.request_post_paint();
                    return;
                }
                if let Some(drag) = &mut self.drag {
                    let mut became_active = false;
                    match drag {
                        DragState::Card {
                            start,
                            current,
                            slop,
                            active,
                            ..
                        }
                        | DragState::Column {
                            start,
                            current,
                            slop,
                            active,
                            ..
                        } => {
                            *current = local;
                            if !*active && start.distance(local) >= *slop {
                                *active = true;
                                became_active = true;
                            }
                        }
                    }
                    if became_active {
                        self.hover = None;
                        self.last_click = None;
                    }
                    if self.drag.as_ref().is_some_and(DragState::is_active) {
                        self.refresh_drag_target();
                        let (vx, vy) = self.edge_scroll_velocity();
                        if vx != 0.0 || vy.is_some() {
                            ctx.request_anim_frame();
                        }
                        ctx.request_paint_only();
                        ctx.request_post_paint();
                        ctx.set_handled();
                    }
                    return;
                }
                if self.inside_prompt(local) {
                    if self.hover.take().is_some() {
                        ctx.request_paint_only();
                    }
                    return;
                }
                let next_hover = self.layout_cache.as_ref().and_then(|l| l.hit_test(local));
                if next_hover != self.hover {
                    self.hover = next_hover;
                    ctx.request_paint_only();
                }
            }
            PointerEvent::Leave(_) => {
                self.pointer = None;
                if self.hover.take().is_some() {
                    ctx.request_paint_only();
                }
            }
            PointerEvent::Up(up) => {
                let local = ctx.local_position(up.state.position);
                if self.scroll_drag.take().is_some() {
                    ctx.request_paint_only();
                }
                if let Some(drag) = self.drag.take() {
                    match drag {
                        DragState::Card {
                            from_col,
                            from_idx,
                            active: true,
                            target: Some(target),
                            ..
                        } => {
                            remap_collapsed_after_card_move(
                                &mut self.collapsed_subtasks,
                                from_col,
                                from_idx,
                                target.to_col,
                                target.move_to_idx,
                            );
                            ctx.submit_action::<KanbanAction>(KanbanAction::MoveCard {
                                from_col,
                                from_idx,
                                to_col: target.to_col,
                                to_idx: target.move_to_idx,
                            });
                        }
                        DragState::Column {
                            from_col,
                            active: true,
                            target: Some(target),
                            ..
                        } => {
                            remap_after_column_move(
                                &mut self.collapsed_subtasks,
                                &mut self.col_scroll,
                                from_col,
                                target.move_to_col,
                            );
                            ctx.submit_action::<KanbanAction>(KanbanAction::MoveColumn {
                                from: from_col,
                                to: target.move_to_col,
                            });
                        }
                        _ => {}
                    }
                    self.hover = self.layout_cache.as_ref().and_then(|l| l.hit_test(local));
                    ctx.request_paint_only();
                    ctx.request_post_paint();
                    ctx.set_handled();
                }
            }
            PointerEvent::Cancel(_) => {
                let mut changed = self.scroll_drag.take().is_some();
                changed |= self.drag.take().is_some();
                if changed {
                    ctx.request_paint_only();
                    ctx.request_post_paint();
                }
            }
            PointerEvent::Scroll(PointerScrollEvent { delta, state, .. }) => {
                let local = ctx.local_position(state.position);
                let page = self.size.height.max(200.0);
                let d = crate::ui::scroll::pixels(delta, ctx.scale_factor(), page);
                let sideways = pointer::sideways(state.modifiers);
                let horizontal = sideways || d.x.abs() > d.y.abs();

                let mut changed = false;
                if horizontal {
                    let delta_x = if sideways && d.x == 0.0 { -d.y } else { -d.x };
                    changed = self.scroll_board_x(delta_x);
                } else {
                    let col_hit = self
                        .layout_cache
                        .as_ref()
                        .and_then(|l| l.columns.iter().position(|c| c.outer.contains(local)));
                    if let Some(c) = col_hit
                        && self.layout_cache.as_ref().is_some_and(|l| l.columns[c].max_scroll_y > 0.5)
                    {
                        changed = self.scroll_column_y(c, -d.y);
                    } else if self.layout_cache.as_ref().is_some_and(|l| l.max_scroll_x > 0.5) {
                        changed = self.scroll_board_x(-d.y);
                    }
                }
                if changed {
                    self.layout_cache = None;
                    let (font_cx, layout_cx) = ctx.text_contexts();
                    let empty_label = crate::i18n::t("kanban.emptyColumn");
                    let no_matches_label = crate::i18n::t("kanban.noMatches");
                    self.layout_cache = Some(super::layout::compute_board_layout(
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
                    if self.drag.as_ref().is_some_and(DragState::is_active) {
                        match &mut self.drag {
                            Some(DragState::Card { current, .. })
                            | Some(DragState::Column { current, .. }) => *current = local,
                            None => {}
                        }
                        self.hover = None;
                        self.refresh_drag_target();
                        ctx.request_post_paint();
                    } else {
                        self.hover = self.layout_cache.as_ref().and_then(|l| l.hit_test(local));
                    }
                    if self.asking.is_some() {
                        ctx.request_layout();
                    }
                    ctx.request_paint_only();
                    ctx.set_handled();
                } else if matches!(delta, ScrollDelta::LineDelta(_, _) | ScrollDelta::PixelDelta(_)) {
                    // Nothing scrolled; let parent handle if needed.
                }
            }
            PointerEvent::Down(down) if pointer::context(down.button) => {
                let local = ctx.local_position(down.state.position);
                if self.drag.take().is_some() {
                    ctx.request_paint_only();
                    ctx.request_post_paint();
                    ctx.set_handled();
                    return;
                }
                if self.inside_prompt(local) {
                    return;
                }
                self.dismiss_prompt(ctx);
                ctx.request_focus();
                if let Some(target) = self.layout_cache.as_ref().and_then(|l| menu_target_at(l, local)) {
                    ctx.submit_action::<KanbanAction>(KanbanAction::Menu {
                        at: ctx.to_window(local),
                        target,
                    });
                    ctx.set_handled();
                }
            }
            PointerEvent::Down(down) if pointer::press(down.button) => {
                let local = ctx.local_position(down.state.position);
                self.pointer = Some(local);
                let new_tab = keymap::action(down.state.modifiers);

                if self.inside_prompt(local) {
                    return;
                }
                if self.asking.is_some() {
                    self.dismiss_prompt(ctx);
                }

                let is_double = down.state.count >= 2
                    || self
                        .last_click
                        .is_some_and(|(at, prev)| at.elapsed() <= DOUBLE_CLICK_TIME && prev.distance(local) <= DOUBLE_CLICK_DIST);
                self.last_click = if is_double { None } else { Some((Instant::now(), local)) };

                let hit = self.layout_cache.as_ref().and_then(|l| l.hit_test(local));
                match hit {
                    Some(HoverTarget::HScrollThumb) => {
                        self.scroll_drag = Some(ScrollDrag::Horizontal {
                            start_x: local.x,
                            start_offset: self.scroll_x,
                        });
                        ctx.capture_pointer();
                        ctx.set_handled();
                        return;
                    }
                    Some(HoverTarget::VScrollThumb(col)) => {
                        self.scroll_drag = Some(ScrollDrag::Vertical {
                            col,
                            start_y: local.y,
                            start_offset: self.col_scroll.get(col).copied().unwrap_or(0.0),
                        });
                        ctx.capture_pointer();
                        ctx.set_handled();
                        return;
                    }
                    Some(HoverTarget::CardCheckbox(col, card)) => {
                        ctx.request_focus();
                        ctx.submit_action::<KanbanAction>(KanbanAction::ToggleCard { col, card });
                        ctx.set_handled();
                        return;
                    }
                    Some(HoverTarget::SubtaskCheckbox(col, card, sub)) => {
                        ctx.request_focus();
                        ctx.submit_action::<KanbanAction>(KanbanAction::ToggleSubtask { col, card, sub });
                        ctx.set_handled();
                        return;
                    }
                    Some(HoverTarget::CardLink(_, _, target)) | Some(HoverTarget::SubtaskLink(_, _, _, target)) => {
                        ctx.request_focus();
                        ctx.submit_action::<KanbanAction>(KanbanAction::OpenLink { target, new_tab });
                        ctx.set_handled();
                        return;
                    }
                    Some(HoverTarget::CardTag(_, _, tag)) | Some(HoverTarget::SubtaskTag(_, _, _, tag)) => {
                        ctx.request_focus();
                        ctx.submit_action::<KanbanAction>(KanbanAction::FilterTag(tag));
                        ctx.set_handled();
                        return;
                    }
                    Some(HoverTarget::SubtaskToggle(col, card)) => {
                        if !self.collapsed_subtasks.remove(&(col, card)) {
                            self.collapsed_subtasks.insert((col, card));
                        }
                        self.layout_cache = None;
                        ctx.request_layout();
                        ctx.request_paint_only();
                        ctx.set_handled();
                        return;
                    }
                    Some(HoverTarget::SubtaskAdd(col, card)) => {
                        ctx.submit_action::<KanbanAction>(KanbanAction::Prompt {
                            target: KanbanPrompt::AddSubtask(col, card),
                            text: String::new(),
                        });
                        ctx.set_handled();
                        return;
                    }
                    Some(HoverTarget::SubtaskDelete(col, card, sub)) => {
                        ctx.submit_action::<KanbanAction>(KanbanAction::DeleteSubtask { col, card, sub });
                        ctx.set_handled();
                        return;
                    }
                    Some(HoverTarget::ColumnMenu(col)) => {
                        ctx.request_focus();
                        ctx.submit_action::<KanbanAction>(KanbanAction::Menu {
                            at: ctx.to_window(local),
                            target: super::KanbanMenuTarget::Column(col),
                        });
                        ctx.set_handled();
                        return;
                    }
                    Some(HoverTarget::CardMenu(col, card)) => {
                        ctx.request_focus();
                        ctx.submit_action::<KanbanAction>(KanbanAction::Menu {
                            at: ctx.to_window(local),
                            target: super::KanbanMenuTarget::Card(col, card),
                        });
                        ctx.set_handled();
                        return;
                    }
                    Some(HoverTarget::AddCard(col)) => {
                        ctx.submit_action::<KanbanAction>(KanbanAction::Prompt {
                            target: KanbanPrompt::AddCard(col),
                            text: String::new(),
                        });
                        ctx.set_handled();
                        return;
                    }
                    Some(HoverTarget::AddColumn) => {
                        ctx.submit_action::<KanbanAction>(KanbanAction::Prompt {
                            target: KanbanPrompt::AddColumn,
                            text: String::new(),
                        });
                        ctx.set_handled();
                        return;
                    }
                    _ => {}
                }

                if is_double && let Some(target) = self.layout_cache.as_ref().and_then(|l| card_for_double_click(l, local)) {
                    let initial = match target {
                        KanbanPrompt::RenameColumn(c) => self.board.columns.get(c).map(|col| col.title.clone()).unwrap_or_default(),
                        KanbanPrompt::EditCard(c, i) => self
                            .board
                            .columns
                            .get(c)
                            .and_then(|col| col.cards.get(i))
                            .map(|card| card.title.clone())
                            .unwrap_or_default(),
                        KanbanPrompt::EditSubtask(c, i, s) => self
                            .board
                            .columns
                            .get(c)
                            .and_then(|col| col.cards.get(i))
                            .and_then(|card| card.subtasks.get(s))
                            .map(|sub| sub.title.clone())
                            .unwrap_or_default(),
                        _ => String::new(),
                    };
                    ctx.submit_action::<KanbanAction>(KanbanAction::Prompt { target, text: initial });
                    ctx.set_handled();
                    return;
                }

                if !is_double
                    && self.asking.is_none()
                    && let Some(layout) = &self.layout_cache
                {
                    let slop = pointer::drag_slop(down.pointer.pointer_type);
                    if let Some((col, card)) = card_drag_at(layout, local)
                        && let Some(card_origin) = layout.columns[col]
                            .cards
                            .iter()
                            .find(|c| c.card_idx == card)
                            .map(|c| c.rect.origin())
                    {
                        self.drag = Some(DragState::Card {
                            from_col: col,
                            from_idx: card,
                            start: local,
                            current: local,
                            grab_offset: local - card_origin,
                            slop,
                            active: false,
                            target: None,
                        });
                        ctx.capture_pointer();
                        ctx.request_focus();
                        ctx.set_handled();
                        return;
                    }
                    if let Some(col) = column_header_drag_at(layout, local) {
                        let col_x0 = layout.columns[col].outer.x0;
                        self.drag = Some(DragState::Column {
                            from_col: col,
                            start: local,
                            current: local,
                            grab_offset_x: local.x - col_x0,
                            slop,
                            active: false,
                            target: None,
                        });
                        ctx.capture_pointer();
                        ctx.request_focus();
                        ctx.set_handled();
                        return;
                    }
                }

                ctx.request_focus();
            }
            _ => {}
        }
    }

    pub(super) fn key(&mut self, ctx: &mut EventCtx<'_>, key: &KeyboardEvent) {
        if key.state != KeyState::Down || self.asking.is_some() {
            return;
        }
        if key.key == Key::Named(NamedKey::Escape) && self.drag.take().is_some() {
            ctx.request_paint_only();
            ctx.request_post_paint();
            ctx.set_handled();
            return;
        }
        let action = keymap::action(key.modifiers);
        let shift = key.modifiers.shift();
        let character = match &key.key {
            Key::Character(c) => Some(c.to_lowercase()),
            _ => None,
        };
        match character.as_deref() {
            Some("z") if action => {
                ctx.submit_action::<KanbanAction>(KanbanAction::Undo { redo: shift });
                ctx.set_handled();
            }
            Some("y") if action => {
                ctx.submit_action::<KanbanAction>(KanbanAction::Undo { redo: true });
                ctx.set_handled();
            }
            _ => {}
        }
    }

    fn drag_scroll(&mut self, local: Point) -> bool {
        let Some(drag) = self.scroll_drag else {
            return false;
        };
        let Some(layout) = &self.layout_cache else {
            return false;
        };
        match drag {
            ScrollDrag::Horizontal { start_x, start_offset } => {
                let (Some(track), Some(thumb)) = (layout.h_scroll_track, layout.h_scroll_thumb) else {
                    return false;
                };
                let travel = (track.width() - thumb.width()).max(1.0);
                let dx = local.x - start_x;
                self.scroll_x = (start_offset + dx / travel * layout.max_scroll_x).clamp(0.0, layout.max_scroll_x);
                true
            }
            ScrollDrag::Vertical { col, start_y, start_offset } => {
                let Some(c) = layout.columns.get(col) else {
                    return false;
                };
                let (Some(track), Some(thumb)) = (c.v_scroll_track, c.v_scroll_thumb) else {
                    return false;
                };
                let travel = (track.height() - thumb.height()).max(1.0);
                let dy = local.y - start_y;
                if let Some(slot) = self.col_scroll.get_mut(col) {
                    *slot = (start_offset + dy / travel * c.max_scroll_y).clamp(0.0, c.max_scroll_y);
                }
                true
            }
        }
    }

    fn scroll_board_x(&mut self, delta: f64) -> bool {
        let max_x = self.layout_cache.as_ref().map_or(0.0, |l| l.max_scroll_x);
        let next = (self.scroll_x + delta).clamp(0.0, max_x);
        if (next - self.scroll_x).abs() > 0.1 {
            self.scroll_x = next;
            true
        } else {
            false
        }
    }

    fn scroll_column_y(&mut self, col: usize, delta: f64) -> bool {
        let max_y = self
            .layout_cache
            .as_ref()
            .and_then(|l| l.columns.get(col))
            .map_or(0.0, |c| c.max_scroll_y);
        let Some(slot) = self.col_scroll.get_mut(col) else {
            return false;
        };
        let next = (*slot + delta).clamp(0.0, max_y);
        if (next - *slot).abs() > 0.1 {
            *slot = next;
            true
        } else {
            false
        }
    }
}

fn remap_collapsed_after_card_move(
    collapsed: &mut std::collections::HashSet<(usize, usize)>,
    from_col: usize,
    from_idx: usize,
    to_col: usize,
    to_idx: usize,
) {
    let prev: Vec<_> = collapsed.drain().collect();
    for (c, i) in prev {
        if c == from_col && i == from_idx {
            collapsed.insert((to_col, to_idx));
            continue;
        }
        let mut ni = i;
        if c == from_col && i > from_idx {
            ni -= 1;
        }
        if c == to_col && ni >= to_idx {
            ni += 1;
        }
        collapsed.insert((c, ni));
    }
}

fn remap_after_column_move(
    collapsed: &mut std::collections::HashSet<(usize, usize)>,
    col_scroll: &mut Vec<f64>,
    from_col: usize,
    to_col: usize,
) {
    if from_col == to_col {
        return;
    }
    if from_col < col_scroll.len() && to_col < col_scroll.len() {
        let v = col_scroll.remove(from_col);
        col_scroll.insert(to_col, v);
    }
    let prev: Vec<_> = collapsed.drain().collect();
    for (c, i) in prev {
        let nc = if c == from_col {
            to_col
        } else if from_col < to_col && c > from_col && c <= to_col {
            c - 1
        } else if from_col > to_col && c >= to_col && c < from_col {
            c + 1
        } else {
            c
        };
        collapsed.insert((nc, i));
    }
}
