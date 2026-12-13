use std::rc::Rc;

use gpui::{
    Context, IntoElement, MouseButton, Pixels, Rgba, SharedString, TextRun, Window, div,
    prelude::*, px,
};

use crate::state::Tally;
use crate::ui::components::icon::icon;
use crate::ui::motion::Motion;
use crate::ui::theme::Theme;

pub const TAB_H: f32 = 44.0;
pub const TAB_RADIUS: f32 = 12.0;
const BTN_BASE_W: f32 = 36.0;
const BTN_GAP: f32 = 4.0;
const LABEL_GAP: f32 = 8.0;

#[derive(Clone, Copy)]
pub struct ActionDef {
    pub label: &'static str,
    pub icon_path: &'static str,
    pub motion_key: u64,
}

pub fn notch_width(app: &mut Tally, actions: &[ActionDef], window: &Window) -> f32 {
    let specs = action_specs(app, actions, window);
    let gap_total = BTN_GAP * actions.len().saturating_sub(1) as f32;
    TAB_RADIUS + specs.iter().map(|(w, _)| *w).sum::<f32>() + gap_total
}

pub fn toolbar<L, F>(
    app: &mut Tally,
    left: L,
    actions: &[ActionDef],
    enabled: bool,
    on_trigger: F,
    t: Theme,
    window: &Window,
    cx: &mut Context<Tally>,
) -> impl IntoElement + use<L, F>
where
    L: IntoElement,
    F: Fn(usize, &mut Tally, &mut Context<Tally>) + 'static,
{
    let specs = action_specs(app, actions, window);
    let gap_total = BTN_GAP * actions.len().saturating_sub(1) as f32;
    let actions_w = TAB_RADIUS + specs.iter().map(|(w, _)| *w).sum::<f32>() + gap_total;
    let on_trigger = Rc::new(on_trigger);

    let mut pills = Vec::with_capacity(actions.len());
    for (idx, def) in actions.iter().enumerate() {
        let (btn_w, label_w) = specs[idx];
        let trigger = Rc::clone(&on_trigger);
        pills.push(action_pill(
            *def,
            btn_w,
            label_w,
            enabled,
            move |this, cx| trigger(idx, this, cx),
            t,
            cx,
        ));
    }

    div()
        .h(px(TAB_H))
        .flex()
        .items_end()
        .child(div().flex_1().h_full().p(px(6.0)).child(left))
        .child(
            div()
                .w(px(actions_w))
                .h_full()
                .pl(px(TAB_RADIUS))
                .pb(px(6.0))
                .flex()
                .items_end()
                .gap(px(BTN_GAP))
                .children(pills),
        )
}

fn action_specs(app: &mut Tally, actions: &[ActionDef], window: &Window) -> Vec<(f32, f32)> {
    actions
        .iter()
        .map(|a| {
            let k = app.motion.get(a.motion_key, 0.0).clamp(0.0, 1.12);
            let text_w = f32::from(measure_label(a.label, window));
            let label_w = ((text_w + LABEL_GAP) * k).max(0.0);
            (BTN_BASE_W + label_w, label_w)
        })
        .collect()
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

fn action_pill<F>(
    def: ActionDef,
    btn_w: f32,
    label_w: f32,
    enabled: bool,
    on_press: F,
    t: Theme,
    cx: &mut Context<Tally>,
) -> impl IntoElement + use<F>
where
    F: Fn(&mut Tally, &mut Context<Tally>) + 'static,
{
    let fg: Rgba = if enabled { t.text_primary } else { t.text_muted };
    let key = def.motion_key;

    div()
        .id(def.label)
        .w(px(btn_w))
        .h(px(32.0))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .overflow_hidden()
        .rounded_full()
        .bg(t.pill)
        .border_1()
        .border_color(t.hairline_strong)
        .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
            let mut motion: Motion = std::mem::take(&mut this.motion);
            motion.set(key, if *hovered { 1.0 } else { 0.0 }, cx);
            this.motion = motion;
        }))
        .when(enabled, move |el| {
            el.cursor_pointer().hover(move |s| s.bg(t.row_hover)).on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    on_press(this, cx);
                }),
            )
        })
        .child(icon(def.icon_path, fg))
        .when(label_w > 0.5, move |el| {
            el.child(
                div()
                    .w(px(label_w))
                    .pl(px(LABEL_GAP.min(label_w)))
                    .overflow_hidden()
                    .text_sm()
                    .whitespace_nowrap()
                    .text_color(fg)
                    .child(def.label),
            )
        })
}
