use gpui::{Context, Window};

use crate::state::Tally;
use crate::ui::components::toolbar::{ActionDef, notch_width as toolbar_notch_width};
use crate::ui::motion;
use crate::win::actions::processes::{
    ActionAvailability, PrimaryAction, TargetProcess, can_efficiency, can_end, can_suspend,
    end_processes, evaluate_targets, restart_explorer, set_efficiency_mode, set_suspended,
};

use super::state::SelectedTarget;

#[rustfmt::skip]
const PROC_ACTIONS_END: [ActionDef; 3] = [
    ActionDef {
        label: "End Task",
        icon_path: "icons/do_not_disturb.svg",
        motion_key: motion::key("proc_action", 0),
    },
    ActionDef {
        label: "Suspend",
        icon_path: "icons/snowflake.svg",
        motion_key: motion::key("proc_action", 1),
    },
    ActionDef {
        label: "Efficiency Mode",
        icon_path: "icons/energy_savings_leaf.svg",
        motion_key: motion::key("proc_action", 2),
    },
];

#[rustfmt::skip]
const PROC_ACTIONS_RESTART: [ActionDef; 3] = [
    ActionDef {
        label: "Restart",
        icon_path: "icons/restart_alt.svg",
        motion_key: motion::key("proc_action", 0),
    },
    ActionDef {
        label: "Suspend",
        icon_path: "icons/snowflake.svg",
        motion_key: motion::key("proc_action", 1),
    },
    ActionDef {
        label: "Efficiency Mode",
        icon_path: "icons/energy_savings_leaf.svg",
        motion_key: motion::key("proc_action", 2),
    },
];

pub fn selected_targets(app: &Tally) -> Vec<TargetProcess<'_>> {
    match app.processes.selected {
        Some(SelectedTarget::Pid(pid)) => app
            .processes
            .groups
            .iter()
            .flat_map(|g| &g.children)
            .find(|c| c.pid == pid)
            .map(|c| {
                vec![TargetProcess {
                    pid: c.pid,
                    exe_name: &c.exe_name,
                    image_path: &c.image_path,
                    status: c.status,
                }]
            })
            .unwrap_or_default(),
        Some(SelectedTarget::Group(key)) => app
            .processes
            .groups
            .iter()
            .find(|g| g.group_key == key)
            .map(|g| {
                g.children
                    .iter()
                    .map(|c| TargetProcess {
                        pid: c.pid,
                        exe_name: &c.exe_name,
                        image_path: &c.image_path,
                        status: c.status,
                    })
                    .collect()
            })
            .unwrap_or_default(),
        None => Vec::new(),
    }
}

pub fn selection_availability(app: &Tally) -> ActionAvailability {
    let targets = selected_targets(app);
    evaluate_targets(&targets)
}

pub fn actions_for(avail: ActionAvailability) -> &'static [ActionDef; 3] {
    match avail.primary {
        PrimaryAction::Restart => &PROC_ACTIONS_RESTART,
        PrimaryAction::End => &PROC_ACTIONS_END,
    }
}

pub fn notch_width(app: &mut Tally, window: &Window) -> f32 {
    let avail = selection_availability(app);
    toolbar_notch_width(app, actions_for(avail), window)
}

pub fn run_action(idx: usize, this: &mut Tally, cx: &mut Context<Tally>) {
    let targets = selected_targets(this);
    if targets.is_empty() {
        return;
    }
    let avail = evaluate_targets(&targets);

    match idx {
        0 if avail.primary == PrimaryAction::Restart && avail.can_primary => {
            let pids: Vec<u32> = targets.iter().map(|t| t.pid).collect();
            cx.background_executor()
                .spawn(async move {
                    restart_explorer(&pids);
                })
                .detach();
        }
        0 if avail.can_primary => {
            let pids: Vec<u32> =
                targets.iter().copied().filter(|&t| can_end(t)).map(|t| t.pid).collect();
            cx.background_executor()
                .spawn(async move {
                    end_processes(&pids);
                })
                .detach();
        }
        1 if avail.can_suspend => {
            let pids: Vec<u32> =
                targets.iter().copied().filter(|&t| can_suspend(t)).map(|t| t.pid).collect();
            let suspend = !avail.resume_instead;
            cx.background_executor()
                .spawn(async move {
                    set_suspended(&pids, suspend);
                })
                .detach();
        }
        2 if avail.can_efficiency => {
            let pids: Vec<u32> =
                targets.iter().copied().filter(|&t| can_efficiency(t)).map(|t| t.pid).collect();
            let enable = !avail.disable_efficiency;
            cx.background_executor()
                .spawn(async move {
                    set_efficiency_mode(&pids, enable);
                })
                .detach();
        }
        _ => {}
    }
    cx.notify();
}
