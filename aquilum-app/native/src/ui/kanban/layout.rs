use std::collections::HashSet;

use aquilum_core::kanban::{InlineSpan, KanbanBoard};
use masonry::core::BrushIndex;
use masonry::kurbo::{Point, Rect, Size};
use masonry::parley::style::StyleProperty;
use masonry::parley::{Affinity, Cursor, FontContext, Layout, LayoutContext, Selection, TextWrapMode};

use super::{HoverTarget, KanbanPrompt};
use crate::ui::text::{self, Style};
use crate::ui::theme;

pub(crate) const BOARD_PAD_X: f64 = 24.0;
pub(crate) const BOARD_PAD_Y: f64 = 16.0;
pub(crate) const COLUMN_WIDTH: f64 = 296.0;
pub(crate) const COLUMN_GAP: f64 = 16.0;
pub(crate) const ADD_COL_WIDTH: f64 = 248.0;
pub(crate) const ADD_COL_HEIGHT: f64 = 48.0;
pub(crate) const COLUMN_RADIUS: f64 = 12.0;
pub(crate) const COL_HEADER_H: f64 = 44.0;
pub(crate) const COL_FOOTER_H: f64 = 42.0;
pub(crate) const COL_PAD_X: f64 = 10.0;

pub(crate) const CARD_RADIUS: f64 = 8.0;
pub(crate) const CARD_PAD_X: f64 = 12.0;
pub(crate) const CARD_PAD_Y: f64 = 10.0;
pub(crate) const CARD_GAP: f64 = 8.0;
pub(crate) const CHECKBOX_SIZE: f64 = 16.0;
pub(crate) const CHECKBOX_GAP: f64 = 9.0;
pub(crate) const SUB_CHECKBOX_SIZE: f64 = 13.0;
pub(crate) const SUB_CHECKBOX_GAP: f64 = 8.0;
pub(crate) const SUB_HEADER_H: f64 = 24.0;
pub(crate) const SUB_ROW_GAP: f64 = 6.0;
pub(crate) const ACTION_BTN: f64 = 22.0;
pub(crate) const SCROLLBAR_THICKNESS: f64 = 6.0;
pub(crate) const SCROLLBAR_INSET: f64 = 3.0;
pub(crate) const H_BAR_RESERVE: f64 = 14.0;

pub(crate) struct RichText {
    pub layout: Layout<BrushIndex>,
    pub height: f64,
    pub links: Vec<(String, Vec<Rect>)>,
    pub tags: Vec<(String, Vec<Rect>)>,
}

pub(crate) struct SubtaskLayout {
    pub rect: Rect,
    pub checkbox_rect: Rect,
    pub text_origin: Point,
    pub text: RichText,
    pub delete_rect: Rect,
}

pub(crate) struct CardLayout {
    pub card_idx: usize,
    pub rect: Rect,
    pub checkbox_rect: Rect,
    pub title_origin: Point,
    pub title: RichText,
    pub menu_rect: Rect,
    pub subtask_sep_y: Option<f64>,
    pub subtask_header_rect: Option<Rect>,
    pub subtask_chevron_rect: Option<Rect>,
    pub subtask_bar_rect: Option<Rect>,
    pub subtask_bar_fill: f64,
    pub subtask_count_origin: Option<Point>,
    pub subtask_count_layout: Option<Layout<BrushIndex>>,
    pub subtask_add_rect: Option<Rect>,
    pub subtasks: Vec<SubtaskLayout>,
    pub collapsed: bool,
}

pub(crate) struct ColumnLayout {
    pub outer: Rect,
    pub header_rect: Rect,
    pub done_badge_origin: Option<Point>,
    pub title_origin: Point,
    pub title_rect: Rect,
    pub title_layout: Layout<BrushIndex>,
    pub count_rect: Rect,
    pub count_origin: Point,
    pub count_layout: Layout<BrushIndex>,
    pub menu_rect: Rect,
    pub cards_viewport: Rect,
    pub total_cards: usize,
    pub cards: Vec<CardLayout>,
    pub empty_origin: Option<Point>,
    pub empty_layout: Option<Layout<BrushIndex>>,
    pub max_scroll_y: f64,
    pub footer_rect: Rect,
    pub add_card_rect: Rect,
    pub v_scroll_track: Option<Rect>,
    pub v_scroll_thumb: Option<Rect>,
}

pub(crate) struct BoardLayout {
    pub columns: Vec<ColumnLayout>,
    pub add_column_rect: Rect,
    pub max_scroll_x: f64,
    pub h_scroll_track: Option<Rect>,
    pub h_scroll_thumb: Option<Rect>,
}

pub(crate) fn build_rich_text(
    font_cx: &mut FontContext,
    layout_cx: &mut LayoutContext<BrushIndex>,
    raw: &str,
    max_width: f64,
    style: Style,
    strikethrough: bool,
) -> RichText {
    let spans = aquilum_core::kanban::parse_inline_links(raw);
    let mut display = String::new();
    let mut link_ranges: Vec<(String, std::ops::Range<usize>)> = Vec::new();
    let mut tag_ranges: Vec<(String, std::ops::Range<usize>)> = Vec::new();
    for span in spans {
        match span {
            InlineSpan::Text(t) => display.push_str(&t),
            InlineSpan::WikiLink { target, display: label } => {
                let start = display.len();
                display.push_str(&label);
                let end = display.len();
                if end > start {
                    link_ranges.push((target, start..end));
                }
            }
            InlineSpan::Tag(tag) => {
                let start = display.len();
                display.push_str(&tag);
                let end = display.len();
                if end > start {
                    tag_ranges.push((tag, start..end));
                }
            }
        }
    }
    if display.is_empty() {
        display.push(' ');
    }

    let font = theme::ui_font_settings();
    let mut builder = text::builder(font_cx, layout_cx, &display, theme::ui_font(&font.family), style);
    builder.push_default(StyleProperty::Brush(BrushIndex(0)));
    if strikethrough {
        builder.push_default(StyleProperty::Strikethrough(true));
    }
    for (_, range) in &link_ranges {
        builder.push(StyleProperty::Brush(BrushIndex(1)), range.clone());
    }
    for (_, range) in &tag_ranges {
        builder.push(StyleProperty::Brush(BrushIndex(2)), range.clone());
    }
    let mut layout = builder.build(&display);
    layout.break_all_lines(Some(max_width.max(24.0) as f32));

    let height = f64::from(layout.height()).max(style.line_height);
    let extract_rects = |ranges: Vec<(String, std::ops::Range<usize>)>| -> Vec<(String, Vec<Rect>)> {
        ranges
            .into_iter()
            .map(|(target, range)| {
                let selection = Selection::new(
                    Cursor::from_byte_index(&layout, range.start, Affinity::Downstream),
                    Cursor::from_byte_index(&layout, range.end, Affinity::Upstream),
                );
                let rects = selection
                    .geometry(&layout)
                    .into_iter()
                    .map(|(r, _)| Rect::new(f64::from(r.x0), f64::from(r.y0), f64::from(r.x1), f64::from(r.y1)))
                    .collect();
                (target, rects)
            })
            .collect()
    };
    let links = extract_rects(link_ranges);
    let tags = extract_rects(tag_ranges);

    RichText { layout, height, links, tags }
}

fn single_line_ellipsis(
    font_cx: &mut FontContext,
    layout_cx: &mut LayoutContext<BrushIndex>,
    text_str: &str,
    max_width: f64,
    style: Style,
) -> Layout<BrushIndex> {
    let font = theme::ui_font_settings();
    let family = theme::ui_font(&font.family);
    let mut builder = text::builder(font_cx, layout_cx, text_str, family.clone(), style);
    builder.push_default(StyleProperty::TextWrapMode(TextWrapMode::NoWrap));
    let mut full = builder.build(text_str);
    full.break_all_lines(None);
    if f64::from(full.width()) <= max_width {
        return full;
    }

    let mut eb = text::builder(font_cx, layout_cx, "…", family.clone(), style);
    eb.push_default(StyleProperty::TextWrapMode(TextWrapMode::NoWrap));
    let mut el = eb.build("…");
    el.break_all_lines(None);
    let ellipsis_w = f64::from(el.width());

    let cut_at = text::cut(&full, (max_width - ellipsis_w).max(0.0)).unwrap_or(0);
    let truncated = format!("{}…", text_str[..cut_at].trim_end());
    let mut tb = text::builder(font_cx, layout_cx, &truncated, family, style);
    tb.push_default(StyleProperty::TextWrapMode(TextWrapMode::NoWrap));
    let mut out = tb.build(&truncated);
    out.break_all_lines(None);
    out
}

pub(crate) fn compute_board_layout(
    board: &KanbanBoard,
    size: Size,
    scroll_x: &mut f64,
    col_scroll: &mut Vec<f64>,
    collapsed_subtasks: &HashSet<(usize, usize)>,
    filter_query: &str,
    hide_completed: bool,
    font_cx: &mut FontContext,
    layout_cx: &mut LayoutContext<BrushIndex>,
    empty_label: &str,
    no_matches_label: &str,
) -> BoardLayout {
    col_scroll.resize(board.columns.len(), 0.0);

    let font = theme::ui_font_settings();
    let card_style = Style {
        size: font.size,
        weight: font.weight,
        line_height: (f64::from(font.size) * 1.4).round().max(18.0),
    };
    let sub_size = (font.size - 1.5).max(11.0);
    let sub_style = Style {
        size: sub_size,
        weight: font.weight,
        line_height: (f64::from(sub_size) * 1.38).round().max(16.0),
    };
    let header_style = Style {
        size: font.size + 0.5,
        weight: 600.0,
        line_height: 20.0,
    };
    let small_style = Style {
        size: (font.size - 2.0).max(11.0),
        weight: 500.0,
        line_height: 16.0,
    };

    let n_cols = board.columns.len();
    let content_width = BOARD_PAD_X * 2.0
        + (n_cols as f64) * COLUMN_WIDTH
        + (n_cols as f64) * COLUMN_GAP
        + ADD_COL_WIDTH;
    let max_scroll_x = (content_width - size.width).max(0.0);
    *scroll_x = scroll_x.clamp(0.0, max_scroll_x);

    let h_reserve = if max_scroll_x > 0.5 { H_BAR_RESERVE } else { 0.0 };
    let col_height = (size.height - BOARD_PAD_Y * 2.0 - h_reserve).max(160.0);
    let inner_col_w = COLUMN_WIDTH - COL_PAD_X * 2.0;

    let mut columns = Vec::with_capacity(n_cols);
    for (c_idx, col) in board.columns.iter().enumerate() {
        let col_x = BOARD_PAD_X + (c_idx as f64) * (COLUMN_WIDTH + COLUMN_GAP) - *scroll_x;
        let outer = Rect::from_origin_size((col_x, BOARD_PAD_Y), (COLUMN_WIDTH, col_height));
        let header_rect = Rect::from_origin_size((col_x, BOARD_PAD_Y), (COLUMN_WIDTH, COL_HEADER_H));
        let footer_rect = Rect::from_origin_size(
            (col_x, outer.y1 - COL_FOOTER_H),
            (COLUMN_WIDTH, COL_FOOTER_H),
        );
        let cards_viewport = Rect::new(
            col_x + 2.0,
            header_rect.y1,
            outer.x1 - 2.0,
            footer_rect.y0,
        );

        let is_done_col = board.is_done_column(c_idx);
        let filtered_indices: Vec<usize> = col
            .cards
            .iter()
            .enumerate()
            .filter(|(_, card)| card.matches_filter(filter_query, hide_completed))
            .map(|(i, _)| i)
            .collect();
        let filter_active = !filter_query.trim().is_empty() || hide_completed;
        let count_str = if filter_active && filtered_indices.len() != col.cards.len() {
            format!("{}/{}", filtered_indices.len(), col.cards.len())
        } else {
            col.cards.len().to_string()
        };
        let count_layout = single_line_ellipsis(font_cx, layout_cx, &count_str, 58.0, small_style);
        let count_w = (f64::from(count_layout.width()) + 12.0).max(22.0);
        let count_h = 18.0;

        let menu_rect = Rect::from_origin_size(
            (outer.x1 - COL_PAD_X - ACTION_BTN, header_rect.y0 + (COL_HEADER_H - ACTION_BTN) / 2.0),
            (ACTION_BTN, ACTION_BTN),
        );

        let done_badge_origin = is_done_col.then(|| Point::new(col_x + COL_PAD_X + 3.0, header_rect.y0 + (COL_HEADER_H - 14.0) / 2.0));
        let title_x = col_x + COL_PAD_X + if is_done_col { 20.0 } else { 4.0 };
        let max_title_w = (menu_rect.x0 - title_x - count_w - 14.0).max(40.0);
        let title_layout = single_line_ellipsis(font_cx, layout_cx, &col.title, max_title_w, header_style);
        let title_origin = Point::new(title_x, header_rect.y0 + (COL_HEADER_H - 20.0) / 2.0);
        let title_w = f64::from(title_layout.width()).min(max_title_w);
        let title_rect = Rect::from_origin_size(
            (title_x - 2.0, header_rect.y0 + 6.0),
            (title_w + 8.0, COL_HEADER_H - 12.0),
        );

        let count_x = (title_x + title_w + 8.0).min(menu_rect.x0 - count_w - 6.0);
        let count_rect = Rect::from_origin_size(
            (count_x, header_rect.y0 + (COL_HEADER_H - count_h) / 2.0),
            (count_w, count_h),
        );
        let count_origin = Point::new(
            count_rect.x0 + (count_w - f64::from(count_layout.width())) / 2.0,
            count_rect.y0 + (count_h - 16.0) / 2.0,
        );

        // First measure every visible card's natural height so we know max_scroll_y before positioning.
        let card_x = col_x + COL_PAD_X;
        let card_w = inner_col_w;
        let card_text_w = (card_w - CARD_PAD_X * 2.0 - CHECKBOX_SIZE - CHECKBOX_GAP).max(40.0);

        struct MeasuredCard {
            card_idx: usize,
            title: RichText,
            height: f64,
            sub_header_h: f64,
            sub_count_layout: Option<Layout<BrushIndex>>,
            sub_bar_fill: f64,
            collapsed: bool,
            subtasks: Vec<(RichText, f64)>,
        }

        let mut measured = Vec::with_capacity(filtered_indices.len());
        let mut total_cards_h = 0.0;

        for (pos, &i_idx) in filtered_indices.iter().enumerate() {
            let card = &col.cards[i_idx];
            let title = build_rich_text(font_cx, layout_cx, &card.title, card_text_w, card_style, card.done);
            let top_block_h = title.height.max(CHECKBOX_SIZE);
            let mut h = CARD_PAD_Y + top_block_h + CARD_PAD_Y;
            let collapsed = collapsed_subtasks.contains(&(c_idx, i_idx));

            let mut sub_header_h = 0.0;
            let mut sub_count_layout = None;
            let mut sub_bar_fill = 0.0;
            let mut measured_subs = Vec::new();

            if !card.subtasks.is_empty() {
                let (done_sub, total_sub) = card.subtask_counts();
                sub_bar_fill = if total_sub > 0 { done_sub as f64 / total_sub as f64 } else { 0.0 };
                let count_text = format!("{done_sub}/{total_sub}");
                sub_count_layout = Some(single_line_ellipsis(font_cx, layout_cx, &count_text, 64.0, small_style));
                sub_header_h = SUB_HEADER_H;
                h += 8.0 + SUB_HEADER_H;

                if !collapsed {
                    let sub_text_w = (card_w - CARD_PAD_X * 2.0 - SUB_CHECKBOX_SIZE - SUB_CHECKBOX_GAP - 22.0).max(40.0);
                    h += 4.0;
                    for (s_idx, sub) in card.subtasks.iter().enumerate() {
                        let sub_rich = build_rich_text(font_cx, layout_cx, &sub.title, sub_text_w, sub_style, sub.done);
                        let row_h = sub_rich.height.max(SUB_CHECKBOX_SIZE + 2.0);
                        h += row_h;
                        if s_idx + 1 < card.subtasks.len() {
                            h += SUB_ROW_GAP;
                        }
                        measured_subs.push((sub_rich, row_h));
                    }
                }
            }

            total_cards_h += h;
            if pos + 1 < filtered_indices.len() {
                total_cards_h += CARD_GAP;
            }
            measured.push(MeasuredCard {
                card_idx: i_idx,
                title,
                height: h,
                sub_header_h,
                sub_count_layout,
                sub_bar_fill,
                collapsed,
                subtasks: measured_subs,
            });
        }

        let top_pad = 4.0;
        let bottom_pad = 6.0;
        let content_h = if measured.is_empty() {
            0.0
        } else {
            top_pad + total_cards_h + bottom_pad
        };
        let max_scroll_y = (content_h - cards_viewport.height()).max(0.0);
        col_scroll[c_idx] = col_scroll[c_idx].clamp(0.0, max_scroll_y);
        let sy = col_scroll[c_idx];

        let mut cards = Vec::with_capacity(measured.len());
        let mut cursor_y = cards_viewport.y0 + top_pad - sy;

        for m in measured {
            let rect = Rect::from_origin_size((card_x, cursor_y), (card_w, m.height));
            let title_x = card_x + CARD_PAD_X + CHECKBOX_SIZE + CHECKBOX_GAP;
            let title_y = cursor_y + CARD_PAD_Y;
            let checkbox_y = title_y + (card_style.line_height - CHECKBOX_SIZE) / 2.0;
            let checkbox_rect = Rect::from_origin_size((card_x + CARD_PAD_X, checkbox_y), (CHECKBOX_SIZE, CHECKBOX_SIZE));
            let menu_rect = Rect::from_origin_size(
                (rect.x1 - 6.0 - ACTION_BTN, rect.y0 + 6.0),
                (ACTION_BTN, ACTION_BTN),
            );

            let mut subtask_sep_y = None;
            let mut subtask_header_rect = None;
            let mut subtask_chevron_rect = None;
            let mut subtask_bar_rect = None;
            let mut subtask_count_origin = None;
            let mut subtask_add_rect = None;
            let mut subtasks = Vec::with_capacity(m.subtasks.len());

            if m.sub_header_h > 0.0 {
                let top_h = m.title.height.max(CHECKBOX_SIZE);
                let sep_y = cursor_y + CARD_PAD_Y + top_h + 7.0;
                subtask_sep_y = Some(sep_y);
                let header_y = sep_y + 1.0;
                let sh_rect = Rect::from_origin_size(
                    (card_x + CARD_PAD_X, header_y),
                    (card_w - CARD_PAD_X * 2.0, SUB_HEADER_H),
                );
                let chevron = Rect::from_origin_size((sh_rect.x0, header_y + 4.0), (16.0, 16.0));
                let add_rect = Rect::from_origin_size((sh_rect.x1 - 18.0, header_y + 3.0), (18.0, 18.0));
                let count_w = m
                    .sub_count_layout
                    .as_ref()
                    .map_or(0.0, |l| f64::from(l.width()));
                let bar_x = chevron.x1 + 6.0;
                let count_x = add_rect.x0 - count_w - 6.0;
                let bar_w = (count_x - bar_x - 8.0).max(24.0);
                let bar = Rect::from_origin_size((bar_x, header_y + (SUB_HEADER_H - 4.0) / 2.0), (bar_w, 4.0));
                let count_origin = Point::new(count_x, header_y + (SUB_HEADER_H - 16.0) / 2.0);

                subtask_header_rect = Some(sh_rect);
                subtask_chevron_rect = Some(chevron);
                subtask_bar_rect = Some(bar);
                subtask_count_origin = Some(count_origin);
                subtask_add_rect = Some(add_rect);

                let mut sub_y = header_y + SUB_HEADER_H + 4.0;
                for (sub_rich, row_h) in m.subtasks {
                    let row_rect = Rect::from_origin_size((card_x + CARD_PAD_X, sub_y), (card_w - CARD_PAD_X * 2.0, row_h));
                    let cb_y = sub_y + (sub_style.line_height - SUB_CHECKBOX_SIZE) / 2.0;
                    let cb_rect = Rect::from_origin_size((row_rect.x0, cb_y), (SUB_CHECKBOX_SIZE, SUB_CHECKBOX_SIZE));
                    let del_rect = Rect::from_origin_size((row_rect.x1 - 18.0, sub_y + 1.0), (18.0, 18.0));
                    let text_origin = Point::new(cb_rect.x1 + SUB_CHECKBOX_GAP, sub_y);
                    subtasks.push(SubtaskLayout {
                        rect: row_rect,
                        checkbox_rect: cb_rect,
                        text_origin,
                        text: sub_rich,
                        delete_rect: del_rect,
                    });
                    sub_y += row_h + SUB_ROW_GAP;
                }
            }

            cards.push(CardLayout {
                card_idx: m.card_idx,
                rect,
                checkbox_rect,
                title_origin: Point::new(title_x, title_y),
                title: m.title,
                menu_rect,
                subtask_sep_y,
                subtask_header_rect,
                subtask_chevron_rect,
                subtask_bar_rect,
                subtask_bar_fill: m.sub_bar_fill,
                subtask_count_origin,
                subtask_count_layout: m.sub_count_layout,
                subtask_add_rect,
                subtasks,
                collapsed: m.collapsed,
            });
            cursor_y += m.height + CARD_GAP;
        }

        let (empty_origin, empty_layout) = if cards.is_empty() {
            let msg = if col.cards.is_empty() { empty_label } else { no_matches_label };
            let layout = single_line_ellipsis(font_cx, layout_cx, msg, inner_col_w - 16.0, card_style);
            let w = f64::from(layout.width());
            let origin = Point::new(
                cards_viewport.x0 + (cards_viewport.width() - w) / 2.0,
                cards_viewport.y0 + 24.0,
            );
            (Some(origin), Some(layout))
        } else {
            (None, None)
        };

        let add_card_rect = Rect::from_origin_size(
            (col_x + COL_PAD_X, footer_rect.y0 + 6.0),
            (inner_col_w, COL_FOOTER_H - 12.0),
        );

        let (v_scroll_track, v_scroll_thumb) = if max_scroll_y > 0.5 && cards_viewport.height() > 24.0 {
            let track = Rect::new(
                outer.x1 - SCROLLBAR_THICKNESS - SCROLLBAR_INSET,
                cards_viewport.y0 + 4.0,
                outer.x1 - SCROLLBAR_INSET,
                cards_viewport.y1 - 4.0,
            );
            let ratio = (cards_viewport.height() / content_h).clamp(0.08, 1.0);
            let thumb_h = (track.height() * ratio).max(24.0).min(track.height());
            let travel = (track.height() - thumb_h).max(0.0);
            let frac = if max_scroll_y > 0.0 { sy / max_scroll_y } else { 0.0 };
            let thumb_y = track.y0 + travel * frac;
            let thumb = Rect::from_origin_size((track.x0, thumb_y), (SCROLLBAR_THICKNESS, thumb_h));
            (Some(track), Some(thumb))
        } else {
            (None, None)
        };

        columns.push(ColumnLayout {
            outer,
            header_rect,
            done_badge_origin,
            title_origin,
            title_rect,
            title_layout,
            count_rect,
            count_origin,
            count_layout,
            menu_rect,
            cards_viewport,
            total_cards: col.cards.len(),
            cards,
            empty_origin,
            empty_layout,
            max_scroll_y,
            footer_rect,
            add_card_rect,
            v_scroll_track,
            v_scroll_thumb,
        });
    }

    let add_col_x = BOARD_PAD_X + (n_cols as f64) * (COLUMN_WIDTH + COLUMN_GAP) - *scroll_x;
    let add_column_rect = Rect::from_origin_size((add_col_x, BOARD_PAD_Y), (ADD_COL_WIDTH, ADD_COL_HEIGHT));

    let (h_scroll_track, h_scroll_thumb) = if max_scroll_x > 0.5 && size.width > 48.0 {
        let track = Rect::new(
            BOARD_PAD_X,
            size.height - SCROLLBAR_THICKNESS - 4.0,
            (size.width - BOARD_PAD_X).max(BOARD_PAD_X + 24.0),
            size.height - 4.0,
        );
        let ratio = (size.width / content_width).clamp(0.08, 1.0);
        let thumb_w = (track.width() * ratio).max(32.0).min(track.width());
        let travel = (track.width() - thumb_w).max(0.0);
        let frac = if max_scroll_x > 0.0 { *scroll_x / max_scroll_x } else { 0.0 };
        let thumb_x = track.x0 + travel * frac;
        let thumb = Rect::from_origin_size((thumb_x, track.y0), (thumb_w, SCROLLBAR_THICKNESS));
        (Some(track), Some(thumb))
    } else {
        (None, None)
    };

    BoardLayout {
        columns,
        add_column_rect,
        max_scroll_x,
        h_scroll_track,
        h_scroll_thumb,
    }
}

impl BoardLayout {
    pub(crate) fn hit_test(&self, pos: Point) -> Option<HoverTarget> {
        if let Some(thumb) = self.h_scroll_thumb
            && thumb.inflate(4.0, 4.0).contains(pos)
        {
            return Some(HoverTarget::HScrollThumb);
        }

        for (c_idx, col) in self.columns.iter().enumerate() {
            if let Some(thumb) = col.v_scroll_thumb
                && thumb.inflate(4.0, 4.0).contains(pos)
            {
                return Some(HoverTarget::VScrollThumb(c_idx));
            }
            if !col.outer.contains(pos) {
                continue;
            }
            if col.menu_rect.contains(pos) {
                return Some(HoverTarget::ColumnMenu(c_idx));
            }
            if col.add_card_rect.contains(pos) {
                return Some(HoverTarget::AddCard(c_idx));
            }
            if col.cards_viewport.contains(pos) {
                for card in &col.cards {
                    if !card.rect.contains(pos) {
                        continue;
                    }
                    let i_idx = card.card_idx;
                    if card.menu_rect.contains(pos) {
                        return Some(HoverTarget::CardMenu(c_idx, i_idx));
                    }
                    if card.checkbox_rect.inflate(3.0, 3.0).contains(pos) {
                        return Some(HoverTarget::CardCheckbox(c_idx, i_idx));
                    }
                    if let Some(add_rect) = card.subtask_add_rect
                        && add_rect.contains(pos)
                    {
                        return Some(HoverTarget::SubtaskAdd(c_idx, i_idx));
                    }
                    if let Some(sh_rect) = card.subtask_header_rect
                        && sh_rect.contains(pos)
                    {
                        return Some(HoverTarget::SubtaskToggle(c_idx, i_idx));
                    }
                    for (s_idx, sub) in card.subtasks.iter().enumerate() {
                        if !sub.rect.contains(pos) {
                            continue;
                        }
                        if sub.delete_rect.contains(pos) {
                            return Some(HoverTarget::SubtaskDelete(c_idx, i_idx, s_idx));
                        }
                        if sub.checkbox_rect.inflate(3.0, 3.0).contains(pos) {
                            return Some(HoverTarget::SubtaskCheckbox(c_idx, i_idx, s_idx));
                        }
                        for (target, rects) in &sub.text.links {
                            if rects.iter().any(|r| (*r + sub.text_origin.to_vec2()).contains(pos)) {
                                return Some(HoverTarget::SubtaskLink(c_idx, i_idx, s_idx, target.clone()));
                            }
                        }
                        for (tag, rects) in &sub.text.tags {
                            if rects.iter().any(|r| (*r + sub.text_origin.to_vec2()).inflate(3.0, 1.0).contains(pos)) {
                                return Some(HoverTarget::SubtaskTag(c_idx, i_idx, s_idx, tag.clone()));
                            }
                        }
                    }
                    for (target, rects) in &card.title.links {
                        if rects.iter().any(|r| (*r + card.title_origin.to_vec2()).contains(pos)) {
                            return Some(HoverTarget::CardLink(c_idx, i_idx, target.clone()));
                        }
                    }
                    for (tag, rects) in &card.title.tags {
                        if rects.iter().any(|r| (*r + card.title_origin.to_vec2()).inflate(3.0, 1.0).contains(pos)) {
                            return Some(HoverTarget::CardTag(c_idx, i_idx, tag.clone()));
                        }
                    }
                    return Some(HoverTarget::Card(c_idx, i_idx));
                }
            }
            return None;
        }

        if self.add_column_rect.contains(pos) {
            return Some(HoverTarget::AddColumn);
        }
        None
    }

    pub(crate) fn prompt_rect(&self, target: &KanbanPrompt, view_size: Size) -> Option<Rect> {
        let prompt_h: f64 = 34.0;
        let raw = match *target {
            KanbanPrompt::AddColumn => Rect::from_origin_size(
                self.add_column_rect.origin(),
                (self.add_column_rect.width().max(220.0), prompt_h.max(self.add_column_rect.height().min(40.0))),
            ),
            KanbanPrompt::RenameColumn(col) => {
                let c = self.columns.get(col)?;
                Rect::from_origin_size(
                    (c.header_rect.x0 + COL_PAD_X, c.header_rect.y0 + 5.0),
                    (COLUMN_WIDTH - COL_PAD_X * 2.0, prompt_h),
                )
            }
            KanbanPrompt::AddCard(col) => {
                let c = self.columns.get(col)?;
                Rect::from_origin_size(
                    (c.footer_rect.x0 + COL_PAD_X, c.footer_rect.y0 + 4.0),
                    (COLUMN_WIDTH - COL_PAD_X * 2.0, prompt_h),
                )
            }
            KanbanPrompt::EditCard(col, card) => {
                let card_l = self.columns.get(col)?.cards.iter().find(|c| c.card_idx == card)?;
                let y = card_l.rect.y0.clamp(self.columns[col].cards_viewport.y0, self.columns[col].cards_viewport.y1 - prompt_h);
                Rect::from_origin_size((card_l.rect.x0, y), (card_l.rect.width(), prompt_h))
            }
            KanbanPrompt::AddSubtask(col, card) => {
                let c = self.columns.get(col)?;
                let card_l = c.cards.iter().find(|c| c.card_idx == card)?;
                let y = (card_l.rect.y1 - 4.0).clamp(c.cards_viewport.y0, c.cards_viewport.y1 - prompt_h);
                Rect::from_origin_size((card_l.rect.x0 + 8.0, y), (card_l.rect.width() - 16.0, prompt_h))
            }
            KanbanPrompt::EditSubtask(col, card, sub) => {
                let c = self.columns.get(col)?;
                let sub_l = c.cards.iter().find(|c| c.card_idx == card)?.subtasks.get(sub)?;
                let y = sub_l.rect.y0.clamp(c.cards_viewport.y0, c.cards_viewport.y1 - prompt_h);
                Rect::from_origin_size((sub_l.rect.x0, y), (sub_l.rect.width(), prompt_h))
            }
        };

        let x = raw.x0.clamp(8.0, (view_size.width - raw.width() - 8.0).max(8.0));
        let y = raw.y0.clamp(8.0, (view_size.height - raw.height() - 8.0).max(8.0));
        Some(Rect::from_origin_size((x, y), raw.size()))
    }
}

pub(crate) fn card_for_double_click(layout: &BoardLayout, pos: Point) -> Option<KanbanPrompt> {
    for (c_idx, col) in layout.columns.iter().enumerate() {
        if col.title_rect.contains(pos) {
            return Some(KanbanPrompt::RenameColumn(c_idx));
        }
        if col.cards_viewport.contains(pos) {
            for card in &col.cards {
                if !card.rect.contains(pos) {
                    continue;
                }
                let i_idx = card.card_idx;
                for (s_idx, sub) in card.subtasks.iter().enumerate() {
                    if sub.rect.contains(pos)
                        && !sub.checkbox_rect.inflate(3.0, 3.0).contains(pos)
                        && !sub.delete_rect.contains(pos)
                    {
                        return Some(KanbanPrompt::EditSubtask(c_idx, i_idx, s_idx));
                    }
                }
                if !card.checkbox_rect.inflate(3.0, 3.0).contains(pos)
                    && !card.menu_rect.contains(pos)
                    && !card.subtask_header_rect.is_some_and(|r| r.contains(pos))
                {
                    return Some(KanbanPrompt::EditCard(c_idx, i_idx));
                }
            }
        }
    }
    None
}

pub(crate) fn menu_target_at(layout: &BoardLayout, pos: Point) -> Option<super::KanbanMenuTarget> {
    for (c_idx, col) in layout.columns.iter().enumerate() {
        if !col.outer.contains(pos) {
            continue;
        }
        if col.cards_viewport.contains(pos) {
            for card in &col.cards {
                if !card.rect.contains(pos) {
                    continue;
                }
                let i_idx = card.card_idx;
                for (s_idx, sub) in card.subtasks.iter().enumerate() {
                    if sub.rect.contains(pos) {
                        return Some(super::KanbanMenuTarget::Subtask(c_idx, i_idx, s_idx));
                    }
                }
                return Some(super::KanbanMenuTarget::Card(c_idx, i_idx));
            }
        }
        return Some(super::KanbanMenuTarget::Column(c_idx));
    }
    None
}

pub(crate) fn card_drag_at(layout: &BoardLayout, pos: Point) -> Option<(usize, usize)> {
    match layout.hit_test(pos) {
        Some(HoverTarget::Card(col, card)) => Some((col, card)),
        _ => None,
    }
}

pub(crate) fn column_header_drag_at(layout: &BoardLayout, pos: Point) -> Option<usize> {
    layout
        .columns
        .iter()
        .position(|col| col.header_rect.contains(pos) && !col.menu_rect.contains(pos))
}

pub(crate) fn card_drop_target(
    layout: &BoardLayout,
    from_col: usize,
    from_idx: usize,
    pointer: Point,
) -> Option<super::CardDropTarget> {
    let to_col = layout.columns.iter().position(|col| {
        pointer.x >= col.outer.x0 - COLUMN_GAP * 0.5 && pointer.x <= col.outer.x1 + COLUMN_GAP * 0.5
    })?;
    let col = &layout.columns[to_col];
    let insert_slot = col
        .cards
        .iter()
        .position(|card| pointer.y < card.rect.center().y)
        .unwrap_or(col.cards.len());

    let move_to_idx = if to_col == from_col {
        let visual_from = col.cards.iter().position(|c| c.card_idx == from_idx);
        if visual_from.is_some_and(|vf| insert_slot == vf || insert_slot == vf + 1) {
            return None;
        }
        let dest = col.cards.get(insert_slot).map_or(col.total_cards, |c| c.card_idx);
        if dest > from_idx { dest - 1 } else { dest }
    } else {
        col.cards.get(insert_slot).map_or(col.total_cards, |c| c.card_idx)
    };

    let (indicator_rect, is_empty_col) = if col.cards.is_empty() {
        (
            Rect::from_origin_size(
                (col.outer.x0 + COL_PAD_X, col.cards_viewport.y0 + 8.0),
                (COLUMN_WIDTH - COL_PAD_X * 2.0, 44.0),
            ),
            true,
        )
    } else {
        let raw_y = if insert_slot == 0 {
            col.cards[0].rect.y0 - CARD_GAP * 0.5
        } else if insert_slot >= col.cards.len() {
            col.cards.last().expect("non-empty cards").rect.y1 + CARD_GAP * 0.5
        } else {
            (col.cards[insert_slot - 1].rect.y1 + col.cards[insert_slot].rect.y0) * 0.5
        };
        let min_y = col.cards_viewport.y0 + 4.0;
        let max_y = (col.cards_viewport.y1 - 4.0).max(min_y);
        let y = raw_y.clamp(min_y, max_y);
        (
            Rect::from_origin_size(
                (col.outer.x0 + COL_PAD_X, y - 1.5),
                (COLUMN_WIDTH - COL_PAD_X * 2.0, 3.0),
            ),
            false,
        )
    };

    Some(super::CardDropTarget {
        to_col,
        insert_slot,
        move_to_idx,
        indicator_rect,
        is_empty_col,
    })
}

pub(crate) fn column_drop_target(
    layout: &BoardLayout,
    from_col: usize,
    pointer: Point,
) -> Option<super::ColumnDropTarget> {
    if layout.columns.len() < 2 {
        return None;
    }
    let insert_slot = layout
        .columns
        .iter()
        .position(|col| pointer.x < col.outer.center().x)
        .unwrap_or(layout.columns.len());
    if insert_slot == from_col || insert_slot == from_col + 1 {
        return None;
    }
    let move_to_col = if insert_slot > from_col {
        insert_slot - 1
    } else {
        insert_slot
    };

    let x = if insert_slot == 0 {
        layout.columns[0].outer.x0 - COLUMN_GAP * 0.5
    } else if insert_slot >= layout.columns.len() {
        layout.columns.last().expect("columns >= 2").outer.x1 + COLUMN_GAP * 0.5
    } else {
        (layout.columns[insert_slot - 1].outer.x1 + layout.columns[insert_slot].outer.x0) * 0.5
    };
    let top = layout.columns[0].outer.y0;
    let bottom = layout.columns[0].outer.y1;
    let indicator_rect = Rect::new(x - 1.5, top + 6.0, x + 1.5, bottom - 6.0);

    Some(super::ColumnDropTarget {
        insert_slot,
        move_to_col,
        indicator_rect,
    })
}
