use aquilum_core::kanban::KanbanBoard;
use masonry::core::{NewWidget, PropertySet, Widget, WidgetId};
use masonry::layout::Length;
use masonry::properties::types::{CrossAxisAlignment, MainAxisAlignment};
use masonry::properties::{Gap, Padding};
use masonry::widgets::{Flex, SizedBox};

use super::KanbanView;
use crate::i18n::{t, t_with};
use crate::ui::editor::TextEditor;
use crate::ui::handle::Handle;
use crate::ui::icons;
use crate::ui::note::TitleField;
use crate::ui::search::{self, Placeholder};
use crate::ui::settings::controls::InputBox;
use crate::ui::tokens::size;
use crate::ui::widgets::{BAR_HEIGHT, Caption, ControlSize, IconButton, IconView, Label, Leading, Slot, TextButton, Variant};
use crate::ui::{style, theme};

pub struct KanbanPageView<'a> {
    pub file_name: &'a str,
    pub title: &'a str,
    pub board: KanbanBoard,
    pub can_back: bool,
    pub can_forward: bool,
    pub compact: bool,
}

pub struct KanbanIds {
    pub back: WidgetId,
    pub forward: WidgetId,
    pub filter_button: WidgetId,
    pub add_column: WidgetId,
    pub source_toggle: WidgetId,
    pub more: WidgetId,
    pub filter_slot: Handle<Slot>,
    pub error_slot: Handle<Slot>,
    pub name: Handle<Caption>,
    pub title_box: Handle<TitleField>,
    pub title: Handle<TextEditor>,
    pub summary: Handle<Label>,
    pub board: Handle<KanbanView>,
}

pub struct KanbanFilterIds {
    pub field: Handle<TextEditor>,
    pub placeholder: Handle<Placeholder>,
    pub count: Handle<Label>,
    pub hide_completed: Handle<TextButton>,
    pub close: WidgetId,
}

pub fn filter_bar(query: &str, hide_completed: bool, count_text: &str) -> (NewWidget<dyn Widget>, KanbanFilterIds) {
    let (placeholder, field, placeholder_handle) = search::field(query, t("kanban.filterPlaceholder"), size::SIZE_24);
    let count = NewWidget::new(Label::new(count_text, |t| t.text_muted).nowrap());
    let count_handle = Handle::of(&count);
    let icon = IconView::new(icons::SEARCH, size::SIZE_16, size::SIZE_16, 1.4, || theme::current().icon_secondary);
    let input = InputBox::new(search::input_row(icon, placeholder, Some(search::after_gap(count).erased())), size::PAGE_SEARCH_MAX_WIDTH);
    let hide_btn = NewWidget::new(
        TextButton::new(t("kanban.hideCompleted"), Variant::Ghost)
            .size(ControlSize::Xs)
            .pressed(hide_completed),
    );
    let hide_handle = Handle::of(&hide_btn);
    let close = NewWidget::new(IconButton::new(icons::X, t("kanban.clearFilter")));
    let close_id = close.id();
    let ids = KanbanFilterIds {
        field,
        placeholder: placeholder_handle,
        count: count_handle,
        hide_completed: hide_handle,
        close: close_id,
    };
    let actions = NewWidget::new(
        Flex::row()
            .cross_axis_alignment(CrossAxisAlignment::Center)
            .with_fixed(hide_btn)
            .with_fixed(close),
    )
    .with_props(PropertySet::new().with(Gap::new(Length::px(size::SPACE_4))));
    let group = NewWidget::new(
        Flex::row()
            .cross_axis_alignment(CrossAxisAlignment::Center)
            .with(input, 1.0)
            .with_fixed(actions),
    )
    .with_props(PropertySet::new().with(Gap::new(Length::px(size::SPACE_8))));
    let widest = size::PAGE_SEARCH_MAX_WIDTH + size::SPACE_8 + 200.0;
    let bar = NewWidget::new(Flex::row().with(crate::ui::widgets::MaxWidth::new(group, widest), 1.0))
        .with_props(PropertySet::new().with(Padding::from_vh(Length::px(size::SPACE_4), Length::px(size::SPACE_12))))
        .with_class(style::EDITOR);
    (bar.erased(), ids)
}

pub fn format_summary(board: &KanbanBoard) -> String {
    let total = board.total_cards();
    if total == 0 {
        String::new()
    } else {
        let done = board.done_cards();
        t_with("kanban.progress", &[("done", &done.to_string()), ("total", &total.to_string())])
    }
}

pub fn page(view: KanbanPageView<'_>) -> (NewWidget<Flex>, KanbanIds) {
    let back = NewWidget::new(IconButton::new(icons::ARROW_LEFT, t("editor.back"))).disabled(!view.can_back);
    let forward = NewWidget::new(IconButton::new(icons::ARROW_RIGHT, t("editor.forward"))).disabled(!view.can_forward);
    let (back_id, forward_id) = (back.id(), forward.id());

    let filter_button = NewWidget::new(IconButton::new(icons::SEARCH, t("kanban.filter")));
    let filter_button_id = filter_button.id();

    let add_column = NewWidget::new(
        TextButton::new(t("kanban.addColumn"), Variant::Ghost)
            .size(ControlSize::Xs)
            .icon_before(icons::PLUS),
    );
    let add_column_id = add_column.id();

    let source_toggle = NewWidget::new(
        TextButton::new(t("kanban.viewMarkdown"), Variant::Ghost)
            .size(ControlSize::Xs)
            .icon_before(icons::FILE_TEXT),
    );
    let source_toggle_id = source_toggle.id();

    let more = NewWidget::new(IconButton::new(icons::MORE_HORIZONTAL, t("editor.noteActions")));
    let more_id = more.id();

    let name = NewWidget::new(Caption::new(view.file_name));
    let name_handle = Handle::of(&name);
    let name_slot = Slot::shown(name, !view.compact);

    let left = NewWidget::new(
        Flex::row()
            .cross_axis_alignment(CrossAxisAlignment::Center)
            .with_fixed(back)
            .with_fixed(forward),
    )
    .with_props(PropertySet::new().with(Gap::new(Length::px(size::SPACE_4))));

    let right = NewWidget::new(
        Flex::row()
            .cross_axis_alignment(CrossAxisAlignment::Center)
            .with_fixed(filter_button)
            .with_fixed(Slot::shown(add_column, !view.compact))
            .with_fixed(source_toggle)
            .with_fixed(more),
    )
    .with_props(PropertySet::new().with(Gap::new(Length::px(size::SPACE_4))));

    let toolbar = Flex::row()
        .main_axis_alignment(MainAxisAlignment::SpaceBetween)
        .cross_axis_alignment(CrossAxisAlignment::Center)
        .with_fixed(left)
        .with(name_slot, 1.0)
        .with_fixed(right);
    let toolbar = NewWidget::new(SizedBox::new(NewWidget::new(toolbar)).height(Length::px(BAR_HEIGHT)))
        .with_props(
            PropertySet::new()
                .with(Padding::all(Length::px(size::SPACE_4)))
                .with(Gap::new(Length::px(size::SPACE_8))),
        )
        .with_class(style::EDITOR);

    let filter_slot = Slot::fit(NewWidget::new(SizedBox::empty()).erased());
    let filter_slot_handle = Handle::of(&filter_slot);

    let error_slot = Slot::fit(NewWidget::new(SizedBox::empty()).erased());
    let error_slot_handle = Handle::of(&error_slot);

    let title_area = NewWidget::new(
        TextEditor::single_line(view.title)
            .wrapping()
            .styled(style::editor_title),
    )
    .with_class(style::EDITOR_TEXT);
    let title = Handle::of(&title_area);
    let title_field = TitleField::new(title_area, view.title.is_empty());
    let title_box = Handle::of(&title_field);

    let summary_text = format_summary(&view.board);
    let summary_label = crate::ui::text::label(&summary_text, |t| t.text_tertiary, None, Leading::Px(size::SIZE_20 as f32));
    let summary = Handle::of(&summary_label);

    let header_row = NewWidget::new(
        Flex::row()
            .main_axis_alignment(MainAxisAlignment::SpaceBetween)
            .cross_axis_alignment(CrossAxisAlignment::Center)
            .with(title_field, 1.0)
            .with_fixed(summary_label),
    )
    .with_props(
        PropertySet::new()
            .with(Padding {
                left: Length::px(24.0),
                right: Length::px(24.0),
                top: Length::px(4.0),
                bottom: Length::ZERO,
            })
            .with(Gap::new(Length::px(size::SPACE_12))),
    );

    let board_widget = KanbanView::new(view.board);
    let board = Handle::of(&board_widget);

    let page = Flex::column()
        .cross_axis_alignment(CrossAxisAlignment::Stretch)
        .with_fixed(toolbar)
        .with_fixed(filter_slot)
        .with_fixed(error_slot)
        .with_fixed(header_row)
        .with(board_widget, 1.0);
    let page = NewWidget::new(page).with_class(style::EDITOR);

    let ids = KanbanIds {
        back: back_id,
        forward: forward_id,
        filter_button: filter_button_id,
        add_column: add_column_id,
        source_toggle: source_toggle_id,
        more: more_id,
        filter_slot: filter_slot_handle,
        error_slot: error_slot_handle,
        name: name_handle,
        title_box,
        title,
        summary,
        board,
    };

    (page, ids)
}
