use gpui::{AnyElement, Context, MouseButton, MouseDownEvent, div, prelude::*, px};

use crate::state::Tally;
use crate::types::{ColumnSpec, SortDir};
use crate::ui::components::table::{self, sort_header_cell};
use crate::ui::theme::Theme;

pub const PROCESS_COLUMN_COUNT: usize = 14;

#[repr(usize)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum ProcessColumn {
    Status = 0,
    Publisher = 1,
    Pid = 2,
    ProcessName = 3,
    CommandLine = 4,
    Cpu = 5,
    Memory = 6,
    Disk = 7,
    Network = 8,
    Gpu = 9,
    GpuEngine = 10,
    PowerUsage = 11,
    PowerTrend = 12,
    Port = 13,
}

impl ColumnSpec for ProcessColumn {
    const ALL: &'static [Self] = &[
        Self::ProcessName,
        Self::Status,
        Self::Publisher,
        Self::Pid,
        Self::CommandLine,
        Self::Cpu,
        Self::Memory,
        Self::Disk,
        Self::Network,
        Self::Gpu,
        Self::GpuEngine,
        Self::PowerUsage,
        Self::PowerTrend,
        Self::Port,
    ];

    const LOCKED: Self = Self::ProcessName;

    fn index(self) -> usize {
        self as usize
    }

    fn label(self) -> &'static str {
        match self {
            Self::Status => "Status",
            Self::Publisher => "Publisher",
            Self::Pid => "PID",
            Self::ProcessName => "Process name",
            Self::CommandLine => "Command line",
            Self::Cpu => "CPU",
            Self::Memory => "Memory",
            Self::Disk => "Disk",
            Self::Network => "Network",
            Self::Gpu => "GPU",
            Self::GpuEngine => "GPU engine",
            Self::PowerUsage => "Power usage",
            Self::PowerTrend => "Power usage trend",
            Self::Port => "Port",
        }
    }

    fn default_width(self) -> f32 {
        match self {
            Self::Status => 32.0,
            Self::Publisher => 150.0,
            Self::Pid => 72.0,
            Self::ProcessName => 240.0,
            Self::CommandLine => 260.0,
            Self::Cpu | Self::Memory | Self::Gpu => 84.0,
            Self::Disk | Self::Network | Self::Port => 96.0,
            Self::GpuEngine => 130.0,
            Self::PowerUsage | Self::PowerTrend => 112.0,
        }
    }

    fn min_width(self) -> f32 {
        match self {
            Self::Status => 32.0,
            Self::Pid => 56.0,
            Self::ProcessName => 140.0,
            _ => 68.0,
        }
    }

    fn fixed_width(self) -> Option<f32> {
        matches!(self, Self::Status).then_some(32.0)
    }

    fn default_sort_dir(self) -> SortDir {
        match self {
            Self::Cpu
            | Self::Memory
            | Self::Disk
            | Self::Network
            | Self::Gpu
            | Self::PowerUsage
            | Self::PowerTrend => SortDir::Desc,
            _ => SortDir::Asc,
        }
    }
}

pub const DEFAULT_PROCESS_COL_MASK: u16 = (1 << ProcessColumn::Status as usize)
    | (1 << ProcessColumn::ProcessName as usize)
    | (1 << ProcessColumn::Cpu as usize)
    | (1 << ProcessColumn::Memory as usize)
    | (1 << ProcessColumn::Disk as usize)
    | (1 << ProcessColumn::Network as usize)
    | (1 << ProcessColumn::PowerTrend as usize)
    | (1 << ProcessColumn::Port as usize);

pub fn build_headers(
    app: &Tally,
    cols: &[ProcessColumn],
    t: Theme,
    cx: &mut Context<Tally>,
) -> Vec<AnyElement> {
    let sort = app.processes.table.sort;
    cols.iter()
        .enumerate()
        .map(|(ix, &col)| {
            let left = ix > 0;
            let last = ix + 1 == cols.len();
            let w = app.processes.table.cols.width(col);
            let label = if col == ProcessColumn::Status { "" } else { col.label() };
            let numeric = matches!(
                col,
                ProcessColumn::Pid
                    | ProcessColumn::Cpu
                    | ProcessColumn::Memory
                    | ProcessColumn::Disk
                    | ProcessColumn::Network
                    | ProcessColumn::Gpu
                    | ProcessColumn::Port
            );
            let cell = sort_header_cell(
                label,
                w,
                sort.by == col,
                sort.dir,
                numeric,
                left,
                last,
                &app.motion,
                move |this, cx| {
                    this.processes.table.sort.toggle(col);
                    cx.notify();
                    this.processes.table.sort.dir
                },
                t,
                cx,
            );
            if col.fixed_width().is_some() {
                return cell;
            }
            div()
                .relative()
                .w(px(w))
                .h_full()
                .flex_shrink_0()
                .child(cell)
                .child(
                    div()
                        .id(("col-resize", col.index()))
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .right_0()
                        .w(px(6.0))
                        .cursor_col_resize()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                this.processes
                                    .table
                                    .cols
                                    .begin_resize(col, f32::from(ev.position.x));
                                cx.notify();
                            }),
                        ),
                )
                .into_any_element()
        })
        .collect()
}

pub fn open_column_menu(this: &mut Tally, ev: &MouseDownEvent, cx: &mut Context<Tally>) {
    table::open_column_menu(this, ev, cx, |app| &mut app.processes.table.cols);
}
