use gpui::{
    AnyElement, Context, ElementId, FontWeight, IntoElement, MouseButton, Rgba, div, prelude::*,
    px, rgba,
};

use crate::state::Tally;
use crate::ui::components::table::ROW_H;
use crate::ui::theme::Theme;

pub const MAX_ANIM_DRAWER_H: f32 = 280.0;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RowSelection {
    None,
    Primary,
    Inherited,
}

pub fn selectable_row(
    id: impl Into<ElementId>,
    selection: RowSelection,
    on_select: impl Fn(&mut Tally, &mut Context<Tally>) + 'static,
    cells: impl IntoIterator<Item = AnyElement>,
    t: Theme,
    cx: &mut Context<Tally>,
) -> AnyElement {
    let bg = match selection {
        RowSelection::None => rgba(0x00000000),
        RowSelection::Primary => Rgba { a: 0.24, ..t.accent },
        RowSelection::Inherited => Rgba { a: 0.11, ..t.accent },
    };
    let hover_bg = match selection {
        RowSelection::None => t.row_hover,
        RowSelection::Primary => Rgba { a: 0.30, ..t.accent },
        RowSelection::Inherited => Rgba { a: 0.17, ..t.accent },
    };

    div()
        .id(id)
        .w_full()
        .h(px(ROW_H))
        .flex()
        .items_stretch()
        .flex_shrink_0()
        .px_2()
        .text_xs()
        .cursor_pointer()
        .bg(bg)
        .hover(move |s| s.bg(hover_bg))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _, _, cx| {
                on_select(this, cx);
            }),
        )
        .children(cells)
        .into_any_element()
}

pub const CATEGORY_GAP: f32 = 14.0;

pub fn category_heading_cell(
    heading: &'static str,
    count: usize,
    width: f32,
    has_gap: bool,
    right_border: bool,
    t: Theme,
) -> AnyElement {
    let top_gap = if has_gap { CATEGORY_GAP } else { 0.0 };

    div()
        .w(px(width))
        .h_full()
        .flex_shrink_0()
        .pt(px(top_gap))
        .px_1()
        .pb(px(3.0))
        .flex()
        .items_end()
        .gap(px(6.0))
        .when(right_border, |el| el.border_r_1().border_color(t.hairline))
        .child(
            div()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(t.text_primary)
                .child(heading),
        )
        .child(div().pb(px(1.0)).text_xs().text_color(t.text_muted).child(format!("{count}")))
        .into_any_element()
}

pub fn category_row(
    id: impl Into<ElementId>,
    has_gap: bool,
    cells: impl IntoIterator<Item = AnyElement>,
) -> AnyElement {
    let top_gap = if has_gap { CATEGORY_GAP } else { 0.0 };

    div()
        .id(id)
        .w_full()
        .h(px(ROW_H + top_gap))
        .flex_shrink_0()
        .px_2()
        .flex()
        .items_stretch()
        .children(cells)
        .into_any_element()
}

pub fn expandable_drawer(
    id: impl Into<ElementId>,
    expand_t: f32,
    child_count: usize,
    children: impl IntoIterator<Item = AnyElement>,
) -> AnyElement {
    let full_h = child_count as f32 * ROW_H;
    let vis_h = if expand_t >= 0.999 {
        full_h
    } else {
        (full_h.min(MAX_ANIM_DRAWER_H) * expand_t).max(0.0)
    };
    let fade = ((expand_t - 0.12) / 0.88).clamp(0.0, 1.0);
    let slide_y = (1.0 - expand_t) * -6.0;

    div()
        .id(id)
        .w_full()
        .h(px(vis_h))
        .flex_shrink_0()
        .overflow_hidden()
        .child(div().w_full().flex().flex_col().mt(px(slide_y)).opacity(fade).children(children))
        .into_any_element()
}
