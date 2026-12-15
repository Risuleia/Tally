mod actions;
mod columns;
mod model;
mod rows;
mod state;

pub use actions::notch_width;
pub use columns::{DEFAULT_STARTUP_COL_MASK, STARTUP_COLUMN_COUNT, StartupColumn};
pub use model::build_items;
pub use state::StartupState;

use gpui::{Context, IntoElement, MouseButton, MouseMoveEvent, Window, div, prelude::*};

use crate::state::Tally;
use crate::ui::components::{
    scrollbars::build_scrollbars,
    search::search_bar,
    table::{ScrollDrag, TableViewportConfig, ensure_min_col_widths, table_viewport},
    toolbar::toolbar,
};
use crate::ui::theme::Theme;

use actions::{actions_for, run_action, selection_availability};
use columns::{build_headers, open_column_menu};
use model::{build_rows, window_rows};
use rows::build_row_element;

const ROW_PAD_X: f32 = 16.0;

pub fn render(
    app: &mut Tally,
    t: Theme,
    window: &Window,
    cx: &mut Context<Tally>,
) -> impl IntoElement + use<> {
    let rem_px = f32::from(window.rem_size());
    if (app.measured_rem_px - rem_px).abs() >= 0.01 {
        app.measured_rem_px = rem_px;
        ensure_min_col_widths(&mut app.startup.table.cols, window);
    }

    let cols = app.startup.table.cols.active();
    let widths: Vec<_> = cols.iter().map(|&c| (c, app.startup.table.cols.width(c))).collect();
    let avail = selection_availability(app);
    let has_selection = avail.can_toggle || avail.can_open_location;
    let actions = actions_for(avail);

    let rows = build_rows(app);
    let scroll_y = app.startup.scroll.y();
    let viewport_h = f32::from(app.startup.scroll.handle.bounds().size.height).max(900.0);
    let slice = window_rows(rows.len(), scroll_y, viewport_h);

    let content_w: f32 = widths.iter().map(|&(_, w)| w).sum::<f32>() + ROW_PAD_X;
    let scroll = build_scrollbars(
        &app.startup.scroll.handle,
        content_w,
        slice.total_h,
        app.startup.scroll.x,
        scroll_y,
        "startup-scroll-thumb",
        t,
        cx,
        |this, start_y, start_scroll_y| {
            this.startup.scroll.drag = Some(ScrollDrag::Vertical { start_y, start_scroll_y });
        },
        |this, start_x, start_scroll_x| {
            this.startup.scroll.drag = Some(ScrollDrag::Horizontal { start_x, start_scroll_x });
        },
    );
    app.startup.scroll.clamp_x(scroll.max_scroll_x);
    let max_scroll_x = scroll.max_scroll_x;
    let max_scroll_y = scroll.max_scroll_y;
    let v_travel = scroll.v_travel;
    let h_travel = scroll.h_travel;

    let search = search_bar("startup-search", &app.search, "Search any name or publisher", t);
    let bar = toolbar(app, search, actions, has_selection, run_action, t, window, cx);
    let headers = build_headers(app, &cols, t, cx);

    let start = slice.range.start;
    let count = slice.range.len();
    let list_items: Vec<_> = rows
        .into_iter()
        .skip(start)
        .take(count)
        .map(|item_ix| build_row_element(app, &widths, item_ix, t, cx))
        .collect();

    let viewport = table_viewport(
        TableViewportConfig {
            scroll_id: "startup-scroll",
            scroll_state: &app.startup.scroll,
            scroll,
            top_pad: slice.top_pad,
            bottom_pad: slice.bottom_pad,
            line_h: window.line_height(),
            headers,
            items: list_items,
        },
        t,
        cx,
        open_column_menu,
        |app| &mut app.startup.scroll,
    );

    div()
        .flex_1()
        .flex()
        .flex_col()
        .overflow_hidden()
        .on_mouse_move(cx.listener(move |this, ev: &MouseMoveEvent, _, cx| {
            let x = f32::from(ev.position.x);
            let y = f32::from(ev.position.y);
            if this.startup.table.cols.update_resize(x)
                || this.startup.scroll.update_drag(
                    x,
                    y,
                    v_travel,
                    max_scroll_y,
                    h_travel,
                    max_scroll_x,
                )
            {
                cx.notify();
            }
        }))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|this, _, _, cx| {
                if this.startup.table.cols.end_resize() | this.startup.scroll.end_drag() {
                    cx.notify();
                }
            }),
        )
        .on_mouse_up_out(
            MouseButton::Left,
            cx.listener(|this, _, _, cx| {
                if this.startup.table.cols.end_resize() | this.startup.scroll.end_drag() {
                    cx.notify();
                }
            }),
        )
        .child(bar)
        .child(viewport)
}
