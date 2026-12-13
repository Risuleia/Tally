// src/ui/pages/performance.rs
use gpui::{IntoElement, div, prelude::*, px, rgba};

pub fn render() -> impl IntoElement {
    div().flex_1().p_4().pb(px(58.0)).text_sm().text_color(rgba(0x9aa3b2ff)).child("Performance")
}
