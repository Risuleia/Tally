use std::cmp::Ordering;
use std::ops::Range;

use crate::state::Tally;
use crate::sys::{
    app_meta::MetaCache,
    classify::{
        ProcessCategory, ProcessGroup, ProcessLeaf, classify_process, collect_app_windows,
        group_processes,
    },
};
use crate::types::{SortDir, TableSort};
use crate::ui::components::rows::MAX_ANIM_DRAWER_H;
use crate::ui::components::table::ROW_H;
use crate::ui::motion;
use crate::win::sampler::ProcessSample;

use super::columns::ProcessColumn;

const CATEGORY_GAP: f32 = 14.0;
const OVERSCAN_PX: f32 = 160.0;

#[derive(Clone, Copy)]
pub enum ListRow {
    Header { category: ProcessCategory, count: usize },
    Group { group_ix: usize, group_key: u64, expanded: bool, expandable: bool },
    Drawer { group_ix: usize, group_key: u64 },
}

pub struct WindowSlice {
    pub total_h: f32,
    pub top_pad: f32,
    pub bottom_pad: f32,
    pub range: Range<usize>,
}

pub fn build_groups(samples: &[ProcessSample], meta_cache: &mut MetaCache) -> Vec<ProcessGroup> {
    let windows = collect_app_windows();
    let sys_root = std::env::var("SystemRoot")
        .unwrap_or_else(|_| r"C:\Windows".to_owned())
        .to_ascii_lowercase();
    let mut items = Vec::with_capacity(samples.len());

    for s in samples {
        if s.pid == 0 {
            continue;
        }
        let image_path = s.exe_path.clone().unwrap_or_default();
        let win_aumid = windows.get(&s.pid).and_then(|w| w.aumid.as_deref());
        let meta = match win_aumid {
            Some(aumid) => {
                meta_cache.get_or_resolve_packaged(&image_path, &s.exe_name, Some(aumid))
            }
            None => meta_cache.get_or_resolve_for_pid(s.pid, &image_path, &s.exe_name),
        };
        let cat =
            classify_process(s.pid, &image_path, meta.publisher.as_deref(), &sys_root, &windows);
        let label = windows
            .get(&s.pid)
            .and_then(|w| w.title.clone())
            .unwrap_or_else(|| meta.display_name.clone());

        let leaf = ProcessLeaf {
            pid: s.pid,
            label,
            exe_name: s.exe_name.clone(),
            image_path,
            publisher: meta.publisher,
            command_line: s.command_line.clone(),
            icon: meta.icon,
            status: s.status,
            cpu_pct: s.cpu_pct,
            memory_bytes: s.memory_bytes,
            gpu_pct: s.gpu_pct,
            gpu_engine: s.gpu_engine.clone(),
            disk_bps: s.disk_bps,
            net_bps: s.net_bps,
            power_usage: s.power_usage,
            power_trend: s.power_trend,
            power_trend_score: s.power_trend_score,
            power_history: s.power_history,
            ports: s.ports.clone(),
        };
        items.push((leaf, meta.display_name, cat));
    }

    group_processes(items)
}

pub fn build_rows(app: &mut Tally) -> Vec<ListRow> {
    let query = app.search.trim().to_string();
    let searching = !query.is_empty();
    let sort = app.processes.table.sort;
    let mut rows = Vec::new();

    for cat in ProcessCategory::ALL {
        let mut bucket: Vec<usize> = app
            .processes
            .groups
            .iter()
            .enumerate()
            .filter(|(_, g)| g.category == cat && g.matches_query(&query))
            .map(|(ix, _)| ix)
            .collect();

        if bucket.is_empty() {
            continue;
        }

        sort_group_indices(&app.processes.groups, &mut bucket, sort);
        rows.push(ListRow::Header { category: cat, count: bucket.len() });

        for group_ix in bucket {
            let g = &app.processes.groups[group_ix];
            let group_key = g.group_key;
            let expandable = g.children.len() > 1;
            let expanded = expandable && (searching || app.processes.is_expanded(group_key));
            let expand_t = if expandable {
                app.motion
                    .get(motion::key("proc_expand", group_key), if expanded { 1.0 } else { 0.0 })
                    .clamp(0.0, 1.0)
            } else {
                0.0
            };

            rows.push(ListRow::Group { group_ix, group_key, expanded, expandable });
            if expandable && (expanded || expand_t > 0.002) {
                rows.push(ListRow::Drawer { group_ix, group_key });
            }
        }
    }

    rows
}

pub fn window_rows(
    app: &mut Tally,
    rows: &[ListRow],
    scroll_y: f32,
    viewport_h: f32,
) -> WindowSlice {
    let win_start = (scroll_y - OVERSCAN_PX).max(0.0);
    let win_end = scroll_y + viewport_h + OVERSCAN_PX;

    let mut y = 0.0f32;
    let mut top_pad = 0.0f32;
    let mut bottom_pad = 0.0f32;
    let mut visible: Option<(usize, usize)> = None;

    for (ix, row) in rows.iter().enumerate() {
        let h = row_height(app, ix, row);
        let row_end = y + h;
        if h > 0.0 && row_end >= win_start && y <= win_end {
            match &mut visible {
                None => {
                    top_pad = y;
                    visible = Some((ix, ix + 1));
                }
                Some((_, end)) => *end = ix + 1,
            }
        } else if visible.is_some() {
            bottom_pad += h;
        }
        y = row_end;
    }
    if visible.is_none() {
        top_pad = y;
    }

    let (start, end) = visible.unwrap_or((0, 0));
    WindowSlice { total_h: y, top_pad, bottom_pad, range: start..end }
}

fn row_height(app: &mut Tally, row_ix: usize, row: &ListRow) -> f32 {
    match row {
        ListRow::Header { .. } => {
            if row_ix > 0 {
                ROW_H + CATEGORY_GAP
            } else {
                ROW_H
            }
        }
        ListRow::Group { .. } => ROW_H,
        ListRow::Drawer { group_ix, group_key } => {
            let expand_key = motion::key("proc_expand", *group_key);
            let target = if !app.search.trim().is_empty() || app.processes.is_expanded(*group_key) {
                1.0
            } else {
                0.0
            };
            let expand_t = app.motion.get(expand_key, target).clamp(0.0, 1.0);
            let full_h = app.processes.groups[*group_ix].children.len() as f32 * ROW_H;
            if expand_t >= 0.999 {
                full_h
            } else {
                (full_h.min(MAX_ANIM_DRAWER_H) * expand_t).max(0.0)
            }
        }
    }
}

fn apply_dir(ord: Ordering, dir: SortDir) -> Ordering {
    match dir {
        SortDir::Asc => ord,
        SortDir::Desc => ord.reverse(),
    }
}

fn cmp_opt<T>(
    a: Option<T>,
    b: Option<T>,
    dir: SortDir,
    cmp: impl FnOnce(T, T) -> Ordering,
) -> Ordering {
    match (a, b) {
        (Some(a), Some(b)) => apply_dir(cmp(a, b), dir),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

fn cmp_opt_str(a: Option<&str>, b: Option<&str>, dir: SortDir) -> Ordering {
    let a = a.filter(|s| !s.is_empty());
    let b = b.filter(|s| !s.is_empty());
    cmp_opt(a, b, dir, |a, b| a.to_ascii_lowercase().cmp(&b.to_ascii_lowercase()))
}

fn single_child_str(
    g: &ProcessGroup,
    f: impl FnOnce(&ProcessGroup) -> Option<&str>,
) -> Option<&str> {
    (g.children.len() == 1).then(|| f(g)).flatten()
}

pub fn sort_group_indices(
    groups: &[ProcessGroup],
    indices: &mut [usize],
    sort: TableSort<ProcessColumn>,
) {
    indices.sort_by(|&a, &b| {
        let ga = &groups[a];
        let gb = &groups[b];
        let ord = match sort.by {
            ProcessColumn::Status => apply_dir((ga.status as u8).cmp(&(gb.status as u8)), sort.dir),
            ProcessColumn::Publisher => {
                cmp_opt_str(ga.publisher.as_deref(), gb.publisher.as_deref(), sort.dir)
            }
            ProcessColumn::Pid => {
                let pa = (ga.children.len() == 1).then(|| ga.children[0].pid);
                let pb = (gb.children.len() == 1).then(|| gb.children[0].pid);
                cmp_opt(pa, pb, sort.dir, |a, b| a.cmp(&b))
            }
            ProcessColumn::ProcessName => apply_dir(
                ga.display_name.to_ascii_lowercase().cmp(&gb.display_name.to_ascii_lowercase()),
                sort.dir,
            ),
            ProcessColumn::CommandLine => cmp_opt_str(
                single_child_str(ga, |g| g.children[0].command_line.as_deref()),
                single_child_str(gb, |g| g.children[0].command_line.as_deref()),
                sort.dir,
            ),
            ProcessColumn::Cpu => apply_dir(ga.cpu_pct.total_cmp(&gb.cpu_pct), sort.dir),
            ProcessColumn::Memory => apply_dir(ga.memory_bytes.cmp(&gb.memory_bytes), sort.dir),
            ProcessColumn::Disk => apply_dir(ga.disk_bps.cmp(&gb.disk_bps), sort.dir),
            ProcessColumn::Network => apply_dir(ga.net_bps.cmp(&gb.net_bps), sort.dir),
            ProcessColumn::Gpu => apply_dir(ga.gpu_pct.total_cmp(&gb.gpu_pct), sort.dir),
            ProcessColumn::GpuEngine => cmp_opt_str(
                single_child_str(ga, |g| g.children[0].gpu_engine.as_deref()),
                single_child_str(gb, |g| g.children[0].gpu_engine.as_deref()),
                sort.dir,
            ),
            ProcessColumn::PowerUsage => {
                apply_dir((ga.power_usage as u8).cmp(&(gb.power_usage as u8)), sort.dir)
            }
            ProcessColumn::PowerTrend => {
                apply_dir(ga.power_trend_score.total_cmp(&gb.power_trend_score), sort.dir)
            }
            ProcessColumn::Port => cmp_opt(
                ga.ports.first().map(|p| p.socket.local_port),
                gb.ports.first().map(|p| p.socket.local_port),
                sort.dir,
                |a, b| a.cmp(&b),
            ),
        };
        ord.then_with(|| {
            ga.display_name.to_ascii_lowercase().cmp(&gb.display_name.to_ascii_lowercase())
        })
    });
}
