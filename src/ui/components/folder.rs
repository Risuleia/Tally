use gpui::{IntoElement, PathBuilder, Rgba, canvas, point, prelude::*, px};

pub struct FolderSpec {
    pub tab_h: f32,
    pub notch_w: f32,
    pub radius: f32,
    pub fill: Rgba,
    pub stroke: Rgba,
    pub stroke_w: f32,
}

pub fn folder_shape(spec: FolderSpec) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let x = f32::from(bounds.origin.x);
            let y = f32::from(bounds.origin.y);
            let w = f32::from(bounds.size.width);
            let h = f32::from(bounds.size.height);

            let mut fill = PathBuilder::fill();
            trace(&mut fill, x, y, w, h, &spec);
            if let Ok(path) = fill.build() {
                window.paint_path(path, spec.fill);
            }

            if spec.stroke_w > 0.0 {
                let mut stroke = PathBuilder::stroke(px(spec.stroke_w));
                trace(&mut stroke, x, y, w, h, &spec);
                if let Ok(path) = stroke.build() {
                    window.paint_path(path, spec.stroke);
                }
            }
        },
    )
    .absolute()
    .inset_0()
    .size_full()
}

fn trace(b: &mut PathBuilder, x: f32, y: f32, w: f32, h: f32, s: &FolderSpec) {
    let half = s.stroke_w * 0.5;
    let l = x + half;
    let top = y + half;
    let right = x + w - half;
    let bot = y + h - half;
    let outer_r = s.radius.min(((right - l) * 0.5).max(0.0)).min(((bot - top) * 0.5).max(0.0));

    let notch_w = s.notch_w.max(0.0);
    let collapse_span = (s.radius * 2.0).max(1.0);
    let t = (notch_w / collapse_span).clamp(0.0, 1.0);
    let step_h = s.tab_h * (t * t * (3.0 - 2.0 * t));

    if step_h <= 0.05 {
        let k = 0.552_284_8 * outer_r;
        b.move_to(point(px(l + outer_r), px(top)));
        b.line_to(point(px(right - outer_r), px(top)));
        b.cubic_bezier_to(
            point(px(right), px(top + outer_r)),
            point(px(right - outer_r + k), px(top)),
            point(px(right), px(top + outer_r - k)),
        );
        b.line_to(point(px(right), px(bot - outer_r)));
        b.cubic_bezier_to(
            point(px(right - outer_r), px(bot)),
            point(px(right), px(bot - outer_r + k)),
            point(px(right - outer_r + k), px(bot)),
        );
        b.line_to(point(px(l + outer_r), px(bot)));
        b.cubic_bezier_to(
            point(px(l), px(bot - outer_r)),
            point(px(l + outer_r - k), px(bot)),
            point(px(l), px(bot - outer_r + k)),
        );
        b.line_to(point(px(l), px(top + outer_r)));
        b.cubic_bezier_to(
            point(px(l + outer_r), px(top)),
            point(px(l), px(top + outer_r - k)),
            point(px(l + outer_r - k), px(top)),
        );
        b.close();
        return;
    }

    let shelf = top + step_h;
    // Local radius for the notch bends shrinks smoothly as step_h approaches 0.
    let nr = outer_r.min(step_h * 0.5).min(notch_w * 0.5).max(0.0);
    let nk = 0.552_284_8 * nr;
    let ok = 0.552_284_8 * outer_r;
    let split = (right - notch_w).max(l + outer_r + nr);

    // Top edge of raised tab -> convex top-right
    b.move_to(point(px(l + outer_r), px(top)));
    b.line_to(point(px(split - nr), px(top)));
    b.cubic_bezier_to(
        point(px(split), px(top + nr)),
        point(px(split - nr + nk), px(top)),
        point(px(split), px(top + nr - nk)),
    );

    // Step down -> concave outward fillet onto shelf
    b.line_to(point(px(split), px(shelf - nr)));
    b.cubic_bezier_to(
        point(px(split + nr), px(shelf)),
        point(px(split), px(shelf - nr + nk)),
        point(px(split + nr - nk), px(shelf)),
    );

    // Shelf -> convex top-right of main body
    b.line_to(point(px(right - nr), px(shelf)));
    b.cubic_bezier_to(
        point(px(right), px(shelf + nr)),
        point(px(right - nr + nk), px(shelf)),
        point(px(right), px(shelf + nr - nk)),
    );

    // Right edge -> convex bottom-right
    b.line_to(point(px(right), px(bot - outer_r)));
    b.cubic_bezier_to(
        point(px(right - outer_r), px(bot)),
        point(px(right), px(bot - outer_r + ok)),
        point(px(right - outer_r + ok), px(bot)),
    );

    // Bottom edge -> convex bottom-left
    b.line_to(point(px(l + outer_r), px(bot)));
    b.cubic_bezier_to(
        point(px(l), px(bot - outer_r)),
        point(px(l + outer_r - ok), px(bot)),
        point(px(l), px(bot - outer_r + ok)),
    );

    // Left edge -> convex top-left
    b.line_to(point(px(l), px(top + outer_r)));
    b.cubic_bezier_to(
        point(px(l + outer_r), px(top)),
        point(px(l), px(top + outer_r - ok)),
        point(px(l + outer_r - ok), px(top)),
    );
    b.close();
}
