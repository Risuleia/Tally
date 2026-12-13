use gpui::{AnyElement, Context, MouseButton, MouseDownEvent, ScrollHandle, div, prelude::*, px};

use crate::state::Tally;
use crate::ui::theme::Theme;

const BAR_THICKNESS: f32 = 6.0;
const BAR_INSET: f32 = 2.0;
const MIN_THUMB_PX: f32 = 24.0;

pub struct ScrollLayout {
    pub inner_w: f32,
    pub max_scroll_x: f32,
    pub max_scroll_y: f32,
    pub v_travel: f32,
    pub h_travel: f32,
    pub v_bar: Option<AnyElement>,
    pub h_bar: Option<AnyElement>,
}

pub fn build_scrollbars<FV, FH>(
    handle: &ScrollHandle,
    content_w: f32,
    total_h: f32,
    scroll_x: f32,
    scroll_y: f32,
    id_prefix: &'static str,
    t: Theme,
    cx: &mut Context<Tally>,
    on_v_start: FV,
    on_h_start: FH,
) -> ScrollLayout
where
    FV: Fn(&mut Tally, f32, f32) + 'static,
    FH: Fn(&mut Tally, f32, f32) + 'static,
{
    let view_w = f32::from(handle.bounds().size.width);
    let view_h = f32::from(handle.bounds().size.height);

    let max_scroll_x = if view_w > 0.0 { (content_w - view_w).max(0.0) } else { 0.0 };
    let max_scroll_y = if view_h > 0.0 { (total_h - view_h).max(0.0) } else { 0.0 };
    let scroll_x = scroll_x.clamp(0.0, max_scroll_x);
    let inner_w = content_w.max(view_w);

    let show_v = max_scroll_y > 0.5;
    let show_h = max_scroll_x > 0.5;
    let corner = BAR_THICKNESS + BAR_INSET * 2.0;

    let v_track_h = (view_h - if show_h { corner } else { 0.0 }).max(0.0);
    let h_track_w = (view_w - if show_v { corner } else { 0.0 }).max(0.0);

    let (v_thumb_h, v_travel, v_thumb_y) = if show_v {
        let thumb_h =
            (v_track_h * (view_h / total_h)).clamp(MIN_THUMB_PX.min(v_track_h), v_track_h);
        let travel = (v_track_h - thumb_h).max(0.0);
        let thumb_y = (scroll_y / max_scroll_y).clamp(0.0, 1.0) * travel;
        (thumb_h, travel, thumb_y)
    } else {
        (0.0, 0.0, 0.0)
    };

    let (h_thumb_w, h_travel, h_thumb_x) = if show_h {
        let thumb_w =
            (h_track_w * (view_w / content_w)).clamp(MIN_THUMB_PX.min(h_track_w), h_track_w);
        let travel = (h_track_w - thumb_w).max(0.0);
        let thumb_x = (scroll_x / max_scroll_x).clamp(0.0, 1.0) * travel;
        (thumb_w, travel, thumb_x)
    } else {
        (0.0, 0.0, 0.0)
    };

    let v_bar = show_v.then(|| {
        div()
            .absolute()
            .top(px(BAR_INSET))
            .right(px(BAR_INSET))
            .w(px(BAR_THICKNESS))
            .h(px(v_track_h))
            .child(
                div()
                    .id((id_prefix, 0usize))
                    .absolute()
                    .top(px(v_thumb_y))
                    .left_0()
                    .right_0()
                    .h(px(v_thumb_h))
                    .rounded_full()
                    .bg(t.text_muted)
                    .opacity(0.45)
                    .hover(|s| s.opacity(0.75))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            on_v_start(this, f32::from(ev.position.y), scroll_y);
                            cx.notify();
                        }),
                    ),
            )
            .into_any_element()
    });

    let h_bar = show_h.then(|| {
        div()
            .absolute()
            .bottom(px(BAR_INSET))
            .left(px(BAR_INSET))
            .h(px(BAR_THICKNESS))
            .w(px(h_track_w))
            .child(
                div()
                    .id((id_prefix, 1usize))
                    .absolute()
                    .left(px(h_thumb_x))
                    .top_0()
                    .bottom_0()
                    .w(px(h_thumb_w))
                    .rounded_full()
                    .bg(t.text_muted)
                    .opacity(0.45)
                    .hover(|s| s.opacity(0.75))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            on_h_start(this, f32::from(ev.position.x), scroll_x);
                            cx.notify();
                        }),
                    ),
            )
            .into_any_element()
    });

    ScrollLayout { inner_w, max_scroll_x, max_scroll_y, v_travel, h_travel, v_bar, h_bar }
}
