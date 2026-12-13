use gpui::{ElementId, IntoElement, div, prelude::*};

use crate::ui::theme::Theme;

pub fn search_bar<I>(
    id: I,
    query: &str,
    placeholder: &'static str,
    t: Theme,
) -> impl IntoElement + use<I>
where
    I: Into<ElementId>,
{
    let empty = query.is_empty();
    let text = if empty { placeholder.to_string() } else { query.to_string() };
    let color = if empty { t.text_muted } else { t.text_primary };

    div()
        .id(id)
        .size_full()
        .px_3()
        .flex()
        .items_center()
        .rounded_lg()
        .bg(t.glass_well)
        .border_1()
        .border_color(t.hairline)
        .text_xs()
        .text_color(color)
        .truncate()
        .child(text)
}
