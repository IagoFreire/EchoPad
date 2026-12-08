// Procedural app icon (pure std, no deps): shared by the app and build.rs.
// A violet→cyan rounded tile with five white "sound wave" bars.

const VIOLET: [f32; 3] = [124.0, 92.0, 255.0];
const CYAN: [f32; 3] = [34.0, 211.0, 238.0];
const BAR_HEIGHTS: [f32; 5] = [0.26, 0.48, 0.70, 0.48, 0.26];
const BAR_WIDTH: f32 = 0.085;
const BAR_GAP: f32 = 0.05;

/// Signed distance to a rounded box centred at the origin (negative = inside).
fn sd_round_box(px: f32, py: f32, hw: f32, hh: f32, r: f32) -> f32 {
    let qx = px.abs() - hw + r;
    let qy = py.abs() - hh + r;
    let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
    outside + qx.max(qy).min(0.0) - r
}

fn coverage(distance_px: f32) -> f32 {
    (0.5 - distance_px).clamp(0.0, 1.0)
}

/// RGBA8 pixels (straight alpha), `size` x `size`.
pub fn render_icon(size: u32) -> Vec<u8> {
    let s = size as f32;
    let total = BAR_HEIGHTS.len() as f32 * BAR_WIDTH + (BAR_HEIGHTS.len() - 1) as f32 * BAR_GAP;
    let mut px = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let u = (x as f32 + 0.5) / s;
            let v = (y as f32 + 0.5) / s;
            let tile = coverage(sd_round_box(u - 0.5, v - 0.5, 0.45, 0.45, 0.22) * s);
            if tile <= 0.0 {
                px.extend_from_slice(&[0, 0, 0, 0]);
                continue;
            }
            let t = ((u + v) * 0.5).clamp(0.0, 1.0);
            let shade = 1.0 - 0.18 * v; // a touch darker towards the bottom
            let gloss = if v < 0.5 { 1.0 + 0.10 * (0.5 - v) } else { 1.0 };
            let mut rgb = [0.0f32; 3];
            for (c, out) in rgb.iter_mut().enumerate() {
                *out = (VIOLET[c] + (CYAN[c] - VIOLET[c]) * t) * shade * gloss;
            }
            let bars = BAR_HEIGHTS
                .iter()
                .enumerate()
                .map(|(i, h)| {
                    let cx = 0.5 - total / 2.0 + BAR_WIDTH / 2.0 + i as f32 * (BAR_WIDTH + BAR_GAP);
                    let half_w = BAR_WIDTH / 2.0;
                    coverage(sd_round_box(u - cx, v - 0.5, half_w, h / 2.0, half_w) * s)
                })
                .fold(0.0f32, f32::max);
            for out in rgb.iter_mut() {
                *out += (255.0 - *out) * bars;
            }
            px.extend_from_slice(&[
                rgb[0].clamp(0.0, 255.0) as u8,
                rgb[1].clamp(0.0, 255.0) as u8,
                rgb[2].clamp(0.0, 255.0) as u8,
                (tile * 255.0) as u8,
            ]);
        }
    }
    px
}
