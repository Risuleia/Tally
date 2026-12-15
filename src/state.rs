use std::time::Duration;

use gpui::Context;
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

use crate::sys::app_meta::MetaCache;
use crate::types::ColumnSpec;
use crate::ui::components::context_menu::ContextMenu;
use crate::ui::motion::Motion;
use crate::ui::pages::processes::{ProcessColumn, ProcessesState, build_groups};
use crate::ui::pages::startup::{StartupState, build_items};
use crate::ui::theme::{Theme, ThemeMode, system_prefers_light};
use crate::win::{
    sampler::{SampleColumns, Sampler},
    startup::collect_startup_entries,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Processes,
    Performance,
    Startup,
}

impl Page {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Processes => "Processes",
            Self::Performance => "Performance",
            Self::Startup => "Startup",
        }
    }
}

pub struct Tally {
    pub page: Page,
    pub theme_mode: ThemeMode,
    pub system_light: bool,
    pub total_ram_bytes: u64,
    pub measured_rem_px: f32,
    pub paused: bool,
    pub processes: ProcessesState,
    pub startup: StartupState,
    pub context_menu: Option<ContextMenu>,
    pub exe_mb: f32,
    pub motion: Motion,
    pub search: String,
}

impl AsMut<Motion> for Tally {
    fn as_mut(&mut self) -> &mut Motion {
        &mut self.motion
    }
}

fn sample_columns_from_mask(mask: u16) -> SampleColumns {
    let has = |col: ProcessColumn| (mask & col.bit()) != 0;
    SampleColumns {
        status: has(ProcessColumn::Status),
        memory: has(ProcessColumn::Memory),
        disk: has(ProcessColumn::Disk),
        network: has(ProcessColumn::Network),
        gpu: has(ProcessColumn::Gpu) || has(ProcessColumn::GpuEngine),
        power: has(ProcessColumn::PowerUsage) || has(ProcessColumn::PowerTrend),
        cmdline: has(ProcessColumn::CommandLine),
        ports: has(ProcessColumn::Port),
    }
}

impl Tally {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let exe_mb = std::env::current_exe()
            .ok()
            .and_then(|p| std::fs::metadata(p).ok())
            .map(|m| m.len() as f32 / (1024.0 * 1024.0))
            .unwrap_or(0.0);

        println!("{exe_mb}");

        let system_light = system_prefers_light();
        let total_ram_bytes = query_total_ram_bytes();
        let mut processes = ProcessesState::default();
        let mut startup = StartupState::default();

        let mut sampler = Sampler::new();
        let mut meta_cache = MetaCache::default();
        let mut initial = Vec::with_capacity(256);
        sampler.sample_into(sample_columns_from_mask(processes.table.cols.mask), &mut initial);
        let mut initial_groups = build_groups(&initial, &mut meta_cache);

        let raw_startup = collect_startup_entries();
        let mut initial_startup = build_items(&raw_startup, &initial, &mut meta_cache);

        processes.apply_snapshot(&mut initial, &mut initial_groups);
        startup.apply_snapshot(&mut initial_startup);

        cx.spawn(async move |this, cx| {
            let mut buf = Vec::with_capacity(256);
            let mut last_page = Page::Processes;
            loop {
                cx.background_executor().timer(Duration::from_millis(1000)).await;

                let state = this.update(cx, |app, _| {
                    (app.paused, app.page, app.processes.table.cols.mask, app.theme_mode)
                });
                let Ok((paused, page, mask, theme_mode)) = state else {
                    break;
                };

                let light_now = if theme_mode == ThemeMode::System {
                    Some(system_prefers_light())
                } else {
                    None
                };

                let entered_startup = page == Page::Startup && last_page != Page::Startup;
                last_page = page;

                if paused && !entered_startup {
                    if let Some(is_light) = light_now {
                        let _ = this.update(cx, |app, cx| {
                            if app.system_light != is_light {
                                app.system_light = is_light;
                                cx.notify();
                            }
                        });
                    }
                    continue;
                }

                if !paused {
                    sampler.sample_into(sample_columns_from_mask(mask), &mut buf);
                }
                let mut next_groups = (!paused).then(|| build_groups(&buf, &mut meta_cache));

                let mut next_startup = entered_startup.then(|| {
                    let entries = collect_startup_entries();
                    build_items(&entries, &buf, &mut meta_cache)
                });

                if this
                    .update(cx, |app, cx| {
                        if let Some(is_light) = light_now {
                            app.system_light = is_light;
                        }
                        if let Some(groups) = &mut next_groups {
                            app.processes.apply_snapshot(&mut buf, groups);
                            app.startup.sync_running(&app.processes.samples);
                        }
                        if let Some(items) = &mut next_startup {
                            app.startup.apply_snapshot(items);
                            if paused {
                                app.startup.sync_running(&app.processes.samples);
                            }
                        }
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();

        Self {
            page: Page::Processes,
            theme_mode: ThemeMode::System,
            system_light,
            total_ram_bytes,
            measured_rem_px: 0.0,
            paused: false,
            processes,
            startup,
            context_menu: None,
            exe_mb,
            motion: Motion::default(),
            search: String::new(),
        }
    }

    #[inline]
    pub fn theme(&self) -> Theme {
        match self.theme_mode {
            ThemeMode::System => {
                if self.system_light {
                    Theme::light()
                } else {
                    Theme::dark()
                }
            }
            ThemeMode::Dark => Theme::dark(),
            ThemeMode::Light => Theme::light(),
        }
    }
}

fn query_total_ram_bytes() -> u64 {
    let mut status = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    if unsafe { GlobalMemoryStatusEx(&mut status) }.is_ok() { status.ullTotalPhys } else { 0 }
}
