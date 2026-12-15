use gpui::{AnyElement, Context, FontWeight, div, prelude::*, px};

use crate::state::Tally;
use crate::ui::components::{
    rows::{RowSelection, selectable_row},
    table::{item_icon, metric_cell},
};
use crate::ui::theme::{HeatLevel, Theme};
use crate::util::fmt_bytes;
use crate::win::actions::startup::StartupStatus;
use crate::win::startup::StartupImpact;

use super::columns::StartupColumn;
use super::model::StartupItem;

fn impact_heat(impact: StartupImpact) -> HeatLevel {
    match impact {
        StartupImpact::High => HeatLevel::High,
        StartupImpact::Medium => HeatLevel::Med,
        StartupImpact::Low => HeatLevel::Low,
        StartupImpact::None | StartupImpact::NotMeasured => HeatLevel::None,
    }
}

fn status_label(status: StartupStatus) -> &'static str {
    match status {
        StartupStatus::Enabled => "Enabled",
        StartupStatus::Disabled => "Disabled",
    }
}

fn format_cpu_ms(ms: Option<u64>) -> String {
    match ms {
        Some(ms) if ms >= 1_000 => format!("{:.1} s", ms as f64 / 1_000.0),
        Some(ms) => format!("{ms} ms"),
        None => String::new(),
    }
}

fn render_row_cells(
    widths: &[(StartupColumn, f32)],
    item: &StartupItem,
    t: Theme,
) -> Vec<AnyElement> {
    let last_ix = widths.len().saturating_sub(1);
    widths
        .iter()
        .enumerate()
        .map(|(ix, &(col, w))| {
            let left = ix > 0;
            let last = ix == last_ix;
            match col {
                StartupColumn::Name => div()
                    .w(px(w))
                    .h_full()
                    .flex_shrink_0()
                    .pl(px(8.0))
                    .pr_1()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .overflow_hidden()
                    .child(item_icon(item.icon.clone(), t))
                    .child(
                        div()
                            .flex_1()
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(t.text_primary)
                            .child(item.name.clone()),
                    )
                    .into_any_element(),
                StartupColumn::Publisher => metric_cell(
                    w,
                    HeatLevel::None,
                    item.publisher.clone().unwrap_or_default(),
                    left,
                    last,
                    t,
                ),
                StartupColumn::Status => metric_cell(
                    w,
                    HeatLevel::None,
                    status_label(item.status).to_owned(),
                    left,
                    last,
                    t,
                ),
                StartupColumn::StartupImpact => metric_cell(
                    w,
                    impact_heat(item.impact),
                    item.impact.label().to_owned(),
                    left,
                    last,
                    t,
                ),
                StartupColumn::StartupType => {
                    metric_cell(w, HeatLevel::None, item.startup_type.to_owned(), left, last, t)
                }
                StartupColumn::DiskIoAtStartup => metric_cell(
                    w,
                    HeatLevel::None,
                    item.disk_io_bytes.map(fmt_bytes).unwrap_or_default(),
                    left,
                    last,
                    t,
                ),
                StartupColumn::CpuAtStartup => {
                    metric_cell(w, HeatLevel::None, format_cpu_ms(item.cpu_ms), left, last, t)
                }
                StartupColumn::RunningNow => metric_cell(
                    w,
                    HeatLevel::None,
                    if item.running_now { "Yes" } else { "No" }.to_owned(),
                    left,
                    last,
                    t,
                ),
                StartupColumn::DisabledTime => {
                    metric_cell(w, HeatLevel::None, item.disabled_time_label.clone(), left, last, t)
                }
                StartupColumn::CommandLine => {
                    metric_cell(w, HeatLevel::None, item.command_line.clone(), left, last, t)
                }
            }
        })
        .collect()
}

pub fn build_row_element(
    app: &Tally,
    widths: &[(StartupColumn, f32)],
    item_ix: usize,
    t: Theme,
    cx: &mut Context<Tally>,
) -> AnyElement {
    let item = &app.startup.items[item_ix];
    let id = item.id;
    let selection =
        if app.startup.selected == Some(id) { RowSelection::Primary } else { RowSelection::None };

    let cells = render_row_cells(widths, item, t);

    selectable_row(
        ("startup-row", id),
        selection,
        move |this, cx| {
            this.startup.select(id);
            cx.notify();
        },
        cells,
        t,
        cx,
    )
}
