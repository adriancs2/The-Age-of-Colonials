//! Painterly battle-field and unit art (procedural, macroquad primitives, lit from upper-left).
use crate::art::*;
use macroquad::prelude::*;

pub const BRITISH_RED: Color = Color::new(0.52, 0.13, 0.11, 1.0);
const BRASS: Color = Color::new(0.62, 0.48, 0.24, 1.0);
const WOOD: Color = Color::new(0.36, 0.25, 0.15, 1.0);
const IRON: Color = Color::new(0.22, 0.22, 0.23, 1.0);

const NATIVE_SKIN: Color = Color::new(0.66, 0.44, 0.31, 1.0);
const BUCKSKIN: Color = Color::new(0.52, 0.38, 0.24, 1.0);
const OCHRE_RED: Color = Color::new(0.60, 0.17, 0.12, 1.0);
const DARK_HAIR: Color = Color::new(0.12, 0.10, 0.09, 1.0);
const MOCCASIN: Color = Color::new(0.28, 0.19, 0.12, 1.0);
const SPAIN_COAT: Color = Color::new(0.80, 0.77, 0.68, 1.0);
const PORTUGAL_COAT: Color = Color::new(0.11, 0.14, 0.30, 1.0);
const DUTCH_COAT: Color = Color::new(0.22, 0.25, 0.32, 1.0);
const DUTCH_ORANGE: Color = Color::new(0.76, 0.42, 0.13, 1.0);
/// Danish-Norwegian infantry red, warmer/brighter than Britain's so the two don't read the same.
const DENMARK_COAT: Color = Color::new(0.62, 0.17, 0.09, 1.0);
/// Carolean blue, matching the Swedish army's historic coat and its flag's field.
const SWEDEN_COAT: Color = Color::new(0.10, 0.22, 0.50, 1.0);
/// Prussian infantry blue, drilled and cold next to Sweden's warmer navy.
const PRUSSIA_COAT: Color = Color::new(0.16, 0.20, 0.34, 1.0);
/// Imperial Russian infantry green.
const RUSSIA_COAT: Color = Color::new(0.14, 0.30, 0.16, 1.0);

/// Team cross-belt colors: a fixed red/blue marker on every soldier so the two sides stay easy
/// to tell apart at a glance, independent of whichever nation uniforms are in play.
const TEAM1_FLAG: Color = Color::new(0.80, 0.14, 0.11, 1.0);
const TEAM2_FLAG: Color = Color::new(0.14, 0.38, 0.80, 1.0);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Nation {
    Spain,
    Portugal,
    Britain,
    France,
    Dutch,
    DenmarkNorway,
    Sweden,
    Prussia,
    Russia,
    Natives,
}

impl Nation {
    pub fn from_key(s: &str) -> Option<Nation> {
        match s.trim().to_ascii_lowercase().as_str() {
            "spain" | "spanish" => Some(Nation::Spain),
            "portugal" | "portuguese" => Some(Nation::Portugal),
            "britain" | "great britain" | "british" | "england" => Some(Nation::Britain),
            "france" | "french" => Some(Nation::France),
            "dutch" | "dutch republic" | "netherlands" => Some(Nation::Dutch),
            "denmark-norway" | "denmark_norway" | "denmark" | "norway" | "danish" | "norwegian" | "danish-norwegian" => Some(Nation::DenmarkNorway),
            "sweden" | "swedish" => Some(Nation::Sweden),
            "prussia" | "prussian" => Some(Nation::Prussia),
            "russia" | "russian" => Some(Nation::Russia),
            "natives" | "native" => Some(Nation::Natives),
            _ => None,
        }
    }

    pub fn coat(self) -> Color {
        match self {
            Nation::Spain => SPAIN_COAT,
            Nation::Portugal => PORTUGAL_COAT,
            Nation::Britain => BRITISH_RED,
            Nation::France => FRENCH_BLUE,
            Nation::Dutch => DUTCH_COAT,
            Nation::DenmarkNorway => DENMARK_COAT,
            Nation::Sweden => SWEDEN_COAT,
            Nation::Prussia => PRUSSIA_COAT,
            Nation::Russia => RUSSIA_COAT,
            Nation::Natives => BUCKSKIN,
        }
    }
}

/// Team marker color for the cross-belt on every soldier: team 1 = red, team 2 = blue.
fn team_flag(team: u8) -> Color {
    if team <= 1 {
        TEAM1_FLAG
    } else {
        TEAM2_FLAG
    }
}

thread_local! {
    static TEAM_NATIONS: std::cell::Cell<[Option<Nation>; 2]> = const { std::cell::Cell::new([None, None]) };
}

pub fn set_team_nations(n: [Option<Nation>; 2]) {
    TEAM_NATIONS.with(|c| c.set(n));
}

pub fn team_nation(team: u8) -> Nation {
    TEAM_NATIONS.with(|c| {
        let arr = c.get();
        let idx = if team <= 1 { 0 } else { 1 };
        arr[idx].unwrap_or(if team <= 1 { Nation::France } else { Nation::Britain })
    })
}

pub fn team_coat(team: u8) -> Color {
    team_nation(team).coat()
}

/// Isometric projection of the battle grid. Grid corner coords (fx, fy) -> screen.
#[derive(Clone, Copy)]
pub struct Iso {
    pub o: Vec2,
    pub s: f32,
}

impl Iso {
    pub fn p(&self, fx: f32, fy: f32) -> Vec2 {
        vec2(self.o.x + (fx - fy) * TILE_W * self.s * 0.5, self.o.y + (fx + fy) * TILE_H * self.s * 0.5)
    }
    pub fn center(&self, x: i32, y: i32) -> Vec2 {
        self.p(x as f32 + 0.5, y as f32 + 0.5)
    }
    pub fn to_grid(&self, sp: Vec2) -> (f32, f32) {
        let a = (sp.x - self.o.x) / (TILE_W * self.s * 0.5);
        let b = (sp.y - self.o.y) / (TILE_H * self.s * 0.5);
        ((a + b) * 0.5, (b - a) * 0.5)
    }
}

fn quad(a: Vec2, b: Vec2, c: Vec2, d: Vec2, col: Color) {
    draw_triangle(a, b, c, col);
    draw_triangle(a, c, d, col);
}

pub fn diamond(iso: &Iso, x: i32, y: i32, inset: f32, col: Color) {
    let (fx, fy) = (x as f32, y as f32);
    let (i, j) = (inset, 1.0 - inset);
    quad(iso.p(fx + i, fy + i), iso.p(fx + j, fy + i), iso.p(fx + j, fy + j), iso.p(fx + i, fy + j), col);
}

pub fn diamond_outline(iso: &Iso, x: i32, y: i32, inset: f32, th: f32, col: Color) {
    let (fx, fy) = (x as f32, y as f32);
    let (i, j) = (inset, 1.0 - inset);
    let pts = [iso.p(fx + i, fy + i), iso.p(fx + j, fy + i), iso.p(fx + j, fy + j), iso.p(fx + i, fy + j)];
    for k in 0..4 {
        draw_line(pts[k].x, pts[k].y, pts[(k + 1) % 4].x, pts[(k + 1) % 4].y, th, col);
    }
}

pub fn draw_field(iso: &Iso, cols: i32, rows: i32, bw: i32, bh: i32) {
    let s = iso.s;
    let (c, r) = (cols as f32, rows as f32);
    // earthen slab sides (front faces): left face lit, right face in shade
    let depth = vec2(0.0, 14.0 * s);
    let (l, b, rt) = (iso.p(0.0, r), iso.p(c, r), iso.p(c, 0.0));
    quad(l, b, b + depth, l + depth, mix(MUD, HIGHLIGHT_TINT, 0.12));
    quad(b, rt, rt + depth, b + depth, mix(MUD, SHADOW_TINT, 0.35));
    // ground shadow under the slab
    draw_triangle(b + depth, rt + depth, rt + depth + vec2(10.0 * s, 8.0 * s), CAST_SHADOW);
    for y in 0..rows {
        for x in 0..cols {
            let seed = hash2(x as u32, y as u32);
            let block = ((x / bw.max(1)) + (y / bh.max(1))) % 2;
            let mut base = if block == 0 { GRASS } else { mix(GRASS, HILL_GRASS, 0.45) };
            // gentle light gradient: upper-left of field brighter
            let t = (x as f32 / c + y as f32 / r) * 0.5;
            base = mix(mix(base, HIGHLIGHT_TINT, 0.08), SHADOW_TINT, t * 0.18);
            diamond(iso, x, y, 0.0, jitter(base, seed, 1, 0.025));
            // grass tufts & mottling
            for k in 0..5 {
                let fx = x as f32 + 0.15 + 0.7 * rand01(seed, 10 + k);
                let fy = y as f32 + 0.15 + 0.7 * rand01(seed, 20 + k);
                let p = iso.p(fx, fy);
                let tc = if k % 2 == 0 { shade(base, -0.12) } else { shade(base, 0.18) };
                draw_line(p.x, p.y, p.x - 1.0 * s, p.y - 4.0 * s, 1.2 * s.max(0.7), with_alpha(tc, 0.7));
                draw_line(p.x, p.y, p.x + 1.5 * s, p.y - 3.5 * s, 1.0 * s.max(0.7), with_alpha(tc, 0.6));
            }
            if rand01(seed, 3) < 0.25 {
                let p = iso.center(x, y) + vec2((rand01(seed, 4) - 0.5) * 20.0 * s, (rand01(seed, 5) - 0.5) * 8.0 * s);
                draw_ellipse(p.x, p.y, 9.0 * s, 3.5 * s, 0.0, with_alpha(mix(base, MUD, 0.35), 0.35));
            }
        }
    }
    // fine square lines
    let thin = with_alpha(shade(GRASS, 0.3), 0.18);
    for x in 0..=cols {
        let (a, b) = (iso.p(x as f32, 0.0), iso.p(x as f32, r));
        draw_line(a.x, a.y, b.x, b.y, 1.0, thin);
    }
    for y in 0..=rows {
        let (a, b) = (iso.p(0.0, y as f32), iso.p(c, y as f32));
        draw_line(a.x, a.y, b.x, b.y, 1.0, thin);
    }
    // block borders: darker tone, a hint of a trodden path with a lit edge
    let dark = with_alpha(mix(MUD, SHADOW_TINT, 0.3), 0.55);
    let lit = with_alpha(mix(GRASS, HIGHLIGHT_TINT, 0.35), 0.35);
    for x in (0..=cols).step_by(bw.max(1) as usize) {
        let (a, b) = (iso.p(x as f32, 0.0), iso.p(x as f32, r));
        draw_line(a.x, a.y, b.x, b.y, 2.2 * s.max(0.8), dark);
        draw_line(a.x - 1.5, a.y, b.x - 1.5, b.y, 1.0, lit);
    }
    for y in (0..=rows).step_by(bh.max(1) as usize) {
        let (a, b) = (iso.p(0.0, y as f32), iso.p(c, y as f32));
        draw_line(a.x, a.y, b.x, b.y, 2.2 * s.max(0.8), dark);
        draw_line(a.x, a.y - 1.5, b.x, b.y - 1.5, 1.0, lit);
    }
}

/// What a unit is doing right now; the f32 is animation progress 0..1.
#[derive(Clone, Copy, PartialEq)]
pub enum Pose {
    Idle,
    Fire(f32),
    #[allow(dead_code)] // wired in Wave 2 (main.rs)
    Melee(f32),
    Hurt(f32),
    Die(f32),
}

/// Colour filter for a pose: red flash when hurt, fade-out at the end of a death.
#[derive(Clone, Copy)]
struct Fx {
    red: f32,
    alpha: f32,
}

impl Fx {
    fn of(pose: Pose) -> Fx {
        match pose {
            Pose::Hurt(t) => Fx { red: 0.55 * (1.0 - t), alpha: 1.0 },
            Pose::Die(t) => Fx { red: 0.0, alpha: if t > 0.7 { (1.0 - (t - 0.7) / 0.3).max(0.0) } else { 1.0 } },
            _ => Fx { red: 0.0, alpha: 1.0 },
        }
    }
    fn c(&self, c: Color) -> Color {
        let c = if self.red > 0.0 { mix(c, Color::new(0.85, 0.12, 0.08, c.a), self.red) } else { c };
        Color::new(c.r, c.g, c.b, c.a * self.alpha)
    }
}

/// Screen direction a unit of this team faces (toward the enemy side of the field).
pub fn facing(team: u8) -> Vec2 {
    let d = vec2(-0.894, 0.447);
    if team == 1 {
        d
    } else {
        -d
    }
}

/// Muzzle flash, sparks, burning powder and a drifting smoke cloud. `t` = 0..1.
pub fn muzzle_fx(at: Vec2, dir: Vec2, s: f32, t: f32, big: bool, seed: u32) {
    let m = if big { 2.2 } else { 1.0 };
    // smoke first (behind the flash): dark powder smoke that greys and thins as it drifts up
    let n = if big { 9 } else { 5 };
    for i in 0..n {
        let fi = i as f32;
        let jx = (rand01(seed, i as u32) - 0.5) * 6.0 * s * m;
        let jy = (rand01(seed, i as u32 + 40) - 0.5) * 3.0 * s * m;
        let c = at + dir * (fi * 2.6 * s * m * (0.6 + t)) + vec2(jx, jy - t * (8.0 + fi * 1.5) * s * m);
        let r = (2.2 + fi * 0.5 + t * 7.0) * s * m * 0.7;
        let g = 0.16 + 0.42 * t;
        let a = (0.85 * (1.0 - t)).max(0.0) * if t < 0.06 { t / 0.06 } else { 1.0 };
        draw_circle(c.x, c.y, r, Color::new(g, g, g * 1.02, a));
    }
    // flash + cone
    if t < 0.2 {
        let k = 1.0 - t / 0.2;
        let side = vec2(-dir.y, dir.x);
        let tip = at + dir * 10.0 * s * m * (0.7 + 0.5 * k);
        draw_triangle(at + side * 3.0 * s * m * k, at - side * 3.0 * s * m * k, tip, Color::new(1.0, 0.62, 0.18, 0.9 * k));
        draw_circle(at.x, at.y, 4.0 * s * m * (0.6 + 0.6 * k), Color::new(1.0, 0.78, 0.35, 0.95 * k));
        draw_circle(at.x, at.y, 2.0 * s * m * k, Color::new(1.0, 0.97, 0.85, k));
    }
    // sparks
    if t < 0.35 {
        let k = 1.0 - t / 0.35;
        for i in 0..(if big { 8 } else { 4 }) {
            let a = (rand01(seed, i + 90) - 0.5) * 1.2;
            let d = vec2(dir.x * a.cos() - dir.y * a.sin(), dir.x * a.sin() + dir.y * a.cos());
            let p = at + d * (4.0 + 22.0 * t + rand01(seed, i + 70) * 6.0) * s * m;
            draw_circle(p.x, p.y + t * 6.0 * s, 0.9 * s.max(0.6), Color::new(1.0, 0.8, 0.3, k));
        }
    }
}

/// Crisp sweeping steel slash arc and glint for close-quarters saber/bayonet strikes. `t` = 0..1.
pub fn slash_fx(at: Vec2, dir: Vec2, s: f32, t: f32) {
    let dir = dir.normalize_or_zero();
    if dir == Vec2::ZERO || t >= 0.95 {
        return;
    }
    let sweep = ((t - 0.04) / 0.42).clamp(0.0, 1.0);
    let fade = if t < 0.30 { 1.0 } else { (1.0 - (t - 0.30) / 0.65).max(0.0) };
    if sweep <= 0.0 || fade <= 0.0 {
        return;
    }
    let base = dir.y.atan2(dir.x);
    let a0 = base - 1.10;
    let a1 = a0 + 2.15 * sweep;
    let center = at - dir * 2.0 * s;
    let r = 11.5 * s;
    let steps = 7usize;
    let steel = Color::new(0.92, 0.96, 1.0, 0.88 * fade);
    let glint = Color::new(1.0, 0.88, 0.52, 0.65 * fade);
    for i in 0..steps {
        let f0 = i as f32 / steps as f32;
        let f1 = (i + 1) as f32 / steps as f32;
        let ang0 = a0 + (a1 - a0) * f0;
        let ang1 = a0 + (a1 - a0) * f1;
        let p0 = center + vec2(ang0.cos(), ang0.sin()) * r;
        let p1 = center + vec2(ang1.cos(), ang1.sin()) * r;
        let w = (1.2 + 1.6 * f1) * s.max(0.65);
        draw_line(p0.x, p0.y, p1.x, p1.y, w, steel);
        if i + 2 >= steps {
            draw_line(p0.x, p0.y, p1.x, p1.y, w * 0.55, glint);
        }
    }
    if (0.12..0.52).contains(&t) {
        let k = 1.0 - (t - 0.12) / 0.40;
        let tip = center + vec2(a1.cos(), a1.sin()) * r;
        draw_circle(tip.x, tip.y, 2.0 * s * k, Color::new(1.0, 0.96, 0.78, 0.9 * k));
    }
}

fn rand01(seed: u32, i: u32) -> f32 {
    crate::art::rand01(seed.wrapping_mul(2654435761).wrapping_add(i.wrapping_mul(97)), i)
}

fn nation_plume(n: Nation) -> Color {
    match n {
        Nation::Spain => BRITISH_RED,
        Nation::Portugal => GOLD_BRAID,
        Nation::Britain => WHITE_WOOL,
        Nation::France => BRITISH_RED,
        Nation::Dutch => DUTCH_ORANGE,
        Nation::DenmarkNorway => WHITE_WOOL,
        Nation::Sweden => GOLD_BRAID,
        Nation::Prussia => WHITE_WOOL,
        Nation::Russia => GOLD_BRAID,
        Nation::Natives => WHITE_WOOL,
    }
}

/// A soldier lying / falling: a line figure rotated about the feet (`fall` 0 = upright, 1 = flat).
fn fallen_figure(p: Vec2, h: f32, s: f32, team: u8, side: f32, fall: f32, fx: Fx, musket: bool) {
    let nat = team_nation(team);
    let a = fall.min(1.0) * 1.45;
    let u = vec2(a.sin() * side, -a.cos());
    let coat = team_coat(team);
    let hip = p + u * 0.46 * h;
    let neck = p + u * 0.80 * h;
    let head = p + u * 0.88 * h;
    draw_ellipse(p.x + u.x * 0.4 * h, p.y + 1.0 * s, (6.0 + 10.0 * fall) * s, 2.4 * s, 0.0, fx.c(CAST_SHADOW));
    if nat == Nation::Natives {
        draw_line(p.x, p.y, hip.x, hip.y, 0.17 * h, fx.c(shade(BUCKSKIN, -0.05)));
        draw_line(hip.x, hip.y, neck.x, neck.y, 0.27 * h, fx.c(mix(BUCKSKIN, SHADOW_TINT, 0.12)));
        draw_line(hip.x, hip.y, neck.x, neck.y, 0.08 * h, fx.c(with_alpha(OCHRE_RED, 0.7)));
        draw_circle(head.x, head.y, 0.062 * h, fx.c(NATIVE_SKIN));
        let band = p + u * 0.94 * h;
        draw_circle(band.x, band.y, 0.055 * h, fx.c(DARK_HAIR));
        draw_line(band.x, band.y, band.x + side * 0.14 * h, band.y - 0.10 * h, 1.3 * s.max(0.7), fx.c(WHITE_WOOL));
    } else {
        draw_line(p.x, p.y, hip.x, hip.y, 0.17 * h, fx.c(WHITE_WOOL));
        draw_line(hip.x, hip.y, neck.x, neck.y, 0.28 * h, fx.c(mix(coat, SHADOW_TINT, 0.15)));
        draw_line(hip.x, hip.y, neck.x, neck.y, 0.10 * h, fx.c(with_alpha(team_flag(team), 0.6)));
        draw_circle(head.x, head.y, 0.062 * h, fx.c(SKIN));
        let hat = p + u * 0.98 * h + vec2(side * fall * 3.0 * s, 0.0);
        draw_circle(hat.x, hat.y, 0.07 * h, fx.c(LEATHER_BLACK));
    }
    if musket {
        // dropped musket lying beside him
        let m0 = p + vec2(-side * 4.0 * s, 1.0 * s);
        let m1 = m0 + vec2(side * 0.9 * h * fall.max(0.3), -0.2 * h * (1.0 - fall));
        draw_line(m0.x, m0.y, m1.x, m1.y, 1.4 * s.max(0.7), fx.c(WOOD));
    }
}

/// Native foot warrior in buckskin tunic & leggings, headband with feathers, and trade musket/carbine.
fn native_soldier(p: Vec2, s: f32, team: u8, musket: bool, seed: u32, time: f32, pose: Pose) {
    let h = 30.0 * s;
    let fwd = facing(team);
    let dir = if team == 1 { 1.0 } else { -1.0 };
    let fx = Fx::of(pose);
    let off = match pose {
        Pose::Fire(t) if t < 0.3 => -fwd * 2.0 * s * (1.0 - t / 0.3) * (t / 0.05).min(1.0),
        Pose::Melee(t) => fwd * 4.0 * s * (std::f32::consts::PI * t).sin(),
        Pose::Hurt(t) => -fwd * 4.0 * s * (std::f32::consts::PI * t).sin() + vec2((t * 50.0).sin() * 1.2 * s * (1.0 - t), 0.0),
        _ => Vec2::ZERO,
    };
    let lean = match pose {
        Pose::Hurt(t) => -fwd.x * 4.0 * s * (std::f32::consts::PI * t).sin(),
        _ => 0.0,
    };
    let p = p + off;
    let buck = jitter(BUCKSKIN, seed, 1, 0.03);
    let breath = (time * 1.3 + seed as f32 * 0.37).sin() * 0.15 * s;
    draw_ellipse(p.x + 4.0 * s, p.y, 7.0 * s, 2.4 * s, 0.0, fx.c(CAST_SHADOW));
    // Buckskin leggings & moccasins
    let lw = 0.082 * h;
    draw_rectangle(p.x - lw - 0.3, p.y - 0.46 * h, lw, 0.46 * h, fx.c(shade(buck, 0.05)));
    draw_rectangle(p.x + 0.3, p.y - 0.46 * h, lw, 0.46 * h, fx.c(mix(buck, SHADOW_TINT, 0.30)));
    draw_rectangle(p.x - lw - 0.5, p.y - 0.08 * h, lw * 2.0 + 1.0, 0.08 * h, fx.c(MOCCASIN));
    // Buckskin fringed tunic
    let px = p.x + lean;
    let ty = p.y - 0.80 * h + breath;
    let cw = 0.14 * h;
    draw_rectangle(px - cw, ty, cw, 0.36 * h, fx.c(mix(buck, HIGHLIGHT_TINT, 0.12)));
    draw_rectangle(px, ty, cw, 0.36 * h, fx.c(mix(buck, SHADOW_TINT, 0.32)));
    draw_triangle(
        vec2(px - cw, ty + 0.34 * h),
        vec2(px + cw, ty + 0.34 * h),
        vec2(px + dir * 0.8 * cw, ty + 0.50 * h),
        fx.c(mix(buck, SHADOW_TINT, 0.18)),
    );
    // Red ochre sash & powder horn strap
    draw_rectangle(px - cw, ty + 0.30 * h, cw * 2.0, 0.06 * h, fx.c(OCHRE_RED));
    draw_line(px - cw, ty + 0.03 * h, px + cw, ty + 0.30 * h, 1.1 * s.max(0.6), fx.c(MOCCASIN));
    draw_line(px + cw * 0.7, ty + 0.02 * h, px - cw * 0.7, ty + 0.28 * h, 0.9 * s.max(0.5), fx.c(with_alpha(WHITE_WOOL, 0.7)));
    // Head, dark hair, headband & feathers
    let hy = p.y - 0.87 * h + breath;
    draw_circle(px, hy, 0.062 * h, fx.c(NATIVE_SKIN));
    draw_circle(px + 0.02 * h, hy + 0.01 * h, 0.04 * h, fx.c(with_alpha(SHADOW_TINT, 0.25)));
    // Hair & headband
    draw_circle(px - dir * 0.025 * h, hy - 0.02 * h, 0.056 * h, fx.c(DARK_HAIR));
    draw_rectangle(px - 0.066 * h, hy - 0.075 * h, 0.132 * h, 0.038 * h, fx.c(OCHRE_RED));
    // Two angled feathers (varied subtly by seed)
    let tilt = (rand01(seed, 5) - 0.5) * 0.03 * h;
    draw_line(px - dir * 0.02 * h, hy - 0.06 * h, px - dir * 0.08 * h + tilt, hy - 0.22 * h, 1.3 * s.max(0.7), fx.c(WHITE_WOOL));
    draw_line(px - dir * 0.06 * h + tilt * 0.7, hy - 0.17 * h, px - dir * 0.08 * h + tilt, hy - 0.22 * h, 1.3 * s.max(0.7), fx.c(DARK_HAIR));
    draw_line(px + 0.01 * h, hy - 0.06 * h, px - dir * 0.02 * h, hy - 0.19 * h, 1.1 * s.max(0.6), fx.c(OCHRE_RED));
    if !musket {
        return;
    }
    match pose {
        Pose::Fire(t) => {
            let stock = vec2(px - fwd.x * 0.05 * h, p.y - 0.70 * h + breath);
            let tip = stock + fwd * 0.92 * h;
            draw_line(stock.x, stock.y, tip.x, tip.y, 1.6 * s.max(0.7), fx.c(WOOD));
            draw_line(stock.x + fwd.x * 0.58 * h, stock.y + fwd.y * 0.58 * h, tip.x, tip.y, 1.0 * s.max(0.6), fx.c(mix(IRON, WHITE_WOOL, 0.35)));
            if t < 0.1 {
                let lock = stock + fwd * 0.18 * h;
                draw_circle(lock.x, lock.y - 1.0 * s, 2.5 * s * (1.0 - t / 0.1), Color::new(1.0, 0.85, 0.4, 0.9));
            }
            muzzle_fx(tip, fwd, s, t, false, seed);
        }
        Pose::Melee(t) => {
            let lunge = (std::f32::consts::PI * t).sin();
            let stock = vec2(px - fwd.x * 0.08 * h, p.y - 0.66 * h + breath) + fwd * (0.18 * h * lunge);
            let tip = stock + fwd * 0.94 * h;
            let blade = tip + fwd * 0.16 * h;
            draw_line(stock.x, stock.y, tip.x, tip.y, 1.5 * s.max(0.7), fx.c(WOOD));
            draw_line(tip.x, tip.y, blade.x, blade.y, 1.1 * s.max(0.65), fx.c(mix(IRON, WHITE_WOOL, 0.65)));
            slash_fx(blade, fwd, s * 0.75, t);
        }
        _ => {
            // Trade carbine / musket held diagonally across the body
            let b = vec2(px - dir * 0.18 * h, p.y - 0.42 * h);
            let t = vec2(px + dir * 0.16 * h, p.y - 1.08 * h);
            let m = b + (t - b) * 0.55;
            draw_line(b.x, b.y, t.x, t.y, 1.4 * s.max(0.7), fx.c(WOOD));
            draw_line(m.x, m.y, t.x, t.y, 1.0 * s.max(0.6), fx.c(mix(IRON, WHITE_WOOL, 0.45)));
        }
    }
}

/// Foot soldier anchored at ground point, facing the enemy of `team`.
pub fn soldier(p: Vec2, s: f32, team: u8, musket: bool, seed: u32, time: f32, pose: Pose) {
    let nat = team_nation(team);
    let h = 30.0 * s;
    let fwd = facing(team);
    let dir = if team == 1 { 1.0 } else { -1.0 };
    let fx = Fx::of(pose);
    if let Pose::Die(t) = pose {
        // stagger for a moment, then topple backwards
        let fall = ((t - 0.08) / 0.4).clamp(0.0, 1.0);
        let fall = fall * fall * (3.0 - 2.0 * fall);
        fallen_figure(p, h, s, team, -fwd.x.signum(), fall, fx, musket);
        return;
    }
    if nat == Nation::Natives {
        native_soldier(p, s, team, musket, seed, time, pose);
        return;
    }
    // body offset: recoil when firing, knock-back when hit
    let off = match pose {
        Pose::Fire(t) if t < 0.3 => -fwd * 2.0 * s * (1.0 - t / 0.3) * (t / 0.05).min(1.0),
        Pose::Melee(t) => fwd * 4.0 * s * (std::f32::consts::PI * t).sin(),
        Pose::Hurt(t) => -fwd * 4.0 * s * (std::f32::consts::PI * t).sin() + vec2((t * 50.0).sin() * 1.2 * s * (1.0 - t), 0.0),
        _ => Vec2::ZERO,
    };
    let lean = match pose {
        Pose::Hurt(t) => -fwd.x * 4.0 * s * (std::f32::consts::PI * t).sin(),
        _ => 0.0,
    };
    let p = p + off;
    let coat = jitter(team_coat(team), seed, 1, 0.02);
    let belt = team_flag(team);
    let breath = (time * 1.3 + seed as f32 * 0.37).sin() * 0.15 * s;
    draw_ellipse(p.x + 4.0 * s, p.y, 7.0 * s, 2.4 * s, 0.0, fx.c(CAST_SHADOW));
    let lw = 0.085 * h;
    draw_rectangle(p.x - lw - 0.3, p.y - 0.46 * h, lw, 0.46 * h, fx.c(WHITE_WOOL));
    draw_rectangle(p.x + 0.3, p.y - 0.46 * h, lw, 0.46 * h, fx.c(mix(WHITE_WOOL, SHADOW_TINT, 0.3)));
    draw_rectangle(p.x - lw - 0.3, p.y - 0.14 * h, lw * 2.0 + 0.6, 0.14 * h, fx.c(LEATHER_BLACK));
    let px = p.x + lean;
    let ty = p.y - 0.80 * h + breath;
    let cw = 0.14 * h;
    draw_rectangle(px - cw, ty, cw, 0.36 * h, fx.c(mix(coat, HIGHLIGHT_TINT, 0.10)));
    draw_rectangle(px, ty, cw, 0.36 * h, fx.c(mix(coat, SHADOW_TINT, 0.35)));
    draw_triangle(vec2(px - cw, ty + 0.34 * h), vec2(px + cw, ty + 0.34 * h), vec2(px + dir * 0.9 * cw, ty + 0.52 * h), fx.c(mix(coat, SHADOW_TINT, 0.2)));
    // dark outline first so the team cross-belt stays visible against any coat color
    draw_line(px - cw, ty + 0.02 * h, px + cw, ty + 0.30 * h, 1.7 * s.max(0.9), fx.c(with_alpha(LEATHER_BLACK, 0.6)));
    draw_line(px + cw, ty + 0.02 * h, px - cw, ty + 0.30 * h, 1.7 * s.max(0.9), fx.c(with_alpha(LEATHER_BLACK, 0.5)));
    draw_line(px - cw, ty + 0.02 * h, px + cw, ty + 0.30 * h, 1.0 * s.max(0.6), fx.c(with_alpha(belt, 0.95)));
    draw_line(px + cw, ty + 0.02 * h, px - cw, ty + 0.30 * h, 1.0 * s.max(0.6), fx.c(with_alpha(belt, 0.85)));
    let hy = p.y - 0.87 * h + breath;
    draw_circle(px, hy, 0.062 * h, fx.c(SKIN));
    draw_circle(px + 0.02 * h, hy + 0.01 * h, 0.04 * h, fx.c(with_alpha(SHADOW_TINT, 0.25)));
    draw_rectangle(px - 0.07 * h, hy - 0.16 * h, 0.14 * h, 0.11 * h, fx.c(LEATHER_BLACK));
    draw_rectangle(px - 0.075 * h, hy - 0.06 * h, 0.15 * h, 0.02 * h, fx.c(shade(LEATHER_BLACK, 0.3)));
    let plume = nation_plume(nat);
    draw_rectangle(px - 0.015 * h, hy - 0.23 * h, 0.03 * h, 0.07 * h, fx.c(plume));
    if !musket {
        return;
    }
    match pose {
        Pose::Fire(t) => {
            // musket levelled at the shoulder toward the enemy
            let stock = vec2(px - fwd.x * 0.05 * h, p.y - 0.70 * h + breath);
            let tip = stock + fwd * 0.95 * h;
            draw_line(stock.x, stock.y, tip.x, tip.y, 1.6 * s.max(0.7), fx.c(WOOD));
            draw_line(stock.x + fwd.x * 0.6 * h, stock.y + fwd.y * 0.6 * h, tip.x, tip.y, 1.0 * s.max(0.6), fx.c(mix(IRON, WHITE_WOOL, 0.4)));
            // priming-pan flash at the lock, then the shot
            if t < 0.1 {
                let lock = stock + fwd * 0.18 * h;
                draw_circle(lock.x, lock.y - 1.0 * s, 2.5 * s * (1.0 - t / 0.1), Color::new(1.0, 0.85, 0.4, 0.9));
            }
            muzzle_fx(tip, fwd, s, t, false, seed);
        }
        Pose::Melee(t) => {
            // fixed bayonet thrust forward toward adjacent enemy
            let lunge = (std::f32::consts::PI * t).sin();
            let stock = vec2(px - fwd.x * 0.08 * h, p.y - 0.66 * h + breath) + fwd * (0.20 * h * lunge);
            let tip = stock + fwd * 0.94 * h;
            let bayonet = tip + fwd * 0.22 * h;
            draw_line(stock.x, stock.y, tip.x, tip.y, 1.5 * s.max(0.7), fx.c(WOOD));
            draw_line(tip.x, tip.y, bayonet.x, bayonet.y, 1.1 * s.max(0.65), fx.c(mix(IRON, WHITE_WOOL, 0.7)));
            slash_fx(bayonet, fwd, s * 0.75, t);
        }
        _ => {
            let b = vec2(px - dir * 0.16 * h, p.y - 0.36 * h);
            let t = vec2(px - dir * 0.05 * h, p.y - 1.18 * h);
            draw_line(b.x, b.y, t.x, t.y, 1.4 * s.max(0.7), fx.c(WOOD));
            draw_line(t.x, t.y, t.x + dir * 0.01 * h, t.y - 0.14 * h, 0.9 * s.max(0.6), fx.c(mix(IRON, WHITE_WOOL, 0.5)));
        }
    }
}

/// Small roster icon of a unit type (reserve trays, deployment roster). `p` = ground point.
pub fn unit_icon(p: Vec2, s: f32, team: u8, kind: crate::sim::Kind, seed: u32, time: f32) {
    use crate::sim::Kind;
    let (a, b) = (p - vec2(7.0, 3.5) * s, p + vec2(7.0, 3.5) * s);
    match kind {
        Kind::Infantry => soldier(p, s, team, true, seed, time, Pose::Idle),
        Kind::Cavalry => cavalry(a, b, s, team, seed, time, Pose::Idle),
        Kind::Artillery => artillery(a, b, s, team, seed, time, Pose::Idle),
    }
}

/// Mounted trooper spanning from `a` (rear square) to `b` (front square), ground points.
pub fn cavalry(a: Vec2, b: Vec2, s: f32, team: u8, seed: u32, time: f32, pose: Pose) {
    let nat = team_nation(team);
    let is_native = nat == Nation::Natives;
    let fx = Fx::of(pose);
    let fwd = (b - a).normalize_or_zero();
    let len = 26.0 * s;
    let base_horse = if is_native && rand01(seed, 7) < 0.5 { mix(HORSE_BAY, HIGHLIGHT_TINT, 0.18) } else { HORSE_BAY };
    let horse = jitter(base_horse, seed, 2, 0.05);
    let coat = team_coat(team);
    if let Pose::Die(t) = pose {
        // horse collapses onto its side, rider thrown down beside it
        let mid = (a + b) * 0.5;
        let k = (t / 0.45).clamp(0.0, 1.0);
        let body_y = mid.y - (13.0 - 8.0 * k) * s;
        draw_ellipse(mid.x + 6.0 * s, mid.y + 1.0 * s, len * 0.9, 5.0 * s, 0.0, fx.c(CAST_SHADOW));
        for i in 0..4 {
            let x = mid.x + (i as f32 - 1.5) * 5.0 * s;
            let l = vec2(x, body_y + 2.0 * s);
            let e = l + vec2(fwd.x * 6.0 * s * k, (10.0 - 7.0 * k) * s);
            draw_line(l.x, l.y, e.x, e.y, 2.0 * s, fx.c(mix(horse, SHADOW_TINT, 0.3)));
        }
        draw_ellipse(mid.x, body_y, len * 0.55, (5.5 - 1.0 * k) * s, 0.0, fx.c(horse));
        draw_ellipse(mid.x - 1.0 * s, body_y - 2.0 * s, len * 0.45, 2.2 * s, 0.0, fx.c(mix(horse, HIGHLIGHT_TINT, 0.15)));
        let head = vec2(mid.x + fwd.x * len * 0.6, body_y + (-9.0 + 9.0 * k) * s);
        draw_line(mid.x + fwd.x * len * 0.35, body_y - 1.0 * s, head.x, head.y, 4.5 * s, fx.c(horse));
        draw_ellipse(head.x + fwd.x * 2.0 * s, head.y + 1.5 * s, 4.0 * s, 2.0 * s, 0.0, fx.c(shade(horse, -0.05)));
        let blanket = if is_native { OCHRE_RED } else { mix(coat, SHADOW_TINT, 0.2) };
        draw_rectangle(mid.x - 4.0 * s, body_y - 3.0 * s, 8.0 * s, 6.0 * s, fx.c(blanket));
        let fall = ((t - 0.15) / 0.45).clamp(0.0, 1.0);
        fallen_figure(mid + vec2(-fwd.x * 10.0 * s * fall, 4.0 * s * fall), 30.0 * s * 0.85, s, team, -fwd.x.signum(), fall, fx, false);
        return;
    }
    // firing: the trooper levels a carbine; the horse checks and steps back slightly on the shot
    let aim = facing(team);
    let off = match pose {
        Pose::Fire(t) if t < 0.3 => -aim * 2.0 * s * (1.0 - t / 0.3) * (t / 0.05).min(1.0),
        Pose::Melee(t) => aim * 4.5 * s * (std::f32::consts::PI * t).sin(),
        Pose::Hurt(t) => -fwd * 3.0 * s * (std::f32::consts::PI * t).sin() + vec2((t * 45.0).sin() * 1.2 * s * (1.0 - t), 0.0),
        _ => Vec2::ZERO,
    };
    let rear_up = match pose {
        Pose::Hurt(t) => 4.0 * s * (std::f32::consts::PI * t).sin(),
        Pose::Melee(t) => 2.5 * s * (std::f32::consts::PI * t).sin(),
        _ => 0.0,
    };
    let (a, b) = (a + off, b + off);
    let mid = (a + b) * 0.5;
    let gallop = false;
    let bob = (time * if gallop { 9.0 } else { 1.6 } + seed as f32).sin() * if gallop { 1.2 } else { 0.4 } * s;
    draw_ellipse(mid.x + 6.0 * s, mid.y + 1.0 * s, len * 0.9, 5.0 * s, 0.0, fx.c(CAST_SHADOW));
    let body_y = mid.y - 13.0 * s + bob;
    let rear = vec2(mid.x - fwd.x * len * 0.5, body_y);
    let front = vec2(mid.x + fwd.x * len * 0.5, body_y - rear_up);
    for (k, base) in [rear, front].iter().enumerate() {
        for side in [-1.0f32, 1.0] {
            let x = base.x + side * 2.0 * s + if k == 0 { fwd.x * 2.0 * s } else { -fwd.x * 2.0 * s };
            let lc = if side > 0.0 { mix(horse, SHADOW_TINT, 0.4) } else { horse };
            let speed = if gallop { 14.0 } else { 1.6 };
            let swing = ((time * speed + seed as f32 + k as f32 + side).sin()) * if gallop { 3.0 } else { 0.6 } * s;
            draw_line(x, base.y + 2.0 * s, x + swing, mid.y - 0.5 * s - if k == 1 { rear_up } else { 0.0 }, 2.2 * s, fx.c(lc));
            draw_line(x + swing - 1.0 * s, mid.y - 0.5 * s, x + swing + 1.2 * s, mid.y - 0.5 * s, 1.6 * s, fx.c(LEATHER_BLACK));
        }
    }
    let tilt = (front.y - rear.y).atan2((front.x - rear.x).abs().max(1.0)).to_degrees() * fwd.x.signum();
    draw_ellipse(mid.x, body_y - rear_up * 0.5, len * 0.55, 5.5 * s, tilt, fx.c(horse));
    draw_ellipse(mid.x - 1.0 * s, body_y - 2.0 * s - rear_up * 0.5, len * 0.45, 2.6 * s, tilt, fx.c(mix(horse, HIGHLIGHT_TINT, 0.18)));
    draw_ellipse(mid.x + 1.0 * s, body_y + 3.0 * s - rear_up * 0.5, len * 0.45, 2.2 * s, tilt, fx.c(mix(horse, SHADOW_TINT, 0.35)));
    if is_native && rand01(seed, 8) < 0.6 {
        // muted pinto mustang markings
        draw_ellipse(mid.x - fwd.x * 4.0 * s, body_y - 1.0 * s - rear_up * 0.5, 4.5 * s, 3.0 * s, tilt, fx.c(with_alpha(WHITE_WOOL, 0.72)));
        draw_ellipse(mid.x + fwd.x * 5.0 * s, body_y + 0.5 * s - rear_up * 0.5, 3.2 * s, 2.2 * s, tilt, fx.c(with_alpha(WHITE_WOOL, 0.65)));
    }
    let neck = vec2(front.x - fwd.x * 2.0 * s, front.y - 2.0 * s);
    let head = vec2(front.x + fwd.x * 5.0 * s, front.y - 11.0 * s);
    draw_line(neck.x, neck.y, head.x, head.y + 2.0 * s, 5.0 * s, fx.c(horse));
    draw_ellipse(head.x + fwd.x * 2.0 * s, head.y + 2.5 * s, 4.2 * s, 2.0 * s, fwd.x.signum() * 30.0, fx.c(shade(horse, -0.05)));
    draw_line(rear.x - fwd.x * 1.0 * s, body_y - 1.0 * s, rear.x - fwd.x * 5.0 * s, body_y + 7.0 * s, 2.2 * s, fx.c(LEATHER_BLACK));

    let rp = vec2(mid.x, body_y - 1.0 * s - rear_up * 0.5);
    if is_native {
        // Woven ochre saddle blanket + bridle feather
        draw_rectangle(mid.x - 4.5 * s, body_y - 3.0 * s - rear_up * 0.5, 9.0 * s, 6.2 * s, fx.c(OCHRE_RED));
        draw_line(mid.x - 4.0 * s, body_y + 2.5 * s - rear_up * 0.5, mid.x + 4.0 * s, body_y + 2.5 * s - rear_up * 0.5, 1.0 * s, fx.c(GOLD_BRAID));
        draw_line(head.x, head.y + 2.5 * s, head.x - fwd.x * 1.5 * s, head.y + 6.5 * s, 1.0 * s, fx.c(WHITE_WOOL));
        // Native rider: buckskin leggings & tunic, headband + feathers
        draw_line(rp.x, rp.y, rp.x + fwd.x * 1.0, rp.y + 8.0 * s, 2.0 * s, fx.c(BUCKSKIN));
        draw_rectangle(rp.x - 3.0 * s, rp.y - 10.0 * s, 3.0 * s, 10.0 * s, fx.c(mix(BUCKSKIN, HIGHLIGHT_TINT, 0.12)));
        draw_rectangle(rp.x, rp.y - 10.0 * s, 3.0 * s, 10.0 * s, fx.c(mix(BUCKSKIN, SHADOW_TINT, 0.30)));
        draw_line(rp.x - 3.0 * s, rp.y - 2.0 * s, rp.x + 3.0 * s, rp.y - 2.0 * s, 1.2 * s, fx.c(OCHRE_RED));
        draw_circle(rp.x, rp.y - 12.5 * s, 2.0 * s, fx.c(NATIVE_SKIN));
        draw_circle(rp.x - fwd.x * 0.9 * s, rp.y - 13.0 * s, 1.7 * s, fx.c(DARK_HAIR));
        draw_rectangle(rp.x - 2.1 * s, rp.y - 14.5 * s, 4.2 * s, 1.2 * s, fx.c(OCHRE_RED));
        // Two eagle feathers
        draw_line(rp.x - fwd.x * 0.8 * s, rp.y - 14.5 * s, rp.x - fwd.x * 3.0 * s, rp.y - 19.2 * s, 1.1 * s, fx.c(WHITE_WOOL));
        draw_line(rp.x - fwd.x * 2.2 * s, rp.y - 17.5 * s, rp.x - fwd.x * 3.0 * s, rp.y - 19.2 * s, 1.1 * s, fx.c(DARK_HAIR));
        draw_line(rp.x + fwd.x * 0.4 * s, rp.y - 14.5 * s, rp.x - fwd.x * 1.0 * s, rp.y - 18.2 * s, 1.0 * s, fx.c(OCHRE_RED));
    } else {
        draw_rectangle(mid.x - 4.0 * s, body_y - 3.0 * s - rear_up * 0.5, 8.0 * s, 6.0 * s, fx.c(mix(coat, SHADOW_TINT, 0.2)));
        draw_line(rp.x, rp.y, rp.x + fwd.x * 1.0, rp.y + 8.0 * s, 2.0 * s, fx.c(WHITE_WOOL));
        draw_rectangle(rp.x - 3.0 * s, rp.y - 10.0 * s, 3.0 * s, 10.0 * s, fx.c(mix(coat, HIGHLIGHT_TINT, 0.1)));
        draw_rectangle(rp.x, rp.y - 10.0 * s, 3.0 * s, 10.0 * s, fx.c(mix(coat, SHADOW_TINT, 0.35)));
        draw_circle(rp.x, rp.y - 12.5 * s, 2.0 * s, fx.c(SKIN));
        draw_rectangle(rp.x - 2.3 * s, rp.y - 16.5 * s, 4.6 * s, 3.2 * s, fx.c(BRASS));
        draw_line(rp.x - 2.5 * s, rp.y - 16.5 * s, rp.x + 2.5 * s, rp.y - 17.5 * s, 1.6 * s, fx.c(LEATHER_BLACK));
        draw_line(rp.x - fwd.x * 0.8 * s, rp.y - 16.8 * s, rp.x - fwd.x * 1.6 * s, rp.y - 19.2 * s, 1.0 * s, fx.c(nation_plume(nat)));
    }
    let hand = vec2(rp.x + fwd.x * 3.0 * s, rp.y - 8.0 * s);
    if let Pose::Fire(t) = pose {
        // carbine levelled at the shoulder toward the enemy: pan flash, muzzle flash, smoke
        let stock = vec2(rp.x - aim.x * 1.0 * s, rp.y - 9.0 * s);
        let tip = stock + aim * 16.0 * s;
        draw_line(stock.x, stock.y, tip.x, tip.y, 1.6 * s.max(0.7), fx.c(WOOD));
        draw_line(stock.x + aim.x * 9.0 * s, stock.y + aim.y * 9.0 * s, tip.x, tip.y, 1.0 * s.max(0.6), fx.c(mix(IRON, WHITE_WOOL, 0.4)));
        if t < 0.1 {
            let lock = stock + aim * 4.0 * s;
            draw_circle(lock.x, lock.y - 1.0 * s, 2.2 * s * (1.0 - t / 0.1), Color::new(1.0, 0.85, 0.4, 0.9));
        }
        muzzle_fx(tip, aim, s, t, false, seed);
        if !is_native {
            // sabre stays sheathed at the hip while shooting
            draw_line(rp.x - fwd.x * 2.0 * s, rp.y + 1.0 * s, rp.x - fwd.x * 9.0 * s, rp.y + 6.0 * s, 1.1 * s.max(0.6), fx.c(mix(IRON, LEATHER_BLACK, 0.5)));
        }
    } else if let Pose::Melee(t) = pose {
        if is_native {
            let stock = vec2(rp.x - aim.x * 1.5 * s, rp.y - 8.5 * s);
            let tip = stock + aim * (15.0 + 3.0 * (std::f32::consts::PI * t).sin()) * s;
            draw_line(stock.x, stock.y, tip.x, tip.y, 1.5 * s.max(0.7), fx.c(WOOD));
            slash_fx(hand + aim * 4.5 * s, aim, s * 0.85, t);
        } else {
            // sweeping sabre slash in-place toward the adjacent enemy
            let k = (t / 0.55).min(1.0);
            let ang = -1.75 + 2.30 * k;
            let blade = vec2(fwd.x.signum() * ang.cos(), ang.sin()) * 11.5 * s;
            draw_line(hand.x, hand.y, hand.x + blade.x, hand.y + blade.y, 1.4 * s.max(0.7), fx.c(mix(IRON, WHITE_WOOL, 0.72)));
            draw_circle(hand.x, hand.y, 1.5 * s, fx.c(BRASS));
            slash_fx(hand + aim * 4.5 * s, aim, s, t);
        }
    } else if is_native {
        // Native carbine held ready diagonally across saddle
        let stock = vec2(rp.x - fwd.x * 3.5 * s, rp.y - 5.0 * s);
        let tip = vec2(rp.x + fwd.x * 6.5 * s, rp.y - 14.5 * s);
        let mid_c = stock + (tip - stock) * 0.55;
        draw_line(stock.x, stock.y, tip.x, tip.y, 1.5 * s.max(0.7), fx.c(WOOD));
        draw_line(mid_c.x, mid_c.y, tip.x, tip.y, 1.0 * s.max(0.6), fx.c(mix(IRON, WHITE_WOOL, 0.4)));
    } else {
        // sabre raised when idle
        let blade = vec2(fwd.x.signum() * (-1.0f32).cos(), (-1.0f32).sin()) * 10.0 * s;
        draw_line(hand.x, hand.y, hand.x + blade.x, hand.y + blade.y, 1.1 * s.max(0.6), fx.c(mix(IRON, WHITE_WOOL, 0.6)));
    }
}

const CAST_IRON_BASE: Color = Color::new(0.11, 0.115, 0.13, 1.0);
const CAST_IRON_LIT: Color = Color::new(0.23, 0.24, 0.27, 1.0);
const CAST_IRON_RIDGE: Color = Color::new(0.34, 0.36, 0.40, 1.0);
const CAST_IRON_SHADOW: Color = Color::new(0.055, 0.06, 0.08, 1.0);

#[derive(Clone, Copy)]
enum ArtilleryCrewRole {
    GunnerLinstock,
    LoaderRammer,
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
    let faces = [
        (b00, b10, t10, t00),
        (b10, b11, t11, t10),
        (b11, b01, t01, t11),
        (b01, b00, t00, t01),
    ];
    for (p0, p1, q1, q0) in faces {
        if (p0.y + p1.y) * 0.5 >= base.y - 0.5 {
            let col = if (p0.x + p1.x) * 0.5 < base.x { left_col } else { right_col };
            quad(p0, p1, q1, q0, col);
        }
    }
    quad(t00, t10, t11, t01, top_col);
}

/// 3D-lit isometric spoked wheel in the vertical plane spanned by `fwd` and vertical `up`.
fn draw_artillery_wheel(
    center: Vec2,
    fwd: Vec2,
    rx: f32,
    ry: f32,
    spin: f32,
    wood_col: Color,
    iron_col: Color,
    hub_col: Color,
    squash_y: f32,
    fx: Fx,
) {
    let segs = 18usize;
    let spokes = 8usize;
    let pt = |ang: f32, r_scale: f32| -> Vec2 {
        center + fwd * (ang.cos() * rx * r_scale) + vec2(0.0, -ang.sin() * ry * r_scale * squash_y)
    };
    for k in 0..spokes {
        let an = spin + k as f32 * (2.0 * std::f32::consts::PI / spokes as f32);
        let rim = pt(an, 0.88);
        let spoke_col = if an.sin() > 0.0 {
            mix(wood_col, HIGHLIGHT_TINT, 0.14)
        } else {
            mix(wood_col, SHADOW_TINT, 0.22)
        };
        draw_line(center.x, center.y, rim.x, rim.y, (rx * 0.15).max(1.1), fx.c(spoke_col));
    }
    for i in 0..segs {
        let a0 = i as f32 * 2.0 * std::f32::consts::PI / segs as f32;
        let a1 = (i + 1) as f32 * 2.0 * std::f32::consts::PI / segs as f32;
        let am = (a0 + a1) * 0.5;
        let lit = (-am.cos() * fwd.x * 0.3 + am.sin() * 0.7).clamp(-1.0, 1.0);
        let fcol = if lit > 0.0 {
            mix(wood_col, HIGHLIGHT_TINT, lit * 0.22)
        } else {
            mix(wood_col, SHADOW_TINT, -lit * 0.35)
        };
        let icol = if lit > 0.0 {
            mix(iron_col, CAST_IRON_LIT, lit * 0.45)
        } else {
            mix(iron_col, CAST_IRON_SHADOW, -lit * 0.55)
        };
        let w0 = pt(a0, 0.88);
        let w1 = pt(a1, 0.88);
        draw_line(w0.x, w0.y, w1.x, w1.y, (rx * 0.22).max(1.6), fx.c(fcol));
        let t0 = pt(a0, 1.0);
        let t1 = pt(a1, 1.0);
        draw_line(t0.x, t0.y, t1.x, t1.y, (rx * 0.14).max(1.1), fx.c(icol));
    }
    let hub_r = (rx * 0.24).max(1.8);
    draw_circle(center.x, center.y, hub_r, fx.c(mix(wood_col, SHADOW_TINT, 0.25)));
    draw_circle(center.x - hub_r * 0.18, center.y - hub_r * 0.18, hub_r * 0.56, fx.c(hub_col));
}

/// 3D-lit tapered cast-iron cannon tube segment with charcoal-black body and cool dark-gray upper-left highlight.
fn draw_cast_iron_segment(p0: Vec2, p1: Vec2, r0: f32, r1: f32, fx: Fx) {
    let axis = (p1 - p0).normalize_or_zero();
    if axis == Vec2::ZERO {
        return;
    }
    let mut nrm = vec2(-axis.y, axis.x);
    if nrm.y > 0.0 {
        nrm = -nrm;
    }
    quad(p0 - nrm * r0, p1 - nrm * r1, p1 + nrm * r1, p0 + nrm * r0, fx.c(CAST_IRON_BASE));
    quad(
        p0 + nrm * (r0 * 0.08),
        p1 + nrm * (r1 * 0.08),
        p1 + nrm * (r1 * 0.84),
        p0 + nrm * (r0 * 0.84),
        fx.c(CAST_IRON_LIT),
    );
    quad(
        p0 + nrm * (r0 * 0.34),
        p1 + nrm * (r1 * 0.34),
        p1 + nrm * (r1 * 0.56),
        p0 + nrm * (r0 * 0.56),
        fx.c(CAST_IRON_RIDGE),
    );
    quad(
        p0 - nrm * r0,
        p1 - nrm * r1,
        p1 - nrm * (r1 * 0.24),
        p0 - nrm * (r0 * 0.24),
        fx.c(CAST_IRON_SHADOW),
    );
}

fn draw_cast_iron_ring(p: Vec2, nrm: Vec2, radius: f32, width: f32, fx: Fx) {
    let up_n = if nrm.y > 0.0 { -nrm } else { nrm };
    draw_line(
        p.x - up_n.x * radius,
        p.y - up_n.y * radius,
        p.x + up_n.x * radius,
        p.y + up_n.y * radius,
        width,
        fx.c(CAST_IRON_SHADOW),
    );
    draw_line(
        p.x + up_n.x * (radius * 0.08),
        p.y + up_n.y * (radius * 0.08),
        p.x + up_n.x * (radius * 0.86),
        p.y + up_n.y * (radius * 0.86),
        width * 0.72,
        fx.c(CAST_IRON_RIDGE),
    );
}

/// 18th-century artillery crew member (gunner with linstock or loader with sponge/rammer).
fn draw_artillery_crew(
    p: Vec2,
    s: f32,
    team: u8,
    fwd: Vec2,
    role: ArtilleryCrewRole,
    seed: u32,
    time: f32,
    pose: Pose,
    target_pt: Vec2,
) {
    let nat = team_nation(team);
    let h = 28.5 * s;
    let dir_x = if fwd.x != 0.0 { fwd.x.signum() } else { 1.0 };
    let fx = Fx::of(pose);

    if let Pose::Die(t) = pose {
        let fall = ((t - 0.08) / 0.42).clamp(0.0, 1.0);
        let fall = fall * fall * (3.0 - 2.0 * fall);
        let side = -dir_x;
        fallen_figure(p, h, s, team, side, fall, fx, false);
        let drop_a = p + vec2(-side * 4.0 * s, 1.5 * s);
        let drop_b = drop_a + vec2(side * 12.0 * s, 2.0 * s);
        draw_line(drop_a.x, drop_a.y, drop_b.x, drop_b.y, 1.4 * s.max(0.7), fx.c(WOOD));
        return;
    }

    let (off, lean_x) = match pose {
        Pose::Fire(t) => match role {
            ArtilleryCrewRole::GunnerLinstock => {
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
            ArtilleryCrewRole::LoaderRammer => {
                if t < 0.35 {
                    let k = (t / 0.12).min(1.0) * (1.0 - (t - 0.12).max(0.0) / 0.23);
                    (-fwd * 2.2 * s * k, -fwd.x * 1.5 * s * k)
                } else {
                    (Vec2::ZERO, 0.0)
                }
            }
        },
        Pose::Hurt(t) => (
            -fwd * 3.5 * s * (std::f32::consts::PI * t).sin()
                + vec2((t * 50.0).sin() * 1.1 * s * (1.0 - t), 0.0),
            -fwd.x * 3.5 * s * (std::f32::consts::PI * t).sin(),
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
        let buck = jitter(BUCKSKIN, seed, 1, 0.03);
        draw_rectangle(p.x - lw - 0.3, p.y - 0.46 * h, lw, 0.46 * h, fx.c(shade(buck, 0.05)));
        draw_rectangle(p.x + 0.3, p.y - 0.46 * h, lw, 0.46 * h, fx.c(mix(buck, SHADOW_TINT, 0.30)));
        draw_rectangle(p.x - lw - 0.5, p.y - 0.08 * h, lw * 2.0 + 1.0, 0.08 * h, fx.c(MOCCASIN));
        draw_rectangle(px - cw, ty, cw, 0.36 * h, fx.c(mix(buck, HIGHLIGHT_TINT, 0.12)));
        draw_rectangle(px, ty, cw, 0.36 * h, fx.c(mix(buck, SHADOW_TINT, 0.32)));
        draw_rectangle(px - cw, ty + 0.30 * h, cw * 2.0, 0.06 * h, fx.c(OCHRE_RED));
        draw_circle(px, hy, 0.062 * h, fx.c(NATIVE_SKIN));
        draw_circle(px - dir_x * 0.024 * h, hy - 0.02 * h, 0.055 * h, fx.c(DARK_HAIR));
        draw_rectangle(px - 0.066 * h, hy - 0.075 * h, 0.132 * h, 0.038 * h, fx.c(OCHRE_RED));
        draw_line(
            px - dir_x * 0.02 * h,
            hy - 0.06 * h,
            px - dir_x * 0.08 * h,
            hy - 0.21 * h,
            1.2 * s.max(0.7),
            fx.c(WHITE_WOOL),
        );
    } else {
        let coat = jitter(team_coat(team), seed, 1, 0.02);
        let belt = team_flag(team);
        let plume = nation_plume(nat);
        draw_rectangle(p.x - lw - 0.3, p.y - 0.46 * h, lw, 0.46 * h, fx.c(WHITE_WOOL));
        draw_rectangle(p.x + 0.3, p.y - 0.46 * h, lw, 0.46 * h, fx.c(mix(WHITE_WOOL, SHADOW_TINT, 0.3)));
        draw_rectangle(p.x - lw - 0.3, p.y - 0.16 * h, lw * 2.0 + 0.6, 0.16 * h, fx.c(LEATHER_BLACK));
        draw_rectangle(px - cw, ty, cw, 0.36 * h, fx.c(mix(coat, HIGHLIGHT_TINT, 0.10)));
        draw_rectangle(px, ty, cw, 0.36 * h, fx.c(mix(coat, SHADOW_TINT, 0.35)));
        draw_triangle(
            vec2(px - cw, ty + 0.34 * h),
            vec2(px + cw, ty + 0.34 * h),
            vec2(px + dir_x * 0.9 * cw, ty + 0.52 * h),
            fx.c(mix(coat, SHADOW_TINT, 0.2)),
        );
        // dark outline first so the team cross-belt stays visible against any coat color
        draw_line(px - cw, ty + 0.02 * h, px + cw, ty + 0.30 * h, 1.7 * s.max(0.9), fx.c(with_alpha(LEATHER_BLACK, 0.6)));
        draw_line(px + cw, ty + 0.02 * h, px - cw, ty + 0.30 * h, 1.7 * s.max(0.9), fx.c(with_alpha(LEATHER_BLACK, 0.5)));
        draw_line(px - cw, ty + 0.02 * h, px + cw, ty + 0.30 * h, 1.0 * s.max(0.6), fx.c(with_alpha(belt, 0.95)));
        draw_line(px + cw, ty + 0.02 * h, px - cw, ty + 0.30 * h, 1.0 * s.max(0.6), fx.c(with_alpha(belt, 0.85)));
        draw_circle(px, hy, 0.062 * h, fx.c(SKIN));
        draw_circle(px + 0.02 * h, hy + 0.01 * h, 0.04 * h, fx.c(with_alpha(SHADOW_TINT, 0.25)));
        draw_rectangle(px - 0.072 * h, hy - 0.155 * h, 0.144 * h, 0.105 * h, fx.c(LEATHER_BLACK));
        draw_rectangle(px - 0.085 * h, hy - 0.06 * h, 0.17 * h, 0.022 * h, fx.c(shade(LEATHER_BLACK, 0.3)));
        draw_rectangle(px - 0.014 * h, hy - 0.22 * h, 0.028 * h, 0.065 * h, fx.c(plume));
    }

    let shoulder = vec2(px + dir_x * 0.08 * h, ty + 0.09 * h);
    let coat_arm = if nat == Nation::Natives { BUCKSKIN } else { team_coat(team) };
    match role {
        ArtilleryCrewRole::GunnerLinstock => {
            let reach = match pose {
                Pose::Fire(t) if t < 0.14 => (t / 0.06).min(1.0),
                Pose::Fire(t) => (1.0 - (t - 0.14) / 0.26).max(0.0),
                _ => 0.0,
            };
            let hand = shoulder + vec2(dir_x * (4.0 + 2.5 * reach) * s, (3.0 - 1.5 * reach) * s);
            draw_line(shoulder.x, shoulder.y, hand.x, hand.y, 2.2 * s.max(0.8), fx.c(shade(coat_arm, 0.08)));
            let rest_end = hand + fwd * 8.0 * s + vec2(0.0, -7.5 * s);
            let end = rest_end.lerp(target_pt, reach);
            draw_line(hand.x, hand.y, end.x, end.y, 1.3 * s.max(0.7), fx.c(WOOD));
            let glow = 0.6 + 0.4 * (time * 7.0 + seed as f32).sin().abs();
            draw_circle(end.x, end.y, 1.3 * s, Color::new(1.0, 0.45, 0.12, glow * fx.alpha));
        }
        ArtilleryCrewRole::LoaderRammer => {
            let swab = match pose {
                Pose::Fire(t) if t > 0.45 => ((t - 0.45) * 2.0 * std::f32::consts::PI / 0.55).sin().abs(),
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
            let tail = hand - dir * 9.5 * s;
            let tip = hand + dir * 20.0 * s;
            draw_line(tail.x, tail.y, tip.x, tip.y, 1.35 * s.max(0.75), fx.c(WOOD));
            draw_circle(tail.x, tail.y, 1.6 * s, fx.c(BRASS));
            draw_ellipse(
                tip.x,
                tip.y,
                2.3 * s,
                1.7 * s,
                dir.y.atan2(dir.x).to_degrees(),
                fx.c(mix(WHITE_WOOL, SAND, 0.3)),
            );
        }
    }
}

/// Cast-iron field battery (Gribeauval carriage, ammo chest, shot pyramid & 2-man gun crew)
/// spanning `a` (rear) to `b` (muzzle side).
pub fn artillery(a: Vec2, b: Vec2, s: f32, team: u8, seed: u32, time: f32, pose: Pose) {
    let fx = Fx::of(pose);
    let mut fwd = (b - a).normalize_or_zero();
    if fwd == Vec2::ZERO {
        fwd = facing(team);
    }
    // True isometric lateral axis whose screen-y is always > 0:
    // `-axle_dir` is the far/background side (behind barrel), `+axle_dir` is the near/foreground side.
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
    let recoil = -fwd * (9.0 * s * recoil_mag) + hurt_shudder;
    let dead = if let Pose::Die(t) = pose { (t / 0.42).clamp(0.0, 1.0) } else { 0.0 };

    let base_mid = (a + b) * 0.5;
    let mid = base_mid + recoil;

    // Ground cast shadow under the gun carriage
    draw_ellipse(mid.x + 6.0 * s, mid.y + 3.0 * s, 30.0 * s, 8.5 * s, 0.0, fx.c(CAST_SHADOW));

    let chest_pos = base_mid - fwd * 20.0 * s - axle_dir * 13.0 * s;
    let shot_pos = base_mid + fwd * 8.0 * s + axle_dir * 14.5 * s;
    let gunner_pos = base_mid - fwd * 14.0 * s + axle_dir * 13.5 * s;
    // Loader stands on the far (`-axle_dir`) side near the muzzle so the barrel & front wheel
    // always occlude his lower body/legs in both SW and NE facings.
    let loader_pos = if fwd.y >= 0.0 {
        base_mid + fwd * 13.0 * s - axle_dir * 14.5 * s
    } else {
        base_mid + fwd * 26.0 * s - axle_dir * 11.5 * s
    };

    let axle = mid + fwd * 5.0 * s + vec2(0.0, -(13.0 - 4.5 * dead) * s);
    let breech = axle - fwd * 10.0 * s + vec2(0.0, -1.5 * s);
    let muzzle = axle + fwd * 28.5 * s + vec2(0.0, (-6.0 + 10.5 * dead) * s);
    let vent_pt = breech + vec2(0.0, -4.5 * s);

    // 1. Far-side props & loader (always behind wheels, carriage & cast-iron barrel)
    draw_ellipse(chest_pos.x + 2.8 * s, chest_pos.y + 1.4 * s, 7.8 * s, 3.4 * s, 0.0, fx.c(CAST_SHADOW));
    draw_iso_box(
        chest_pos,
        fwd,
        axle_dir,
        5.0 * s,
        3.5 * s,
        6.0 * s,
        fx.c(mix(WOOD, HIGHLIGHT_TINT, 0.16)),
        fx.c(mix(WOOD, HIGHLIGHT_TINT, 0.05)),
        fx.c(mix(WOOD, SHADOW_TINT, 0.34)),
    );
    let lid_c = chest_pos + vec2(0.0, -6.0 * s);
    draw_line(
        lid_c.x - fwd.x * 4.0 * s,
        lid_c.y - fwd.y * 4.0 * s,
        lid_c.x + fwd.x * 4.0 * s,
        lid_c.y + fwd.y * 4.0 * s,
        1.0 * s.max(0.6),
        fx.c(IRON),
    );

    draw_artillery_crew(loader_pos, s * 0.96, team, fwd, ArtilleryCrewRole::LoaderRammer, seed ^ 19, time, pose, muzzle);

    // 2. Far wheel (behind carriage & barrel)
    let wheel_rx = 7.4 * s;
    let wheel_ry = 14.0 * s;
    let wheel_spin = -recoil_mag * 0.85;
    let far_w = axle - axle_dir * 8.2 * s + vec2(0.0, 3.5 * dead * s);
    draw_artillery_wheel(
        far_w,
        fwd,
        wheel_rx,
        wheel_ry,
        wheel_spin,
        mix(WOOD, SHADOW_TINT, 0.35),
        CAST_IRON_SHADOW,
        CAST_IRON_BASE,
        1.0 - 0.25 * dead,
        fx,
    );

    // 3. Gribeauval twin oak trail cheeks, iron reinforcing bands, lunette & elevating screw
    let trail_end = mid - fwd * 26.0 * s + vec2(0.0, 2.5 * s);
    let wood_main = mix(WOOD, Color::new(0.35, 0.35, 0.21, 1.0), 0.35);
    let cheek_off = axle_dir * 2.2 * s;
    for side_mul in [-1.0f32, 1.0] {
        let ca = axle + cheek_off * side_mul + vec2(0.0, 2.0 * s);
        let ct = trail_end + cheek_off * side_mul * 0.75;
        let col = if side_mul < 0.0 { mix(wood_main, SHADOW_TINT, 0.35) } else { wood_main };
        draw_line(ca.x, ca.y, ct.x, ct.y, 3.5 * s, fx.c(col));
        draw_line(
            ca.x,
            ca.y - 1.3 * s,
            ct.x,
            ct.y - 1.1 * s,
            1.3 * s,
            fx.c(mix(wood_main, HIGHLIGHT_TINT, 0.16)),
        );
    }
    for f in [0.22f32, 0.56, 0.88] {
        let p = (axle + vec2(0.0, 2.0 * s)).lerp(trail_end, f);
        draw_line(
            p.x - cheek_off.x * 1.1,
            p.y - cheek_off.y * 1.1 - 1.4 * s,
            p.x + cheek_off.x * 1.1,
            p.y + cheek_off.y * 1.1 + 1.4 * s,
            1.4 * s,
            fx.c(CAST_IRON_BASE),
        );
    }
    let lunette = trail_end - fwd * 2.1 * s;
    draw_circle_lines(lunette.x, lunette.y, 1.8 * s, 1.2 * s, fx.c(CAST_IRON_BASE));
    let screw_bot = breech + vec2(0.0, 5.8 * s);
    draw_line(breech.x, breech.y, screw_bot.x, screw_bot.y, 1.7 * s, fx.c(CAST_IRON_BASE));

    // 4. Cast-iron tapered 12-pounder barrel (charcoal-black body + cool dark-gray highlights)
    let axis = (muzzle - breech).normalize_or_zero();
    let nrm = vec2(-axis.y, axis.x);
    let p_r1 = breech + (muzzle - breech) * 0.34;
    let p_r2 = breech + (muzzle - breech) * 0.62;
    let p_neck = breech + (muzzle - breech) * 0.87;

    // Cascabel knob
    let casc = breech - axis * 4.0 * s;
    draw_line(breech.x, breech.y, casc.x, casc.y, 2.1 * s, fx.c(CAST_IRON_SHADOW));
    draw_circle(casc.x, casc.y, 2.0 * s, fx.c(CAST_IRON_BASE));
    draw_circle(casc.x - 0.55 * s, casc.y - 0.55 * s, 0.85 * s, fx.c(CAST_IRON_RIDGE));

    // First reinforce, second reinforce, chase, and flared muzzle swell
    draw_cast_iron_segment(breech, p_r1, 5.2 * s, 4.7 * s, fx);
    draw_cast_iron_segment(p_r1, p_r2, 4.5 * s, 3.9 * s, fx);
    draw_cast_iron_segment(p_r2, p_neck, 3.7 * s, 3.0 * s, fx);
    draw_cast_iron_segment(p_neck, muzzle, 3.0 * s, 4.0 * s, fx);

    // Astragal reinforcing rings
    draw_cast_iron_ring(breech, nrm, 5.6 * s, 1.7 * s, fx);
    draw_cast_iron_ring(p_r1, nrm, 5.0 * s, 1.4 * s, fx);
    draw_cast_iron_ring(p_r2, nrm, 4.2 * s, 1.3 * s, fx);
    draw_cast_iron_ring(p_neck, nrm, 3.5 * s, 1.2 * s, fx);

    // Trunnion + iron cap-square
    let trunnion = axle + vec2(0.0, -2.8 * s) + axle_dir * 2.8 * s;
    draw_circle(trunnion.x, trunnion.y, 2.1 * s, fx.c(CAST_IRON_LIT));
    draw_circle(trunnion.x, trunnion.y, 1.2 * s, fx.c(CAST_IRON_SHADOW));

    // Muzzle face & dark bore
    draw_circle(muzzle.x, muzzle.y, 4.1 * s, fx.c(CAST_IRON_LIT));
    draw_circle(muzzle.x + 0.3 * s, muzzle.y + 0.3 * s, 3.7 * s, fx.c(CAST_IRON_BASE));
    draw_circle(muzzle.x, muzzle.y, 2.3 * s, fx.c(Color::new(0.04, 0.045, 0.06, 1.0)));

    // 5. Near wheel (foreground, occludes barrel axle & background loader)
    let near_w = axle + axle_dir * 8.2 * s + vec2(0.0, 4.5 * dead * s);
    draw_artillery_wheel(
        near_w,
        fwd,
        wheel_rx,
        wheel_ry,
        wheel_spin,
        WOOD,
        CAST_IRON_BASE,
        CAST_IRON_LIT,
        1.0 - 0.45 * dead,
        fx,
    );

    // 6. Foreground shot pyramid & gunner with linstock
    draw_ellipse(shot_pos.x + 2.2 * s, shot_pos.y + 1.1 * s, 6.5 * s, 3.0 * s, 0.0, fx.c(CAST_SHADOW));
    draw_ellipse(shot_pos.x, shot_pos.y, 4.8 * s, 2.3 * s, 0.0, fx.c(mix(WOOD, SHADOW_TINT, 0.2)));
    for bpos in [
        shot_pos + vec2(-2.0 * s, -1.1 * s),
        shot_pos + vec2(2.0 * s, -1.1 * s),
        shot_pos + vec2(0.0, 0.6 * s),
        shot_pos + vec2(0.0, -3.2 * s),
    ] {
        draw_circle(bpos.x, bpos.y, 2.0 * s, fx.c(CAST_IRON_BASE));
        draw_circle(bpos.x - 0.6 * s, bpos.y - 0.65 * s, 0.68 * s, fx.c(CAST_IRON_RIDGE));
    }

    draw_artillery_crew(gunner_pos, s * 0.98, team, fwd, ArtilleryCrewRole::GunnerLinstock, seed ^ 7, time, pose, vent_pt);

    // 7. Firing & wreck effects
    if let Pose::Fire(t) = pose {
        if t < 0.09 {
            draw_circle(vent_pt.x, vent_pt.y, 3.5 * s * (1.0 - t / 0.09), Color::new(1.0, 0.86, 0.42, 0.95));
        }
        muzzle_fx(muzzle, axis, s * 1.15, t, true, seed);
    }
    if let Pose::Die(t) = pose {
        for i in 0..4 {
            let c = axle + vec2((i as f32 - 1.5) * 4.5 * s, -(6.0 + t * 15.0 + i as f32 * 3.0) * s);
            draw_circle(c.x, c.y, (3.0 + t * 5.2) * s, Color::new(0.24, 0.24, 0.24, 0.45 * (1.0 - t)));
        }
    }
}

fn flag_cell_color(nat: Nation, u: f32, v: f32) -> Color {
    match nat {
        Nation::Britain => {
            if (u - 0.5).abs() < 0.08 || (v - 0.5).abs() < 0.11 {
                BRITISH_RED
            } else if (u - 0.5).abs() < 0.13 || (v - 0.5).abs() < 0.17 {
                WHITE_WOOL
            } else if (u - v).abs() < 0.10 || (u + v - 1.0).abs() < 0.10 {
                WHITE_WOOL
            } else {
                FRENCH_BLUE
            }
        }
        Nation::France => {
            // Royal Bourbon white & blue banner with 3 golden fleur-de-lis medallions
            let fleur = |cx: f32, cy: f32| (u - cx).abs() * 1.4 + (v - cy).abs() < 0.13;
            if fleur(0.32, 0.34) || fleur(0.68, 0.34) || fleur(0.50, 0.68) {
                GOLD_BRAID
            } else if u < 0.08 || u > 0.92 || v < 0.10 || v > 0.90 {
                FRENCH_BLUE
            } else {
                WHITE_WOOL
            }
        }
        Nation::Spain => {
            if (u - v).abs() < 0.10 || (u + v - 1.0).abs() < 0.10 {
                BRITISH_RED
            } else {
                WHITE_WOOL
            }
        }
        Nation::Portugal => {
            let dx = (u - 0.5) * 1.4;
            let dy = v - 0.5;
            if dx * dx + dy * dy < 0.032 {
                GOLD_BRAID
            } else if u < 0.5 {
                PORTUGAL_COAT
            } else {
                WHITE_WOOL
            }
        }
        Nation::Dutch => {
            if v < 0.33 {
                DUTCH_ORANGE
            } else if v < 0.67 {
                WHITE_WOOL
            } else {
                FRENCH_BLUE
            }
        }
        Nation::DenmarkNorway => {
            // Dannebrog: Nordic cross, white on red, offset toward the hoist
            if (u - 0.33).abs() < 0.08 || (v - 0.5).abs() < 0.11 {
                WHITE_WOOL
            } else {
                DENMARK_COAT
            }
        }
        Nation::Sweden => {
            // Nordic cross, gold on blue, offset toward the hoist
            if (u - 0.33).abs() < 0.08 || (v - 0.5).abs() < 0.11 {
                GOLD_BRAID
            } else {
                SWEDEN_COAT
            }
        }
        Nation::Prussia => {
            // Black Prussian cross on white
            if (u - 0.5).abs() < 0.09 || (v - 0.5).abs() < 0.13 {
                LEATHER_BLACK
            } else {
                WHITE_WOOL
            }
        }
        Nation::Russia => {
            // Imperial Russian horizontal tricolor: white, blue, red
            if v < 0.33 {
                WHITE_WOOL
            } else if v < 0.67 {
                SWEDEN_COAT
            } else {
                BRITISH_RED
            }
        }
        Nation::Natives => {
            // Buckskin hide standard with red ochre diamond/chevron motif
            let d = (u - 0.5).abs() * 1.2 + (v - 0.5).abs();
            if d < 0.18 {
                OCHRE_RED
            } else if d < 0.26 || v < 0.12 || v > 0.88 {
                WHITE_WOOL
            } else {
                Color::new(0.55, 0.40, 0.25, 1.0)
            }
        }
    }
}

pub fn flag(base: Vec2, s: f32, team: u8, time: f32) {
    let nat = team_nation(team);
    let h = 70.0 * s;
    draw_ellipse(base.x + 5.0 * s, base.y, 6.0 * s, 2.0 * s, 0.0, CAST_SHADOW);
    draw_line(base.x, base.y, base.x, base.y - h, 2.0 * s, WOOD);
    if nat == Nation::Natives {
        // War-lance spear tip & hanging feathers instead of European brass finial
        draw_triangle(
            vec2(base.x, base.y - h - 6.0 * s),
            vec2(base.x - 2.4 * s, base.y - h + 1.0 * s),
            vec2(base.x + 2.4 * s, base.y - h + 1.0 * s),
            mix(IRON, WHITE_WOOL, 0.4),
        );
    } else {
        draw_circle(base.x, base.y - h, 2.0 * s, BRASS);
    }
    let (fw, fh, cols, rows) = (34.0 * s, 22.0 * s, 12usize, 9usize);
    let wave = |t: f32| (time * 2.0 - t * 5.0).sin() * 3.0 * s * t;
    for k in 0..cols {
        let t0 = k as f32 / cols as f32;
        let t1 = (k + 1) as f32 / cols as f32;
        let u = (t0 + t1) * 0.5;
        let (x0, x1) = (base.x + t0 * fw, base.x + t1 * fw);
        let (wy0, wy1) = (base.y - h + 2.0 * s + wave(t0), base.y - h + 2.0 * s + wave(t1));
        let lit = (time * 2.0 - t0 * 5.0).cos() * 0.12;
        for r in 0..rows {
            let v0 = r as f32 / rows as f32;
            let v1 = (r + 1) as f32 / rows as f32;
            let v = (v0 + v1) * 0.5;
            let col = flag_cell_color(nat, u, v);
            let col = if lit > 0.0 { mix(col, HIGHLIGHT_TINT, lit) } else { mix(col, SHADOW_TINT, -lit * 2.0) };
            quad(
                vec2(x0, wy0 + v0 * fh),
                vec2(x1, wy1 + v0 * fh),
                vec2(x1, wy1 + v1 * fh),
                vec2(x0, wy0 + v1 * fh),
                col,
            );
        }
        if nat == Nation::Natives && k % 3 == 1 {
            // Hanging eagle feathers from the lower hide edge
            let fx = (x0 + x1) * 0.5;
            let fy = (wy0 + wy1) * 0.5 + fh;
            let sway = (time * 2.5 - t0 * 4.0).sin() * 1.5 * s;
            draw_line(fx, fy, fx + sway, fy + 6.5 * s, 1.4 * s.max(0.7), WHITE_WOOL);
            draw_line(fx + sway * 0.6, fy + 4.0 * s, fx + sway, fy + 6.5 * s, 1.4 * s.max(0.7), DARK_HAIR);
            draw_circle(fx, fy, 1.0 * s, OCHRE_RED);
        }
    }
}

/// HP plaque above a unit.
pub fn hp_plaque(p: Vec2, hp: i32, max: i32, team: u8, spent: bool) {
    let txt = format!("{hp}");
    let w = 22.0f32.max(measure_text(&txt, None, 18, 1.0).width + 10.0);
    let r = Rect::new(p.x - w / 2.0, p.y - 18.0, w, 17.0);
    let bg = if spent { Color::new(0.25, 0.24, 0.22, 0.85) } else { Color::new(0.12, 0.10, 0.08, 0.88) };
    draw_rectangle(r.x, r.y, r.w, r.h, bg);
    draw_rectangle(r.x, r.y + r.h - 3.0, r.w * (hp.max(0) as f32 / max.max(1) as f32).min(1.0), 3.0, mix(team_coat(team), WHITE_WOOL, 0.25));
    let col = if hp * 2 <= max { Color::new(0.92, 0.55, 0.42, 1.0) } else { WHITE_WOOL };
    draw_text(&txt, r.x + (r.w - measure_text(&txt, None, 18, 1.0).width) / 2.0, r.y + 12.5, 18.0, col);
}

/// Dual tactical indicators flanking an active unit's HP plaque (`top`):
/// - Left: travel quota (bright teal/cyan chevrons = remaining, dim hollow = spent).
/// - Right: attack availability (gold target diamond = ready, dim grey = already attacked, muted red crossed = 0 team quota).
#[allow(dead_code)] // wired in Wave 2 (main.rs)
pub fn draw_unit_indicators(
    top: Vec2,
    travel_left: i32,
    travel_max: i32,
    can_attack: bool,
    team_has_attack_quota: bool,
) {
    let cy = top.y - 9.5;
    let bg = Color::new(0.10, 0.09, 0.08, 0.84);

    // 1. Travel Quota Indicator (left of plaque)
    let total = travel_max.clamp(1, 5);
    let left = travel_left.clamp(0, total);
    let step = 6.0;
    let badge_w = total as f32 * step + 5.0;
    let rx = top.x - 17.0;
    let bx = rx - badge_w;
    draw_rectangle(bx, cy - 6.5, badge_w, 13.0, bg);
    draw_rectangle_lines(bx, cy - 6.5, badge_w, 13.0, 1.0, Color::new(0.28, 0.27, 0.25, 0.70));
    let x0 = bx + 5.0;
    for k in 0..total {
        let cx = x0 + k as f32 * step;
        let t_pt = vec2(cx - 1.8, cy - 3.5);
        let m_pt = vec2(cx + 2.2, cy);
        let b_pt = vec2(cx - 1.8, cy + 3.5);
        if k < left {
            let teal = Color::new(0.22, 0.88, 0.92, 1.0);
            let core = Color::new(0.75, 0.98, 1.0, 0.90);
            draw_line(t_pt.x, t_pt.y, m_pt.x, m_pt.y, 2.0, teal);
            draw_line(m_pt.x, m_pt.y, b_pt.x, b_pt.y, 2.0, teal);
            draw_line(t_pt.x, t_pt.y, m_pt.x, m_pt.y, 0.9, core);
            draw_line(m_pt.x, m_pt.y, b_pt.x, b_pt.y, 0.9, core);
        } else {
            let dim = Color::new(0.32, 0.42, 0.45, 0.55);
            draw_line(t_pt.x, t_pt.y, m_pt.x, m_pt.y, 1.2, dim);
            draw_line(m_pt.x, m_pt.y, b_pt.x, b_pt.y, 1.2, dim);
        }
    }

    // 2. Attack Availability Indicator (right of plaque)
    let ax = top.x + 23.5;
    let ar = Rect::new(ax - 6.5, cy - 6.5, 13.0, 13.0);
    draw_rectangle(ar.x, ar.y, ar.w, ar.h, bg);
    let n = vec2(ax, cy - 4.2);
    let e = vec2(ax + 4.2, cy);
    let s = vec2(ax, cy + 4.2);
    let w = vec2(ax - 4.2, cy);
    if can_attack {
        let gold = Color::new(1.0, 0.82, 0.24, 1.0);
        let core = Color::new(1.0, 0.96, 0.68, 1.0);
        draw_rectangle_lines(ar.x, ar.y, ar.w, ar.h, 1.0, Color::new(0.95, 0.76, 0.22, 0.75));
        quad(n, e, s, w, gold);
        draw_circle(ax, cy, 1.6, core);
        // subtle crosshair ticks
        draw_line(ax, cy - 5.3, ax, cy - 3.2, 1.1, core);
        draw_line(ax, cy + 3.2, ax, cy + 5.3, 1.1, core);
        draw_line(ax - 5.3, cy, ax - 3.2, cy, 1.1, core);
        draw_line(ax + 3.2, cy, ax + 5.3, cy, 1.1, core);
    } else if !team_has_attack_quota {
        let red = Color::new(0.84, 0.28, 0.25, 0.90);
        draw_rectangle_lines(ar.x, ar.y, ar.w, ar.h, 1.0, Color::new(0.65, 0.22, 0.20, 0.65));
        draw_line(n.x, n.y, e.x, e.y, 1.2, red);
        draw_line(e.x, e.y, s.x, s.y, 1.2, red);
        draw_line(s.x, s.y, w.x, w.y, 1.2, red);
        draw_line(w.x, w.y, n.x, n.y, 1.2, red);
        draw_line(ax - 3.6, cy - 3.6, ax + 3.6, cy + 3.6, 1.5, red);
        draw_line(ax + 3.6, cy - 3.6, ax - 3.6, cy + 3.6, 1.5, red);
    } else {
        let grey = Color::new(0.46, 0.46, 0.46, 0.65);
        draw_rectangle_lines(ar.x, ar.y, ar.w, ar.h, 1.0, Color::new(0.30, 0.30, 0.30, 0.55));
        draw_line(n.x, n.y, e.x, e.y, 1.1, grey);
        draw_line(e.x, e.y, s.x, s.y, 1.1, grey);
        draw_line(s.x, s.y, w.x, w.y, 1.1, grey);
        draw_line(w.x, w.y, n.x, n.y, 1.1, grey);
    }
}
