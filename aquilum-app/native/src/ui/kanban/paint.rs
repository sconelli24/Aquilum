use masonry::core::{PaintCtx, render_text};
use masonry::imaging::{ClipRef, GroupRef, PaintSink, Painter};
use masonry::kurbo::{Affine, Circle, Line, Point, Rect, RoundedRect, Stroke, Vec2};
use masonry::peniko::Color;

use super::layout::{
    CARD_RADIUS, CHECKBOX_SIZE, COLUMN_RADIUS, CardLayout, ColumnLayout, SUB_CHECKBOX_SIZE,
    compute_board_layout,
};
use super::{DragState, HoverTarget, KanbanView};
use crate::i18n::t;
use crate::ui::icons;
use crate::ui::text::{self, Style};
use crate::ui::theme;

impl KanbanView {
    pub(super) fn paint_board(&mut self, ctx: &mut PaintCtx<'_>, painter: &mut Painter<'_>) {
        let tm = theme::current();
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

        // Board backdrop
        painter.fill(self.size.to_rect(), tm.editor_bg).draw();

        let add_col_label = t("kanban.addColumn");
        let add_card_label = t("kanban.addCard");
        let (add_col_rect, h_track, h_thumb) = {
            let layout = self.layout_cache.as_ref().expect("layout is built above");
            (layout.add_column_rect, layout.h_scroll_track, layout.h_scroll_thumb)
        };

        // Pre-shape button labels outside the layout borrow.
        let add_col_text_layout = {
            let (font_cx, layout_cx) = ctx.text_contexts();
            let style = Style::ui(18.0);
            let font = theme::ui_font_settings();
            let b = text::builder(font_cx, layout_cx, &add_col_label, theme::ui_font(&font.family), style);
            let mut l = b.build(&add_col_label);
            l.break_all_lines(None);
            l
        };
        let add_card_text_layout = {
            let (font_cx, layout_cx) = ctx.text_contexts();
            let style = Style::ui(18.0);
            let font = theme::ui_font_settings();
            let b = text::builder(font_cx, layout_cx, &add_card_label, theme::ui_font(&font.family), style);
            let mut l = b.build(&add_card_label);
            l.break_all_lines(None);
            l
        };

        let layout = self.layout_cache.as_ref().expect("layout is built above");
        let view_rect = self.size.to_rect();

        let active_card_drag = match &self.drag {
            Some(DragState::Card {
                from_col,
                from_idx,
                active: true,
                target,
                ..
            }) => Some((*from_col, *from_idx, target.as_ref())),
            _ => None,
        };
        let active_col_drag = match &self.drag {
            Some(DragState::Column {
                from_col,
                active: true,
                target,
                ..
            }) => Some((*from_col, target.as_ref())),
            _ => None,
        };

        for (c_idx, col) in layout.columns.iter().enumerate() {
            if col.outer.intersect(view_rect).area() <= 0.0 {
                continue;
            }
            if active_col_drag.is_some_and(|(from, _)| from == c_idx) {
                let ghost = RoundedRect::from_rect(col.outer, COLUMN_RADIUS);
                painter.fill(ghost, tm.bg_surface_subtle).draw();
                painter.stroke(ghost, &Stroke::new(1.5), tm.border_emphasis).draw();
                continue;
            }

            let target_col = active_card_drag.and_then(|(_, _, t)| t).is_some_and(|t| t.to_col == c_idx);
            let col_shape = RoundedRect::from_rect(col.outer, COLUMN_RADIUS);
            painter.fill(col_shape, tm.sidebar_bg).draw();
            painter
                .stroke(
                    col_shape,
                    &Stroke::new(if target_col { 1.5 } else { 1.0 }),
                    if target_col {
                        tm.border_accent.multiply_alpha(0.65)
                    } else {
                        tm.border_subtle
                    },
                )
                .draw();

            // Column header
            if let Some(badge_origin) = col.done_badge_origin {
                icons::CHECK.draw(painter, badge_origin, 14.0, 2.0, tm.icon_success);
            }
            render_text(
                painter,
                Affine::translate(col.title_origin.to_vec2()),
                &col.title_layout,
                &[tm.text_primary.into()],
                true,
            );

            let badge = RoundedRect::from_rect(col.count_rect, 9.0);
            painter.fill(badge, tm.bg_surface_overlay).draw();
            render_text(
                painter,
                Affine::translate(col.count_origin.to_vec2()),
                &col.count_layout,
                &[tm.text_tertiary.into()],
                true,
            );

            let menu_hovered = matches!(self.hover, Some(HoverTarget::ColumnMenu(c)) if c == c_idx);
            if menu_hovered {
                painter
                    .fill(RoundedRect::from_rect(col.menu_rect, 6.0), tm.bg_surface_hover)
                    .draw();
            }
            icons::MORE_HORIZONTAL.draw(
                painter,
                col.menu_rect.origin() + Vec2::new((col.menu_rect.width() - 15.0) / 2.0, (col.menu_rect.height() - 15.0) / 2.0),
                15.0,
                1.75,
                if menu_hovered { tm.icon_primary } else { tm.icon_muted },
            );

            // Clipped card list
            let drop_in_col = active_card_drag.and_then(|(_, _, t)| t.filter(|t| t.to_col == c_idx));
            painter.with_group(GroupRef::new().with_clip(ClipRef::fill(col.cards_viewport)), |painter| {
                if col.cards.is_empty() {
                    if drop_in_col.is_none()
                        && let (Some(origin), Some(empty_layout)) = (col.empty_origin, &col.empty_layout)
                    {
                        render_text(
                            painter,
                            Affine::translate(origin.to_vec2()),
                            empty_layout,
                            &[tm.text_muted.into()],
                            true,
                        );
                    }
                } else {
                    for card in &col.cards {
                        if card.rect.intersect(col.cards_viewport).area() <= 0.0 {
                            continue;
                        }
                        let i_idx = card.card_idx;
                        if active_card_drag.is_some_and(|(fc, fi, _)| fc == c_idx && fi == i_idx) {
                            let ghost = RoundedRect::from_rect(card.rect, CARD_RADIUS);
                            painter.fill(ghost, tm.bg_surface_subtle).draw();
                            painter.stroke(ghost, &Stroke::new(1.5), tm.border_default).draw();
                            continue;
                        }
                        let board_card = &self.board.columns[c_idx].cards[i_idx];
                        paint_card_at(
                            &self.hover,
                            self.pointer,
                            painter,
                            c_idx,
                            i_idx,
                            card,
                            board_card,
                            &tm,
                            Vec2::ZERO,
                            false,
                        );
                    }
                }

                if let Some(target) = drop_in_col {
                    if target.is_empty_col {
                        let zone = RoundedRect::from_rect(target.indicator_rect, CARD_RADIUS);
                        painter.fill(zone, tm.bg_accent_subtle).draw();
                        painter.stroke(zone, &Stroke::new(1.5), tm.border_accent).draw();
                    } else {
                        let bar = RoundedRect::from_rect(target.indicator_rect, 1.5);
                        painter.fill(bar, tm.bg_accent).draw();
                        let mid_y = target.indicator_rect.center().y;
                        painter.fill(Circle::new((target.indicator_rect.x0, mid_y), 3.5), tm.bg_accent).draw();
                        painter.fill(Circle::new((target.indicator_rect.x1, mid_y), 3.5), tm.bg_accent).draw();
                    }
                }
            });

            // Vertical scrollbar inside column
            if let (Some(track), Some(thumb)) = (col.v_scroll_track, col.v_scroll_thumb) {
                let _ = track;
                let active = matches!(self.hover, Some(HoverTarget::VScrollThumb(c)) if c == c_idx)
                    || matches!(self.scroll_drag, Some(super::ScrollDrag::Vertical { col: c, .. }) if c == c_idx);
                let color = if active { tm.scrollbar_thumb_hover } else { tm.scrollbar_thumb };
                painter.fill(RoundedRect::from_rect(thumb, 3.0), color).draw();
            }

            // Column footer: "+ Add card"
            let add_hovered = matches!(self.hover, Some(HoverTarget::AddCard(c)) if c == c_idx);
            let add_shape = RoundedRect::from_rect(col.add_card_rect, 7.0);
            if add_hovered {
                painter.fill(add_shape, tm.bg_surface_hover).draw();
            }
            let icon_size = 14.0;
            let text_w = f64::from(add_card_text_layout.width());
            let total_w = icon_size + 6.0 + text_w;
            let start_x = col.add_card_rect.x0 + 10.0;
            let _ = total_w;
            let icon_origin = Point::new(start_x, col.add_card_rect.y0 + (col.add_card_rect.height() - icon_size) / 2.0);
            let text_color = if add_hovered { tm.text_primary } else { tm.text_tertiary };
            icons::PLUS.draw(
                painter,
                icon_origin,
                icon_size,
                1.75,
                if add_hovered { tm.icon_primary } else { tm.icon_muted },
            );
            render_text(
                painter,
                Affine::translate(Vec2::new(
                    start_x + icon_size + 6.0,
                    col.add_card_rect.y0 + (col.add_card_rect.height() - 18.0) / 2.0,
                )),
                &add_card_text_layout,
                &[text_color.into()],
                true,
            );
        }

        // Trailing "+ Add column" card
        if add_col_rect.intersect(view_rect).area() > 0.0 {
            let hovered = matches!(self.hover, Some(HoverTarget::AddColumn));
            let shape = RoundedRect::from_rect(add_col_rect, COLUMN_RADIUS);
            painter
                .fill(shape, if hovered { tm.bg_surface_hover } else { tm.bg_surface_subtle })
                .draw();
            painter
                .stroke(
                    shape,
                    &Stroke::new(1.0),
                    if hovered { tm.border_emphasis } else { tm.border_default },
                )
                .draw();
            let icon_size = 15.0;
            let text_w = f64::from(add_col_text_layout.width());
            let group_w = icon_size + 7.0 + text_w;
            let start_x = add_col_rect.x0 + (add_col_rect.width() - group_w) / 2.0;
            let icon_y = add_col_rect.y0 + (add_col_rect.height() - icon_size) / 2.0;
            icons::PLUS.draw(
                painter,
                Point::new(start_x, icon_y),
                icon_size,
                1.75,
                if hovered { tm.icon_primary } else { tm.icon_secondary },
            );
            render_text(
                painter,
                Affine::translate(Vec2::new(
                    start_x + icon_size + 7.0,
                    add_col_rect.y0 + (add_col_rect.height() - 18.0) / 2.0,
                )),
                &add_col_text_layout,
                &[(if hovered { tm.text_primary } else { tm.text_secondary }).into()],
                true,
            );
        }

        // Column reorder insertion indicator
        if let Some((_, Some(target))) = active_col_drag {
            let bar = RoundedRect::from_rect(target.indicator_rect, 1.5);
            painter.fill(bar, tm.bg_accent).draw();
            let mid_x = target.indicator_rect.center().x;
            painter.fill(Circle::new((mid_x, target.indicator_rect.y0), 3.5), tm.bg_accent).draw();
            painter.fill(Circle::new((mid_x, target.indicator_rect.y1), 3.5), tm.bg_accent).draw();
        }

        // Board horizontal scrollbar
        if let (Some(_track), Some(thumb)) = (h_track, h_thumb) {
            let active = matches!(self.hover, Some(HoverTarget::HScrollThumb))
                || matches!(self.scroll_drag, Some(super::ScrollDrag::Horizontal { .. }));
            let color = if active { tm.scrollbar_thumb_hover } else { tm.scrollbar_thumb };
            painter.fill(RoundedRect::from_rect(thumb, 3.0), color).draw();
        }
    }

    pub(super) fn paint_drag_overlay(&self, _ctx: &mut PaintCtx<'_>, painter: &mut Painter<'_>) {
        let Some(layout) = &self.layout_cache else {
            return;
        };
        let Some(drag) = &self.drag else {
            return;
        };
        if !drag.is_active() {
            return;
        }
        let tm = theme::current();
        match drag {
            DragState::Card {
                from_col,
                from_idx,
                current,
                grab_offset,
                ..
            } => {
                let Some(card) = layout.columns.get(*from_col).and_then(|c| c.cards.iter().find(|card| card.card_idx == *from_idx)) else {
                    return;
                };
                let Some(board_card) = self.board.columns.get(*from_col).and_then(|c| c.cards.get(*from_idx)) else {
                    return;
                };
                let delta = (*current - *grab_offset) - card.rect.origin();
                paint_card_at(
                    &None,
                    None,
                    painter,
                    *from_col,
                    *from_idx,
                    card,
                    board_card,
                    &tm,
                    delta,
                    true,
                );
            }
            DragState::Column {
                from_col,
                current,
                grab_offset_x,
                ..
            } => {
                let Some(col) = layout.columns.get(*from_col) else {
                    return;
                };
                let dx = (current.x - *grab_offset_x) - col.outer.x0;
                paint_column_overlay(painter, col, &self.board.columns[*from_col], *from_col, Vec2::new(dx, 0.0), &tm);
            }
        }
    }
}

fn paint_column_overlay<S: PaintSink + ?Sized>(
    painter: &mut Painter<'_, S>,
    col: &ColumnLayout,
    board_col: &aquilum_core::kanban::Column,
    c_idx: usize,
    offset: Vec2,
    tm: &crate::ui::tokens::Theme,
) {
    let outer = col.outer + offset;
    painter
        .fill(RoundedRect::from_rect(outer + Vec2::new(0.0, 6.0), COLUMN_RADIUS), tm.shadow_md)
        .draw();
    let shape = RoundedRect::from_rect(outer, COLUMN_RADIUS);
    painter.fill(shape, tm.sidebar_bg).draw();
    painter.stroke(shape, &Stroke::new(1.5), tm.border_accent).draw();

    if let Some(badge_origin) = col.done_badge_origin {
        icons::CHECK.draw(painter, badge_origin + offset, 14.0, 2.0, tm.icon_success);
    }
    render_text(
        painter,
        Affine::translate((col.title_origin + offset).to_vec2()),
        &col.title_layout,
        &[tm.text_primary.into()],
        true,
    );
    painter
        .fill(RoundedRect::from_rect(col.count_rect + offset, 9.0), tm.bg_surface_overlay)
        .draw();
    render_text(
        painter,
        Affine::translate((col.count_origin + offset).to_vec2()),
        &col.count_layout,
        &[tm.text_tertiary.into()],
        true,
    );

    let viewport = col.cards_viewport + offset;
    painter.with_group(GroupRef::new().with_clip(ClipRef::fill(viewport)), |painter| {
        for card in &col.cards {
            if (card.rect + offset).intersect(viewport).area() <= 0.0 {
                continue;
            }
            if let Some(board_card) = board_col.cards.get(card.card_idx) {
                paint_card_at(&None, None, painter, c_idx, card.card_idx, card, board_card, tm, offset, false);
            }
        }
    });
}

fn is_card_hovered(hover: &Option<HoverTarget>, c_idx: usize, i_idx: usize) -> bool {
    match hover {
        Some(HoverTarget::Card(c, i))
        | Some(HoverTarget::CardCheckbox(c, i))
        | Some(HoverTarget::CardMenu(c, i))
        | Some(HoverTarget::CardLink(c, i, _))
        | Some(HoverTarget::CardTag(c, i, _))
        | Some(HoverTarget::SubtaskToggle(c, i))
        | Some(HoverTarget::SubtaskAdd(c, i))
        | Some(HoverTarget::SubtaskCheckbox(c, i, _))
        | Some(HoverTarget::SubtaskLink(c, i, _, _))
        | Some(HoverTarget::SubtaskTag(c, i, _, _))
        | Some(HoverTarget::SubtaskDelete(c, i, _)) => *c == c_idx && *i == i_idx,
        _ => false,
    }
}

fn paint_card_at<S: PaintSink + ?Sized>(
    hover: &Option<HoverTarget>,
    pointer: Option<Point>,
    painter: &mut Painter<'_, S>,
    c_idx: usize,
    i_idx: usize,
    card: &CardLayout,
    board_card: &aquilum_core::kanban::Card,
    tm: &crate::ui::tokens::Theme,
    offset: Vec2,
    elevated: bool,
) {
    let card_hovered = !elevated && is_card_hovered(hover, c_idx, i_idx);
    let card_rect = card.rect + offset;

    if elevated {
        painter
            .fill(RoundedRect::from_rect(card_rect + Vec2::new(0.0, 8.0), CARD_RADIUS), tm.shadow_sm)
            .draw();
        painter
            .fill(RoundedRect::from_rect(card_rect + Vec2::new(0.0, 4.0), CARD_RADIUS), tm.shadow_md)
            .draw();
    } else {
        let shadow_rect = RoundedRect::from_rect(card_rect + Vec2::new(0.0, 1.0), CARD_RADIUS);
        painter.fill(shadow_rect, tm.shadow_sm).draw();
    }

    let shape = RoundedRect::from_rect(card_rect, CARD_RADIUS);
    painter.fill(shape, tm.editor_bg).draw();
    painter
        .stroke(
            shape,
            &Stroke::new(if elevated { 1.5 } else { 1.0 }),
            if elevated {
                tm.border_accent
            } else if card_hovered {
                tm.border_emphasis
            } else {
                tm.border_default
            },
        )
        .draw();

    // Card checkbox
    let cb_hovered = !elevated && matches!(hover, Some(HoverTarget::CardCheckbox(c, i)) if *c == c_idx && *i == i_idx);
    paint_checkbox(painter, card.checkbox_rect + offset, CHECKBOX_SIZE, 4.0, board_card.done, cb_hovered, tm);

    // Card title with wikilink and tag highlights
    let title_origin = card.title_origin + offset;
    let base_color = if board_card.done { tm.text_tertiary } else { tm.text_primary };
    let link_color = if board_card.done { tm.text_accent.multiply_alpha(0.7) } else { tm.text_accent };
    let tag_color = if board_card.done { tm.text_info.multiply_alpha(0.7) } else { tm.text_info };
    let hovered_tag = if !elevated
        && let Some(HoverTarget::CardTag(c, i, tag)) = hover
        && *c == c_idx
        && *i == i_idx
    {
        Some(tag.as_str())
    } else {
        None
    };
    paint_tag_pills(painter, &card.title.tags, title_origin, hovered_tag, tm);
    render_text(
        painter,
        Affine::translate(title_origin.to_vec2()),
        &card.title.layout,
        &[base_color.into(), link_color.into(), tag_color.into()],
        true,
    );

    // Underline hovered wikilink on card title
    if !elevated
        && let Some(HoverTarget::CardLink(c, i, target)) = hover
        && *c == c_idx
        && *i == i_idx
    {
        for (link_target, rects) in &card.title.links {
            if link_target == target {
                paint_link_underline(painter, rects, title_origin, link_color);
            }
        }
    }

    // Subtask section
    if let Some(sep_y) = card.subtask_sep_y {
        let sep_y = sep_y + offset.y;
        painter
            .stroke(
                Line::new((card_rect.x0 + 10.0, sep_y), (card_rect.x1 - 10.0, sep_y)),
                &Stroke::new(1.0),
                tm.border_subtle,
            )
            .draw();

        if let Some(chevron_rect) = card.subtask_chevron_rect {
            let chevron = if card.collapsed { icons::CHEVRON_RIGHT } else { icons::CHEVRON_DOWN };
            let toggle_hovered = !elevated && matches!(hover, Some(HoverTarget::SubtaskToggle(c, i)) if *c == c_idx && *i == i_idx);
            chevron.draw(
                painter,
                chevron_rect.origin() + offset + Vec2::new(2.0, 2.0),
                12.0,
                1.75,
                if toggle_hovered { tm.icon_primary } else { tm.icon_muted },
            );
        }

        if let Some(bar_rect) = card.subtask_bar_rect {
            let bar_rect = bar_rect + offset;
            painter.fill(RoundedRect::from_rect(bar_rect, 2.0), tm.bg_surface_overlay).draw();
            if card.subtask_bar_fill > 0.0 {
                let fill_w = (bar_rect.width() * card.subtask_bar_fill).max(4.0);
                let fill_rect = Rect::from_origin_size(bar_rect.origin(), (fill_w, bar_rect.height()));
                let bar_color = if card.subtask_bar_fill >= 0.999 { tm.bg_success } else { tm.bg_accent };
                painter.fill(RoundedRect::from_rect(fill_rect, 2.0), bar_color).draw();
            }
        }

        if let (Some(origin), Some(count_layout)) = (card.subtask_count_origin, &card.subtask_count_layout) {
            render_text(
                painter,
                Affine::translate((origin + offset).to_vec2()),
                count_layout,
                &[tm.text_tertiary.into()],
                true,
            );
        }

        if let Some(add_rect) = card.subtask_add_rect
            && card_hovered
        {
            let add_rect = add_rect + offset;
            let add_hovered = matches!(hover, Some(HoverTarget::SubtaskAdd(c, i)) if *c == c_idx && *i == i_idx);
            if add_hovered {
                painter.fill(RoundedRect::from_rect(add_rect, 4.0), tm.bg_surface_hover).draw();
            }
            icons::PLUS.draw(
                painter,
                add_rect.origin() + Vec2::new(3.0, 3.0),
                12.0,
                1.75,
                if add_hovered { tm.icon_primary } else { tm.icon_muted },
            );
        }

        for (s_idx, sub) in card.subtasks.iter().enumerate() {
            let board_sub = &board_card.subtasks[s_idx];
            let sub_cb_hover = !elevated && matches!(hover, Some(HoverTarget::SubtaskCheckbox(c, i, s)) if *c == c_idx && *i == i_idx && *s == s_idx);
            paint_checkbox(painter, sub.checkbox_rect + offset, SUB_CHECKBOX_SIZE, 3.0, board_sub.done, sub_cb_hover, tm);

            let sub_origin = sub.text_origin + offset;
            let sub_color = if board_sub.done { tm.text_tertiary } else { tm.text_secondary };
            let sub_link_color = if board_sub.done { tm.text_accent.multiply_alpha(0.7) } else { tm.text_accent };
            let sub_tag_color = if board_sub.done { tm.text_info.multiply_alpha(0.7) } else { tm.text_info };
            let sub_hovered_tag = if !elevated
                && let Some(HoverTarget::SubtaskTag(c, i, s, tag)) = hover
                && *c == c_idx
                && *i == i_idx
                && *s == s_idx
            {
                Some(tag.as_str())
            } else {
                None
            };
            paint_tag_pills(painter, &sub.text.tags, sub_origin, sub_hovered_tag, tm);
            render_text(
                painter,
                Affine::translate(sub_origin.to_vec2()),
                &sub.text.layout,
                &[sub_color.into(), sub_link_color.into(), sub_tag_color.into()],
                true,
            );

            if !elevated
                && let Some(HoverTarget::SubtaskLink(c, i, s, target)) = hover
                && *c == c_idx
                && *i == i_idx
                && *s == s_idx
            {
                for (link_target, rects) in &sub.text.links {
                    if link_target == target {
                        paint_link_underline(painter, rects, sub_origin, sub_link_color);
                    }
                }
            }

            let row_hovered = !elevated
                && (sub.rect.contains(pointer.unwrap_or(Point::new(-1.0, -1.0)))
                    || matches!(hover, Some(HoverTarget::SubtaskDelete(c, i, s)) if *c == c_idx && *i == i_idx && *s == s_idx));
            if row_hovered {
                let del_rect = sub.delete_rect + offset;
                let del_hovered = matches!(hover, Some(HoverTarget::SubtaskDelete(c, i, s)) if *c == c_idx && *i == i_idx && *s == s_idx);
                if del_hovered {
                    painter.fill(RoundedRect::from_rect(del_rect, 4.0), tm.bg_surface_hover).draw();
                }
                icons::X.draw(
                    painter,
                    del_rect.origin() + Vec2::new(3.5, 3.5),
                    11.0,
                    1.75,
                    if del_hovered { tm.icon_danger } else { tm.icon_muted },
                );
            }
        }
    }

    // Hover "..." action pill on card top-right (with solid backdrop so it stays readable over long titles)
    if card_hovered {
        let menu_rect = card.menu_rect + offset;
        let menu_hovered = matches!(hover, Some(HoverTarget::CardMenu(c, i)) if *c == c_idx && *i == i_idx);
        let pill = RoundedRect::from_rect(menu_rect, 5.0);
        painter.fill(pill, if menu_hovered { tm.bg_surface_hover } else { tm.editor_bg.multiply_alpha(0.92) }).draw();
        painter.stroke(pill, &Stroke::new(1.0), tm.border_subtle).draw();
        icons::MORE_HORIZONTAL.draw(
            painter,
            menu_rect.origin() + Vec2::new((menu_rect.width() - 14.0) / 2.0, (menu_rect.height() - 14.0) / 2.0),
            14.0,
            1.75,
            if menu_hovered { tm.icon_primary } else { tm.icon_muted },
        );
    }
}

fn paint_checkbox<S: PaintSink + ?Sized>(
    painter: &mut Painter<'_, S>,
    rect: Rect,
    size: f64,
    radius: f64,
    checked: bool,
    hovered: bool,
    tm: &crate::ui::tokens::Theme,
) {
    let shape = RoundedRect::from_rect(rect, radius);
    if checked {
        painter.fill(shape, tm.bg_accent).draw();
        let pad = (size * 0.2).round();
        icons::CHECK.draw(
            painter,
            rect.origin() + Vec2::new(pad, pad),
            size - pad * 2.0,
            2.1,
            tm.text_on_accent,
        );
    } else {
        if hovered {
            painter.fill(shape, tm.bg_surface_hover).draw();
        }
        painter
            .stroke(
                shape,
                &Stroke::new(1.5),
                if hovered { tm.border_accent } else { tm.border_emphasis },
            )
            .draw();
    }
}

fn paint_link_underline<S: PaintSink + ?Sized>(painter: &mut Painter<'_, S>, rects: &[Rect], origin: Point, color: Color) {
    for r in rects {
        let r = *r + origin.to_vec2();
        let y = r.y1 - 1.0;
        painter.stroke(Line::new((r.x0, y), (r.x1, y)), &Stroke::new(1.0), color).draw();
    }
}

fn paint_tag_pills<S: PaintSink + ?Sized>(
    painter: &mut Painter<'_, S>,
    tags: &[(String, Vec<Rect>)],
    origin: Point,
    hovered_tag: Option<&str>,
    tm: &crate::ui::tokens::Theme,
) {
    let shift = origin.to_vec2();
    for (tag, rects) in tags {
        let fill = if hovered_tag == Some(tag.as_str()) {
            tm.bg_accent_subtle
        } else {
            tm.bg_info_subtle
        };
        for r in rects {
            let r = *r + shift;
            let pill = Rect::new(r.x0 - 2.0, r.y0, r.x1 + 2.0, r.y1);
            painter.fill(RoundedRect::from_rect(pill, 4.0), fill).draw();
        }
    }
}
