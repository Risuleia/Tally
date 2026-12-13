mod state;
mod ui;
mod win;
mod sys;
mod util;
mod types;

use gpui::{
    App, AppContext, Application, TitlebarOptions, WindowBackgroundAppearance,
    WindowBounds, WindowOptions, bounds, point, px, size,
};
use state::Tally;

use crate::ui::icons::Icons;

fn main() {
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds(
            point(px(120.0), px(80.0)),
            size(px(960.0), px(540.0)),
        ))),
        window_min_size: Some(size(px(640.0), px(360.0))),
        window_background: WindowBackgroundAppearance::Blurred,
        titlebar: Some(TitlebarOptions {
            title: Some("Tally".into()),
            appears_transparent: true,
            traffic_light_position: None,
        }),
        ..Default::default()
    };

    Application::with_platform(gpui_platform::current_platform(false)).with_assets(Icons).run(
        |cx: &mut App| {
            cx.open_window(options, |_, cx| cx.new(Tally::new)).detach();
        },
    );
}
