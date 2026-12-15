use std::{ffi::OsStr, os::windows::ffi::OsStrExt};

use gpui::{Pixels, Point, point};

pub fn fmt_bytes(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = KIB * 1024.0;
    const GIB: f64 = MIB * 1024.0;
    const TIB: f64 = GIB * 1024.0;

    let b = bytes as f64;
    if b >= TIB {
        format!("{:.1} TB", b / TIB)
    } else if b >= GIB {
        format!("{:.1} GB", b / GIB)
    } else if b >= MIB {
        format!("{:.1} MB", b / MIB)
    } else if b >= KIB {
        format!("{:.0} KB", b / KIB)
    } else {
        format!("{bytes} B")
    }
}

pub fn fmt_net_bps(bytes_per_sec: u64) -> String {
    let bits = bytes_per_sec.saturating_mul(8) as f64;
    if bits >= 1_000_000.0 {
        format!("{:.1} Mbps", bits / 1_000_000.0)
    } else if bits >= 1_000.0 {
        format!("{:.0} Kbps", bits / 1_000.0)
    } else {
        "0 Mbps".to_owned()
    }
}

pub fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

pub fn catmull_rom_to_cubic(
    p0: Point<Pixels>,
    p1: Point<Pixels>,
    p2: Point<Pixels>,
    p3: Point<Pixels>,
    min_y: Pixels,
    max_y: Pixels,
) -> (Point<Pixels>, Point<Pixels>) {
    let c1x = p1.x + (p2.x - p0.x) / 6.0;
    let c1y = (p1.y + (p2.y - p0.y) / 6.0).clamp(min_y, max_y);
    let c2x = p2.x - (p3.x - p1.x) / 6.0;
    let c2y = (p2.y - (p3.y - p1.y) / 6.0).clamp(min_y, max_y);
    (point(c1x, c1y), point(c2x, c2y))
}
