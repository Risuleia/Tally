// src/ui/pages/startup.rs
use gpui::{IntoElement, Window, div, prelude::*, px, rgba};

use crate::state::Tally;

const TAB_RADIUS: f32 = 12.0;
const STARTUP_CONTROLS_W: f32 = 76.0;

pub fn notch_width(_app: &Tally, _window: &Window) -> f32 {
    TAB_RADIUS + STARTUP_CONTROLS_W
}

pub fn render() -> impl IntoElement {
    div().flex_1().p_4().pb(px(58.0)).text_sm().text_color(rgba(0x9aa3b2ff)).child("Startup apps")
}
