use std::sync::Arc;

use gpui::{AnyElement, Context, FontWeight, MouseButton, RenderImage, div, prelude::*, px};

use crate::state::Tally;
use crate::ui::components::{
    icon::icon,
    rows::{RowSelection, category_heading_cell, category_row, expandable_drawer, selectable_row},
    table::{item_icon, metric_cell, power_trend_cell, status_cell},
};
use crate::ui::motion::{self, Motion};
use crate::ui::theme::{HeatLevel, Theme, heat_bg};
use crate::util::{fmt_bytes, fmt_net_bps};
use crate::win::sampler::{PowerHistory, ProcessPort, ProcessStatus};

use super::columns::ProcessColumn;
use super::model::ListRow;
use super::state::SelectedTarget;

const CHEVRON_ICON: &str = "icons/arrow_forward_ios.svg";

enum NameKind {
    Group { group_key: u64, expandable: bool, expand_key: u64, angle: f32 },
    Child,
}

struct RowCellData {
    name: String,
    icon: Option<Arc<RenderImage>>,
    status: ProcessStatus,
    publisher: String,
    pid: String,
    command_line: String,
    cpu_pct: f32,
    memory_bytes: u64,
    disk_bps: u64,
    net_bps: u64,
    gpu_pct: f32,
    gpu_engine: String,
    power_usage: (HeatLevel, String),
    power_history: PowerHistory,
    port_label: String,
}

fn format_ports(ports: &[ProcessPort]) -> String {
    let Some(first) = ports.first() else {
        return String::new();
    };
    if ports.len() > 1 {
        format!(":{} +{}", first.socket.local_port, ports.len() - 1)
    } else {
        format!(":{}", first.socket.local_port)
    }
}

fn render_row_cells(
    widths: &[(ProcessColumn, f32)],
    total_ram: u64,
    data: RowCellData,
    kind: NameKind,
    t: Theme,
    cx: &mut Context<Tally>,
) -> Vec<AnyElement> {
    let last_ix = widths.len().saturating_sub(1);
    widths
        .iter()
        .enumerate()
        .map(|(ix, &(col, w))| {
            let left = ix > 0;
            let last = ix == last_ix;
            match col {
                ProcessColumn::Status => status_cell(data.status, w, left, last, t),
                ProcessColumn::Publisher => {
                    metric_cell(w, HeatLevel::None, data.publisher.clone(), left, last, t)
                }
                ProcessColumn::Pid => {
                    metric_cell(w, HeatLevel::None, data.pid.clone(), left, last, t)
                }
                ProcessColumn::ProcessName => {
                    let (pl, weight, color, chevron) = match kind {
                        NameKind::Group { group_key, expandable, expand_key, angle } => (
                            4.0,
                            FontWeight::MEDIUM,
                            t.text_primary,
                            Some(
                                div()
                                    .id(("proc-toggle", group_key))
                                    .w(px(16.0))
                                    .h(px(16.0))
                                    .flex_shrink_0()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .when(expandable, |el| {
                                        el.cursor_pointer()
                                            .on_mouse_down(
                                                MouseButton::Left,
                                                cx.listener(move |this, _, _, cx| {
                                                    cx.stop_propagation();
                                                    let now_expanded =
                                                        this.processes.toggle_expanded(group_key);
                                                    let mut motion: Motion =
                                                        std::mem::take(&mut this.motion);
                                                    motion.seed(
                                                        expand_key,
                                                        if now_expanded { 0.0 } else { 1.0 },
                                                    );
                                                    motion.set(
                                                        expand_key,
                                                        if now_expanded { 1.0 } else { 0.0 },
                                                        cx,
                                                    );
                                                    this.motion = motion;
                                                    cx.notify();
                                                }),
                                            )
                                            .child(
                                                icon(CHEVRON_ICON, t.text_muted)
                                                    .size(12.0)
                                                    .rotate(angle),
                                            )
                                    }),
                            ),
                        ),
                        NameKind::Child => (44.0, FontWeight::NORMAL, t.text_secondary, None),
                    };

                    div()
                        .w(px(w))
                        .h_full()
                        .flex_shrink_0()
                        .pl(px(pl))
                        .pr_1()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .overflow_hidden()
                        .children(chevron)
                        .child(item_icon(data.icon.clone(), t))
                        .child(
                            div()
                                .flex_1()
                                .truncate()
                                .font_weight(weight)
                                .text_color(color)
                                .child(data.name.clone()),
                        )
                        .into_any_element()
                }
                ProcessColumn::CommandLine => {
                    metric_cell(w, HeatLevel::None, data.command_line.clone(), left, last, t)
                }
                ProcessColumn::Cpu => metric_cell(
                    w,
                    HeatLevel::cpu(data.cpu_pct),
                    format!("{:.1}%", data.cpu_pct),
                    left,
                    last,
                    t,
                ),
                ProcessColumn::Memory => metric_cell(
                    w,
                    HeatLevel::memory(data.memory_bytes, total_ram),
                    fmt_bytes(data.memory_bytes),
                    left,
                    last,
                    t,
                ),
                ProcessColumn::Disk => metric_cell(
                    w,
                    HeatLevel::disk(data.disk_bps),
                    format!("{}/s", fmt_bytes(data.disk_bps)),
                    left,
                    last,
                    t,
                ),
                ProcessColumn::Network => metric_cell(
                    w,
                    HeatLevel::network(data.net_bps),
                    fmt_net_bps(data.net_bps),
                    left,
                    last,
                    t,
                ),
                ProcessColumn::Gpu => metric_cell(
                    w,
                    HeatLevel::gpu(data.gpu_pct),
                    format!("{:.1}%", data.gpu_pct),
                    left,
                    last,
                    t,
                ),
                ProcessColumn::GpuEngine => {
                    metric_cell(w, HeatLevel::None, data.gpu_engine.clone(), left, last, t)
                }
                ProcessColumn::PowerUsage => {
                    metric_cell(w, data.power_usage.0, data.power_usage.1.clone(), left, last, t)
                }
                ProcessColumn::PowerTrend => power_trend_cell(
                    w,
                    data.power_history,
                    heat_bg(data.power_usage.0, t),
                    left,
                    last,
                    t,
                ),
                ProcessColumn::Port => {
                    metric_cell(w, HeatLevel::None, data.port_label.clone(), left, last, t)
                }
            }
        })
        .collect()
}

pub fn build_row_element(
    app: &Tally,
    widths: &[(ProcessColumn, f32)],
    total_ram: u64,
    row_ix: usize,
    row: ListRow,
    t: Theme,
    cx: &mut Context<Tally>,
) -> AnyElement {
    match row {
        ListRow::Header { category, count } => {
            let has_gap = row_ix > 0;
            let last_ix = widths.len().saturating_sub(1);
            let cells: Vec<AnyElement> = widths
                .iter()
                .enumerate()
                .map(|(ix, &(col, w))| {
                    let left = ix > 0;
                    let last = ix == last_ix;
                    if col == ProcessColumn::ProcessName {
                        category_heading_cell(category.heading(), count, w, has_gap, last, t)
                    } else {
                        metric_cell(w, HeatLevel::None, String::new(), left, last, t)
                    }
                })
                .collect();
            category_row(("proc-cat", category as usize), has_gap, cells)
        }

        ListRow::Group { group_ix, group_key, expanded, expandable } => {
            let expand_key = motion::key("proc_expand", group_key);
            let selection = if app.processes.selected == Some(SelectedTarget::Group(group_key)) {
                RowSelection::Primary
            } else {
                RowSelection::None
            };
            let g = &app.processes.groups[group_ix];
            let data = RowCellData {
                name: if expandable {
                    format!("{} ({})", g.display_name, g.children.len())
                } else {
                    g.display_name.clone()
                },
                icon: g.icon.clone(),
                status: g.status,
                publisher: g.publisher.clone().unwrap_or_default(),
                pid: (g.children.len() == 1)
                    .then(|| g.children[0].pid.to_string())
                    .unwrap_or_default(),
                command_line: (g.children.len() == 1)
                    .then(|| g.children[0].command_line.clone())
                    .flatten()
                    .unwrap_or_default(),
                cpu_pct: g.cpu_pct,
                memory_bytes: g.memory_bytes,
                disk_bps: g.disk_bps,
                net_bps: g.net_bps,
                gpu_pct: g.gpu_pct,
                gpu_engine: (g.children.len() == 1)
                    .then(|| g.children[0].gpu_engine.clone())
                    .flatten()
                    .unwrap_or_default(),
                power_usage: (HeatLevel::power(g.power_usage), g.power_usage.label().to_owned()),
                power_history: g.power_history,
                port_label: format_ports(&g.ports),
            };
            let expand_t =
                app.motion.get(expand_key, if expanded { 1.0 } else { 0.0 }).clamp(0.0, 1.0);
            let angle = expand_t * std::f32::consts::FRAC_PI_2;
            let cells = render_row_cells(
                widths,
                total_ram,
                data,
                NameKind::Group { group_key, expandable, expand_key, angle },
                t,
                cx,
            );

            selectable_row(
                ("proc-group", group_key),
                selection,
                move |this, cx| {
                    this.processes.select_group(group_key);
                    cx.notify();
                },
                cells,
                t,
                cx,
            )
        }

        ListRow::Drawer { group_ix, group_key } => {
            let expand_key = motion::key("proc_expand", group_key);
            let target = if !app.search.trim().is_empty() || app.processes.is_expanded(group_key) {
                1.0
            } else {
                0.0
            };
            let expand_t = app.motion.get(expand_key, target).clamp(0.0, 1.0);
            let group_selected = app.processes.selected == Some(SelectedTarget::Group(group_key));
            let selected = app.processes.selected;

            let items: Vec<(u32, RowCellData)> = app.processes.groups[group_ix]
                .children
                .iter()
                .map(|c| {
                    (
                        c.pid,
                        RowCellData {
                            name: c.label.clone(),
                            icon: c.icon.clone(),
                            status: c.status,
                            publisher: c.publisher.clone().unwrap_or_default(),
                            pid: c.pid.to_string(),
                            command_line: c.command_line.clone().unwrap_or_default(),
                            cpu_pct: c.cpu_pct,
                            memory_bytes: c.memory_bytes,
                            disk_bps: c.disk_bps,
                            net_bps: c.net_bps,
                            gpu_pct: c.gpu_pct,
                            gpu_engine: c.gpu_engine.clone().unwrap_or_default(),
                            power_usage: (
                                HeatLevel::power(c.power_usage),
                                c.power_usage.label().to_owned(),
                            ),
                            power_history: c.power_history,
                            port_label: format_ports(&c.ports),
                        },
                    )
                })
                .collect();

            let mut child_rows = Vec::with_capacity(items.len());
            for (pid, data) in items {
                let selection = if selected == Some(SelectedTarget::Pid(pid)) {
                    RowSelection::Primary
                } else if group_selected {
                    RowSelection::Inherited
                } else {
                    RowSelection::None
                };
                let cells = render_row_cells(widths, total_ram, data, NameKind::Child, t, cx);
                child_rows.push(selectable_row(
                    ("proc-pid", pid as u64),
                    selection,
                    move |this, cx| {
                        this.processes.select_pid(pid);
                        cx.notify();
                    },
                    cells,
                    t,
                    cx,
                ));
            }

            expandable_drawer(("proc-drawer", group_key), expand_t, child_rows.len(), child_rows)
        }
    }
}
