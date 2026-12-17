//! The General (commander on foot) art. OWNED BY GENERAL AGENT. Keep the public API unchanged.
use crate::art::*;
use macroquad::prelude::*;

/// 8 isometric facings, screen-space. E = toward screen right.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Facing {
    N,
    NE,
    E,
    SE,
    S,
    SW,
    W,
    NW,
}

impl Facing {
    /// From a screen-space direction vector.
    pub fn from_dir(d: Vec2) -> Facing {
        let a = d.y.atan2(d.x); // y down
        let oct = ((a / (std::f32::consts::PI / 4.0)).round() as i32).rem_euclid(8);
        [Facing::E, Facing::SE, Facing::S, Facing::SW, Facing::W, Facing::NW, Facing::N, Facing::NE][oct as usize]
    }

    /// Unit direction: x = screen right, y = toward viewer.
    fn dir(self) -> Vec2 {
        let d = std::f32::consts::FRAC_1_SQRT_2;
        match self {
            Facing::E => vec2(1.0, 0.0),
            Facing::SE => vec2(d, d),
            Facing::S => vec2(0.0, 1.0),
            Facing::SW => vec2(-d, d),
            Facing::W => vec2(-1.0, 0.0),
            Facing::NW => vec2(-d, -d),
            Facing::N => vec2(0.0, -1.0),
            Facing::NE => vec2(d, -d),
        }
    }
}

const COAT: Color = Color::new(0.11, 0.15, 0.32, 1.0);

thread_local! {
    static COAT_OVERRIDE: std::cell::Cell<Option<[f32; 4]>> = const { std::cell::Cell::new(None) };
}

/// Set the coat colour used by the next `draw_general` calls (None = default dark blue).
pub fn set_coat(c: Option<Color>) {
    COAT_OVERRIDE.with(|o| o.set(c.map(|c| [c.r, c.g, c.b, c.a])));
}

fn coat_color() -> Color {
    COAT_OVERRIDE.with(|o| o.get()).map(|a| Color::new(a[0], a[1], a[2], a[3])).unwrap_or(COAT)
}

fn is_native_coat(c: Color) -> bool {
    (c.r - 0.52).abs() < 0.04 && (c.g - 0.38).abs() < 0.04 && (c.b - 0.24).abs() < 0.04
}

const SASH: Color = Color::new(0.62, 0.12, 0.10, 1.0);
const HAIR: Color = Color::new(0.55, 0.50, 0.46, 1.0);
const NATIVE_SKIN: Color = Color::new(0.66, 0.44, 0.31, 1.0);
const BUCKSKIN: Color = Color::new(0.52, 0.38, 0.24, 1.0);
const OCHRE_RED: Color = Color::new(0.60, 0.17, 0.12, 1.0);
const DARK_HAIR: Color = Color::new(0.12, 0.10, 0.09, 1.0);
const MOCCASIN: Color = Color::new(0.28, 0.19, 0.12, 1.0);
const WOOD_BOW: Color = Color::new(0.36, 0.24, 0.14, 1.0);

/// Drawing context: anchor and scale.
struct Pen {
    o: Vec2,
    s: f32,
}

impl Pen {
    fn p(&self, v: Vec2) -> Vec2 {
        self.o + v * self.s
    }
    fn line(&self, a: Vec2, b: Vec2, w: f32, c: Color) {
        let (a, b) = (self.p(a), self.p(b));
        draw_line(a.x, a.y, b.x, b.y, w * self.s, c);
        draw_circle(a.x, a.y, w * 0.5 * self.s, c);
        draw_circle(b.x, b.y, w * 0.5 * self.s, c);
    }
    fn quad(&self, a: Vec2, b: Vec2, c: Vec2, d: Vec2, col: Color) {
        let (a, b, c, d) = (self.p(a), self.p(b), self.p(c), self.p(d));
        draw_triangle(a, b, c, col);
        draw_triangle(a, c, d, col);
    }
    fn circle(&self, c: Vec2, r: f32, col: Color) {
        let c = self.p(c);
        draw_circle(c.x, c.y, r * self.s, col);
    }
    fn ellipse(&self, c: Vec2, w: f32, h: f32, col: Color) {
        let c = self.p(c);
        draw_ellipse(c.x, c.y, w * self.s, h * self.s, 0.0, col);
    }
}

/// Draw the General anchored at ground point (x, y) in screen px.
/// `walk_phase` advances continuously while moving (radians-ish, ~2π per stride cycle);
/// `moving` false = idle pose (subtle breathing allowed via `time`).
/// `selected` = draw a selection ring on the ground under him.
#[allow(clippy::too_many_arguments)]
pub fn draw_general(x: f32, y: f32, scale: f32, facing: Facing, walk_phase: f32, moving: bool, selected: bool, time: f32) {
    let pen = Pen { o: vec2(x, y), s: scale };
    let coat = coat_color();
    if is_native_coat(coat) {
        draw_native_general(&pen, scale, facing, walk_phase, moving, selected, time);
        return;
    }
    let d = facing.dir();
    let front = d.y; // +1 toward viewer
    let side = d.x;
    // Lateral (his right-hand side) in screen space, and forward ground vector.
    let lat = vec2(-front, side * 0.5);
    let fwd = vec2(side, front * 0.5);
    let face_vis = front.max(0.0);
    let back_vis = (-front).max(0.0);

    // Selection ring
    if selected {
        let pulse = 0.5 + 0.5 * (time * 2.5).sin();
        pen.ellipse(Vec2::ZERO, 15.0, 7.0, with_alpha(GOLD_BRAID, 0.10 + 0.06 * pulse));
        let c = pen.p(Vec2::ZERO);
        draw_ellipse_lines(c.x, c.y, 15.0 * scale, 7.0 * scale, 0.0, 1.5 * scale, with_alpha(mix(GOLD_BRAID, WHITE_WOOL, 0.4), 0.75));
        draw_ellipse_lines(c.x, c.y, (16.5 + pulse) * scale, (7.8 + pulse * 0.5) * scale, 0.0, 1.0 * scale, with_alpha(GOLD_BRAID, 0.25 * (1.0 - pulse) + 0.1));
    }
    // Cast shadow toward lower-right
    pen.ellipse(vec2(4.0, 1.5), 11.0, 4.0, CAST_SHADOW);
    pen.ellipse(vec2(2.0, 0.8), 6.5, 2.5, with_alpha(CAST_SHADOW, 0.25));

    // Animation
    let (swing, bob, breathe) = if moving {
        (walk_phase.sin(), -(walk_phase.sin().abs()) * 1.2, 0.0)
    } else {
        (0.0, 0.0, (time * 1.7).sin() * 0.35)
    };
    let hip_y = -25.0 + bob;
    let hip_w = 2.6;
    let stride = 5.5;

    // ---- Legs: (sign: +1 = his right) ----
    let leg = |sgn: f32| {
        let sw = swing * sgn;
        let hip = vec2(0.0, hip_y) + lat * hip_w * sgn;
        let foot_lift = if moving { (-(walk_phase + if sgn > 0.0 { 0.0 } else { std::f32::consts::PI }).cos()).max(0.0) * 2.0 } else { 0.0 };
        let foot = lat * hip_w * sgn + fwd * (sw * stride) + vec2(0.0, -foot_lift);
        let knee = (hip + foot) * 0.5 + fwd * (1.2 + sw.max(0.0) * 1.5) + vec2(0.0, -0.5);
        let lit = -0.1 * sgn * front.signum().max(0.0) + 0.08 * -side * sgn;
        // breeches thigh
        pen.line(hip, knee, 3.6, shade(WHITE_WOOL, lit - 0.05));
        // boot (tall, to knee, with turned-down cuff)
        pen.line(knee + vec2(0.0, 0.8), foot + vec2(0.0, -1.0), 3.3, shade(LEATHER_BLACK, 0.05));
        pen.line(knee + vec2(-0.6, 1.5), foot + vec2(-0.6, -2.0), 0.7, shade(LEATHER_BLACK, 0.35));
        pen.line(knee + vec2(0.0, 0.3), knee + vec2(0.0, 1.0), 3.8, shade(LEATHER_BLACK, 0.18));
        // foot
        pen.line(foot + vec2(0.0, -0.8), foot + fwd * 2.2 + vec2(0.0, -0.6), 2.2, LEATHER_BLACK);
    };
    // Draw the far leg first (the one further from viewer = smaller screen y offset)
    let r_depth = lat.y * hip_w + fwd.y * swing * stride;
    let l_depth = -lat.y * hip_w - fwd.y * swing * stride;
    let leg_order = if r_depth < l_depth { [1.0, -1.0] } else { [-1.0, 1.0] };

    // ---- Torso geometry ----
    let ty = hip_y; // waist base
    let sh_y = -40.5 + bob + breathe * 0.5;
    let half_w = 3.6 + 2.6 * front.abs();
    let sh_half = 4.2 + 2.6 * front.abs();
    let shoulder = |sgn: f32| vec2(0.0, sh_y) + vec2(lat.x * sh_half, lat.y * 3.0) * sgn;

    // Arms: swing counter to legs
    let arm = |sgn: f32| {
        let sw = -swing * sgn;
        let s0 = shoulder(sgn) + vec2(0.0, 1.0);
        let elbow = s0 + vec2(0.0, 7.0) + fwd * (sw * 2.5) + lat * 0.6 * sgn;
        let hand = elbow + vec2(0.0, 6.0) + fwd * (sw * 3.5 + 0.8);
        let lit = if lat.x * sgn < 0.0 { 0.15 } else { -0.25 };
        pen.line(s0, elbow, 3.2, shade(coat, lit));
        pen.line(elbow, hand + vec2(0.0, -1.2), 2.9, shade(coat, lit - 0.05));
        pen.line(hand + vec2(0.0, -1.8), hand + vec2(0.0, -1.0), 3.2, shade(WHITE_WOOL, lit * 0.6)); // cuff
        pen.circle(hand, 1.3, shade(SKIN, lit * 0.6));
    };
    let near_arm_is_right = lat.y > 0.0 || (lat.y == 0.0 && lat.x > 0.0);
    let (far_arm, near_arm) = if near_arm_is_right { (-1.0, 1.0) } else { (1.0, -1.0) };

    // Sword: on his left hip, hanging back
    let sword = || {
        let hilt = vec2(0.0, ty - 1.0) + lat * (-half_w + 0.5) + fwd * 1.2;
        let tip = hilt + vec2(0.0, 13.0) - fwd * 7.0;
        pen.line(hilt, tip, 1.6, shade(LEATHER_BLACK, 0.12));
        pen.line(tip - (tip - hilt) * 0.12, tip, 1.8, GOLD_BRAID);
        pen.line(hilt + vec2(0.0, -3.0) + fwd * 1.5, hilt, 1.1, shade(GOLD_BRAID, 0.2));
        pen.circle(hilt + vec2(0.0, -3.2) + fwd * 1.6, 0.8, shade(GOLD_BRAID, 0.4));
    };
    let sword_behind = lat.y > 0.01 || front < -0.1; // his left is away from viewer

    // ---- Coat tails behind (visible from back / side) ----
    let tails = |front_layer: bool| {
        let tail_top = ty - 1.0;
        let tail_bot = ty + 10.5 + swing.abs() * 0.3;
        let back = -fwd;
        if !front_layer {
            // tails hanging behind the legs (seen from front/side)
            let off = back * 2.0;
            pen.quad(
                vec2(-half_w * 0.8 * lat.x.abs() - 1.0, tail_top) + off,
                vec2(half_w * 0.8 * lat.x.abs() + 1.0, tail_top) + off,
                vec2(half_w * 0.5 * lat.x.abs() + 1.0, tail_bot) + back * 3.5,
                vec2(-half_w * 0.5 * lat.x.abs() - 1.0, tail_bot) + back * 3.5,
                shade(coat, -0.35),
            );
        } else if back_vis > 0.0 {
            // seen from behind: tails over the legs
            let w = half_w * 0.9;
            pen.quad(vec2(-w, tail_top), vec2(w, tail_top), vec2(w * 0.6, tail_bot), vec2(-w * 0.6, tail_bot), shade(coat, -0.05));
            pen.quad(vec2(0.0, tail_top), vec2(w, tail_top), vec2(w * 0.6, tail_bot), vec2(0.2, tail_bot), shade(coat, -0.3));
            pen.line(vec2(0.0, tail_top + 1.0), vec2(0.0, tail_bot - 0.5), 0.5, shade(coat, -0.6));
            pen.line(vec2(-w * 0.6, tail_bot - 0.3), vec2(w * 0.6, tail_bot - 0.3), 0.8, with_alpha(shade(WHITE_WOOL, -0.2), back_vis));
            for sx in [-1.2, 1.2] {
                pen.circle(vec2(sx, tail_top + 0.6), 0.55, GOLD_BRAID);
            }
        }
    };

    // ===== Draw order =====
    tails(false);
    if sword_behind {
        sword();
    }
    for s in leg_order {
        leg(s);
    }
    arm(far_arm);

    // Torso (coat)
    let tw = half_w;
    let a = vec2(-sh_half, sh_y);
    let b = vec2(sh_half, sh_y);
    let c = vec2(tw, ty + 1.0);
    let dd = vec2(-tw, ty + 1.0);
    pen.quad(a, b, c, dd, coat);
    // light from upper-left: warm left, cool right
    pen.quad(a, vec2(-sh_half * 0.35, sh_y), vec2(-tw * 0.35, ty + 1.0), dd, shade(coat, 0.14));
    pen.quad(vec2(sh_half * 0.45, sh_y), b, c, vec2(tw * 0.45, ty + 1.0), shade(coat, -0.32));

    // Front: white waistcoat, lapels, buttons
    if face_vis > 0.05 {
        let cx = side * 1.8;
        let ww = 2.2 * face_vis;
        pen.quad(vec2(cx - ww, sh_y + 1.0), vec2(cx + ww, sh_y + 1.0), vec2(cx + ww * 0.8, ty + 1.0), vec2(cx - ww * 0.8, ty + 1.0), shade(WHITE_WOOL, -0.02));
        pen.quad(vec2(cx + ww * 0.2, sh_y + 1.0), vec2(cx + ww, sh_y + 1.0), vec2(cx + ww * 0.8, ty + 1.0), vec2(cx + ww * 0.1, ty + 1.0), shade(WHITE_WOOL, -0.25));
        // lapel edges (red-faced with gold)
        for sg in [-1.0f32, 1.0] {
            pen.line(vec2(cx + sg * (ww + 0.4), sh_y + 1.0), vec2(cx + sg * (ww * 0.8 + 0.4), ty - 3.0), 0.9, with_alpha(shade(SASH, -0.1), face_vis));
            for i in 0..4 {
                let t = i as f32 / 3.0;
                pen.circle(vec2(cx + sg * (ww + 1.3 - t * 0.4), sh_y + 2.0 + t * 9.0), 0.45, shade(GOLD_BRAID, 0.25));
            }
        }
        // cravat
        pen.ellipse(vec2(cx, sh_y + 0.6), 1.6, 1.0, shade(WHITE_WOOL, 0.15));
    } else {
        // back seam and shoulder blade shading
        pen.line(vec2(side * 1.5, sh_y + 2.0), vec2(side * 1.0, ty), 0.5, shade(coat, -0.5));
    }
    // Red sash at the waist
    pen.quad(vec2(-tw - 0.2, ty - 2.5), vec2(tw + 0.2, ty - 2.5), vec2(tw + 0.2, ty), vec2(-tw - 0.2, ty), SASH);
    pen.quad(vec2(tw * 0.4, ty - 2.5), vec2(tw + 0.2, ty - 2.5), vec2(tw + 0.2, ty), vec2(tw * 0.4, ty), shade(SASH, -0.3));
    pen.line(vec2(-tw, ty - 2.2), vec2(-tw * 0.2, ty - 2.2), 0.5, shade(SASH, 0.3));
    // sash knot & tassels on his left
    let knot = vec2(0.0, ty - 1.2) + lat * (-tw + 0.3);
    pen.circle(knot, 1.1, shade(SASH, -0.05));
    pen.line(knot, knot + vec2(0.0, 5.0) - fwd * 0.6, 0.9, shade(SASH, -0.15));
    pen.line(knot + vec2(0.0, 4.6) - fwd * 0.6, knot + vec2(0.0, 5.6) - fwd * 0.6, 1.4, GOLD_BRAID);

    tails(true);
    if !sword_behind {
        sword();
    }

    // Collar (high standing)
    let neck = vec2(0.0, sh_y - 1.0);
    pen.ellipse(neck + vec2(0.0, 0.6), 2.8 + front.abs() * 0.4, 1.6, shade(coat, -0.15));
    pen.line(neck + vec2(-2.4, 0.2), neck + vec2(2.4, 0.2), 0.6, with_alpha(GOLD_BRAID, 0.9));

    // Epaulettes
    for sg in [-1.0f32, 1.0] {
        let sp = shoulder(sg) + vec2(0.0, 0.3);
        let lit = if lat.x * sg < 0.0 { 0.3 } else { -0.15 };
        pen.ellipse(sp, 2.3, 1.2, shade(GOLD_BRAID, lit));
        for i in 0..4 {
            let fx = -1.6 + i as f32 * 1.07;
            pen.line(sp + vec2(fx, 0.8), sp + vec2(fx * 1.1, 2.3), 0.45, shade(GOLD_BRAID, lit - 0.1));
        }
        pen.circle(sp + vec2(-0.5, -0.3), 0.6, shade(GOLD_BRAID, lit + 0.3));
    }

    arm(near_arm);

    // ---- Head ----
    let hc = vec2(side * 0.6, sh_y - 5.0);
    pen.line(neck, neck + vec2(0.0, -1.8), 2.0, shade(SKIN, -0.2));
    pen.ellipse(hc, 2.9, 3.4, SKIN);
    pen.ellipse(hc + vec2(-0.9, -0.8), 1.5, 1.8, shade(SKIN, 0.18));
    pen.ellipse(hc + vec2(1.4, 0.6), 1.4, 2.4, with_alpha(shade(SKIN, -0.35), 0.6));
    // hair (powdered grey, queue at back)
    if back_vis > 0.1 {
        pen.ellipse(hc + vec2(0.0, -0.3), 2.9, 3.0, HAIR);
        pen.ellipse(hc + vec2(1.0, 0.3), 1.6, 2.4, shade(HAIR, -0.3));
        pen.line(hc + vec2(0.0, 2.2), hc + vec2(0.0, 4.6), 0.8, LEATHER_BLACK);
    } else {
        let hx = -side * 1.4;
        pen.ellipse(hc + vec2(hx, -0.6), 2.0 - face_vis * 0.6, 2.4, HAIR);
    }
    if face_vis > 0.2 {
        let fc = hc + vec2(side * 1.2, 0.0);
        for sg in [-1.0f32, 1.0] {
            pen.circle(fc + vec2(sg * 1.1, -0.3), 0.32, with_alpha(shade(SKIN, -0.65), face_vis));
            pen.line(fc + vec2(sg * 1.1 - 0.5, -1.0), fc + vec2(sg * 1.1 + 0.5, -1.0), 0.3, with_alpha(shade(HAIR, -0.5), 0.6 * face_vis));
        }
        pen.line(fc + vec2(0.2, -0.1), fc + vec2(0.4, 1.0), 0.5, shade(SKIN, -0.25));
        pen.line(fc + vec2(-0.6, 1.8), fc + vec2(0.6, 1.8), 0.35, shade(SKIN, -0.4));
    } else if back_vis < 0.2 {
        // profile: nose bump
        pen.circle(hc + vec2(side * 2.9, 0.1), 0.6, SKIN);
        pen.circle(hc + vec2(side * 1.6, -0.4), 0.3, shade(SKIN, -0.6));
    }

    // ---- Bicorne, worn athwart: long axis across the shoulders ----
    let hat_c = hc + vec2(0.0, -2.8);
    let span = 3.2 + 5.0 * front.abs(); // projected width of the long axis
    let rise = 4.8;
    let hat = shade(LEATHER_BLACK, 0.06);
    // crescent: base band + peaked crown
    pen.quad(hat_c + vec2(-span, -0.3), hat_c + vec2(span, -0.3), hat_c + vec2(span * 0.7, 1.0), hat_c + vec2(-span * 0.7, 1.0), hat);
    let pk_l = hat_c + vec2(-span - 0.4, -1.6);
    let pk_r = hat_c + vec2(span + 0.4, -1.6);
    let top = hat_c + vec2(0.0, -rise);
    pen.quad(pk_l, hat_c + vec2(-span * 0.45, -rise * 0.92), top, hat_c + vec2(0.0, 0.0), hat);
    pen.quad(hat_c + vec2(0.0, 0.0), top, hat_c + vec2(span * 0.45, -rise * 0.92), pk_r, shade(hat, -0.25));
    // warm rim light on the upper-left edge
    pen.line(pk_l, hat_c + vec2(-span * 0.45, -rise * 0.92), 0.5, shade(LEATHER_BLACK, 0.45));
    pen.line(hat_c + vec2(-span * 0.45, -rise * 0.92), top, 0.5, shade(LEATHER_BLACK, 0.35));
    // gold edge lace
    pen.line(hat_c + vec2(-span * 0.9, -0.2), hat_c + vec2(span * 0.9, -0.2), 0.4, with_alpha(GOLD_BRAID, 0.7));
    // Cockade (tricolour) on the front-left of the hat, visible from front & sides
    if back_vis < 0.5 {
        let ck = hat_c + vec2(-span * 0.35 * front.signum() + side * 1.2, -2.0);
        pen.circle(ck, 1.3, shade(Color::new(0.15, 0.22, 0.50, 1.0), 0.05));
        pen.circle(ck, 0.85, WHITE_WOOL);
        pen.circle(ck, 0.45, SASH);
        pen.line(ck + vec2(0.0, -1.3), ck + vec2(0.0, -3.0), 0.5, GOLD_BRAID);
    }
}

/// Native War Chief / Scout commander in buckskin, feathered headdress, bow/quiver, and war lance.
fn draw_native_general(pen: &Pen, scale: f32, facing: Facing, walk_phase: f32, moving: bool, selected: bool, time: f32) {
    let d = facing.dir();
    let front = d.y;
    let side = d.x;
    let lat = vec2(-front, side * 0.5);
    let fwd = vec2(side, front * 0.5);
    let face_vis = front.max(0.0);
    let back_vis = (-front).max(0.0);

    if selected {
        let pulse = 0.5 + 0.5 * (time * 2.5).sin();
        pen.ellipse(Vec2::ZERO, 15.0, 7.0, with_alpha(GOLD_BRAID, 0.10 + 0.06 * pulse));
        let c = pen.p(Vec2::ZERO);
        draw_ellipse_lines(c.x, c.y, 15.0 * scale, 7.0 * scale, 0.0, 1.5 * scale, with_alpha(mix(GOLD_BRAID, WHITE_WOOL, 0.4), 0.75));
        draw_ellipse_lines(c.x, c.y, (16.5 + pulse) * scale, (7.8 + pulse * 0.5) * scale, 0.0, 1.0 * scale, with_alpha(GOLD_BRAID, 0.25 * (1.0 - pulse) + 0.1));
    }
    pen.ellipse(vec2(4.0, 1.5), 11.0, 4.0, CAST_SHADOW);
    pen.ellipse(vec2(2.0, 0.8), 6.5, 2.5, with_alpha(CAST_SHADOW, 0.25));

    let (swing, bob, breathe) = if moving {
        (walk_phase.sin(), -(walk_phase.sin().abs()) * 1.2, 0.0)
    } else {
        (0.0, 0.0, (time * 1.7).sin() * 0.35)
    };
    let hip_y = -25.0 + bob;
    let hip_w = 2.6;
    let stride = 5.5;

    // Buckskin leggings & moccasins
    let leg = |sgn: f32| {
        let sw = swing * sgn;
        let hip = vec2(0.0, hip_y) + lat * hip_w * sgn;
        let foot_lift = if moving { (-(walk_phase + if sgn > 0.0 { 0.0 } else { std::f32::consts::PI }).cos()).max(0.0) * 2.0 } else { 0.0 };
        let foot = lat * hip_w * sgn + fwd * (sw * stride) + vec2(0.0, -foot_lift);
        let knee = (hip + foot) * 0.5 + fwd * (1.2 + sw.max(0.0) * 1.5) + vec2(0.0, -0.5);
        let lit = -0.1 * sgn * front.signum().max(0.0) + 0.08 * -side * sgn;
        pen.line(hip, knee, 3.5, shade(BUCKSKIN, lit));
        pen.line(knee, foot + vec2(0.0, -1.5), 3.0, shade(BUCKSKIN, lit - 0.12));
        pen.line(hip + lat * 1.5 * sgn, foot + lat * 1.3 * sgn + vec2(0.0, -2.0), 0.6, shade(BUCKSKIN, lit + 0.22));
        pen.line(foot + vec2(0.0, -1.2), foot + fwd * 2.3 + vec2(0.0, -0.6), 2.3, MOCCASIN);
        pen.line(foot + vec2(0.0, -2.0), foot + vec2(0.0, -1.2), 2.8, shade(OCHRE_RED, -0.1));
    };
    let r_depth = lat.y * hip_w + fwd.y * swing * stride;
    let l_depth = -lat.y * hip_w - fwd.y * swing * stride;
    let leg_order = if r_depth < l_depth { [1.0, -1.0] } else { [-1.0, 1.0] };

    let ty = hip_y;
    let sh_y = -40.5 + bob + breathe * 0.5;
    let half_w = 3.5 + 2.5 * front.abs();
    let sh_half = 4.1 + 2.5 * front.abs();
    let shoulder = |sgn: f32| vec2(0.0, sh_y) + vec2(lat.x * sh_half, lat.y * 3.0) * sgn;

    let arm = |sgn: f32, holding_lance: bool| {
        let sw = if holding_lance { -swing * sgn * 0.25 } else { -swing * sgn };
        let s0 = shoulder(sgn) + vec2(0.0, 1.0);
        let elbow = s0 + vec2(0.0, 6.5) + fwd * (sw * 2.5) + lat * 0.6 * sgn;
        let hand = if holding_lance {
            elbow + vec2(0.0, 3.0) + fwd * 2.2
        } else {
            elbow + vec2(0.0, 6.0) + fwd * (sw * 3.5 + 0.8)
        };
        let lit = if lat.x * sgn < 0.0 { 0.15 } else { -0.25 };
        pen.line(s0, elbow, 3.0, shade(BUCKSKIN, lit));
        pen.line(elbow, hand + vec2(0.0, -0.8), 2.5, shade(NATIVE_SKIN, lit * 0.7));
        pen.line(elbow + vec2(0.0, -0.5), elbow + vec2(0.0, 0.5), 3.0, OCHRE_RED);
        pen.circle(hand, 1.3, shade(NATIVE_SKIN, lit * 0.6));
        if holding_lance {
            let base = hand + vec2(0.0, 15.0) - fwd * 1.5;
            let tip = hand + vec2(0.0, -24.0) + fwd * 2.5;
            pen.line(base, tip, 1.3, WOOD_BOW);
            pen.line(tip, tip + (tip - base).normalize_or_zero() * 3.5, 1.6, shade(WHITE_WOOL, -0.15));
            let wave = (time * 2.4).sin() * 1.8;
            pen.quad(
                tip + vec2(0.0, 3.0),
                tip + vec2(6.5, 4.0 + wave),
                tip + vec2(5.5, 8.5 + wave),
                tip + vec2(0.0, 7.5),
                OCHRE_RED,
            );
            pen.line(tip + vec2(0.0, 9.0), tip + vec2(-2.2, 13.0 + wave * 0.5), 0.9, WHITE_WOOL);
            pen.line(tip + vec2(0.0, 11.0), tip + vec2(2.4, 15.0 + wave * 0.5), 0.9, DARK_HAIR);
        }
    };
    let near_arm_is_right = lat.y > 0.0 || (lat.y == 0.0 && lat.x > 0.0);
    let (far_arm, near_arm) = if near_arm_is_right { (-1.0, 1.0) } else { (1.0, -1.0) };

    let draw_bow_quiver = || {
        let back = -fwd * 2.2;
        let q0 = vec2(-side * 2.8, sh_y - 1.5) + back;
        let q1 = vec2(side * 2.2, ty - 2.0) + back;
        pen.line(q0, q1, 2.2, MOCCASIN);
        for k in [-1.0f32, 0.0, 1.0] {
            let a0 = q0 + vec2(k * 1.1, -0.5);
            pen.line(a0, a0 + vec2(-side * 1.5, -3.5), 0.6, shade(WOOD_BOW, 0.1));
            pen.circle(a0 + vec2(-side * 1.5, -3.5), 0.65, if k == 0.0 { OCHRE_RED } else { WHITE_WOOL });
        }
        let b_top = vec2(side * 3.5, sh_y - 5.5) + back;
        let b_mid = vec2(0.0, (sh_y + ty) * 0.5) + back + vec2(-side * 1.5, 0.0);
        let b_bot = vec2(-side * 3.5, ty + 3.0) + back;
        pen.line(b_top, b_mid, 1.0, WOOD_BOW);
        pen.line(b_mid, b_bot, 1.0, WOOD_BOW);
    };
    let draw_tomahawk = || {
        let hilt = vec2(0.0, ty - 1.0) + lat * (-half_w + 0.4) + fwd * 1.0;
        let head = hilt + vec2(0.0, 6.5) - fwd * 2.5;
        pen.line(hilt, head, 1.1, WOOD_BOW);
        pen.quad(
            head + vec2(-0.5, -1.0),
            head + fwd * 2.4 + vec2(0.0, -1.5),
            head + fwd * 2.4 + vec2(0.0, 1.0),
            head + vec2(-0.5, 1.2),
            shade(WHITE_WOOL, -0.35),
        );
    };

    if back_vis <= 0.1 {
        draw_bow_quiver();
    }
    let weapon_behind = lat.y > 0.01 || front < -0.1;
    if weapon_behind {
        draw_tomahawk();
    }
    for s in leg_order {
        leg(s);
    }
    arm(far_arm, false);

    // Buckskin war shirt torso with fringed hem
    let tw = half_w;
    let a = vec2(-sh_half, sh_y);
    let b = vec2(sh_half, sh_y);
    let c = vec2(tw, ty + 2.5);
    let dd = vec2(-tw, ty + 2.5);
    pen.quad(a, b, c, dd, BUCKSKIN);
    pen.quad(a, vec2(-sh_half * 0.35, sh_y), vec2(-tw * 0.35, ty + 2.5), dd, shade(BUCKSKIN, 0.16));
    pen.quad(vec2(sh_half * 0.45, sh_y), b, c, vec2(tw * 0.45, ty + 2.5), shade(BUCKSKIN, -0.30));
    for i in 0..5 {
        let fx = -tw + 0.8 + i as f32 * (tw * 2.0 - 1.6) / 4.0;
        pen.line(vec2(fx, ty + 2.3), vec2(fx, ty + 4.4), 0.7, shade(BUCKSKIN, 0.1));
    }

    if face_vis > 0.05 {
        let cx = side * 1.4;
        pen.quad(vec2(cx - 2.0 * face_vis, sh_y + 1.5), vec2(cx + 2.0 * face_vis, sh_y + 1.5), vec2(cx + 1.6 * face_vis, sh_y + 8.0), vec2(cx - 1.6 * face_vis, sh_y + 8.0), shade(WHITE_WOOL, -0.08));
        pen.line(vec2(cx, sh_y + 1.8), vec2(cx, sh_y + 7.8), 0.8, OCHRE_RED);
    }
    pen.quad(vec2(-tw - 0.2, ty - 2.2), vec2(tw + 0.2, ty - 2.2), vec2(tw + 0.2, ty + 0.2), vec2(-tw - 0.2, ty + 0.2), OCHRE_RED);
    pen.line(vec2(-tw, ty - 1.0), vec2(tw, ty - 1.0), 0.6, with_alpha(WHITE_WOOL, 0.75));

    if back_vis > 0.1 {
        draw_bow_quiver();
    }
    if !weapon_behind {
        draw_tomahawk();
    }

    let neck = vec2(0.0, sh_y - 1.0);
    pen.line(vec2(-sh_half, sh_y + 0.5), vec2(sh_half, sh_y + 0.5), 1.2, OCHRE_RED);

    arm(near_arm, true);

    // Head & Feathered War Bonnet
    let hc = vec2(side * 0.6, sh_y - 5.0);
    pen.line(neck, neck + vec2(0.0, -1.8), 2.0, shade(NATIVE_SKIN, -0.2));
    pen.ellipse(hc, 2.9, 3.4, NATIVE_SKIN);
    pen.ellipse(hc + vec2(-0.9, -0.8), 1.5, 1.8, shade(NATIVE_SKIN, 0.15));
    pen.ellipse(hc + vec2(1.4, 0.6), 1.4, 2.4, with_alpha(shade(NATIVE_SKIN, -0.35), 0.6));

    if back_vis > 0.1 {
        pen.ellipse(hc + vec2(0.0, -0.2), 3.0, 3.1, DARK_HAIR);
        pen.line(hc + vec2(-1.4, 1.5), hc + vec2(-1.8, 5.5), 1.0, DARK_HAIR);
        pen.line(hc + vec2(1.4, 1.5), hc + vec2(1.8, 5.5), 1.0, DARK_HAIR);
    } else {
        let hx = -side * 1.3;
        pen.ellipse(hc + vec2(hx, -0.5), 2.0 - face_vis * 0.5, 2.5, DARK_HAIR);
        pen.line(hc + vec2(hx * 1.1, 1.5), hc + vec2(hx * 1.2, 5.2), 0.9, DARK_HAIR);
    }
    if face_vis > 0.2 {
        let fc = hc + vec2(side * 1.2, 0.0);
        for sg in [-1.0f32, 1.0] {
            pen.circle(fc + vec2(sg * 1.1, -0.3), 0.32, with_alpha(DARK_HAIR, face_vis));
            pen.line(fc + vec2(sg * 1.0, 0.6), fc + vec2(sg * 1.8, 0.8), 0.45, with_alpha(OCHRE_RED, 0.85 * face_vis));
        }
        pen.line(fc + vec2(0.2, -0.1), fc + vec2(0.4, 1.0), 0.5, shade(NATIVE_SKIN, -0.25));
    } else if back_vis < 0.2 {
        pen.circle(hc + vec2(side * 2.9, 0.1), 0.6, NATIVE_SKIN);
        pen.circle(hc + vec2(side * 1.6, -0.4), 0.3, shade(NATIVE_SKIN, -0.6));
        pen.line(hc + vec2(side * 1.2, 0.7), hc + vec2(side * 2.2, 0.9), 0.45, OCHRE_RED);
    }

    let band_y = hc.y - 2.0;
    pen.quad(vec2(hc.x - 3.1, band_y - 0.8), vec2(hc.x + 3.1, band_y - 0.8), vec2(hc.x + 3.0, band_y + 0.7), vec2(hc.x - 3.0, band_y + 0.7), OCHRE_RED);
    pen.line(vec2(hc.x - 2.8, band_y), vec2(hc.x + 2.8, band_y), 0.5, GOLD_BRAID);
    let back_dir = -side * 0.6;
    for i in 0..6 {
        let f = (i as f32 / 5.0) - 0.5;
        let ang = f * 1.25 - back_dir * 0.25;
        let base = vec2(hc.x + f * 3.8, band_y - 0.6);
        let tip = base + vec2(ang.sin() * 5.8 + back_dir * 1.2, -ang.cos() * 6.2);
        pen.line(base, tip, 1.2, WHITE_WOOL);
        pen.line(base + (tip - base) * 0.65, tip, 1.2, DARK_HAIR);
        pen.circle(base, 0.7, OCHRE_RED);
    }
}

/// Screen-space hit box (relative to anchor, unscaled) used for click selection.
pub fn hit_test(anchor: Vec2, scale: f32, p: Vec2) -> bool {
    let r = Rect::new(anchor.x - 11.0 * scale, anchor.y - 54.0 * scale, 22.0 * scale, 57.0 * scale);
    r.contains(p)
}
