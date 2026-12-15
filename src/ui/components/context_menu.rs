use gpui::{
    AnyElement, Context, FontWeight, MouseButton, Pixels, Point, Rgba, Window, div, prelude::*, px,
};

use crate::state::Tally;
use crate::ui::theme::Theme;

pub enum MenuEntry {
    Action {
        id: u64,
        label: &'static str,
        enabled: bool,
        close_on_click: bool,
        on_select: Box<dyn Fn(&mut Tally, &mut Window, &mut Context<Tally>)>,
    },
    Toggle {
        id: u64,
        label: &'static str,
        checked: bool,
        enabled: bool,
        on_toggle: Box<dyn Fn(&mut Tally, &mut Window, &mut Context<Tally>)>,
    },
    Separator,
}

pub struct ContextMenu {
    pub origin: Point<Pixels>,
    pub entries: Vec<MenuEntry>,
}

const MENU_W: f32 = 210.0;
const ITEM_H: f32 = 30.0;
const SEP_H: f32 = 9.0;
const MENU_PAD_Y: f32 = 6.0;
const EDGE_MARGIN: f32 = 8.0;

pub fn context_menu_overlay(
    menu: &ContextMenu,
    t: Theme,
    window: &Window,
    cx: &mut Context<Tally>,
) -> AnyElement {
    let vp = window.viewport_size();
    let vp_w = f32::from(vp.width);
    let vp_h = f32::from(vp.height);

    let est_h: f32 = MENU_PAD_Y * 2.0
        + menu
            .entries
            .iter()
            .map(|e| match e {
                MenuEntry::Separator => SEP_H,
                MenuEntry::Action { .. } | MenuEntry::Toggle { .. } => ITEM_H,
            })
            .sum::<f32>();

    let max_h = (vp_h - EDGE_MARGIN * 2.0).max(ITEM_H + MENU_PAD_Y * 2.0);
    let shown_h = est_h.min(max_h);

    let x =
        f32::from(menu.origin.x).clamp(EDGE_MARGIN, (vp_w - MENU_W - EDGE_MARGIN).max(EDGE_MARGIN));
    let y = f32::from(menu.origin.y)
        .clamp(EDGE_MARGIN, (vp_h - shown_h - EDGE_MARGIN).max(EDGE_MARGIN));

    let items: Vec<AnyElement> = menu
        .entries
        .iter()
        .enumerate()
        .map(|(ix, entry)| match entry {
            MenuEntry::Separator => div()
                .w_full()
                .h(px(SEP_H))
                .flex()
                .items_center()
                .px(px(10.0))
                .child(div().w_full().h(px(1.0)).bg(t.hairline))
                .into_any_element(),

            MenuEntry::Action { id, label, enabled, close_on_click, .. } => {
                let enabled = *enabled;
                let close = *close_on_click;
                div()
                    .id(("ctx-action", *id))
                    .w_full()
                    .h(px(ITEM_H))
                    .px(px(10.0))
                    .rounded(px(6.0))
                    .flex()
                    .items_center()
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(if enabled { t.text_primary } else { t.text_muted })
                    .when(enabled, |el| {
                        el.cursor_pointer().hover(move |s| s.bg(t.row_hover)).on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                if let Some(active) = this.context_menu.take() {
                                    if let Some(MenuEntry::Action { on_select, .. }) =
                                        active.entries.get(ix)
                                    {
                                        on_select(this, window, cx);
                                    }
                                    if !close {
                                        this.context_menu = Some(active);
                                    }
                                }
                                cx.notify();
                            }),
                        )
                    })
                    .child(*label)
                    .into_any_element()
            }

            MenuEntry::Toggle { id, label, checked, enabled, .. } => {
                let enabled = *enabled;
                let checked = *checked;
                div()
                    .id(("ctx-toggle", *id))
                    .w_full()
                    .h(px(ITEM_H))
                    .px(px(10.0))
                    .rounded(px(6.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .text_xs()
                    .text_color(if enabled { t.text_primary } else { t.text_muted })
                    .when(enabled, |el| {
                        el.cursor_pointer().hover(move |s| s.bg(t.row_hover)).on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                if let Some(mut active) = this.context_menu.take() {
                                    if let Some(MenuEntry::Toggle {
                                        on_toggle, checked: c, ..
                                    }) = active.entries.get_mut(ix)
                                    {
                                        *c = !*c;
                                        on_toggle(this, window, cx);
                                    }
                                    this.context_menu = Some(active);
                                }
                                cx.notify();
                            }),
                        )
                    })
                    .child(*label)
                    .child(div().w(px(14.0)).text_xs().text_color(t.accent).child(if checked {
                        "✓"
                    } else {
                        ""
                    }))
                    .into_any_element()
            }
        })
        .collect();

    div()
        .id("ctx-backdrop")
        .absolute()
        .inset_0()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, _, cx| {
                this.context_menu = None;
                cx.notify();
            }),
        )
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(|this, _, _, cx| {
                this.context_menu = None;
                cx.notify();
            }),
        )
        .child(
            div()
                .id("ctx-panel")
                .occlude()
                .absolute()
                .left(px(x))
                .top(px(y))
                .w(px(MENU_W))
                .max_h(px(max_h))
                .overflow_y_scroll()
                .p(px(MENU_PAD_Y))
                .flex()
                .flex_col()
                .rounded(px(10.0))
                .backdrop_blur(px(4.0))
                .bg(Rgba { a: 0.72, ..t.pill })
                .border_1()
                .border_color(t.hairline_strong)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|_, _, _, cx| {
                        cx.stop_propagation();
                    }),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(|_, _, _, cx| {
                        cx.stop_propagation();
                    }),
                )
                .children(items),
        )
        .into_any_element()
}
