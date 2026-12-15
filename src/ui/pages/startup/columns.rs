use gpui::{AnyElement, Context, MouseButton, MouseDownEvent, div, prelude::*, px};

use crate::state::Tally;
use crate::types::{ColumnSpec, SortDir};
use crate::ui::components::table::{self, sort_header_cell};
use crate::ui::theme::Theme;

pub const STARTUP_COLUMN_COUNT: usize = 10;

#[repr(usize)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum StartupColumn {
    Name = 0,
    Publisher = 1,
    Status = 2,
    StartupImpact = 3,
    StartupType = 4,
    DiskIoAtStartup = 5,
    CpuAtStartup = 6,
    RunningNow = 7,
    DisabledTime = 8,
    CommandLine = 9,
}

impl ColumnSpec for StartupColumn {
    const ALL: &'static [Self] = &[
        Self::Name,
        Self::Publisher,
        Self::Status,
        Self::StartupImpact,
        Self::StartupType,
        Self::DiskIoAtStartup,
        Self::CpuAtStartup,
        Self::RunningNow,
        Self::DisabledTime,
        Self::CommandLine,
    ];

    const LOCKED: Self = Self::Name;

    fn index(self) -> usize {
        self as usize
    }

    fn label(self) -> &'static str {
        match self {
            Self::Name => "Name",
            Self::Publisher => "Publisher",
            Self::Status => "Status",
            Self::StartupImpact => "Startup impact",
            Self::StartupType => "Startup type",
            Self::DiskIoAtStartup => "Disk I/O at startup",
            Self::CpuAtStartup => "CPU at startup",
            Self::RunningNow => "Running now",
            Self::DisabledTime => "Disabled time",
            Self::CommandLine => "Command line",
        }
    }

    fn default_width(self) -> f32 {
        match self {
            Self::Name => 260.0,
            Self::Publisher => 180.0,
            Self::Status => 96.0,
            Self::StartupImpact => 130.0,
            Self::StartupType => 110.0,
            Self::DiskIoAtStartup | Self::CpuAtStartup => 140.0,
            Self::RunningNow => 110.0,
            Self::DisabledTime => 160.0,
            Self::CommandLine => 280.0,
        }
    }

    fn min_width(self) -> f32 {
        match self {
            Self::Name => 140.0,
            _ => 72.0,
        }
    }

    fn default_sort_dir(self) -> SortDir {
        match self {
            Self::DiskIoAtStartup | Self::CpuAtStartup | Self::DisabledTime => SortDir::Desc,
            _ => SortDir::Asc,
        }
    }
}

pub const DEFAULT_STARTUP_COL_MASK: u16 = (1 << StartupColumn::Name as usize)
    | (1 << StartupColumn::Publisher as usize)
    | (1 << StartupColumn::Status as usize)
    | (1 << StartupColumn::StartupImpact as usize);

pub fn build_headers(
    app: &Tally,
    cols: &[StartupColumn],
    t: Theme,
    cx: &mut Context<Tally>,
) -> Vec<AnyElement> {
    let sort = app.startup.table.sort;
    cols.iter()
        .enumerate()
        .map(|(ix, &col)| {
            let left = ix > 0;
            let last = ix + 1 == cols.len();
            let w = app.startup.table.cols.width(col);
            let numeric =
                matches!(col, StartupColumn::DiskIoAtStartup | StartupColumn::CpuAtStartup);
            let cell = sort_header_cell(
                col.label(),
                w,
                sort.by == col,
                sort.dir,
                numeric,
                left,
                last,
                &app.motion,
                move |this, cx| {
                    this.startup.table.sort.toggle(col);
                    cx.notify();
                    this.startup.table.sort.dir
                },
                t,
                cx,
            );
            div()
                .relative()
                .w(px(w))
                .h_full()
                .flex_shrink_0()
                .child(cell)
                .child(
                    div()
                        .id(("startup-col-resize", col.index()))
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
                                this.startup.table.cols.begin_resize(col, f32::from(ev.position.x));
                                cx.notify();
                            }),
                        ),
                )
                .into_any_element()
        })
        .collect()
}

pub fn open_column_menu(this: &mut Tally, ev: &MouseDownEvent, cx: &mut Context<Tally>) {
    table::open_column_menu(this, ev, cx, |app| &mut app.startup.table.cols);
}
