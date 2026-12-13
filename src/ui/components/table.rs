use std::f32::consts::FRAC_PI_2;
use std::sync::Arc;

use gpui::{
    AnyElement, Context, ImageSource, IntoElement, MouseButton, MouseDownEvent, Pixels,
    RenderImage, Rgba, ScrollEvent, ScrollHandle, SharedString, TextRun, Window, div, img, point,
    prelude::*, px,
};

use crate::state::Tally;
use crate::types::{ColumnSpec, SortDir, TableColumns};
use crate::ui::components::context_menu::{ContextMenu, MenuEntry};
use crate::ui::components::icon::icon;
use crate::ui::components::scrollbars::ScrollLayout;
use crate::ui::motion::{self, Motion};
use crate::ui::theme::{HeatLevel, Theme, heat_bg};
use crate::win::sampler::ProcessStatus;

pub const ROW_H: f32 = 28.0;
const FALLBACK_ICON: &str = "icons/sdk.svg";
const SORT_ARROW_ICON: &str = "icons/play_arrow.svg";

#[derive(Clone, Copy, Debug)]
pub enum ScrollDrag {
    Vertical { start_y: f32, start_scroll_y: f32 },
    Horizontal { start_x: f32, start_scroll_x: f32 },
}

pub struct TableScroll {
    pub handle: ScrollHandle,
    pub x: f32,
    pub drag: Option<ScrollDrag>,
}

impl Default for TableScroll {
    fn default() -> Self {
        Self { handle: ScrollHandle::new(), x: 0.0, drag: None }
    }
}

impl TableScroll {
    pub fn y(&self) -> f32 {
        (-f32::from(self.handle.offset().y)).max(0.0)
    }

    pub fn clamp_x(&mut self, max_x: f32) {
        self.x = self.x.clamp(0.0, max_x.max(0.0));
    }

    pub fn update_drag(
        &mut self,
        pointer_x: f32,
        pointer_y: f32,
        v_travel: f32,
        max_scroll_y: f32,
        h_travel: f32,
        max_scroll_x: f32,
    ) -> bool {
        let Some(drag) = self.drag else {
            return false;
        };
        match drag {
            ScrollDrag::Vertical { start_y, start_scroll_y } => {
                if v_travel <= 0.0 || max_scroll_y <= 0.0 {
                    return false;
                }
                let next = (start_scroll_y + ((pointer_y - start_y) / v_travel) * max_scroll_y)
                    .clamp(0.0, max_scroll_y);
                self.handle.set_offset(point(px(0.0), px(-next)));
                true
            }
            ScrollDrag::Horizontal { start_x, start_scroll_x } => {
                if h_travel <= 0.0 || max_scroll_x <= 0.0 {
                    return false;
                }
                let next = (start_scroll_x + ((pointer_x - start_x) / h_travel) * max_scroll_x)
                    .clamp(0.0, max_scroll_x);
                if (self.x - next).abs() < 0.25 {
                    return false;
                }
                self.x = next;
                true
            }
        }
    }

    pub fn end_drag(&mut self) -> bool {
        self.drag.take().is_some()
    }
}

pub struct TableViewportConfig<'a> {
    pub scroll_id: &'static str,
    pub scroll_state: &'a TableScroll,
    pub scroll: ScrollLayout,
    pub top_pad: f32,
    pub bottom_pad: f32,
    pub line_h: Pixels,
    pub headers: Vec<AnyElement>,
    pub items: Vec<AnyElement>,
}

pub fn table_viewport<FH>(
    cfg: TableViewportConfig<'_>,
    t: Theme,
    cx: &mut Context<Tally>,
    on_header_right_click: FH,
    project_scroll: fn(&mut Tally) -> &mut TableScroll,
) -> AnyElement
where
    FH: Fn(&mut Tally, &MouseDownEvent, &mut Context<Tally>) + 'static,
{
    let TableViewportConfig {
        scroll_id,
        scroll_state,
        scroll,
        top_pad,
        bottom_pad,
        line_h,
        headers,
        items,
    } = cfg;
    let scroll_x = scroll_state.x;
    let inner_w = scroll.inner_w;
    let max_scroll_x = scroll.max_scroll_x;

    div()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .overflow_hidden()
        .child(
            div()
                .w_full()
                .overflow_hidden()
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        on_header_right_click(this, ev, cx);
                    }),
                )
                .child(
                    div()
                        .w(px(inner_w))
                        .ml(px(-scroll_x))
                        .flex_shrink_0()
                        .child(header_bar(t, headers)),
                ),
        )
        .child(
            div()
                .relative()
                .w_full()
                .flex_1()
                .min_h_0()
                .overflow_hidden()
                .child(
                    div()
                        .id(scroll_id)
                        .track_scroll(&scroll_state.handle)
                        .on_scroll(cx.listener(move |this, ev: &ScrollEvent, _, cx| {
                            let delta = ev.delta.pixel_delta(line_h);
                            let dx = -f32::from(delta.x);
                            let shift_dx = if ev.modifiers.shift && dx.abs() < 0.01 {
                                -f32::from(delta.y)
                            } else {
                                dx
                            };
                            if max_scroll_x > 0.5 && shift_dx.abs() > 0.01 {
                                let state = project_scroll(this);
                                state.x = (state.x + shift_dx).clamp(0.0, max_scroll_x);
                            }
                            cx.notify();
                        }))
                        .w_full()
                        .h_full()
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .w(px(inner_w))
                                .ml(px(-scroll_x))
                                .flex_shrink_0()
                                .flex()
                                .flex_col()
                                .when(top_pad > 0.0, |el| {
                                    el.child(div().w_full().h(px(top_pad)).flex_shrink_0())
                                })
                                .children(items)
                                .when(bottom_pad > 0.0, |el| {
                                    el.child(div().w_full().h(px(bottom_pad)).flex_shrink_0())
                                }),
                        ),
                )
                .children(scroll.v_bar)
                .children(scroll.h_bar),
        )
        .into_any_element()
}

pub fn ensure_min_col_widths<C: ColumnSpec, const N: usize>(
    cols: &mut TableColumns<C, N>,
    window: &Window,
) {
    let style = window.text_style();
    let font = style.font();
    let font_size = style.font_size.to_pixels(window.rem_size());
    let text_system = window.text_system();

    const PAD_X: f32 = 24.0;
    const EXTRA_PX: f32 = 12.0;

    for &col in C::ALL {
        if col.fixed_width().is_some() {
            continue;
        }
        let label = SharedString::from(col.label());
        let run = TextRun {
            len: label.len(),
            font: font.clone(),
            color: style.color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let shaped = text_system.shape_line(label, font_size, &[run], None);
        let min_w = (f32::from(shaped.width) + PAD_X + EXTRA_PX).ceil().max(col.min_width());
        let idx = col.index();
        if cols.widths[idx] < min_w {
            cols.widths[idx] = min_w;
        }
    }
}

pub fn header_bar(t: Theme, cells: impl IntoIterator<Item = AnyElement>) -> impl IntoElement {
    div()
        .w_full()
        .flex()
        .items_stretch()
        .h(px(ROW_H))
        .px_2()
        .border_b_1()
        .border_color(t.hairline)
        .children(cells)
}

#[allow(clippy::too_many_arguments)]
pub fn sort_header_cell(
    label: &'static str,
    width: f32,
    active: bool,
    sort_dir: SortDir,
    align_right: bool,
    left_border: bool,
    right_border: bool,
    motion: &Motion,
    on_click: impl Fn(&mut Tally, &mut Context<Tally>) + 'static,
    t: Theme,
    cx: &mut Context<Tally>,
) -> AnyElement {
    let sort_key = motion::key("table_sort_dir", label.as_ptr() as usize as u64);
    let target = match sort_dir {
        SortDir::Asc => 0.0,
        SortDir::Desc => 1.0,
    };
    let dir_t = motion.get(sort_key, target).clamp(0.0, 1.0);
    // 0.0 -> 90 deg (FRAC_PI_2) for Asc, 1.0 -> 270 deg (3 * FRAC_PI_2) for Desc
    let angle = FRAC_PI_2 + dir_t * std::f32::consts::PI;

    div()
        .w(px(width))
        .h_full()
        .flex_shrink_0()
        .px_2()
        .flex()
        .items_center()
        .gap(px(4.0))
        .text_xs()
        .cursor_pointer()
        .text_color(if active { t.accent } else { t.text_muted })
        .when(align_right, |el| el.justify_end())
        .when(left_border, |el| el.border_l_1().border_color(t.hairline))
        .when(right_border, |el| el.border_r_1().border_color(t.hairline))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _, _, cx| {
                let prev = this.motion.get(sort_key, target);
                on_click(this, cx);
                let next_target = if active { 1.0 - target } else { target };
                let mut motion: Motion = std::mem::take(&mut this.motion);
                if active {
                    motion.seed(sort_key, prev);
                    motion.set(sort_key, next_target, cx);
                } else {
                    motion.seed(sort_key, next_target);
                }
                this.motion = motion;
            }),
        )
        .child(label)
        .when(active, |el| el.child(icon(SORT_ARROW_ICON, t.accent).size(16.0).rotate(angle)))
        .into_any_element()
}

pub fn metric_cell(
    width: f32,
    heat: HeatLevel,
    value: String,
    left_border: bool,
    right_border: bool,
    t: Theme,
) -> AnyElement {
    div()
        .w(px(width))
        .h_full()
        .flex_shrink_0()
        .px_2()
        .flex()
        .items_center()
        .justify_end()
        .when(left_border, |el| el.border_l_1())
        .when(right_border, |el| el.border_r_1())
        .border_color(t.hairline)
        .when_some(heat_bg(heat, t), |el, bg| el.bg(bg))
        .text_color(t.text_secondary)
        .truncate()
        .child(value)
        .into_any_element()
}

pub fn status_cell(
    status: ProcessStatus,
    width: f32,
    left_border: bool,
    right_border: bool,
    t: Theme,
) -> AnyElement {
    div()
        .w(px(width))
        .h_full()
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .when(left_border, |el| el.border_l_1())
        .when(right_border, |el| el.border_r_1())
        .border_color(t.hairline)
        .when_some(status.icon(), |el, path| el.child(icon(path, t.text_muted).size(16.0)))
        .into_any_element()
}

pub fn text_cell(
    width: f32,
    color: Rgba,
    value: String,
    left_border: bool,
    right_border: bool,
    t: Theme,
) -> AnyElement {
    div()
        .w(px(width))
        .h_full()
        .flex_shrink_0()
        .px_2()
        .flex()
        .items_center()
        .overflow_hidden()
        .when(left_border, |el| el.border_l_1())
        .when(right_border, |el| el.border_r_1())
        .border_color(t.hairline)
        .child(div().flex_1().truncate().text_color(color).child(value))
        .into_any_element()
}

pub fn open_column_menu<C: ColumnSpec, const N: usize>(
    this: &mut Tally,
    ev: &MouseDownEvent,
    cx: &mut Context<Tally>,
    project: fn(&mut Tally) -> &mut TableColumns<C, N>,
) {
    let mask = project(this).mask;
    let entries = C::ALL
        .iter()
        .copied()
        .map(|col| MenuEntry::Toggle {
            id: col.index() as u64,
            label: col.label(),
            checked: (mask & col.bit()) != 0,
            enabled: col != C::LOCKED,
            on_toggle: Box::new(move |app, _, _| {
                project(app).toggle(col);
            }),
        })
        .collect();
    this.context_menu = Some(ContextMenu { origin: ev.position, entries });
    cx.notify();
}

pub fn item_icon(render_img: Option<Arc<RenderImage>>, t: Theme) -> impl IntoElement {
    div().w(px(16.0)).h(px(16.0)).flex_shrink_0().flex().items_center().justify_center().child(
        match render_img {
            Some(ri) => img(ImageSource::Render(ri)).w(px(16.0)).h(px(16.0)).into_any_element(),
            None => icon(FALLBACK_ICON, t.text_muted).into_any_element(),
        },
    )
}
