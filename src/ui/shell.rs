use gpui::{
    Context, IntoElement, KeyDownEvent, MouseButton, Render, Window, WindowControlArea, div,
    prelude::*, px, rgba,
};

use crate::state::{Page, Tally};
use crate::ui::components::folder::{FolderSpec, folder_shape};
use crate::ui::components::nav;
use crate::ui::motion;
use crate::ui::pages::{performance, processes, startup};
use crate::ui::theme::Theme;

const FOLDER_NOTCH_KEY: u64 = motion::key("folder_notch", 0);

impl Render for Tally {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme();
        let status = if self.paused { "PAUSED (Space)" } else { "LIVE (Space to pause)" };
        let max_glyph = if window.is_maximized() { "\u{E923}" } else { "\u{E922}" };

        let entity = cx.entity().downgrade();
        let pill = nav::nav(self.page, &mut self.motion, t, window, move |target, _, cx| {
            let _ = entity.update(cx, |this, cx| {
                this.page = target;
                let mut motion = std::mem::take(&mut this.motion);
                nav::select(&mut motion, target, cx);
                this.motion = motion;
            });
        });

        let target_notch = match self.page {
            Page::Processes => processes::notch_width(self, window),
            Page::Performance => 0.0,
            Page::Startup => startup::notch_width(self, window),
        };
        let mut motion = std::mem::take(&mut self.motion);
        motion.set_with(FOLDER_NOTCH_KEY, target_notch, motion::Curve::OUT_EXPO.with_duration(140), cx);
        let notch_w = motion.get(FOLDER_NOTCH_KEY, target_notch).max(0.0);
        self.motion = motion;

        let body = match self.page {
            Page::Processes => processes::render(self, t, window, cx).into_any_element(),
            Page::Performance => performance::render().into_any_element(),
            Page::Startup => startup::render().into_any_element(),
        };

        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(t.backdrop)
            .text_color(t.text_primary)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                match event.keystroke.key.as_str() {
                    "space" if this.page != Page::Processes || this.search.is_empty() => {
                        this.paused = !this.paused;
                        cx.notify();
                    }
                    "t" if this.page != Page::Processes || this.search.is_empty() => {
                        this.theme_mode = this.theme_mode.next();
                        cx.notify();
                    }
                    "backspace" if this.page == Page::Processes => {
                        this.search.pop();
                        cx.notify();
                    }
                    "escape" if this.page == Page::Processes && !this.search.is_empty() => {
                        this.search.clear();
                        cx.notify();
                    }
                    _ if this.page == Page::Processes => {
                        if let Some(ch) = &event.keystroke.key_char {
                            if !ch.chars().any(char::is_control) {
                                this.search.push_str(ch);
                                cx.notify();
                            }
                        }
                    }
                    _ => {}
                }
            }))
            .child(
                div()
                    .h(px(36.0))
                    .pl_3()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex_1()
                            .h_full()
                            .flex()
                            .items_center()
                            .justify_between()
                            .pr_3()
                            .window_control_area(WindowControlArea::Drag)
                            .child(div().text_xs().text_color(t.text_primary).child("Tally"))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(if self.paused { t.warn } else { t.text_muted })
                                    .child(status),
                            ),
                    )
                    .child(
                        div()
                            .h_full()
                            .flex()
                            .items_center()
                            .child(caption_button(
                                "win-min",
                                "\u{E921}",
                                WindowControlArea::Min,
                                false,
                                t,
                                |w| w.minimize_window(),
                            ))
                            .child(caption_button(
                                "win-max",
                                max_glyph,
                                WindowControlArea::Max,
                                false,
                                t,
                                |w| w.zoom_window(),
                            ))
                            .child(caption_button(
                                "win-close",
                                "\u{E8BB}",
                                WindowControlArea::Close,
                                true,
                                t,
                                |w| w.remove_window(),
                            )),
                    ),
            )
            .child(
                div().flex_1().px_2().pt_1().pb_2().flex().flex_col().overflow_hidden().child(
                    div()
                        .relative()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .overflow_hidden()
                        .child(folder_shape(FolderSpec {
                            tab_h: 44.0,
                            notch_w,
                            radius: 12.0,
                            fill: t.chrome,
                            stroke: t.hairline_strong,
                            stroke_w: 1.0,
                        }))
                        .child(body),
                ),
            )
            // .child(
            //     div()
            //         .flex()
            //         .items_center()
            //         .justify_between()
            //         .px_3()
            //         .py_1()
            //         .text_xs()
            //         .bg(t.chrome)
            //         .border_t_1()
            //         .border_color(t.hairline)
            //         .text_color(t.text_muted)
            //         .child(format!("{} processes", self.samples.len()))
            //         .child(format!("{:?} · bin {:.2} MB", self.theme_mode, self.exe_mb)),
            // )
            .child(pill)
    }
}

fn caption_button(
    id: &'static str,
    glyph: &'static str,
    area: WindowControlArea,
    is_close: bool,
    t: Theme,
    on_click: impl Fn(&mut Window) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .w(px(46.0))
        .h_full()
        .flex()
        .items_center()
        .justify_center()
        .font_family("Segoe Fluent Icons")
        .text_size(px(10.0))
        .text_color(t.text_primary)
        .window_control_area(area)
        .hover(move |s| {
            if is_close {
                s.bg(rgba(0xc42b1cff)).text_color(rgba(0xffffffff))
            } else {
                s.bg(t.row_hover)
            }
        })
        .on_mouse_down(MouseButton::Left, move |_, window, _| {
            on_click(window);
        })
        .child(glyph)
}
