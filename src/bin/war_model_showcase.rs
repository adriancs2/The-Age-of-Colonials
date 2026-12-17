//! Visual Soldier Showcase & Animation Testing UI for Artillery Models.
//! Run with: `cargo run --bin war-model-showcase`

#[allow(dead_code)]
#[path = "../art.rs"]
mod art;

#[allow(dead_code)]
mod sim {
    #[derive(Clone, Copy, PartialEq, Eq)]
    pub enum Kind {
        Infantry,
        Cavalry,
        Artillery,
    }
}

#[allow(dead_code)]
#[path = "battle/draw.rs"]
mod draw;

use art::*;
use draw::{Iso, Nation, Pose};
use macroquad::prelude::*;
use std::f32::consts::PI;

// Animation durations matching battle/main.rs
const ANIM_FIRE: f32 = 1.4;
const ANIM_HURT: f32 = 0.6;
const ANIM_DIE: f32 = 2.0;

// UI Palette (18th-century dark oak, parchment & brass)
const BG_BACKDROP: Color = Color::new(0.10, 0.09, 0.08, 1.0);
const PANEL_BG: Color = Color::new(0.14, 0.12, 0.10, 0.96);
const CARD_BG: Color = Color::new(0.13, 0.11, 0.10, 0.92);
const CARD_HDR: Color = Color::new(0.17, 0.14, 0.11, 0.98);
const PANEL_EDGE: Color = Color::new(0.56, 0.45, 0.25, 0.85);
const TEXT_MAIN: Color = Color::new(0.90, 0.87, 0.80, 1.0);
const TEXT_DIM: Color = Color::new(0.66, 0.62, 0.55, 1.0);
const TEXT_GOLD: Color = Color::new(0.88, 0.74, 0.42, 1.0);
const BTN_IDLE: Color = Color::new(0.20, 0.17, 0.14, 1.0);
const BTN_HOVER: Color = Color::new(0.28, 0.24, 0.19, 1.0);
const BTN_ACTIVE: Color = Color::new(0.42, 0.31, 0.16, 1.0);

// Material palette for procedural models #2 and #3 (derived from art.rs & draw.rs anchors)
const BRONZE_GUN: Color = Color::new(0.58, 0.44, 0.21, 1.0);
const CAST_IRON_BASE: Color = Color::new(0.11, 0.115, 0.13, 1.0);
const CAST_IRON_LIT: Color = Color::new(0.23, 0.24, 0.27, 1.0);
const CAST_IRON_RIDGE: Color = Color::new(0.34, 0.36, 0.40, 1.0);
const CAST_IRON_SHADOW: Color = Color::new(0.055, 0.06, 0.08, 1.0);
const OAK_WOOD: Color = Color::new(0.36, 0.25, 0.15, 1.0);
const GARRISON_OAK: Color = Color::new(0.32, 0.23, 0.14, 1.0);
const IRON_DARK: Color = Color::new(0.22, 0.22, 0.23, 1.0);
const WICKER: Color = Color::new(0.54, 0.42, 0.24, 1.0);
const ROPE_HEMP: Color = Color::new(0.65, 0.56, 0.39, 1.0);
const BUCKSKIN_MAT: Color = Color::new(0.52, 0.38, 0.24, 1.0);
const NATIVE_SKIN_MAT: Color = Color::new(0.66, 0.44, 0.31, 1.0);
const OCHRE_RED_MAT: Color = Color::new(0.60, 0.17, 0.12, 1.0);
const DARK_HAIR_MAT: Color = Color::new(0.12, 0.10, 0.09, 1.0);
const MOCCASIN_MAT: Color = Color::new(0.28, 0.19, 0.12, 1.0);

const NATIONS: [(&str, &str, Nation); 6] = [
    ("France", "france", Nation::France),
    ("Britain", "britain", Nation::Britain),
    ("Spain", "spain", Nation::Spain),
    ("Portugal", "portugal", Nation::Portugal),
    ("Dutch", "dutch", Nation::Dutch),
    ("Native", "natives", Nation::Natives),
];

const ZOOM_LEVELS: [f32; 4] = [1.0, 1.4, 1.8, 2.2];

#[derive(Clone, Copy, PartialEq, Eq)]
enum PoseKind {
    Idle,
    Fire,
    Hurt,
    Die,
}

impl PoseKind {
    fn label(self) -> &'static str {
        match self {
            PoseKind::Idle => "Idle",
            PoseKind::Fire => "Fire",
            PoseKind::Hurt => "Hurt",
            PoseKind::Die => "Die / Fallen",
        }
    }

    fn duration(self) -> f32 {
        match self {
            PoseKind::Idle => 1.0,
            PoseKind::Fire => ANIM_FIRE,
            PoseKind::Hurt => ANIM_HURT,
            PoseKind::Die => ANIM_DIE,
        }
    }
}

#[derive(Clone, Copy)]
struct Fx {
    red: f32,
    alpha: f32,
}

impl Fx {
    fn of(pose: Pose) -> Self {
        match pose {
            Pose::Hurt(t) => Self {
                red: 0.55 * (1.0 - t),
                alpha: 1.0,
            },
            Pose::Die(t) => Self {
                red: 0.0,
                alpha: if t > 0.7 {
                    (1.0 - (t - 0.7) / 0.3).max(0.0)
                } else {
                    1.0
                },
            },
            _ => Self {
                red: 0.0,
                alpha: 1.0,
            },
        }
    }

    fn c(self, col: Color) -> Color {
        let col = if self.red > 0.0 {
            mix(col, Color::new(0.85, 0.12, 0.08, col.a), self.red)
        } else {
            col
        };
        Color::new(col.r, col.g, col.b, col.a * self.alpha)
    }
}

fn quad(a: Vec2, b: Vec2, c: Vec2, d: Vec2, col: Color) {
    draw_triangle(a, b, c, col);
    draw_triangle(a, c, d, col);
}

fn nation_plume_col(n: Nation) -> Color {
    match n {
        Nation::Spain => draw::BRITISH_RED,
        Nation::Portugal => GOLD_BRAID,
        Nation::Britain => WHITE_WOOL,
        Nation::France => draw::BRITISH_RED,
        Nation::Dutch => Color::new(0.76, 0.42, 0.13, 1.0),
        Nation::Natives => WHITE_WOOL,
    }
}

fn nation_belt_col(n: Nation) -> Color {
    match n {
        Nation::Spain => OCHRE_RED_MAT,
        _ => WHITE_WOOL,
    }
}

/// Isometric 3D box anchored at bottom-center `base`, aligned with iso axes `u_ax` and `v_ax`.
fn draw_iso_box(
    base: Vec2,
    u_ax: Vec2,
    v_ax: Vec2,
    hu: f32,
    hv: f32,
    h: f32,
    top_col: Color,
    left_col: Color,
    right_col: Color,
) {
    let b00 = base - u_ax * hu - v_ax * hv;
    let b10 = base + u_ax * hu - v_ax * hv;
    let b11 = base + u_ax * hu + v_ax * hv;
    let b01 = base - u_ax * hu + v_ax * hv;
    let up = vec2(0.0, -h);
    let t00 = b00 + up;
    let t10 = b10 + up;
    let t11 = b11 + up;
    let t01 = b01 + up;
    // Front-left face (between b01 and b11) or whichever two faces face viewer (+y)
    let faces = [
        (b00, b10, t10, t00),
        (b10, b11, t11, t10),
        (b11, b01, t01, t11),
        (b01, b00, t00, t01),
    ];
    for (p0, p1, q1, q0) in faces {
        // Outward normal check in screen-space: draw faces whose bottom edge runs left-to-right on front
        let mid_y = (p0.y + p1.y) * 0.5;
        if mid_y >= base.y - 0.5 {
            let col = if (p0.x + p1.x) * 0.5 < base.x {
                left_col
            } else {
                right_col
            };
            quad(p0, p1, q1, q0, col);
        }
    }
    quad(t00, t10, t11, t01, top_col);
}

/// 3D-lit isometric spoked wheel in the vertical plane spanned by `fwd` and vertical `up`.
fn draw_iso_wheel(
    center: Vec2,
    fwd: Vec2,
    rx: f32,
    ry: f32,
    spin: f32,
    spokes: usize,
    wood_col: Color,
    iron_col: Color,
    brass_col: Color,
    squash_y: f32,
    fx: Fx,
) {
    let segs = 20usize;
    let pt = |ang: f32, r_scale: f32| -> Vec2 {
        let c = ang.cos();
        let s = ang.sin();
        center + fwd * (c * rx * r_scale) + vec2(0.0, -s * ry * r_scale * squash_y)
    };

    // Spokes first
    for k in 0..spokes {
        let an = spin + k as f32 * (2.0 * PI / spokes as f32);
        let rim = pt(an, 0.88);
        let spoke_col = if an.sin() > 0.0 {
            mix(wood_col, HIGHLIGHT_TINT, 0.14)
        } else {
            mix(wood_col, SHADOW_TINT, 0.22)
        };
        draw_line(
            center.x,
            center.y,
            rim.x,
            rim.y,
            (rx * 0.15).max(1.2),
            fx.c(spoke_col),
        );
    }

    // Wooden felloe ring + outer iron tire
    for i in 0..segs {
        let a0 = i as f32 * 2.0 * PI / segs as f32;
        let a1 = (i + 1) as f32 * 2.0 * PI / segs as f32;
        let am = (a0 + a1) * 0.5;
        let lit = (-am.cos() * fwd.x * 0.3 + am.sin() * 0.7).clamp(-1.0, 1.0);
        let fcol = if lit > 0.0 {
            mix(wood_col, HIGHLIGHT_TINT, lit * 0.22)
        } else {
            mix(wood_col, SHADOW_TINT, -lit * 0.35)
        };
        let icol = if lit > 0.0 {
            mix(iron_col, HIGHLIGHT_TINT, lit * 0.25)
        } else {
            mix(iron_col, SHADOW_TINT, -lit * 0.35)
        };
        let w0 = pt(a0, 0.88);
        let w1 = pt(a1, 0.88);
        draw_line(w0.x, w0.y, w1.x, w1.y, (rx * 0.22).max(1.8), fx.c(fcol));
        let t0 = pt(a0, 1.0);
        let t1 = pt(a1, 1.0);
        draw_line(t0.x, t0.y, t1.x, t1.y, (rx * 0.14).max(1.2), fx.c(icol));
    }

    // Nave hub & brass hubcap
    let hub_r = (rx * 0.24).max(2.0);
    draw_circle(center.x, center.y, hub_r, fx.c(mix(wood_col, SHADOW_TINT, 0.2)));
    draw_circle(
        center.x - hub_r * 0.18,
        center.y - hub_r * 0.18,
        hub_r * 0.58,
        fx.c(brass_col),
    );
}

/// 3D-lit tapered cannon tube segment parameterized by main, lit, ridge, and shadow colors.
fn draw_tube_segment(
    p0: Vec2,
    p1: Vec2,
    r0: f32,
    r1: f32,
    base: Color,
    lit: Color,
    ridge: Color,
    shadow: Color,
    fx: Fx,
) {
    let axis = (p1 - p0).normalize_or_zero();
    if axis == Vec2::ZERO {
        return;
    }
    let mut nrm = vec2(-axis.y, axis.x);
    // Ensure nrm points generally upward (-y) for consistent lighting
    if nrm.y > 0.0 {
        nrm = -nrm;
    }
    // Full tube body
    quad(
        p0 - nrm * r0,
        p1 - nrm * r1,
        p1 + nrm * r1,
        p0 + nrm * r0,
        fx.c(base),
    );
    // Upper lit band
    quad(
        p0 + nrm * (r0 * 0.08),
        p1 + nrm * (r1 * 0.08),
        p1 + nrm * (r1 * 0.82),
        p0 + nrm * (r0 * 0.82),
        fx.c(lit),
    );
    // Crisp specular ridge near upper-left
    quad(
        p0 + nrm * (r0 * 0.34),
        p1 + nrm * (r1 * 0.34),
        p1 + nrm * (r1 * 0.56),
        p0 + nrm * (r0 * 0.56),
        fx.c(ridge),
    );
    // Lower shaded band
    quad(
        p0 - nrm * r0,
        p1 - nrm * r1,
        p1 - nrm * (r1 * 0.25),
        p0 - nrm * (r0 * 0.25),
        fx.c(shadow),
    );
}

/// 3D-lit tapered bronze/brass cannon tube segment with upper-left highlight and cool underside shade.
fn draw_bronze_segment(
    p0: Vec2,
    p1: Vec2,
    r0: f32,
    r1: f32,
    base: Color,
    fx: Fx,
) {
    draw_tube_segment(
        p0,
        p1,
        r0,
        r1,
        base,
        mix(base, HIGHLIGHT_TINT, 0.34),
        mix(base, HIGHLIGHT_TINT, 0.56),
        mix(base, SHADOW_TINT, 0.42),
        fx,
    );
}

fn draw_cast_iron_segment(p0: Vec2, p1: Vec2, r0: f32, r1: f32, fx: Fx) {
    draw_tube_segment(
        p0,
        p1,
        r0,
        r1,
        CAST_IRON_BASE,
        CAST_IRON_LIT,
        CAST_IRON_RIDGE,
        CAST_IRON_SHADOW,
        fx,
    );
}

fn draw_tube_ring(p: Vec2, nrm: Vec2, radius: f32, width: f32, dark: Color, hi: Color, fx: Fx) {
    let up_n = if nrm.y > 0.0 { -nrm } else { nrm };
    draw_line(
        p.x - up_n.x * radius,
        p.y - up_n.y * radius,
        p.x + up_n.x * radius,
        p.y + up_n.y * radius,
        width,
        fx.c(dark),
    );
    draw_line(
        p.x + up_n.x * (radius * 0.1),
        p.y + up_n.y * (radius * 0.1),
        p.x + up_n.x * (radius * 0.85),
        p.y + up_n.y * (radius * 0.85),
        width * 0.72,
        fx.c(hi),
    );
}

fn draw_bronze_ring(p: Vec2, nrm: Vec2, radius: f32, width: f32, base: Color, fx: Fx) {
    draw_tube_ring(
        p,
        nrm,
        radius,
        width,
        mix(base, SHADOW_TINT, 0.26),
        mix(base, HIGHLIGHT_TINT, 0.42),
        fx,
    );
}

fn draw_cast_iron_ring(p: Vec2, nrm: Vec2, radius: f32, width: f32, fx: Fx) {
    draw_tube_ring(p, nrm, radius, width, CAST_IRON_SHADOW, CAST_IRON_RIDGE, fx);
}

#[derive(Clone, Copy)]
enum CrewRole {
    GunnerLinstock,
    LoaderRammer,
    OfficerSpyglass,
    SiegeGunnerPortfire,
}

/// Realistic 7-7.5 heads tall 18th-century artillery crew member wearing active Nation uniform.
fn draw_artillery_crew(
    p: Vec2,
    s: f32,
    team: u8,
    fwd: Vec2,
    role: CrewRole,
    seed: u32,
    time: f32,
    pose: Pose,
    target_pt: Vec2,
) {
    let nat = draw::team_nation(team);
    let h = 29.5 * s;
    let dir_x = fwd.x.signum();
    let fx = Fx::of(pose);

    if let Pose::Die(t) = pose {
        let fall = ((t - 0.08) / 0.42).clamp(0.0, 1.0);
        let fall = fall * fall * (3.0 - 2.0 * fall);
        let side = -dir_x;
        let a = fall * 1.45;
        let u = vec2(a.sin() * side, -a.cos());
        let hip = p + u * 0.46 * h;
        let neck = p + u * 0.80 * h;
        let head = p + u * 0.88 * h;
        draw_ellipse(
            p.x + u.x * 0.4 * h,
            p.y + 1.0 * s,
            (6.0 + 10.0 * fall) * s,
            2.4 * s,
            0.0,
            fx.c(CAST_SHADOW),
        );
        if nat == Nation::Natives {
            draw_line(p.x, p.y, hip.x, hip.y, 0.17 * h, fx.c(shade(BUCKSKIN_MAT, -0.05)));
            draw_line(hip.x, hip.y, neck.x, neck.y, 0.27 * h, fx.c(mix(BUCKSKIN_MAT, SHADOW_TINT, 0.12)));
            draw_circle(head.x, head.y, 0.062 * h, fx.c(NATIVE_SKIN_MAT));
            let band = p + u * 0.94 * h;
            draw_circle(band.x, band.y, 0.052 * h, fx.c(DARK_HAIR_MAT));
        } else {
            let coat = draw::team_coat(team);
            draw_line(p.x, p.y, hip.x, hip.y, 0.17 * h, fx.c(WHITE_WOOL));
            draw_line(hip.x, hip.y, neck.x, neck.y, 0.28 * h, fx.c(mix(coat, SHADOW_TINT, 0.15)));
            draw_circle(head.x, head.y, 0.062 * h, fx.c(SKIN));
            let hat = p + u * 0.98 * h + vec2(side * fall * 3.0 * s, 0.0);
            draw_circle(hat.x, hat.y, 0.068 * h, fx.c(LEATHER_BLACK));
        }
        // Dropped tool beside fallen crewman
        let drop_a = p + vec2(-side * 4.0 * s, 1.5 * s);
        let drop_b = drop_a + vec2(side * 12.0 * s, 2.0 * s);
        let tool_col = match role {
            CrewRole::OfficerSpyglass => BRONZE_GUN,
            _ => OAK_WOOD,
        };
        draw_line(drop_a.x, drop_a.y, drop_b.x, drop_b.y, 1.4 * s.max(0.7), fx.c(tool_col));
        return;
    }

    // Pose offsets & bracing motion
    let (off, lean_x) = match pose {
        Pose::Fire(t) => match role {
            CrewRole::GunnerLinstock | CrewRole::SiegeGunnerPortfire => {
                if t < 0.14 {
                    let k = (t / 0.10).min(1.0);
                    (fwd * 1.4 * s * k, fwd.x * 2.2 * s * k)
                } else if t < 0.42 {
                    let k = 1.0 - (t - 0.14) / 0.28;
                    (-fwd * 1.8 * s * k, -fwd.x * 1.6 * s * k)
                } else {
                    (Vec2::ZERO, 0.0)
                }
            }
            CrewRole::LoaderRammer => {
                if t < 0.35 {
                    let k = (t / 0.12).min(1.0) * (1.0 - (t - 0.12).max(0.0) / 0.23);
                    (-fwd * 2.2 * s * k, -fwd.x * 1.5 * s * k)
                } else {
                    (Vec2::ZERO, 0.0)
                }
            }
            CrewRole::OfficerSpyglass => {
                if t < 0.25 {
                    (fwd * 0.8 * s, fwd.x * 1.0 * s)
                } else {
                    (Vec2::ZERO, 0.0)
                }
            }
        },
        Pose::Hurt(t) => (
            -fwd * 3.5 * s * (PI * t).sin() + vec2((t * 50.0).sin() * 1.1 * s * (1.0 - t), 0.0),
            -fwd.x * 3.5 * s * (PI * t).sin(),
        ),
        _ => (Vec2::ZERO, 0.0),
    };

    let p = p + off;
    let breath = (time * 1.4 + seed as f32 * 0.43).sin() * 0.16 * s;
    draw_ellipse(p.x + 4.0 * s, p.y, 6.8 * s, 2.3 * s, 0.0, fx.c(CAST_SHADOW));

    let lw = 0.082 * h;
    let px = p.x + lean_x;
    let ty = p.y - 0.80 * h + breath;
    let cw = 0.14 * h;
    let hy = p.y - 0.87 * h + breath;

    if nat == Nation::Natives {
        let buck = jitter(BUCKSKIN_MAT, seed, 1, 0.03);
        draw_rectangle(p.x - lw - 0.3, p.y - 0.46 * h, lw, 0.46 * h, fx.c(shade(buck, 0.05)));
        draw_rectangle(p.x + 0.3, p.y - 0.46 * h, lw, 0.46 * h, fx.c(mix(buck, SHADOW_TINT, 0.30)));
        draw_rectangle(p.x - lw - 0.5, p.y - 0.08 * h, lw * 2.0 + 1.0, 0.08 * h, fx.c(MOCCASIN_MAT));
        draw_rectangle(px - cw, ty, cw, 0.36 * h, fx.c(mix(buck, HIGHLIGHT_TINT, 0.12)));
        draw_rectangle(px, ty, cw, 0.36 * h, fx.c(mix(buck, SHADOW_TINT, 0.32)));
        draw_rectangle(px - cw, ty + 0.30 * h, cw * 2.0, 0.06 * h, fx.c(OCHRE_RED_MAT));
        draw_circle(px, hy, 0.062 * h, fx.c(NATIVE_SKIN_MAT));
        draw_circle(px - dir_x * 0.024 * h, hy - 0.02 * h, 0.055 * h, fx.c(DARK_HAIR_MAT));
        draw_rectangle(px - 0.066 * h, hy - 0.075 * h, 0.132 * h, 0.038 * h, fx.c(OCHRE_RED_MAT));
        draw_line(px - dir_x * 0.02 * h, hy - 0.06 * h, px - dir_x * 0.08 * h, hy - 0.21 * h, 1.2 * s.max(0.7), fx.c(WHITE_WOOL));
        if matches!(role, CrewRole::OfficerSpyglass) {
            draw_line(px + 0.01 * h, hy - 0.06 * h, px - dir_x * 0.02 * h, hy - 0.22 * h, 1.2 * s.max(0.7), fx.c(GOLD_BRAID));
        }
    } else {
        let coat = jitter(draw::team_coat(team), seed, 1, 0.02);
        let belt = nation_belt_col(nat);
        let plume = nation_plume_col(nat);
        // Breeches & black gaiters
        draw_rectangle(p.x - lw - 0.3, p.y - 0.46 * h, lw, 0.46 * h, fx.c(WHITE_WOOL));
        draw_rectangle(p.x + 0.3, p.y - 0.46 * h, lw, 0.46 * h, fx.c(mix(WHITE_WOOL, SHADOW_TINT, 0.3)));
        draw_rectangle(p.x - lw - 0.3, p.y - 0.16 * h, lw * 2.0 + 0.6, 0.16 * h, fx.c(LEATHER_BLACK));
        // Dyed-wool coat & coat-tails
        draw_rectangle(px - cw, ty, cw, 0.36 * h, fx.c(mix(coat, HIGHLIGHT_TINT, 0.10)));
        draw_rectangle(px, ty, cw, 0.36 * h, fx.c(mix(coat, SHADOW_TINT, 0.35)));
        draw_triangle(
            vec2(px - cw, ty + 0.34 * h),
            vec2(px + cw, ty + 0.34 * h),
            vec2(px + dir_x * 0.9 * cw, ty + 0.52 * h),
            fx.c(mix(coat, SHADOW_TINT, 0.2)),
        );
        // Facings / crossbelts
        draw_line(px - cw, ty + 0.02 * h, px + cw, ty + 0.30 * h, 1.0 * s.max(0.6), fx.c(with_alpha(belt, 0.85)));
        draw_line(px + cw, ty + 0.02 * h, px - cw, ty + 0.30 * h, 1.0 * s.max(0.6), fx.c(with_alpha(belt, 0.7)));
        if matches!(role, CrewRole::OfficerSpyglass) {
            // Officer gold epaulettes & waist sash
            draw_rectangle(px - cw - 0.02 * h, ty, 0.06 * h, 0.045 * h, fx.c(GOLD_BRAID));
            draw_rectangle(px + cw - 0.04 * h, ty, 0.06 * h, 0.045 * h, fx.c(GOLD_BRAID));
            draw_rectangle(px - cw, ty + 0.29 * h, cw * 2.0, 0.055 * h, fx.c(OCHRE_RED_MAT));
            // Sheathed officer sword at hip
            draw_line(
                px - dir_x * 2.0 * s,
                ty + 0.34 * h,
                px - dir_x * 9.5 * s,
                ty + 0.56 * h,
                1.2 * s.max(0.6),
                fx.c(mix(IRON_DARK, GOLD_BRAID, 0.25)),
            );
        }
        // Head & tricorne/bicorne hat
        draw_circle(px, hy, 0.062 * h, fx.c(SKIN));
        draw_circle(px + 0.02 * h, hy + 0.01 * h, 0.04 * h, fx.c(with_alpha(SHADOW_TINT, 0.25)));
        if matches!(role, CrewRole::OfficerSpyglass) {
            // Broad gold-laced officer bicorne
            draw_triangle(
                vec2(px - 0.13 * h, hy - 0.05 * h),
                vec2(px + 0.13 * h, hy - 0.05 * h),
                vec2(px, hy - 0.17 * h),
                fx.c(LEATHER_BLACK),
            );
            draw_line(px - 0.12 * h, hy - 0.06 * h, px, hy - 0.16 * h, 1.0 * s.max(0.6), fx.c(GOLD_BRAID));
            draw_line(px + 0.12 * h, hy - 0.06 * h, px, hy - 0.16 * h, 1.0 * s.max(0.6), fx.c(GOLD_BRAID));
            draw_rectangle(px - 0.016 * h, hy - 0.24 * h, 0.032 * h, 0.08 * h, fx.c(plume));
        } else {
            // Artillery tricorne/shako
            draw_rectangle(px - 0.072 * h, hy - 0.155 * h, 0.144 * h, 0.105 * h, fx.c(LEATHER_BLACK));
            draw_rectangle(px - 0.085 * h, hy - 0.06 * h, 0.17 * h, 0.022 * h, fx.c(shade(LEATHER_BLACK, 0.3)));
            draw_rectangle(px - 0.014 * h, hy - 0.22 * h, 0.028 * h, 0.065 * h, fx.c(plume));
        }
    }

    // Role-specific arms & equipment
    let shoulder = vec2(px + dir_x * 0.08 * h, ty + 0.09 * h);
    let coat_arm = if nat == Nation::Natives { BUCKSKIN_MAT } else { draw::team_coat(team) };
    match role {
        CrewRole::GunnerLinstock | CrewRole::SiegeGunnerPortfire => {
            let reach = match pose {
                Pose::Fire(t) if t < 0.14 => (t / 0.06).min(1.0),
                Pose::Fire(t) => (1.0 - (t - 0.14) / 0.26).max(0.0),
                _ => 0.0,
            };
            let hand = shoulder + vec2(dir_x * (4.0 + 2.5 * reach) * s, (3.0 - 1.5 * reach) * s);
            draw_line(shoulder.x, shoulder.y, hand.x, hand.y, 2.2 * s.max(0.8), fx.c(shade(coat_arm, 0.08)));
            let rest_end = hand + fwd * 8.0 * s + vec2(0.0, -7.5 * s);
            let end = rest_end.lerp(target_pt, reach);
            draw_line(hand.x, hand.y, end.x, end.y, 1.3 * s.max(0.7), fx.c(OAK_WOOD));
            if matches!(role, CrewRole::SiegeGunnerPortfire) {
                // Brass portfire holder + bright white-orange flare tip
                let grip = hand + (end - hand) * 0.72;
                draw_line(grip.x, grip.y, end.x, end.y, 1.6 * s.max(0.8), fx.c(BRONZE_GUN));
                let glow = 0.65 + 0.35 * (time * 9.0 + seed as f32).sin().abs();
                draw_circle(end.x, end.y, 1.5 * s, Color::new(1.0, 0.72, 0.25, glow * fx.alpha));
                draw_circle(end.x, end.y, 0.7 * s, Color::new(1.0, 0.96, 0.78, glow * fx.alpha));
            } else {
                let glow = 0.6 + 0.4 * (time * 7.0 + seed as f32).sin().abs();
                draw_circle(end.x, end.y, 1.3 * s, Color::new(1.0, 0.45, 0.12, glow * fx.alpha));
            }
        }
        CrewRole::LoaderRammer => {
            // Sponge/rammer staff: braced diagonally in idle, swabs muzzle after recoil
            let swab = match pose {
                Pose::Fire(t) if t > 0.45 => ((t - 0.45) * 2.0 * PI / 0.55).sin().abs(),
                _ => 0.0,
            };
            let brace = match pose {
                Pose::Fire(t) if t < 0.32 => 1.0,
                _ => 0.0,
            };
            let hand = shoulder + vec2(-dir_x * (2.5 + 1.5 * brace) * s, 2.5 * s);
            draw_line(shoulder.x, shoulder.y, hand.x, hand.y, 2.2 * s.max(0.8), fx.c(shade(coat_arm, 0.08)));
            let staff_dir = (target_pt - hand).normalize_or_zero();
            let idle_dir = vec2(-dir_x * 0.32, -0.95).normalize();
            let dir = idle_dir.lerp(staff_dir, swab * 0.85).normalize();
            let tail = hand - dir * 10.0 * s;
            let tip = hand + dir * 21.0 * s;
            draw_line(tail.x, tail.y, tip.x, tip.y, 1.35 * s.max(0.75), fx.c(OAK_WOOD));
            // Brass rammer head at tail, sheepskin sponge at tip
            draw_circle(tail.x, tail.y, 1.7 * s, fx.c(BRONZE_GUN));
            draw_ellipse(tip.x, tip.y, 2.4 * s, 1.8 * s, dir.y.atan2(dir.x).to_degrees(), fx.c(mix(WHITE_WOOL, SAND, 0.3)));
        }
        CrewRole::OfficerSpyglass => {
            // Officer raises sword/arm to signal fire at t < 0.25, otherwise spots through brass spyglass
            let signal = match pose {
                Pose::Fire(t) if t < 0.28 => (1.0 - t / 0.28).min(1.0),
                _ => 0.0,
            };
            if signal > 0.15 {
                let hand = shoulder + vec2(dir_x * 4.5 * s, -7.5 * s * signal);
                draw_line(shoulder.x, shoulder.y, hand.x, hand.y, 2.2 * s.max(0.8), fx.c(shade(coat_arm, 0.1)));
                let blade_tip = hand + vec2(dir_x * 6.5 * s, -11.0 * s);
                draw_line(hand.x, hand.y, blade_tip.x, blade_tip.y, 1.2 * s.max(0.6), fx.c(mix(IRON_DARK, WHITE_WOOL, 0.72)));
                draw_circle(hand.x, hand.y, 1.3 * s, fx.c(GOLD_BRAID));
            } else {
                let eye = vec2(px + dir_x * 1.2 * s, hy - 0.5 * s);
                let hand = eye + fwd * 4.0 * s;
                draw_line(shoulder.x, shoulder.y, hand.x, hand.y, 2.1 * s.max(0.8), fx.c(shade(coat_arm, 0.1)));
                let glass_tip = eye + fwd * 8.5 * s - vec2(0.0, 1.2 * s);
                draw_line(eye.x, eye.y, glass_tip.x, glass_tip.y, 2.0 * s.max(0.9), fx.c(BRONZE_GUN));
                draw_circle(glass_tip.x, glass_tip.y, 1.2 * s, fx.c(mix(BRONZE_GUN, HIGHLIGHT_TINT, 0.5)));
            }
        }
    }
}

/// Model #2: Cast-Iron Field Battery (Gribeauval 12-Pounder) with 2-man gun crew.
fn draw_gribeauval_battery(a: Vec2, b: Vec2, s: f32, team: u8, seed: u32, time: f32, pose: Pose) {
    let fx = Fx::of(pose);
    let fwd = (b - a).normalize_or_zero();
    // True isometric lateral axis whose screen-y > 0 (`-axle_dir` is far/behind barrel, `+axle_dir` is near/in front).
    let axle_dir = if fwd.x * fwd.y <= 0.0 {
        vec2(0.894, 0.447)
    } else {
        vec2(-0.894, 0.447)
    };

    let recoil_mag = match pose {
        Pose::Fire(t) => {
            if t < 0.07 {
                t / 0.07
            } else {
                (1.0 - (t - 0.07) / 0.55).max(0.0)
            }
        }
        _ => 0.0,
    };
    let hurt_shudder = match pose {
        Pose::Hurt(t) => vec2((t * 55.0).sin() * 2.0 * s * (1.0 - t), 0.0),
        _ => Vec2::ZERO,
    };
    let recoil = -fwd * (9.5 * s * recoil_mag) + hurt_shudder;
    let dead = if let Pose::Die(t) = pose {
        (t / 0.42).clamp(0.0, 1.0)
    } else {
        0.0
    };

    let base_mid = (a + b) * 0.5;
    let mid = base_mid + recoil;

    // Ground cast shadows
    draw_ellipse(
        mid.x + 6.0 * s,
        mid.y + 3.0 * s,
        32.0 * s,
        9.0 * s,
        0.0,
        fx.c(CAST_SHADOW),
    );

    // Far-side (`-axle_dir`) and near-side (`+axle_dir`) props & crew coordinates
    let chest_pos = base_mid - fwd * 20.0 * s - axle_dir * 13.0 * s;
    let shot_pos = base_mid + fwd * 8.0 * s + axle_dir * 14.5 * s;
    let gunner_pos = base_mid - fwd * 14.0 * s + axle_dir * 13.5 * s;
    // Front loader always stands on `-axle_dir` (far side) near the muzzle and is drawn BEFORE
    // the wheels and barrel so his lower body/legs are cleanly occluded in both SW and NE facings.
    let loader_pos = if fwd.y >= 0.0 {
        base_mid + fwd * 13.0 * s - axle_dir * 14.5 * s
    } else {
        base_mid + fwd * 26.0 * s - axle_dir * 11.5 * s
    };

    let crew_pose = match pose {
        Pose::Die(t) => Pose::Die(t),
        Pose::Hurt(t) => Pose::Hurt(t),
        Pose::Fire(t) => Pose::Fire(t),
        _ => Pose::Idle,
    };
    let axle = mid + fwd * 5.0 * s + vec2(0.0, -(13.5 - 4.5 * dead) * s);
    let breech = axle - fwd * 10.5 * s + vec2(0.0, -1.5 * s);
    let muzzle = axle + fwd * 29.0 * s + vec2(0.0, (-6.0 + 10.5 * dead) * s);
    let vent_pt = breech + vec2(0.0, -4.5 * s);

    // 1. Far-side ammo chest & front loader (drawn BEFORE wheels, carriage, and gun barrel)
    draw_ellipse(chest_pos.x + 3.0 * s, chest_pos.y + 1.5 * s, 8.5 * s, 3.8 * s, 0.0, fx.c(CAST_SHADOW));
    draw_iso_box(
        chest_pos,
        fwd,
        axle_dir,
        5.5 * s,
        4.0 * s,
        6.5 * s,
        fx.c(mix(OAK_WOOD, HIGHLIGHT_TINT, 0.16)),
        fx.c(mix(OAK_WOOD, HIGHLIGHT_TINT, 0.05)),
        fx.c(mix(OAK_WOOD, SHADOW_TINT, 0.34)),
    );
    let lid_c = chest_pos + vec2(0.0, -6.5 * s);
    draw_line(
        lid_c.x - fwd.x * 4.5 * s,
        lid_c.y - fwd.y * 4.5 * s,
        lid_c.x + fwd.x * 4.5 * s,
        lid_c.y + fwd.y * 4.5 * s,
        1.1 * s.max(0.6),
        fx.c(IRON_DARK),
    );
    draw_artillery_crew(loader_pos, s * 0.96, team, fwd, CrewRole::LoaderRammer, seed ^ 19, time, crew_pose, muzzle);

    // Gun geometry
    let wheel_rx = 7.6 * s;
    let wheel_ry = 14.5 * s;
    let wheel_spin = -recoil_mag * 0.85;
    let trail_end = mid - fwd * 27.0 * s + vec2(0.0, 2.5 * s);

    // 2. Far wheel (behind carriage & barrel)
    let far_w = axle - axle_dir * 8.5 * s + vec2(0.0, 3.5 * dead * s);
    draw_iso_wheel(
        far_w,
        fwd,
        wheel_rx,
        wheel_ry,
        wheel_spin,
        8,
        mix(OAK_WOOD, SHADOW_TINT, 0.35),
        CAST_IRON_SHADOW,
        CAST_IRON_BASE,
        1.0 - 0.25 * dead,
        fx,
    );

    // 3. Gribeauval twin oak trail cheeks + iron brackets + limber hook
    let wood_main = mix(OAK_WOOD, Color::new(0.35, 0.35, 0.21, 1.0), 0.35);
    let cheek_off = axle_dir * 2.3 * s;
    for side_mul in [-1.0f32, 1.0] {
        let ca = axle + cheek_off * side_mul + vec2(0.0, 2.0 * s);
        let ct = trail_end + cheek_off * side_mul * 0.75;
        let col = if side_mul < 0.0 {
            mix(wood_main, SHADOW_TINT, 0.35)
        } else {
            wood_main
        };
        draw_line(ca.x, ca.y, ct.x, ct.y, 3.6 * s, fx.c(col));
        draw_line(
            ca.x,
            ca.y - 1.4 * s,
            ct.x,
            ct.y - 1.2 * s,
            1.4 * s,
            fx.c(mix(wood_main, HIGHLIGHT_TINT, 0.16)),
        );
    }
    // Iron reinforcing bands along trail & lunette ring
    for f in [0.22f32, 0.56, 0.88] {
        let p = (axle + vec2(0.0, 2.0 * s)).lerp(trail_end, f);
        draw_line(
            p.x - cheek_off.x * 1.1,
            p.y - cheek_off.y * 1.1 - 1.5 * s,
            p.x + cheek_off.x * 1.1,
            p.y + cheek_off.y * 1.1 + 1.5 * s,
            1.5 * s,
            fx.c(CAST_IRON_BASE),
        );
    }
    let lunette = trail_end - fwd * 2.2 * s;
    draw_circle_lines(lunette.x, lunette.y, 1.9 * s, 1.2 * s, fx.c(CAST_IRON_BASE));

    // Elevating screw under breech
    let screw_bot = breech + vec2(0.0, 6.0 * s);
    draw_line(breech.x, breech.y, screw_bot.x, screw_bot.y, 1.8 * s, fx.c(CAST_IRON_BASE));

    // 4. Tapered 12-pounder cast-iron barrel (deep charcoal-black + cool dark-gray highlights)
    let axis = (muzzle - breech).normalize_or_zero();
    let nrm = vec2(-axis.y, axis.x);
    let p_r1 = breech + (muzzle - breech) * 0.34;
    let p_r2 = breech + (muzzle - breech) * 0.62;
    let p_neck = breech + (muzzle - breech) * 0.87;

    // Cascabel knob
    let casc = breech - axis * 4.2 * s;
    draw_line(breech.x, breech.y, casc.x, casc.y, 2.2 * s, fx.c(CAST_IRON_SHADOW));
    draw_circle(casc.x, casc.y, 2.1 * s, fx.c(CAST_IRON_BASE));
    draw_circle(casc.x - 0.6 * s, casc.y - 0.6 * s, 0.9 * s, fx.c(CAST_IRON_RIDGE));

    // First reinforce, second reinforce, chase, and flared muzzle swell
    draw_cast_iron_segment(breech, p_r1, 5.4 * s, 4.9 * s, fx);
    draw_cast_iron_segment(p_r1, p_r2, 4.7 * s, 4.1 * s, fx);
    draw_cast_iron_segment(p_r2, p_neck, 3.9 * s, 3.2 * s, fx);
    draw_cast_iron_segment(p_neck, muzzle, 3.2 * s, 4.2 * s, fx);

    // Astragal reinforcing rings
    draw_cast_iron_ring(breech, nrm, 5.8 * s, 1.8 * s, fx);
    draw_cast_iron_ring(p_r1, nrm, 5.2 * s, 1.5 * s, fx);
    draw_cast_iron_ring(p_r2, nrm, 4.4 * s, 1.4 * s, fx);
    draw_cast_iron_ring(p_neck, nrm, 3.7 * s, 1.3 * s, fx);

    // Trunnion + iron cap-square
    let trunnion = axle + vec2(0.0, -3.0 * s) + axle_dir * 3.0 * s;
    draw_circle(trunnion.x, trunnion.y, 2.2 * s, fx.c(CAST_IRON_LIT));
    draw_circle(trunnion.x, trunnion.y, 1.3 * s, fx.c(CAST_IRON_SHADOW));

    // Muzzle face & dark bore
    draw_circle(muzzle.x, muzzle.y, 4.3 * s, fx.c(CAST_IRON_LIT));
    draw_circle(muzzle.x + 0.3 * s, muzzle.y + 0.3 * s, 3.9 * s, fx.c(CAST_IRON_BASE));
    draw_circle(muzzle.x, muzzle.y, 2.4 * s, fx.c(Color::new(0.04, 0.045, 0.06, 1.0)));

    // 5. Near wheel (foreground, occludes barrel axle & loader legs)
    let near_w = axle + axle_dir * 8.5 * s + vec2(0.0, 4.5 * dead * s);
    draw_iso_wheel(
        near_w,
        fwd,
        wheel_rx,
        wheel_ry,
        wheel_spin,
        8,
        OAK_WOOD,
        CAST_IRON_BASE,
        CAST_IRON_LIT,
        1.0 - 0.45 * dead,
        fx,
    );

    // 6. Foreground (`+axle_dir`) shot pyramid & gunner with linstock
    draw_ellipse(shot_pos.x + 2.5 * s, shot_pos.y + 1.2 * s, 7.0 * s, 3.2 * s, 0.0, fx.c(CAST_SHADOW));
    let rack_col = fx.c(mix(OAK_WOOD, SHADOW_TINT, 0.2));
    draw_ellipse(shot_pos.x, shot_pos.y, 5.2 * s, 2.5 * s, 0.0, rack_col);
    for bpos in [
        shot_pos + vec2(-2.2 * s, -1.2 * s),
        shot_pos + vec2(2.2 * s, -1.2 * s),
        shot_pos + vec2(0.0, 0.6 * s),
        shot_pos + vec2(0.0, -3.4 * s),
    ] {
        draw_circle(bpos.x, bpos.y, 2.1 * s, fx.c(CAST_IRON_BASE));
        draw_circle(bpos.x - 0.65 * s, bpos.y - 0.7 * s, 0.7 * s, fx.c(CAST_IRON_RIDGE));
    }
    draw_artillery_crew(gunner_pos, s * 0.98, team, fwd, CrewRole::GunnerLinstock, seed ^ 7, time, crew_pose, vent_pt);

    // 7. Firing & wreck effects
    if let Pose::Fire(t) = pose {
        if t < 0.09 {
            draw_circle(
                vent_pt.x,
                vent_pt.y,
                3.6 * s * (1.0 - t / 0.09),
                Color::new(1.0, 0.86, 0.42, 0.95),
            );
        }
        draw::muzzle_fx(muzzle, axis, s * 1.15, t, true, seed);
    }
    if let Pose::Die(t) = pose {
        for i in 0..4 {
            let c = axle + vec2((i as f32 - 1.5) * 4.5 * s, -(6.0 + t * 15.0 + i as f32 * 3.0) * s);
            draw_circle(
                c.x,
                c.y,
                (3.0 + t * 5.2) * s,
                Color::new(0.24, 0.24, 0.24, 0.45 * (1.0 - t)),
            );
        }
    }
}

/// Woven cylindrical wicker gabion filled with earth.
fn draw_gabion(base: Vec2, s: f32, tilt: f32, fx: Fx) {
    let r = 5.5 * s;
    let h = 12.5 * s;
    draw_ellipse(base.x + 3.0 * s, base.y + 1.0 * s, r * 1.15, r * 0.55, 0.0, fx.c(CAST_SHADOW));
    let top = base + vec2(tilt * 3.0 * s, -h);
    // Cylindrical body (left lit, right shaded)
    quad(
        base - vec2(r, 0.0),
        base,
        top,
        top - vec2(r, 0.0),
        fx.c(mix(WICKER, HIGHLIGHT_TINT, 0.16)),
    );
    quad(
        base,
        base + vec2(r, 0.0),
        top + vec2(r, 0.0),
        top,
        fx.c(mix(WICKER, SHADOW_TINT, 0.36)),
    );
    draw_ellipse(base.x, base.y, r, r * 0.42, 0.0, fx.c(mix(WICKER, SHADOW_TINT, 0.28)));
    // Horizontal woven bands
    for k in 1..4 {
        let f = k as f32 / 4.0;
        let cy = base.lerp(top, f);
        draw_line(
            cy.x - r,
            cy.y,
            cy.x + r,
            cy.y,
            1.1 * s.max(0.6),
            fx.c(mix(WICKER, SHADOW_TINT, 0.42)),
        );
    }
    // Vertical stake tips + packed earth crown
    for k in -2..=2 {
        let sx = k as f32 * (r * 0.38);
        draw_line(
            top.x + sx,
            top.y + 1.0 * s,
            top.x + sx,
            top.y - 2.2 * s,
            1.2 * s.max(0.6),
            fx.c(mix(OAK_WOOD, SHADOW_TINT, 0.25)),
        );
    }
    draw_ellipse(top.x, top.y, r, r * 0.44, 0.0, fx.c(mix(WICKER, HIGHLIGHT_TINT, 0.1)));
    draw_ellipse(top.x, top.y, r * 0.78, r * 0.33, 0.0, fx.c(mix(MUD, SAND, 0.28)));
}

/// Iron-hooped wooden powder keg.
fn draw_powder_keg(base: Vec2, s: f32, fx: Fx) {
    let r = 4.2 * s;
    let h = 8.2 * s;
    draw_ellipse(base.x + 2.5 * s, base.y + 0.8 * s, r * 1.1, r * 0.48, 0.0, fx.c(CAST_SHADOW));
    let top = base + vec2(0.0, -h);
    quad(
        base - vec2(r * 0.88, 0.0),
        base,
        top,
        top - vec2(r * 0.88, 0.0),
        fx.c(mix(OAK_WOOD, HIGHLIGHT_TINT, 0.14)),
    );
    quad(
        base,
        base + vec2(r * 0.88, 0.0),
        top + vec2(r * 0.88, 0.0),
        top,
        fx.c(mix(OAK_WOOD, SHADOW_TINT, 0.36)),
    );
    draw_ellipse(base.x, base.y, r * 0.88, r * 0.38, 0.0, fx.c(mix(OAK_WOOD, SHADOW_TINT, 0.28)));
    for f in [0.22f32, 0.78] {
        let p = base.lerp(top, f);
        draw_line(p.x - r * 0.92, p.y, p.x + r * 0.92, p.y, 1.3 * s.max(0.7), fx.c(IRON_DARK));
    }
    draw_ellipse(top.x, top.y, r * 0.88, r * 0.38, 0.0, fx.c(mix(OAK_WOOD, HIGHLIGHT_TINT, 0.2)));
    draw_circle(top.x - 1.0 * s, top.y, 0.9 * s, fx.c(OCHRE_RED_MAT));
}

/// High-angle siege blast with expanding smoke ring & rising powder plume.
fn siege_muzzle_fx(at: Vec2, dir: Vec2, s: f32, t: f32, seed: u32) {
    let m = 2.4;
    // Smoke ring + billowing vertical plume
    for i in 0..10 {
        let fi = i as f32;
        let jx = (rand01(seed, i as u32) - 0.5) * 7.0 * s * m;
        let jy = (rand01(seed, i as u32 + 50) - 0.5) * 4.0 * s * m;
        let c = at + dir * (fi * 2.5 * s * m * (0.45 + t * 0.95)) + vec2(jx, jy - t * (12.0 + fi * 1.8) * s * m);
        let r = (2.8 + fi * 0.55 + t * 8.0) * s * m * 0.68;
        let g = 0.14 + 0.44 * t;
        let a = (0.88 * (1.0 - t)).max(0.0) * if t < 0.06 { t / 0.06 } else { 1.0 };
        draw_circle(c.x, c.y, r, Color::new(g, g, g * 1.03, a));
    }
    // Smoke ring expanding perpendicular to bore
    if (0.05..0.85).contains(&t) {
        let rt = (t - 0.05) / 0.80;
        let ring_c = at + dir * (10.0 + 28.0 * rt) * s + vec2(0.0, -14.0 * rt * s);
        let ring_r = (4.0 + 13.0 * rt) * s;
        let ra = (0.55 * (1.0 - rt)).max(0.0);
        draw_ellipse_lines(
            ring_c.x,
            ring_c.y,
            ring_r,
            ring_r * 0.55,
            dir.y.atan2(dir.x).to_degrees() + 90.0,
            2.4 * s,
            Color::new(0.45, 0.45, 0.47, ra),
        );
    }
    // Bright upward mortar flash
    if t < 0.22 {
        let k = 1.0 - t / 0.22;
        let side = vec2(-dir.y, dir.x);
        let tip = at + dir * 13.0 * s * m * (0.65 + 0.5 * k);
        draw_triangle(
            at + side * 4.0 * s * m * k,
            at - side * 4.0 * s * m * k,
            tip,
            Color::new(1.0, 0.60, 0.16, 0.92 * k),
        );
        draw_circle(at.x, at.y, 4.6 * s * m * (0.6 + 0.6 * k), Color::new(1.0, 0.78, 0.34, 0.95 * k));
        draw_circle(at.x, at.y, 2.2 * s * m * k, Color::new(1.0, 0.97, 0.84, k));
    }
    // Glowing embers/sparks
    if t < 0.38 {
        let k = 1.0 - t / 0.38;
        for i in 0..9 {
            let a = (rand01(seed, i + 120) - 0.5) * 1.0;
            let d = vec2(dir.x * a.cos() - dir.y * a.sin(), dir.x * a.sin() + dir.y * a.cos());
            let p = at + d * (4.0 + 26.0 * t + rand01(seed, i + 80) * 7.0) * s * m;
            draw_circle(p.x, p.y + t * 8.0 * s, 1.0 * s.max(0.6), Color::new(1.0, 0.80, 0.30, k));
        }
    }
}

/// Model #3: Siege Howitzer & Emplacement Battery with commanding officer + gunner crew.
fn draw_siege_howitzer_battery(a: Vec2, b: Vec2, s: f32, team: u8, seed: u32, time: f32, pose: Pose) {
    let fx = Fx::of(pose);
    let fwd = (b - a).normalize_or_zero();
    let axle_dir = vec2(0.894, 0.447);

    let recoil_mag = match pose {
        Pose::Fire(t) => {
            if t < 0.06 {
                t / 0.06
            } else {
                (1.0 - (t - 0.06) / 0.46).max(0.0)
            }
        }
        _ => 0.0,
    };
    let hurt_shudder = match pose {
        Pose::Hurt(t) => vec2((t * 55.0).sin() * 2.0 * s * (1.0 - t), 0.0),
        _ => Vec2::ZERO,
    };
    let dead = if let Pose::Die(t) = pose {
        (t / 0.45).clamp(0.0, 1.0)
    } else {
        0.0
    };

    let base_mid = (a + b) * 0.5;
    let recoil = -fwd * (5.5 * s * recoil_mag) + hurt_shudder;
    let piece_mid = base_mid + recoil;

    // Timber emplacement platform planks & recoil chocks (fixed on ground)
    draw_ellipse(
        base_mid.x + 5.0 * s,
        base_mid.y + 2.0 * s,
        30.0 * s,
        11.0 * s,
        0.0,
        fx.c(CAST_SHADOW),
    );
    draw_iso_box(
        base_mid,
        fwd,
        axle_dir,
        19.0 * s,
        13.0 * s,
        1.8 * s,
        fx.c(mix(GARRISON_OAK, HIGHLIGHT_TINT, 0.08)),
        fx.c(mix(GARRISON_OAK, HIGHLIGHT_TINT, 0.02)),
        fx.c(mix(GARRISON_OAK, SHADOW_TINT, 0.35)),
    );

    // Depth-sorted emplacement props & crew positions
    let keg_pos = base_mid - fwd * 18.0 * s - axle_dir * 13.0 * s;
    let gab1 = base_mid + fwd * 22.0 * s - axle_dir * 7.5 * s;
    let gab2 = base_mid + fwd * 22.0 * s + axle_dir * 4.5 * s;
    let officer_pos = base_mid - fwd * 12.0 * s + axle_dir * 16.5 * s;
    let gunner_pos = base_mid - fwd * 6.0 * s - axle_dir * 15.0 * s;

    let crew_pose = match pose {
        Pose::Die(t) => Pose::Die(t),
        Pose::Hurt(t) => Pose::Hurt(t),
        Pose::Fire(t) => Pose::Fire(t),
        _ => Pose::Idle,
    };
    let breech = piece_mid - fwd * 5.0 * s + vec2(0.0, (-8.5 + 3.0 * dead) * s);
    let elev_drop = 11.0 * dead;
    let muzzle = piece_mid + fwd * 14.0 * s + vec2(0.0, (-23.5 + elev_drop) * s);
    let vent_pt = breech + vec2(0.0, -6.5 * s);

    let draw_ordnance = || {
        draw_powder_keg(keg_pos, s, fx);
        for (fwd_off, ax_off) in [(-12.5f32, -13.0f32), (-9.0, -16.0)] {
            let sp = base_mid + fwd * (fwd_off * s) + axle_dir * (ax_off * s);
            draw_circle(sp.x, sp.y - 1.5 * s, 2.3 * s, fx.c(IRON_DARK));
            draw_circle(sp.x - 0.6 * s, sp.y - 2.1 * s, 0.7 * s, fx.c(mix(IRON_DARK, HIGHLIGHT_TINT, 0.4)));
            draw_line(sp.x, sp.y - 3.6 * s, sp.x, sp.y - 4.8 * s, 1.1 * s, fx.c(ROPE_HEMP));
        }
    };

    let depth_y = piece_mid.y;
    if keg_pos.y < depth_y {
        draw_ordnance();
    }
    if gab1.y < depth_y {
        draw_gabion(gab1, s, dead * 0.4, fx);
    }
    if gab2.y < depth_y {
        draw_gabion(gab2, s, -dead * 0.25, fx);
    }
    let mut crew_order = [(gunner_pos.y, 0usize), (officer_pos.y, 1usize)];
    crew_order.sort_by(|x, y| x.0.total_cmp(&y.0));
    for &(cy, idx) in &crew_order {
        if cy < depth_y {
            if idx == 0 {
                draw_artillery_crew(gunner_pos, s * 0.96, team, fwd, CrewRole::SiegeGunnerPortfire, seed ^ 13, time, crew_pose, vent_pt);
            } else {
                draw_artillery_crew(officer_pos, s * 1.0, team, fwd, CrewRole::OfficerSpyglass, seed ^ 29, time, crew_pose, muzzle);
            }
        }
    }

    // Far garrison truck roller + stepped timber siege carriage
    let far_roller = piece_mid + fwd * 4.0 * s - axle_dir * 7.5 * s + vec2(0.0, -3.0 * s + 2.0 * dead * s);
    draw_iso_wheel(
        far_roller,
        fwd,
        4.2 * s,
        5.5 * s,
        -recoil_mag * 0.5,
        6,
        mix(GARRISON_OAK, SHADOW_TINT, 0.35),
        mix(IRON_DARK, SHADOW_TINT, 0.3),
        IRON_DARK,
        1.0,
        fx,
    );

    // Heavy stepped garrison carriage cheeks (lower base + stepped upper cheek)
    let carriage_pos = piece_mid - fwd * 2.0 * s + vec2(0.0, -1.5 * s);
    draw_iso_box(
        carriage_pos,
        fwd,
        axle_dir,
        12.5 * s,
        6.4 * s,
        4.2 * s,
        fx.c(mix(GARRISON_OAK, HIGHLIGHT_TINT, 0.12)),
        fx.c(mix(GARRISON_OAK, HIGHLIGHT_TINT, 0.04)),
        fx.c(mix(GARRISON_OAK, SHADOW_TINT, 0.38)),
    );
    draw_iso_box(
        carriage_pos + fwd * 2.0 * s + vec2(0.0, -4.2 * s),
        fwd,
        axle_dir,
        8.2 * s,
        5.8 * s,
        3.4 * s,
        fx.c(mix(GARRISON_OAK, HIGHLIGHT_TINT, 0.16)),
        fx.c(mix(GARRISON_OAK, HIGHLIGHT_TINT, 0.06)),
        fx.c(mix(GARRISON_OAK, SHADOW_TINT, 0.34)),
    );
    // Iron pintle bolts & recoil chocks
    for bf in [-0.55f32, 0.45] {
        let bp = carriage_pos + fwd * (bf * 12.0 * s) + axle_dir * 6.4 * s + vec2(0.0, -4.0 * s);
        draw_circle(bp.x, bp.y, 1.3 * s, fx.c(IRON_DARK));
    }

    // Short, wide-bore bronze siege howitzer angled upward ~38 deg
    let axis = (muzzle - breech).normalize_or_zero();
    let nrm = vec2(-axis.y, axis.x);

    // Breech cascabel
    let casc = breech - axis * 3.8 * s;
    draw_circle(casc.x, casc.y, 2.3 * s, fx.c(mix(BRONZE_GUN, SHADOW_TINT, 0.2)));
    // Wide stubby bronze barrel
    let mid_b = breech.lerp(muzzle, 0.48);
    let neck_b = breech.lerp(muzzle, 0.85);
    draw_bronze_segment(breech, mid_b, 7.6 * s, 7.1 * s, BRONZE_GUN, fx);
    draw_bronze_segment(mid_b, neck_b, 6.9 * s, 6.2 * s, BRONZE_GUN, fx);
    draw_bronze_segment(neck_b, muzzle, 6.2 * s, 7.2 * s, BRONZE_GUN, fx);
    draw_bronze_ring(breech, nrm, 8.0 * s, 2.0 * s, BRONZE_GUN, fx);
    draw_bronze_ring(mid_b, nrm, 7.3 * s, 1.8 * s, BRONZE_GUN, fx);
    draw_bronze_ring(neck_b, nrm, 6.7 * s, 1.6 * s, BRONZE_GUN, fx);

    // Dolphin lifting handle on top of chase
    let d0 = breech.lerp(muzzle, 0.38) + vec2(0.0, -6.2 * s);
    let d1 = breech.lerp(muzzle, 0.64) + vec2(0.0, -6.0 * s);
    let d_arch = (d0 + d1) * 0.5 + vec2(0.0, -3.2 * s);
    draw_line(d0.x, d0.y, d_arch.x, d_arch.y, 1.6 * s, fx.c(mix(BRONZE_GUN, HIGHLIGHT_TINT, 0.35)));
    draw_line(d_arch.x, d_arch.y, d1.x, d1.y, 1.6 * s, fx.c(mix(BRONZE_GUN, HIGHLIGHT_TINT, 0.2)));

    // Wide flared mortar bore
    draw_ellipse(
        muzzle.x,
        muzzle.y,
        6.9 * s,
        5.0 * s,
        axis.y.atan2(axis.x).to_degrees() + 90.0,
        fx.c(mix(BRONZE_GUN, SHADOW_TINT, 0.1)),
    );
    draw_ellipse(
        muzzle.x,
        muzzle.y,
        4.6 * s,
        3.2 * s,
        axis.y.atan2(axis.x).to_degrees() + 90.0,
        fx.c(shade(IRON_DARK, -0.4)),
    );

    // Near garrison truck roller + timber recoil chock
    let near_roller = piece_mid + fwd * 4.5 * s + axle_dir * 7.2 * s + vec2(0.0, -2.0 * s + 2.0 * dead * s);
    draw_iso_wheel(
        near_roller,
        fwd,
        4.2 * s,
        5.5 * s,
        -recoil_mag * 0.5,
        6,
        GARRISON_OAK,
        IRON_DARK,
        BRONZE_GUN,
        1.0 - 0.25 * dead,
        fx,
    );

    // Foreground emplacement props & crew (y >= depth_y)
    if keg_pos.y >= depth_y {
        draw_ordnance();
    }
    if gab1.y >= depth_y {
        draw_gabion(gab1, s, dead * 0.4, fx);
    }
    if gab2.y >= depth_y {
        draw_gabion(gab2, s, -dead * 0.25, fx);
    }
    for &(cy, idx) in &crew_order {
        if cy >= depth_y {
            if idx == 0 {
                draw_artillery_crew(gunner_pos, s * 0.96, team, fwd, CrewRole::SiegeGunnerPortfire, seed ^ 13, time, crew_pose, vent_pt);
            } else {
                draw_artillery_crew(officer_pos, s * 1.0, team, fwd, CrewRole::OfficerSpyglass, seed ^ 29, time, crew_pose, muzzle);
            }
        }
    }

    if let Pose::Fire(t) = pose {
        if t < 0.09 {
            draw_circle(
                vent_pt.x,
                vent_pt.y,
                3.8 * s * (1.0 - t / 0.09),
                Color::new(1.0, 0.88, 0.45, 0.95),
            );
        }
        siege_muzzle_fx(muzzle, axis, s, t, seed);
    }
    if let Pose::Die(t) = pose {
        for i in 0..4 {
            let c = piece_mid + vec2((i as f32 - 1.5) * 4.5 * s, -(7.0 + t * 15.0 + i as f32 * 3.0) * s);
            draw_circle(
                c.x,
                c.y,
                (3.2 + t * 5.4) * s,
                Color::new(0.24, 0.24, 0.24, 0.45 * (1.0 - t)),
            );
        }
    }
}

struct ShowcaseApp {
    pose_kind: PoseKind,
    anim_t: f32,
    paused: bool,
    loop_fire: bool,
    nation_idx: usize,
    facing_ne: bool,
    zoom_idx: usize,
    zoom: f32,
    scrubbing: bool,
    time: f32,
}

impl ShowcaseApp {
    fn new() -> Self {
        draw::set_team_nations([Some(NATIONS[0].2), Some(NATIONS[0].2)]);
        Self {
            pose_kind: PoseKind::Idle,
            anim_t: 0.0,
            paused: false,
            loop_fire: false,
            nation_idx: 0,
            facing_ne: false,
            zoom_idx: 2,
            zoom: ZOOM_LEVELS[2],
            scrubbing: false,
            time: 0.0,
        }
    }

    fn current_pose(&self) -> Pose {
        match self.pose_kind {
            PoseKind::Idle => Pose::Idle,
            PoseKind::Fire => Pose::Fire(self.anim_t.clamp(0.0, 1.0)),
            PoseKind::Hurt => Pose::Hurt(self.anim_t.clamp(0.0, 1.0)),
            PoseKind::Die => Pose::Die(self.anim_t.clamp(0.0, 1.0)),
        }
    }

    fn trigger_pose(&mut self, kind: PoseKind) {
        self.pose_kind = kind;
        self.anim_t = 0.0;
        self.paused = false;
    }

    fn select_nation(&mut self, idx: usize) {
        self.nation_idx = idx;
        let nat = NATIONS[idx].2;
        draw::set_team_nations([Some(nat), Some(nat)]);
    }

    fn update(&mut self, dt: f32) {
        if !self.paused {
            self.time += dt;
        }
        // Keyboard shortcuts
        if is_key_pressed(KeyCode::Key1) {
            self.trigger_pose(PoseKind::Idle);
        } else if is_key_pressed(KeyCode::Key2) || is_key_pressed(KeyCode::Space) {
            self.trigger_pose(PoseKind::Fire);
        } else if is_key_pressed(KeyCode::Key3) {
            self.trigger_pose(PoseKind::Hurt);
        } else if is_key_pressed(KeyCode::Key4) {
            self.trigger_pose(PoseKind::Die);
        } else if is_key_pressed(KeyCode::P) {
            self.paused = !self.paused;
        } else if is_key_pressed(KeyCode::L) {
            self.loop_fire = !self.loop_fire;
            if self.loop_fire && self.pose_kind == PoseKind::Idle {
                self.trigger_pose(PoseKind::Fire);
            }
        } else if is_key_pressed(KeyCode::R) {
            self.anim_t = 0.0;
            self.paused = false;
        } else if is_key_pressed(KeyCode::F) {
            self.facing_ne = !self.facing_ne;
        }

        // Scroll wheel zoom
        let (_, wheel_y) = mouse_wheel();
        if wheel_y.abs() > 0.01 {
            self.zoom = (self.zoom + wheel_y.signum() * 0.15).clamp(0.85, 2.5);
            self.zoom_idx = usize::MAX;
        }

        if !self.paused && !self.scrubbing && self.pose_kind != PoseKind::Idle {
            self.anim_t += dt / self.pose_kind.duration();
            if self.anim_t >= 1.0 {
                match self.pose_kind {
                    PoseKind::Fire if self.loop_fire => {
                        self.anim_t %= 1.0;
                    }
                    PoseKind::Die => {
                        // Settle on the visible fallen/wrecked pose before alpha fade-out
                        self.anim_t = 0.65;
                        self.paused = true;
                    }
                    _ => {
                        self.pose_kind = PoseKind::Idle;
                        self.anim_t = 0.0;
                    }
                }
            }
        }
    }

    fn button(&self, r: Rect, label: &str, active: bool) -> bool {
        let (mx, my) = mouse_position();
        let hover = r.contains(vec2(mx, my));
        let bg = if active {
            BTN_ACTIVE
        } else if hover {
            BTN_HOVER
        } else {
            BTN_IDLE
        };
        let edge = if active { TEXT_GOLD } else { PANEL_EDGE };
        draw_rectangle(r.x, r.y, r.w, r.h, bg);
        draw_rectangle_lines(r.x, r.y, r.w, r.h, if active { 1.6 } else { 1.0 }, edge);
        let m = measure_text(label, None, 15, 1.0);
        let tc = if active { Color::new(1.0, 0.96, 0.85, 1.0) } else { TEXT_MAIN };
        draw_text(
            label,
            r.x + (r.w - m.width) * 0.5,
            r.y + (r.h + m.height) * 0.5 - 2.0,
            15.0,
            tc,
        );
        hover && is_mouse_button_pressed(MouseButton::Left)
    }

    fn draw_ui(&mut self) {
        let w = screen_width();
        let h = screen_height();

        // Top control bar
        draw_rectangle(0.0, 0.0, w, 102.0, PANEL_BG);
        draw_line(0.0, 102.0, w, 102.0, 1.5, PANEL_EDGE);

        // Row 1: Title + Pose controls + Facing + Zoom
        draw_text("WAR MODEL SHOWCASE", 18.0, 24.0, 20.0, TEXT_GOLD);
        draw_text("18th-Century Artillery Comparison", 18.0, 41.0, 13.0, TEXT_DIM);

        let mut x = 258.0;
        let pose_btns = [
            (PoseKind::Idle, "Idle (1)", 72.0),
            (PoseKind::Fire, "Fire (2)", 74.0),
            (PoseKind::Hurt, "Hurt (3)", 74.0),
            (PoseKind::Die, "Die / Fallen (4)", 118.0),
        ];
        for (pk, label, bw) in pose_btns {
            if self.button(Rect::new(x, 10.0, bw, 32.0), label, self.pose_kind == pk) {
                self.trigger_pose(pk);
            }
            x += bw + 6.0;
        }

        x += 8.0;
        if self.button(Rect::new(x, 10.0, 96.0, 32.0), "Loop Fire (L)", self.loop_fire) {
            self.loop_fire = !self.loop_fire;
            if self.loop_fire && self.pose_kind == PoseKind::Idle {
                self.trigger_pose(PoseKind::Fire);
            }
        }
        x += 102.0;

        let pause_lbl = if self.paused { "Resume (P)" } else { "Pause (P)" };
        if self.button(Rect::new(x, 10.0, 92.0, 32.0), pause_lbl, self.paused) {
            self.paused = !self.paused;
        }
        x += 98.0;

        if self.button(Rect::new(x, 10.0, 82.0, 32.0), "Replay (R)", false) {
            self.anim_t = 0.0;
            self.paused = false;
            if self.pose_kind == PoseKind::Idle {
                self.pose_kind = PoseKind::Fire;
            }
        }

        // Right side of Row 1: Facing & Zoom
        let mut rx = w - 18.0;
        for (zi, zl) in ZOOM_LEVELS.iter().enumerate().rev() {
            let bw = 46.0;
            rx -= bw;
            let active = (self.zoom - zl).abs() < 0.03 || self.zoom_idx == zi;
            if self.button(Rect::new(rx, 10.0, bw, 32.0), &format!("{zl:.1}x"), active) {
                self.zoom = *zl;
                self.zoom_idx = zi;
            }
            rx -= 5.0;
        }
        draw_text("Zoom:", rx - 44.0, 31.0, 15.0, TEXT_DIM);
        rx -= 156.0;
        let face_lbl = if self.facing_ne { "Facing: NE (F)" } else { "Facing: SW (F)" };
        if self.button(Rect::new(rx, 10.0, 106.0, 32.0), face_lbl, self.facing_ne) {
            self.facing_ne = !self.facing_ne;
        }

        // Row 2: Nation selector + Timeline scrubber
        draw_text("Nation:", 18.0, 77.0, 15.0, TEXT_DIM);
        let mut nx = 78.0;
        for (idx, (label, _, _)) in NATIONS.iter().enumerate() {
            let bw = 74.0;
            if self.button(Rect::new(nx, 56.0, bw, 30.0), label, self.nation_idx == idx) {
                self.select_nation(idx);
            }
            nx += bw + 6.0;
        }

        // Timeline scrubber & status readout
        let sx = nx + 24.0;
        let sw = (w - 18.0 - sx).max(240.0);
        let readout = format!(
            "Pose: {}   |   t = {:.2}   |   Zoom {:.2}x",
            self.pose_kind.label(),
            self.anim_t,
            self.zoom
        );
        draw_text(&readout, sx, 68.0, 15.0, TEXT_MAIN);

        let bar = Rect::new(sx, 75.0, sw, 14.0);
        draw_rectangle(bar.x, bar.y, bar.w, bar.h, Color::new(0.08, 0.07, 0.06, 1.0));
        draw_rectangle_lines(bar.x, bar.y, bar.w, bar.h, 1.0, PANEL_EDGE);
        let fill_w = bar.w * self.anim_t.clamp(0.0, 1.0);
        draw_rectangle(bar.x + 1.0, bar.y + 1.0, (fill_w - 2.0).max(0.0), bar.h - 2.0, TEXT_GOLD);
        let knob_x = bar.x + fill_w;
        draw_rectangle(knob_x - 3.0, bar.y - 2.0, 6.0, bar.h + 4.0, Color::new(0.98, 0.92, 0.78, 1.0));

        // Scrubber interaction
        let (mx, my) = mouse_position();
        let bar_hit = Rect::new(bar.x - 4.0, bar.y - 6.0, bar.w + 8.0, bar.h + 12.0);
        if is_mouse_button_pressed(MouseButton::Left) && bar_hit.contains(vec2(mx, my)) {
            self.scrubbing = true;
            if self.pose_kind == PoseKind::Idle {
                self.pose_kind = PoseKind::Fire;
            }
            self.paused = true;
        }
        if is_mouse_button_released(MouseButton::Left) {
            self.scrubbing = false;
        }
        if self.scrubbing {
            self.anim_t = ((mx - bar.x) / bar.w).clamp(0.0, 1.0);
        }

        // Bottom shortcut footer
        let foot_y = h - 28.0;
        draw_rectangle(0.0, foot_y, w, 28.0, PANEL_BG);
        draw_line(0.0, foot_y, w, foot_y, 1.0, PANEL_EDGE);
        let foot = "Shortcuts: [1] Idle   [2 / Space] Fire   [3] Hurt   [4] Die / Fallen   [L] Loop Fire   [P] Pause   [R] Replay   [F] Flip Facing   [Scroll] Zoom   [Drag Bar] Scrub";
        draw_text(foot, 18.0, foot_y + 18.0, 13.5, TEXT_DIM);
    }

    fn draw_cards(&self) {
        let w = screen_width();
        let h = screen_height();
        let margin = 18.0;
        let gap = 14.0;
        let card_w = (w - margin * 2.0 - gap * 2.0) / 3.0;
        let card_y = 114.0;
        let card_h = (h - 36.0 - card_y).max(320.0);

        let cards = [
            (
                "1) Battle Engine Artillery (draw::artillery)",
                "Active battle unit: cast-iron 12-pounder field battery",
                "with oak carriage, ammo chest, shot pyramid & 2-man crew.",
            ),
            (
                "2) Alternative Artillery Soldier #2",
                "Cast-Iron Field Battery (Gribeauval 12-Pounder): charcoal-black",
                "& dark-gray barrel, oak cheeks, ammo chest & 2-man crew.",
            ),
            (
                "3) Alternative Artillery Soldier #3",
                "Siege Howitzer & Emplacement: high-angle bronze mortar,",
                "garrison carriage, gabions, powder keg & officer + gunner.",
            ),
        ];

        let pose = self.current_pose();
        let team = if self.facing_ne { 2 } else { 1 };
        let nat_name = NATIONS[self.nation_idx].0;
        let s = self.zoom * 0.68;
        let us = s * 1.3 * 1.2;

        for (i, (title, desc1, desc2)) in cards.iter().enumerate() {
            let cx = margin + i as f32 * (card_w + gap);
            draw_rectangle(cx, card_y, card_w, card_h, CARD_BG);
            draw_rectangle(cx, card_y, card_w, 68.0, CARD_HDR);
            draw_rectangle_lines(cx, card_y, card_w, card_h, 1.2, PANEL_EDGE);
            draw_line(cx, card_y + 68.0, cx + card_w, card_y + 68.0, 1.0, PANEL_EDGE);

            draw_text(title, cx + 14.0, card_y + 24.0, 18.5, TEXT_GOLD);
            draw_text(desc1, cx + 14.0, card_y + 43.0, 13.5, TEXT_MAIN);
            draw_text(desc2, cx + 14.0, card_y + 58.0, 13.5, TEXT_DIM);

            // Stage pedestal centered horizontally, slightly below vertical midpoint for smoke room
            let stage_cx = cx + card_w * 0.5;
            let stage_cy = card_y + 68.0 + (card_h - 68.0) * 0.56;
            let iso = Iso {
                o: vec2(stage_cx, stage_cy - 1.5 * TILE_H * s),
                s,
            };
            draw::draw_field(&iso, 3, 3, 3, 3);

            // Center the 2-tile artillery footprint around tile (1, 1)
            let p_rear = iso.p(1.5, 1.0);
            let p_front = iso.p(1.5, 2.0);
            let (a, b) = if self.facing_ne {
                (p_front, p_rear)
            } else {
                (p_rear, p_front)
            };

            match i {
                0 => draw::artillery(a, b, us, team, 101, self.time, pose),
                1 => draw_gribeauval_battery(a, b, us, team, 202, self.time, pose),
                _ => draw_siege_howitzer_battery(a, b, us, team, 303, self.time, pose),
            }

            // Subtle nation/facing tag at bottom-left of card
            let tag = format!(
                "Nation: {nat_name}   |   Facing: {}",
                if self.facing_ne { "NE" } else { "SW" }
            );
            draw_text(&tag, cx + 14.0, card_y + card_h - 12.0, 13.0, TEXT_DIM);
        }
    }
}

fn window_conf() -> Conf {
    Conf {
        window_title: "War Model Showcase - Artillery".to_string(),
        window_width: 1440,
        window_height: 820,
        high_dpi: false,
        window_resizable: true,
        ..Default::default()
    }
}

#[macroquad::main(window_conf)]
async fn main() {
    let mut app = ShowcaseApp::new();
    loop {
        clear_background(BG_BACKDROP);
        let dt = get_frame_time().min(0.05);
        app.update(dt);
        app.draw_cards();
        app.draw_ui();
        next_frame().await;
    }
}
