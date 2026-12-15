use std::cmp::Ordering;
use std::ops::Range;
use std::sync::Arc;

use gpui::RenderImage;

use crate::state::Tally;
use crate::sys::app_meta::MetaCache;
use crate::types::{SortDir, TableSort};
use crate::ui::components::table::ROW_H;
use crate::win::actions::startup::{StartupSource, StartupStatus};
use crate::win::sampler::ProcessSample;
use crate::win::startup::{StartupEntry, StartupImpact};

use super::columns::StartupColumn;

const OVERSCAN_PX: f32 = 160.0;

#[derive(Clone)]
pub struct StartupItem {
    pub id: u64,
    pub name: String,
    pub exe_name: String,
    pub target_path: String,
    pub command_line: String,
    pub publisher: Option<String>,
    pub icon: Option<Arc<RenderImage>>,
    pub source: StartupSource,
    pub startup_type: &'static str,
    pub status: StartupStatus,
    pub impact: StartupImpact,
    pub disk_io_bytes: Option<u64>,
    pub cpu_ms: Option<u64>,
    pub running_now: bool,
    pub disabled_filetime: Option<u64>,
    pub disabled_time_label: String,
}

impl StartupItem {
    pub fn matches_query(&self, query: &str) -> bool {
        if query.is_empty() {
            return true;
        }
        let q = query.to_ascii_lowercase();
        self.name.to_ascii_lowercase().contains(&q)
            || self.exe_name.to_ascii_lowercase().contains(&q)
            || self.publisher.as_deref().is_some_and(|p| p.to_ascii_lowercase().contains(&q))
            || self.command_line.to_ascii_lowercase().contains(&q)
            || self.startup_type.to_ascii_lowercase().contains(&q)
    }
}

pub struct WindowSlice {
    pub total_h: f32,
    pub top_pad: f32,
    pub bottom_pad: f32,
    pub range: Range<usize>,
}

pub fn build_items(
    entries: &[StartupEntry],
    samples: &[ProcessSample],
    meta_cache: &mut MetaCache,
) -> Vec<StartupItem> {
    entries
        .iter()
        .map(|e| {
            let meta = meta_cache.get_or_resolve_packaged(&e.target_path, &e.exe_name, e.package_aumid.as_deref());

            let name = if matches!(e.source, StartupSource::Packaged { .. })
                && !meta.display_name.is_empty()
                && meta.display_name != e.exe_name
            {
                meta.display_name.clone()
            } else {
                e.name.clone()
            };

            let running_now = is_running(&e.target_path, &e.exe_name, samples);

            StartupItem {
                id: e.id,
                name,
                exe_name: e.exe_name.clone(),
                target_path: e.target_path.clone(),
                command_line: e.command_line.clone(),
                publisher: meta.publisher,
                icon: meta.icon,
                source: e.source.clone(),
                startup_type: e.startup_type,
                status: e.status,
                impact: e.impact,
                disk_io_bytes: e.disk_io_bytes,
                cpu_ms: e.cpu_ms,
                running_now,
                disabled_filetime: e.disabled_filetime,
                disabled_time_label: e.disabled_time_label.clone(),
            }
        })
        .collect()
}

pub fn is_running(target_path: &str, exe_name: &str, samples: &[ProcessSample]) -> bool {
    let norm_target = normalize_path(target_path);
    if !norm_target.is_empty() {
        if samples.iter().any(|s| {
            s.pid != 0 && s.exe_path.as_deref().is_some_and(|p| normalize_path(p) == norm_target)
        }) {
            return true;
        }
    }
    if !exe_name.is_empty() {
        return samples.iter().any(|s| s.pid != 0 && s.exe_name.eq_ignore_ascii_case(exe_name));
    }
    false
}

fn normalize_path(p: &str) -> String {
    p.trim().trim_matches('"').replace('/', "\\").to_ascii_lowercase()
}

pub fn build_rows(app: &Tally) -> Vec<usize> {
    let query = app.search.trim();
    let mut indices: Vec<usize> = app
        .startup
        .items
        .iter()
        .enumerate()
        .filter(|(_, item)| item.matches_query(query))
        .map(|(ix, _)| ix)
        .collect();

    sort_item_indices(&app.startup.items, &mut indices, app.startup.table.sort);
    indices
}

pub fn window_rows(row_count: usize, scroll_y: f32, viewport_h: f32) -> WindowSlice {
    let total_h = row_count as f32 * ROW_H;
    if row_count == 0 {
        return WindowSlice { total_h: 0.0, top_pad: 0.0, bottom_pad: 0.0, range: 0..0 };
    }

    let win_start = (scroll_y - OVERSCAN_PX).max(0.0);
    let win_end = scroll_y + viewport_h + OVERSCAN_PX;

    let start = ((win_start / ROW_H).floor() as usize).min(row_count);
    let end = ((win_end / ROW_H).ceil() as usize).min(row_count);

    let top_pad = start as f32 * ROW_H;
    let bottom_pad = (row_count.saturating_sub(end)) as f32 * ROW_H;

    WindowSlice { total_h, top_pad, bottom_pad, range: start..end }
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

pub fn sort_item_indices(
    items: &[StartupItem],
    indices: &mut [usize],
    sort: TableSort<StartupColumn>,
) {
    indices.sort_by(|&a, &b| {
        let ia = &items[a];
        let ib = &items[b];
        let ord = match sort.by {
            StartupColumn::Name => {
                apply_dir(ia.name.to_ascii_lowercase().cmp(&ib.name.to_ascii_lowercase()), sort.dir)
            }
            StartupColumn::Publisher => {
                cmp_opt_str(ia.publisher.as_deref(), ib.publisher.as_deref(), sort.dir)
            }
            StartupColumn::Status => apply_dir((ia.status as u8).cmp(&(ib.status as u8)), sort.dir),
            StartupColumn::StartupImpact => {
                apply_dir((ia.impact as u8).cmp(&(ib.impact as u8)), sort.dir)
            }
            StartupColumn::StartupType => apply_dir(
                ia.startup_type.to_ascii_lowercase().cmp(&ib.startup_type.to_ascii_lowercase()),
                sort.dir,
            ),
            StartupColumn::DiskIoAtStartup => {
                cmp_opt(ia.disk_io_bytes, ib.disk_io_bytes, sort.dir, |a, b| a.cmp(&b))
            }
            StartupColumn::CpuAtStartup => {
                cmp_opt(ia.cpu_ms, ib.cpu_ms, sort.dir, |a, b| a.cmp(&b))
            }
            StartupColumn::RunningNow => apply_dir(ia.running_now.cmp(&ib.running_now), sort.dir),
            StartupColumn::DisabledTime => {
                cmp_opt(ia.disabled_filetime, ib.disabled_filetime, sort.dir, |a, b| a.cmp(&b))
            }
            StartupColumn::CommandLine => cmp_opt_str(
                Some(ia.command_line.as_str()),
                Some(ib.command_line.as_str()),
                sort.dir,
            ),
        };
        ord.then_with(|| ia.name.to_ascii_lowercase().cmp(&ib.name.to_ascii_lowercase()))
    });
}
