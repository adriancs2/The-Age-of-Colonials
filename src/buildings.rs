//! Procedural colonial-era building art. See ART_GUIDELINE.md:
//! lit from the upper-left (north-west), no outlines, muted earthy palette.
//!
//! Local coordinates: (x, y) in grid units relative to the tile centre (a tile spans
//! -0.5..0.5 on each axis), h in pixels above the ground (at zoom 1).
//! Visible faces of a box are +y (screen lower-left, lit) and +x (lower-right, shade).
use crate::art::*;
use crate::economy::BuildingKind;
use macroquad::prelude::*;

const STONE: Color = Color::new(0.64, 0.60, 0.52, 1.0);
const LIME: Color = Color::new(0.80, 0.76, 0.66, 1.0);
const TIMBER: Color = Color::new(0.50, 0.38, 0.26, 1.0);
const DARK_TIMBER: Color = Color::new(0.30, 0.22, 0.15, 1.0);
const SHINGLE: Color = Color::new(0.38, 0.28, 0.21, 1.0);
const SLATE: Color = Color::new(0.30, 0.32, 0.36, 1.0);
const BRICK: Color = Color::new(0.52, 0.30, 0.22, 1.0);
const WINDOW: Color = Color::new(0.13, 0.13, 0.16, 1.0);
const FLAG_RED: Color = Color::new(0.55, 0.16, 0.14, 1.0);
const WHEAT: Color = Color::new(0.72, 0.62, 0.36, 1.0);

struct P {
    cx: f32,
    cy: f32,
    z: f32,
}

impl P {
    fn pt(&self, x: f32, y: f32, h: f32) -> Vec2 {
        vec2(self.cx + (x - y) * TILE_W * 0.5 * self.z, self.cy + (x + y) * TILE_H * 0.5 * self.z - h * self.z)
    }
}

fn tri(a: Vec2, b: Vec2, c: Vec2, col: Color) {
    draw_triangle(a, b, c, col);
}
fn quad(a: Vec2, b: Vec2, c: Vec2, d: Vec2, col: Color) {
    draw_triangle(a, b, c, col);
    draw_triangle(a, c, d, col);
}

/// Flat quad on the ground (or at height h).
fn ground(p: &P, x0: f32, y0: f32, x1: f32, y1: f32, h: f32, col: Color) {
    quad(p.pt(x0, y0, h), p.pt(x1, y0, h), p.pt(x1, y1, h), p.pt(x0, y1, h), col);
}

/// Soft cast shadow toward the lower-right (+x in grid space).
fn shadow(p: &P, x0: f32, y0: f32, x1: f32, y1: f32, h: f32) {
    let s = h / 55.0;
    quad(p.pt(x0, y0, 0.0), p.pt(x1 + s, y0 + s * 0.3, 0.0), p.pt(x1 + s, y1 + s * 0.3, 0.0), p.pt(x0, y1, 0.0), CAST_SHADOW);
}

/// Box from height h0 to h1.
fn block(p: &P, x0: f32, y0: f32, x1: f32, y1: f32, h0: f32, h1: f32, col: Color) {
    quad(p.pt(x0, y1, h0), p.pt(x1, y1, h0), p.pt(x1, y1, h1), p.pt(x0, y1, h1), shade(col, 0.06));
    quad(p.pt(x1, y1, h0), p.pt(x1, y0, h0), p.pt(x1, y0, h1), p.pt(x1, y1, h1), shade(col, -0.30));
    quad(p.pt(x0, y0, h1), p.pt(x1, y0, h1), p.pt(x1, y1, h1), p.pt(x0, y1, h1), shade(col, 0.16));
}

/// Gable roof on box top `h`, rise `r`. `along_x` = ridge parallel to the x axis.
fn gable(p: &P, x0: f32, y0: f32, x1: f32, y1: f32, h: f32, r: f32, roof: Color, wall: Color, along_x: bool) {
    let o = 0.02; // eave overhang
    let lines = shade(roof, -0.25);
    if along_x {
        let ym = (y0 + y1) * 0.5;
        quad(p.pt(x0 - o, y0 - o, h), p.pt(x1 + o, y0 - o, h), p.pt(x1 + o, ym, h + r), p.pt(x0 - o, ym, h + r), shade(roof, -0.15));
        tri(p.pt(x1, y0, h), p.pt(x1, y1, h), p.pt(x1, ym, h + r), shade(wall, -0.32));
        quad(p.pt(x0 - o, y1 + o, h), p.pt(x1 + o, y1 + o, h), p.pt(x1 + o, ym, h + r), p.pt(x0 - o, ym, h + r), shade(roof, 0.08));
        for i in 1..4 {
            let t = i as f32 / 4.0;
            let a = p.pt(x0 - o, y1 + o + (ym - y1 - o) * t, h + r * t);
            let b = p.pt(x1 + o, y1 + o + (ym - y1 - o) * t, h + r * t);
            draw_line(a.x, a.y, b.x, b.y, 0.8 * p.z, with_alpha(lines, 0.45));
        }
        let (a, b) = (p.pt(x0 - o, ym, h + r), p.pt(x1 + o, ym, h + r));
        draw_line(a.x, a.y, b.x, b.y, 1.2 * p.z, shade(roof, 0.2));
    } else {
        let xm = (x0 + x1) * 0.5;
        quad(p.pt(x0 - o, y0 - o, h), p.pt(x0 - o, y1 + o, h), p.pt(xm, y1 + o, h + r), p.pt(xm, y0 - o, h + r), shade(roof, 0.12));
        tri(p.pt(x0, y1, h), p.pt(x1, y1, h), p.pt(xm, y1, h + r), shade(wall, 0.04));
        quad(p.pt(x1 + o, y0 - o, h), p.pt(x1 + o, y1 + o, h), p.pt(xm, y1 + o, h + r), p.pt(xm, y0 - o, h + r), shade(roof, -0.28));
        for i in 1..4 {
            let t = i as f32 / 4.0;
            let a = p.pt(x1 + o + (xm - x1 - o) * t, y0 - o, h + r * t);
            let b = p.pt(x1 + o + (xm - x1 - o) * t, y1 + o, h + r * t);
            draw_line(a.x, a.y, b.x, b.y, 0.8 * p.z, with_alpha(lines, 0.45));
        }
        let (a, b) = (p.pt(xm, y0 - o, h + r), p.pt(xm, y1 + o, h + r));
        draw_line(a.x, a.y, b.x, b.y, 1.2 * p.z, shade(roof, 0.15));
    }
}

/// Pyramid / hip roof.
fn pyramid(p: &P, x0: f32, y0: f32, x1: f32, y1: f32, h: f32, r: f32, roof: Color) {
    let o = 0.015;
    let apex = p.pt((x0 + x1) * 0.5, (y0 + y1) * 0.5, h + r);
    let (a, b, c, d) = (p.pt(x0 - o, y0 - o, h), p.pt(x1 + o, y0 - o, h), p.pt(x1 + o, y1 + o, h), p.pt(x0 - o, y1 + o, h));
    tri(a, d, apex, shade(roof, 0.18));
    tri(a, b, apex, shade(roof, -0.12));
    tri(d, c, apex, shade(roof, 0.06));
    tri(b, c, apex, shade(roof, -0.30));
}

/// Window on the +y (lit) face at x = xc, sill height h.
fn win_y(p: &P, y: f32, xc: f32, h: f32, w: f32, hh: f32) {
    quad(p.pt(xc - w, y + 0.002, h), p.pt(xc + w, y + 0.002, h), p.pt(xc + w, y + 0.002, h + hh), p.pt(xc - w, y + 0.002, h + hh), WINDOW);
    let (a, b) = (p.pt(xc - w, y, h - 0.5), p.pt(xc + w, y, h - 0.5));
    draw_line(a.x, a.y, b.x, b.y, 1.0 * p.z, with_alpha(LIME, 0.6));
}
/// Window on the +x (shade) face at y = yc.
fn win_x(p: &P, x: f32, yc: f32, h: f32, w: f32, hh: f32) {
    quad(p.pt(x + 0.002, yc - w, h), p.pt(x + 0.002, yc + w, h), p.pt(x + 0.002, yc + w, h + hh), p.pt(x + 0.002, yc - w, h + hh), shade(WINDOW, -0.2));
}

fn flag(p: &P, x: f32, y: f32, h: f32, pole: f32, time: f32, seed: u32) {
    let base = p.pt(x, y, h);
    let top = p.pt(x, y, h + pole);
    draw_line(base.x, base.y, top.x, top.y, 1.2 * p.z, shade(DARK_TIMBER, 0.2));
    let w = 13.0 * p.z;
    let fh = 8.0 * p.z;
    let ph = time * 2.0 + (seed % 100) as f32 * 0.1;
    let cols = [FRENCH_BLUE, WHITE_WOOL, FLAG_RED];
    for (i, c) in cols.iter().enumerate() {
        let (t0, t1) = (i as f32 / 3.0, (i + 1) as f32 / 3.0);
        let wave = |t: f32| (ph + t * 4.0).sin() * 1.6 * p.z * t;
        let a = vec2(top.x + w * t0, top.y + wave(t0));
        let b = vec2(top.x + w * t1, top.y + wave(t1));
        let shade_amt = if (ph + t0 * 4.0).cos() > 0.0 { 0.05 } else { -0.12 };
        quad(a, b, vec2(b.x, b.y + fh), vec2(a.x, a.y + fh), shade(*c, shade_amt));
    }
}

/// Trodden ground pad under a building.
fn pad(p: &P, e: f32, seed: u32) {
    ground(p, -e, -e, e, e, 0.0, with_alpha(jitter(MUD, seed, 1, 0.08), 0.35));
}

fn house(p: &P, x: f32, y: f32, hx: f32, hy: f32, h: f32, wall: Color, roof: Color, along_x: bool) {
    let (x0, y0, x1, y1) = (x - hx, y - hy, x + hx, y + hy);
    shadow(p, x0, y0, x1, y1, h + 10.0);
    block(p, x0, y0, x1, y1, 0.0, h, wall);
    // timber framing corner post
    let (a, b) = (p.pt(x1, y1, 0.0), p.pt(x1, y1, h));
    draw_line(a.x, a.y, b.x, b.y, 1.0 * p.z, with_alpha(DARK_TIMBER, 0.6));
    win_y(p, y1, x - hx * 0.4, h * 0.35, hx * 0.18, h * 0.3);
    win_y(p, y1, x + hx * 0.4, h * 0.35, hx * 0.18, h * 0.3);
    win_x(p, x1, y, h * 0.35, hy * 0.25, h * 0.3);
    gable(p, x0, y0, x1, y1, h, h * 0.7, roof, wall, along_x);
}

fn wheel(c: Vec2, r: f32, z: f32, time: f32) {
    draw_circle(c.x + 1.5 * z, c.y + 1.5 * z, r, with_alpha(SHADOW_TINT, 0.25));
    draw_circle_lines(c.x, c.y, r, 2.2 * z, shade(DARK_TIMBER, 0.1));
    for i in 0..8 {
        let a = time * 0.6 + i as f32 * std::f32::consts::PI / 4.0;
        draw_line(c.x, c.y, c.x + a.cos() * r, c.y + a.sin() * r, 1.2 * z, TIMBER);
    }
    draw_circle(c.x, c.y, 2.0 * z, DARK_TIMBER);
}

/// Mound (spoil heap / haystack) at local (x, y).
fn mound(p: &P, x: f32, y: f32, r: f32, h: f32, col: Color) {
    let c = p.pt(x, y, 0.0);
    let w = r * TILE_W * 0.5 * p.z;
    draw_ellipse(c.x + w * 0.3, c.y + 2.0 * p.z, w, w * 0.45, 0.0, CAST_SHADOW);
    let top = p.pt(x, y, h);
    tri(vec2(c.x - w, c.y), vec2(c.x, c.y + w * 0.4), top, shade(col, 0.08));
    tri(vec2(c.x, c.y + w * 0.4), vec2(c.x + w, c.y), top, shade(col, -0.25));
    tri(vec2(c.x - w, c.y), vec2(c.x, c.y + w * 0.4), top, shade(col, 0.08));
}

fn star_fort(p: &P, r: f32, h: f32, seed: u32) {
    let n = 8;
    let pts: Vec<(f32, f32)> = (0..n)
        .map(|i| {
            let a = i as f32 * std::f32::consts::TAU / n as f32 + std::f32::consts::FRAC_PI_4;
            let rr = if i % 2 == 0 { r } else { r * 0.58 };
            (a.cos() * rr, a.sin() * rr)
        })
        .collect();
    // glacis: low turf slope around the walls
    let c0 = p.pt(0.0, 0.0, 0.0);
    for i in 0..n {
        let (a, b) = (pts[i], pts[(i + 1) % n]);
        tri(c0, p.pt(a.0 * 1.12, a.1 * 1.12, 0.0), p.pt(b.0 * 1.12, b.1 * 1.12, 0.0), shade(GRASS, -0.08));
    }
    for i in 0..n {
        let (a, b) = (pts[i], pts[(i + 1) % n]);
        tri(c0 + vec2(4.0, 3.0) * p.z, p.pt(a.0 + 0.06, a.1, 0.0), p.pt(b.0 + 0.06, b.1, 0.0), CAST_SHADOW);
    }
    // outer walls (visible ones: outward normal toward +x/+y)
    for i in 0..n {
        let (a, b) = (pts[i], pts[(i + 1) % n]);
        let nrm = vec2(b.1 - a.1, -(b.0 - a.0)); // outward for CCW order
        if nrm.x + nrm.y <= 0.0 {
            continue;
        }
        let lit = if nrm.y > nrm.x { 0.02 } else { -0.30 };
        quad(p.pt(a.0, a.1, 0.0), p.pt(b.0, b.1, 0.0), p.pt(b.0, b.1, h), p.pt(a.0, a.1, h), shade(STONE, lit));
    }
    // rampart top
    let ct = p.pt(0.0, 0.0, h);
    for i in 0..n {
        let (a, b) = (pts[i], pts[(i + 1) % n]);
        tri(ct, p.pt(a.0, a.1, h), p.pt(b.0, b.1, h), shade(jitter(HILL_GRASS, seed, i as u32, 0.03), 0.05));
    }
    // inner courtyard, a little lower
    let ir = 0.62;
    let cc = p.pt(0.0, 0.0, h - 2.0);
    for i in 0..n {
        let (a, b) = (pts[i], pts[(i + 1) % n]);
        tri(cc, p.pt(a.0 * ir, a.1 * ir, h - 2.0), p.pt(b.0 * ir, b.1 * ir, h - 2.0), shade(MUD, 0.12));
    }
}

/// Draw building `k` at level `lv` with ground anchor = tile centre (cx, cy).
/// `water` = direction (grid dx, dy) of a water neighbour, for the Port pier.
pub fn draw_building(k: BuildingKind, lv: u8, cx: f32, cy: f32, z: f32, seed: u32, time: f32, water: (i32, i32)) {
    let p = P { cx, cy, z };
    let lv = lv.clamp(1, 4);
    let s = 0.92 + 0.07 * lv as f32; // bigger level = slightly bigger
    let lf = lv as f32;
    use BuildingKind::*;
    match k {
        CityHall => {
            pad(&p, 0.46, seed);
            let (hx, hy) = (0.36 * s, 0.24 * s);
            let h = 22.0 + 4.0 * lf;
            if lv >= 3 {
                // side wing at the back
                house(&p, -0.05, -0.32 * s, 0.14 * s, 0.10, h * 0.7, LIME, SLATE, false);
            }
            shadow(&p, -hx, -hy, hx, hy, h + 40.0);
            block(&p, -hx, -hy, hx, hy, 0.0, h, LIME);
            // rusticated base course
            quad(p.pt(-hx, hy, 0.0), p.pt(hx, hy, 0.0), p.pt(hx, hy, 4.0), p.pt(-hx, hy, 4.0), shade(STONE, 0.0));
            let nwin = 2 + lv as i32;
            for i in 0..nwin {
                let xc = -hx + (i as f32 + 0.5) * 2.0 * hx / nwin as f32;
                win_y(&p, hy, xc, 6.0, 0.025, 7.0);
                if lv >= 2 {
                    win_y(&p, hy, xc, 15.0 + 2.0 * lf, 0.022, 5.0);
                }
            }
            win_x(&p, hx, 0.0, 6.0, 0.04, 7.0);
            // door
            quad(p.pt(-0.03, hy + 0.003, 0.0), p.pt(0.03, hy + 0.003, 0.0), p.pt(0.03, hy + 0.003, 9.0), p.pt(-0.03, hy + 0.003, 9.0), DARK_TIMBER);
            gable(&p, -hx, -hy, hx, hy, h, 12.0, SLATE, LIME, true);
            // clock/bell tower
            let t = 0.075 * s;
            let th = h + 12.0 + 6.0 * lf;
            block(&p, -t, -t, t, t, h + 4.0, th, LIME);
            let c = p.pt(0.0, t, th - 7.0);
            draw_circle(c.x, c.y, 2.6 * z, shade(GOLD_BRAID, -0.1));
            pyramid(&p, -t, -t, t, t, th, 14.0 + 2.0 * lf, shade(SLATE, 0.05));
            flag(&p, 0.0, 0.0, th + 14.0 + 2.0 * lf, 12.0, time, seed);
        }
        Housing => {
            pad(&p, 0.45, seed);
            let wall = if seed % 3 == 0 { TIMBER } else { jitter(LIME, seed, 3, 0.06) };
            let roof = if seed % 2 == 0 { SHINGLE } else { shade(SHINGLE, -0.1) };
            let h = 12.0 + 2.0 * lf;
            match lv {
                1 => house(&p, 0.0, 0.0, 0.22, 0.15, h, wall, roof, true),
                _ => {
                    let spots = [(-0.2, -0.2), (0.2, -0.18), (-0.18, 0.2), (0.2, 0.2)];
                    let mut v: Vec<(f32, f32)> = spots.iter().copied().take(lv as usize).collect();
                    v.sort_by(|a, b| (a.0 + a.1).partial_cmp(&(b.0 + b.1)).unwrap());
                    for (i, (x, y)) in v.into_iter().enumerate() {
                        let w = if (seed as usize + i) % 3 == 0 { TIMBER } else { jitter(LIME, seed, i as u32 + 5, 0.07) };
                        house(&p, x, y, 0.15, 0.11, h + (i % 2) as f32 * 4.0, w, roof, i % 2 == 0);
                    }
                }
            }
        }
        Farm => {
            // fields: one quarter per level, furrows
            let quarters = [(0.0, 0.0), (-0.48, 0.0), (0.0, -0.48), (-0.48, -0.48)];
            for (i, (qx, qy)) in quarters.iter().take((lv as usize + 1).min(4)).enumerate() {
                let col = if i % 2 == 0 { jitter(WHEAT, seed, i as u32, 0.06) } else { jitter(mix(GRASS, WHEAT, 0.35), seed, i as u32, 0.06) };
                ground(&p, *qx + 0.02, *qy + 0.02, qx + 0.46, qy + 0.46, 0.0, col);
                for r in 1..6 {
                    let x = qx + 0.02 + r as f32 * 0.075;
                    let (a, b) = (p.pt(x, qy + 0.03, 0.0), p.pt(x, qy + 0.45, 0.0));
                    draw_line(a.x, a.y, b.x, b.y, 1.2 * z, with_alpha(shade(col, -0.3), 0.5));
                }
            }
            house(&p, -0.26, -0.26, 0.14 * s, 0.10 * s, 12.0 + 2.0 * lf, BRICK, SHINGLE, false);
            mound(&p, 0.25, -0.3, 0.06, 9.0, WHEAT);
            if lv >= 3 {
                mound(&p, -0.3, 0.3, 0.06, 9.0, WHEAT);
            }
        }
        Mill => {
            pad(&p, 0.45, seed);
            // log pile
            for i in 0..(2 + lv) {
                let c = p.pt(-0.15 + i as f32 * 0.07, 0.32, 3.0 + (i % 2) as f32 * 4.0);
                draw_circle(c.x, c.y, 3.2 * z, shade(TIMBER, -0.05));
                draw_circle(c.x - 0.6 * z, c.y - 0.6 * z, 1.8 * z, shade(WHEAT, 0.0));
            }
            house(&p, -0.08, -0.05, 0.22 * s, 0.15 * s, 15.0 + 3.0 * lf, TIMBER, SHINGLE, true);
            // water wheel on the +x side
            let c = p.pt(0.08 + 0.22 * s + 0.04, -0.05, 10.0 + lf);
            wheel(c, (9.0 + 1.5 * lf) * z, z, time);
        }
        MetalMine | GoldMine => {
            pad(&p, 0.45, seed);
            let heap = if k == GoldMine { Color::new(0.62, 0.52, 0.30, 1.0) } else { Color::new(0.40, 0.38, 0.36, 1.0) };
            mound(&p, -0.25, 0.22, 0.12 + 0.02 * lf, 10.0 + 2.0 * lf, heap);
            house(&p, -0.24, -0.22, 0.12 * s, 0.10 * s, 10.0 + lf, TIMBER, SHINGLE, false);
            // headframe: A-frame over the shaft
            let (x, y) = (0.12, 0.0);
            let hh = 30.0 + 6.0 * lf;
            let shaft = p.pt(x, y, 0.0);
            draw_ellipse(shaft.x, shaft.y, 7.0 * z, 3.5 * z, 0.0, WINDOW);
            let top = p.pt(x, y, hh);
            let legs = [(-0.12, -0.08), (0.12, -0.08), (-0.12, 0.08), (0.12, 0.08)];
            for (i, (dx, dy)) in legs.iter().enumerate() {
                let b = p.pt(x + dx, y + dy, 0.0);
                let col = if i % 2 == 1 { shade(DARK_TIMBER, -0.2) } else { shade(TIMBER, 0.05) };
                draw_line(b.x, b.y, top.x, top.y, 2.2 * z, col);
            }
            let brace = (p.pt(x - 0.07, y + 0.05, hh * 0.45), p.pt(x + 0.07, y + 0.05, hh * 0.45));
            draw_line(brace.0.x, brace.0.y, brace.1.x, brace.1.y, 1.5 * z, TIMBER);
            wheel(top, 5.0 * z, z, time * 0.7);
            let rope_end = p.pt(x, y, 2.0);
            draw_line(top.x + 5.0 * z, top.y, rope_end.x + 1.0 * z, rope_end.y, 0.7 * z, with_alpha(LEATHER_BLACK, 0.7));
        }
        Commerce => {
            pad(&p, 0.46, seed);
            let (hx, hy) = (0.27 * s, 0.2 * s);
            let h = 14.0 + 3.0 * lf;
            shadow(&p, -hx, -hy, hx, hy, h + 14.0);
            block(&p, -hx, -hy, hx, hy, 0.0, h, jitter(LIME, seed, 9, 0.05));
            // arcade openings
            let n = 3 + lv as i32 / 2;
            for i in 0..n {
                let xc = -hx + (i as f32 + 0.5) * 2.0 * hx / n as f32;
                win_y(&p, hy, xc, 0.0, 0.035, h * 0.55);
            }
            pyramid(&p, -hx, -hy, hx, hy, h, 12.0, SHINGLE);
            // awning stall and crates in front
            let cols = [FLAG_RED, mix(WHEAT, WHITE_WOOL, 0.4), FRENCH_BLUE];
            let c = cols[(seed % 3) as usize];
            quad(p.pt(0.18, 0.30, 9.0), p.pt(0.38, 0.30, 9.0), p.pt(0.38, 0.42, 6.0), p.pt(0.18, 0.42, 6.0), shade(c, 0.0));
            for i in 0..lv {
                let x = -0.36 + i as f32 * 0.1;
                block(&p, x, 0.30, x + 0.06, 0.38, 0.0, 5.0, TIMBER);
            }
        }
        Fort => {
            let r = 0.50 + 0.03 * lf;
            let h = 9.0 + 2.0 * lf;
            star_fort(&p, r, h, seed);
            house(&p, 0.0, 0.0, 0.10 * s, 0.07 * s, h + 8.0, STONE, SLATE, true);
            flag(&p, -0.18, -0.10, h, 22.0 + 2.0 * lf, time, seed);
            // a cannon on the front bastion
            let c = p.pt(r * 0.85, 0.0, h);
            draw_line(c.x - 4.0 * z, c.y, c.x + 3.0 * z, c.y + 2.0 * z, 2.2 * z, LEATHER_BLACK);
        }
        PowderMill => {
            pad(&p, 0.45, seed);
            let (hx, hy) = (0.22 * s, 0.16 * s);
            let h = 13.0 + 2.0 * lf;
            shadow(&p, -hx, -hy, hx, hy, h + 30.0);
            block(&p, -hx, -hy, hx, hy, 0.0, h, STONE);
            win_y(&p, hy, 0.0, 4.0, 0.03, 6.0);
            gable(&p, -hx, -hy, hx, hy, h, 9.0, SLATE, STONE, true);
            // chimney
            let (c0, c1) = (hx * 0.4, hx * 0.4 + 0.06);
            block(&p, c0, -0.03, c1, 0.03, h, h + 20.0 + 3.0 * lf, BRICK);
            for i in 0..3 {
                let t = (time * 0.25 + i as f32 / 3.0).fract();
                let c = p.pt((c0 + c1) * 0.5 + t * 0.15, 0.0, h + 24.0 + 3.0 * lf + t * 26.0);
                draw_circle(c.x, c.y, (3.0 + t * 6.0) * z, with_alpha(LIME, 0.25 * (1.0 - t)));
            }
            for i in 0..lv {
                let c = p.pt(-0.3 + i as f32 * 0.06, 0.34, 4.0);
                draw_ellipse(c.x, c.y, 3.2 * z, 4.2 * z, 0.0, shade(TIMBER, -0.1));
                draw_line(c.x - 3.0 * z, c.y, c.x + 3.0 * z, c.y, 0.8 * z, DARK_TIMBER);
            }
        }
        WarCollege => {
            pad(&p, 0.47, seed);
            let (hx, hy) = (0.34 * s, 0.22 * s);
            let h = 20.0 + 4.0 * lf;
            shadow(&p, -hx, -hy, hx, hy, h + 20.0);
            block(&p, -hx, -hy, hx, hy, 0.0, h, jitter(LIME, seed, 2, 0.03));
            let n = 4 + lv as i32;
            for i in 0..n {
                let xc = -hx + (i as f32 + 0.5) * 2.0 * hx / n as f32;
                win_y(&p, hy, xc, 5.0, 0.018, 6.0);
                win_y(&p, hy, xc, 13.0 + 2.0 * lf, 0.018, 5.0);
            }
            // portico columns + pediment on the lit face
            let py = hy + 0.06;
            ground(&p, -0.12, hy, 0.12, py, 2.0, shade(STONE, 0.1));
            for i in 0..4 {
                let x = -0.1 + i as f32 * 0.066;
                let (a, b) = (p.pt(x, py, 2.0), p.pt(x, py, h));
                draw_line(a.x, a.y, b.x, b.y, 2.4 * z, shade(LIME, 0.2));
            }
            quad(p.pt(-0.13, py, h), p.pt(0.13, py, h), p.pt(0.13, hy, h), p.pt(-0.13, hy, h), shade(LIME, 0.1));
            tri(p.pt(-0.13, py, h), p.pt(0.13, py, h), p.pt(0.0, py, h + 8.0), shade(LIME, 0.15));
            gable(&p, -hx, -hy, hx, hy, h, 10.0, SLATE, LIME, true);
            flag(&p, 0.0, -0.05, h + 10.0, 12.0, time, seed);
        }
        Tavern => {
            pad(&p, 0.45, seed);
            house(&p, 0.0, -0.04, 0.22 * s, 0.16 * s, 18.0 + 2.0 * lf, TIMBER, SHINGLE, true);
            // half-timber cross beams on the lit face
            let y1 = -0.04 + 0.16 * s;
            for i in 0..3 {
                let x = -0.15 + i as f32 * 0.15;
                let (a, b) = (p.pt(x - 0.04, y1, 2.0), p.pt(x + 0.04, y1, 16.0));
                draw_line(a.x, a.y, b.x, b.y, 1.0 * z, with_alpha(DARK_TIMBER, 0.7));
            }
            // hanging sign
            let post = p.pt(0.3, 0.26, 0.0);
            let top = p.pt(0.3, 0.26, 18.0);
            draw_line(post.x, post.y, top.x, top.y, 1.4 * z, DARK_TIMBER);
            draw_line(top.x, top.y, top.x - 8.0 * z, top.y + 4.0 * z, 1.2 * z, DARK_TIMBER);
            draw_rectangle(top.x - 10.0 * z, top.y + 5.0 * z, 7.0 * z, 6.0 * z, shade(GOLD_BRAID, -0.2));
            let c = p.pt(-0.3, 0.32, 4.0);
            draw_ellipse(c.x, c.y, 3.4 * z, 4.4 * z, 0.0, shade(TIMBER, -0.05));
        }
        Port => {
            // pier toward the water
            let (dx, dy) = (water.0 as f32, water.1 as f32);
            let len = 0.55 + 0.12 * lf;
            let w = 0.07;
            let (x0, x1, y0, y1) = if dx.abs() >= dy.abs() {
                let a = 0.1 * dx.signum();
                let b = a + len * dx.signum();
                (a.min(b), a.max(b), -w, w)
            } else {
                let a = 0.1 * dy.signum();
                let b = a + len * dy.signum();
                (-w, w, a.min(b), a.max(b))
            };
            for i in 0..4 {
                let t = i as f32 / 3.0;
                let (px, py) = (x0 + (x1 - x0) * t, y0 + (y1 - y0) * t);
                let (a, b) = (p.pt(px, py, -3.0), p.pt(px, py, 4.0));
                draw_line(a.x, a.y, b.x, b.y, 1.8 * z, DARK_TIMBER);
            }
            block(&p, x0, y0, x1, y1, 3.0, 5.0, shade(TIMBER, 0.08));
            pad(&p, 0.40, seed);
            // warehouse on the land side
            let (hx, hy) = (0.18 * s, 0.14 * s);
            let (wx, wy) = (-0.18 * dx.signum(), -0.18 * dy.signum());
            house(&p, wx, wy, hx, hy, 14.0 + 2.0 * lf, BRICK, SLATE, dx.abs() >= dy.abs());
            // crane
            let cb = p.pt((x0 + x1) * 0.5, (y0 + y1) * 0.5, 5.0);
            let ct = p.pt((x0 + x1) * 0.5, (y0 + y1) * 0.5, 30.0);
            draw_line(cb.x, cb.y, ct.x, ct.y, 1.8 * z, TIMBER);
            let arm = p.pt(x1 + 0.05 * dx, y1 + 0.05 * dy, 30.0);
            draw_line(ct.x, ct.y, arm.x, arm.y, 1.6 * z, TIMBER);
            draw_line(arm.x, arm.y, arm.x, arm.y + 12.0 * z, 0.7 * z, with_alpha(LEATHER_BLACK, 0.7));
        }
        Culture => {
            pad(&p, 0.45, seed);
            let (hx, hy) = (0.26 * s, 0.14 * s);
            let h = 16.0 + 3.0 * lf;
            let nave_x0 = -hx;
            let nave_x1 = hx - 0.12;
            shadow(&p, -hx, -hy, hx, hy, h + 40.0);
            block(&p, nave_x0, -hy, nave_x1, hy, 0.0, h, LIME);
            for i in 0..3 {
                let xc = nave_x0 + (i as f32 + 0.5) * (nave_x1 - nave_x0) / 3.0;
                win_y(&p, hy, xc, 5.0, 0.02, h * 0.5);
            }
            gable(&p, nave_x0, -hy, nave_x1, hy, h, 12.0, SLATE, LIME, true);
            // steeple at the +x end
            let (t0, t1) = (nave_x1, nave_x1 + 0.13);
            let th = h + 14.0 + 5.0 * lf;
            block(&p, t0, -0.065, t1, 0.065, 0.0, th, LIME);
            win_y(&p, 0.065, (t0 + t1) * 0.5, th - 10.0, 0.02, 6.0);
            pyramid(&p, t0, -0.065, t1, 0.065, th, 26.0 + 3.0 * lf, shade(SLATE, 0.05));
            let tip = p.pt((t0 + t1) * 0.5, 0.0, th + 26.0 + 3.0 * lf);
            draw_line(tip.x, tip.y, tip.x, tip.y - 7.0 * z, 1.2 * z, GOLD_BRAID);
            draw_line(tip.x - 2.5 * z, tip.y - 5.0 * z, tip.x + 2.5 * z, tip.y - 5.0 * z, 1.2 * z, GOLD_BRAID);
        }
    }
}
