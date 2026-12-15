use std::rc::Rc;

use gpui::TextRun;
use gpui::{
    App, Context, InteractiveElement, IntoElement, MouseButton, ParentElement, Pixels, Rgba,
    SharedString, Styled, Window, div, prelude::FluentBuilder, px, rgba,
};

use crate::state::Page;
use crate::ui::components::icon::icon;
use crate::ui::motion::{self, Motion};
use crate::ui::theme::Theme;

pub type OnSelectPage = Rc<dyn Fn(Page, &mut Window, &mut App)>;

#[rustfmt::skip]
const NAV_KEYS: [u64; 3] = [
    motion::key("nav", 0),
    motion::key("nav", 1),
    motion::key("nav", 2),
];

const PAGES: [Page; 3] = [Page::Processes, Page::Performance, Page::Startup];

pub fn select<T: AsMut<Motion> + 'static>(motion: &mut Motion, target: Page, cx: &mut Context<T>) {
    for (i, &page) in PAGES.iter().enumerate() {
        motion.set(NAV_KEYS[i], if page == target { 1.0 } else { 0.0 }, cx);
    }
}

pub fn nav<F>(
    active: Page,
    motion: &mut Motion,
    t: Theme,
    window: &Window,
    on_select: F,
) -> impl IntoElement + use<F>
where
    F: Fn(Page, &mut Window, &mut App) + 'static,
{
    let on_select: OnSelectPage = Rc::new(on_select);

    let p = [
        motion.get(NAV_KEYS[0], if active == Page::Processes { 1.0 } else { 0.0 }),
        motion.get(NAV_KEYS[1], if active == Page::Performance { 1.0 } else { 0.0 }),
        motion.get(NAV_KEYS[2], if active == Page::Startup { 1.0 } else { 0.0 }),
    ];

    div().absolute().bottom(px(20.0)).left_0().right_0().flex().justify_center().child(
        div()
            .occlude()
            .h(px(44.0))
            .px(px(6.0))
            .flex()
            .items_center()
            .gap(px(4.0))
            .rounded_full()
            .bg(t.pill)
            .backdrop_blur(px(4.0))
            .border_1()
            .border_color(t.hairline_strong)
            .child(nav_item(Page::Processes, active, p[0], t, window, Rc::clone(&on_select)))
            .child(nav_item(Page::Performance, active, p[1], t, window, Rc::clone(&on_select)))
            .child(nav_item(Page::Startup, active, p[2], t, window, on_select)),
    )
}

fn measure_label(label: &'static str, window: &Window) -> Pixels {
    let style = window.text_style();
    let font_size = style.font_size.to_pixels(window.rem_size()) * 0.875;
    let run = TextRun {
        len: label.len(),
        font: style.font(),
        color: style.color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };

    window.text_system().shape_line(SharedString::from(label), font_size, &[run], None).width
}

fn nav_item(
    target: Page,
    active_page: Page,
    progress: f32,
    t: Theme,
    window: &Window,
    on_select: OnSelectPage,
) -> impl IntoElement {
    let active = active_page == target;
    let label = target.label();
    let color = if active { t.text_primary } else { t.text_muted };
    let k = progress.clamp(0.0, 1.12);

    let text_w = f32::from(measure_label(label, window));
    let gap = 8.0;
    let label_w = ((text_w + gap) * k).max(0.0);

    div()
        .id(label)
        .h(px(32.0))
        .px(px(11.0))
        .flex()
        .items_center()
        .justify_center()
        .overflow_hidden()
        .rounded_full()
        .cursor_pointer()
        .bg(if active { t.row_selected } else { rgba(0x00000000) })
        .hover(move |s| s.bg(t.row_hover))
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            on_select(target, window, cx);
        })
        .child(page_icon(target, color))
        .when(label_w > 0.5, move |el| {
            el.child(
                div()
                    .w(px(label_w))
                    .px(px(gap * k.min(1.0)))
                    .overflow_hidden()
                    .text_sm()
                    .whitespace_nowrap()
                    .text_color(color)
                    .child(label),
            )
        })
}

fn page_icon(page: Page, color: Rgba) -> impl IntoElement {
    let path = match page {
        Page::Processes => "icons/apps_plus.svg",
        Page::Performance => "icons/query_stats.svg",
        Page::Startup => "icons/speed.svg",
    };

    icon(path, color)
}
