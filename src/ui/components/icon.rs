use gpui::{IntoElement, Rgba, SharedString, Styled, Transformation, px, radians, svg};

#[derive(Debug, Clone)]
pub struct Icon {
    path: SharedString,
    size: f32,
    color: Rgba,
    rotate: f32,
}

impl Icon {
    pub fn new(path: impl Into<SharedString>, color: Rgba) -> Self {
        Self { path: path.into(), size: 16.0, color, rotate: 0.0 }
    }

    pub fn size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }

    pub fn color(mut self, color: Rgba) -> Self {
        self.color = color;
        self
    }

    pub fn rotate(mut self, angle_rad: f32) -> Self {
        self.rotate = angle_rad;
        self
    }
}

impl IntoElement for Icon {
    type Element = gpui::Svg;

    fn into_element(self) -> Self::Element {
        let el = svg().path(self.path).size(px(self.size)).flex_shrink_0().text_color(self.color);
        if self.rotate != 0.0 {
            el.with_transformation(Transformation::rotate(radians(self.rotate)))
        } else {
            el
        }
    }
}

pub fn icon(path: impl Into<SharedString>, color: Rgba) -> Icon {
    Icon::new(path, color)
}
