use gpui::{Context, Window};

use crate::state::Tally;
use crate::ui::components::toolbar::{ActionDef, notch_width as toolbar_notch_width};
use crate::ui::motion;
use crate::win::actions::startup::{
    StartupActionAvailability, StartupSource, StartupStatus, TargetStartup, evaluate_targets,
    open_location, set_enabled,
};

#[rustfmt::skip]
const STARTUP_ACTIONS_ENABLE: [ActionDef; 2] = [
    ActionDef {
        label: "Enable",
        icon_path: "icons/check_circle.svg",
        motion_key: motion::key("startup_action", 0),
    },
    ActionDef {
        label: "Open Location",
        icon_path: "icons/file_open.svg",
        motion_key: motion::key("startup_action", 1),
    },
];

#[rustfmt::skip]
const STARTUP_ACTIONS_DISABLE: [ActionDef; 2] = [
    ActionDef {
        label: "Disable",
        icon_path: "icons/block.svg",
        motion_key: motion::key("startup_action", 0),
    },
    ActionDef {
        label: "Open Location",
        icon_path: "icons/file_open.svg",
        motion_key: motion::key("startup_action", 1),
    },
];

pub fn selected_targets(app: &Tally) -> Vec<TargetStartup<'_>> {
    let Some(id) = app.startup.selected else {
        return Vec::new();
    };
    app.startup
        .items
        .iter()
        .find(|item| item.id == id)
        .map(|item| {
            vec![TargetStartup {
                source: &item.source,
                status: item.status,
                target_path: &item.target_path,
            }]
        })
        .unwrap_or_default()
}

pub fn selection_availability(app: &Tally) -> StartupActionAvailability {
    let targets = selected_targets(app);
    evaluate_targets(&targets)
}

pub fn actions_for(avail: StartupActionAvailability) -> &'static [ActionDef; 2] {
    if avail.disable_instead { &STARTUP_ACTIONS_DISABLE } else { &STARTUP_ACTIONS_ENABLE }
}

pub fn notch_width(app: &mut Tally, window: &Window) -> f32 {
    let avail = selection_availability(app);
    toolbar_notch_width(app, actions_for(avail), window)
}

pub fn run_action(idx: usize, this: &mut Tally, cx: &mut Context<Tally>) {
    let Some(id) = this.startup.selected else {
        return;
    };
    let targets = selected_targets(this);
    if targets.is_empty() {
        return;
    }
    let avail = evaluate_targets(&targets);

    match idx {
        0 if avail.can_toggle => {
            let enable = !avail.disable_instead;
            let owned: Vec<(StartupSource, StartupStatus, String)> = targets
                .iter()
                .map(|t| (t.source.clone(), t.status, t.target_path.to_owned()))
                .collect();

            cx.spawn(async move |this, cx| {
                let changed = cx
                    .background_executor()
                    .spawn(async move {
                        let refs: Vec<TargetStartup<'_>> = owned
                            .iter()
                            .map(|(source, status, target_path)| TargetStartup {
                                source,
                                status: *status,
                                target_path,
                            })
                            .collect();
                        set_enabled(&refs, enable)
                    })
                    .await;

                if changed {
                    let _ = this.update(cx, |app, cx| {
                        app.startup.set_item_status(
                            id,
                            if enable { StartupStatus::Enabled } else { StartupStatus::Disabled },
                        );
                        cx.notify();
                    });
                }
            })
            .detach();
        }
        1 if avail.can_open_location => {
            let path = targets[0].target_path.to_owned();
            cx.background_executor()
                .spawn(async move {
                    open_location(&path);
                })
                .detach();
        }
        _ => {}
    }
    cx.notify();
}
