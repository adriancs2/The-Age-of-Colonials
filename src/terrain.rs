//! Terrain art. OWNED BY TERRAIN AGENT. Keep the public API signatures unchanged.
#![allow(dead_code)]
use crate::art::*;
use macroquad::prelude::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Terrain {
    Grassland,
    Hills,
    River,
    Forest,
    Mountain,
    Desert,
    DeepOcean,
    CoastShallows,
    Tundra,
    Arctic,
}

/// Info about the 4 edge neighbours, so the tile may blend shorelines / river banks.
/// Order: [north-east, south-east, south-west, north-west] diamond edges.
#[derive(Clone, Copy, Debug)]
pub struct Neighbors {
    pub edges: [Terrain; 4],
}

// ---------------------------------------------------------------------------
// Iso-space helpers. A tile is parametrised by (a, b) in [0,1]^2:
// (0,0)=top, (1,0)=right, (1,1)=bottom, (0,1)=left.
// Edges: NE = b=0, SE = a=1, SW = b=1, NW = a=0.
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct Tile {
    cx: f32,
    cy: f32,
    hw: f32,
    hh: f32,
}

impl Tile {
    fn p(&self, a: f32, b: f32) -> Vec2 {
        vec2(self.cx + (a - b) * self.hw, self.cy - self.hh + (a + b) * self.hh)
    }
    /// Axis-aligned (in a,b) rectangle as a quad.
    fn rect(&self, a0: f32, b0: f32, a1: f32, b1: f32, c: Color) {
        let p0 = self.p(a0, b0);
        let p1 = self.p(a1, b0);
        let p2 = self.p(a1, b1);
        let p3 = self.p(a0, b1);
        draw_triangle(p0, p1, p2, c);
        draw_triangle(p0, p2, p3, c);
    }
    /// Soft blob (ellipse flattened to iso) at (a,b), radius r in tile-width units.
    fn blob(&self, a: f32, b: f32, r: f32, c: Color) {
        let q = self.p(a, b);
        draw_ellipse(q.x, q.y, r * self.hw, r * self.hh, 0.0, c);
    }
    /// Strip along edge e of depth d.
    fn edge_strip(&self, e: usize, d: f32, c: Color) {
        match e {
            0 => self.rect(0.0, 0.0, 1.0, d, c),
            1 => self.rect(1.0 - d, 0.0, 1.0, 1.0, c),
            2 => self.rect(0.0, 1.0 - d, 1.0, 1.0, c),
            _ => self.rect(0.0, 0.0, d, 1.0, c),
        }
    }
    /// Channel from tile centre to edge e midpoint with half-width w.
    fn channel(&self, e: usize, w: f32, c: Color) {
        let (lo, hi) = (0.5 - w, 0.5 + w);
        match e {
            0 => self.rect(lo, 0.0, hi, hi, c),
            1 => self.rect(lo, lo, 1.0, hi, c),
            2 => self.rect(lo, lo, hi, 1.0, c),
            _ => self.rect(0.0, lo, hi, hi, c),
        }
    }
}

fn is_water(t: Terrain) -> bool {
    matches!(t, Terrain::DeepOcean | Terrain::CoastShallows)
}

fn connects_river(t: Terrain) -> bool {
    matches!(t, Terrain::River | Terrain::DeepOcean | Terrain::CoastShallows)
}

fn base_color(t: Terrain) -> Color {
    match t {
        Terrain::Grassland => GRASS,
        Terrain::Hills => HILL_GRASS,
        Terrain::River => GRASS,
        Terrain::Forest => FOREST_FLOOR,
        Terrain::Mountain => mix(ROCK, HILL_GRASS, 0.35),
        Terrain::Desert => SAND,
        Terrain::DeepOcean => DEEP_WATER,
        Terrain::CoastShallows => SHALLOW_WATER,
        Terrain::Tundra => TUNDRA,
        Terrain::Arctic => SNOW,
    }
}

/// Pass 1: flat ground diamond (drawn back-to-front, before any feature).
/// (cx, cy) = diamond centre in screen px; scale = zoom; seed = per-tile stable seed;
/// time = seconds, for gentle water animation.
pub fn draw_ground(t: Terrain, cx: f32, cy: f32, scale: f32, seed: u32, time: f32, n: &Neighbors) {
    let tile = Tile {
        cx,
        cy,
        hw: TILE_W * 0.5 * scale,
        hh: TILE_H * 0.5 * scale,
    };
    let base = jitter(base_color(t), seed, 0, 0.025);
    // Slightly oversized base hides sub-pixel seams between tiles.
    let g = Tile {
        hw: tile.hw + 0.6,
        hh: tile.hh + 0.4,
        ..tile
    };
    g.rect(0.0, 0.0, 1.0, 1.0, base);

    // Painterly mottling: soft interior patches (kept away from edges => seamless).
    let (patch_n, amt) = match t {
        Terrain::DeepOcean | Terrain::CoastShallows => (3, 0.06),
        Terrain::Arctic => (4, 0.06),
        _ => (6, 0.10),
    };
    for i in 0..patch_n {
        let a = 0.2 + rand01(seed, 10 + i) * 0.6;
        let b = 0.2 + rand01(seed, 30 + i) * 0.6;
        let r = 0.12 + rand01(seed, 50 + i) * 0.18;
        let s = (rand01(seed, 70 + i) - 0.5) * 2.0 * amt;
        tile.blob(a, b, r, with_alpha(shade(base, s), 0.55));
    }

    match t {
        Terrain::DeepOcean | Terrain::CoastShallows => draw_water(t, &tile, seed, time, n),
        Terrain::River => draw_river(&tile, seed, time, n),
        Terrain::Desert => {
            // wind ripples
            for i in 0..3 {
                let b = 0.25 + i as f32 * 0.22 + rand01(seed, 90 + i) * 0.05;
                let p0 = tile.p(0.2, b);
                let p1 = tile.p(0.8, b);
                draw_line(p0.x, p0.y, p1.x, p1.y, 1.2 * scale, with_alpha(shade(SAND, -0.18), 0.35));
            }
        }
        _ => {}
    }

    // Shorelines on land tiles.
    if !is_water(t) {
        for e in 0..4 {
            if is_water(n.edges[e]) {
                tile.edge_strip(e, 0.22, with_alpha(SAND, 0.45));
                tile.edge_strip(e, 0.12, with_alpha(shade(SAND, 0.08), 0.8));
                tile.edge_strip(e, 0.04, with_alpha(shade(SAND, -0.15), 0.7));
            }
        }
    }
}

fn draw_water(t: Terrain, tile: &Tile, seed: u32, time: f32, n: &Neighbors) {
    let deep = t == Terrain::DeepOcean;
    // Shallow shelf toward neighbouring shallows / land.
    for e in 0..4 {
        let nt = n.edges[e];
        if deep && nt == Terrain::CoastShallows {
            tile.edge_strip(e, 0.3, with_alpha(SHALLOW_WATER, 0.25));
        } else if !is_water(nt) {
            tile.edge_strip(e, 0.30, with_alpha(mix(SHALLOW_WATER, SAND, 0.35), 0.35));
            tile.edge_strip(e, 0.14, with_alpha(mix(SHALLOW_WATER, SAND, 0.6), 0.55));
            // animated foam line
            let f = 0.06 + 0.03 * (time * 1.3 + seed as f32 * 0.01 + e as f32).sin();
            tile.edge_strip(e, f, with_alpha(WHITE_WOOL, 0.35));
        }
    }
    // Gentle glints / ripple strokes.
    let k = if deep { 3 } else { 4 };
    for i in 0..k {
        let ph = rand01(seed, 200 + i) * 6.283;
        let a = 0.2 + rand01(seed, 210 + i) * 0.6 + 0.04 * (time * 0.4 + ph).sin();
        let b = 0.2 + rand01(seed, 220 + i) * 0.6;
        let alpha = 0.10 + 0.10 * (time * 0.9 + ph).sin().max(0.0);
        let p0 = tile.p(a, b);
        let len = tile.hw * 0.18;
        draw_line(p0.x - len * 0.5, p0.y, p0.x + len * 0.5, p0.y, tile.hh * 0.05, with_alpha(HIGHLIGHT_TINT, alpha));
    }
}

fn draw_river(tile: &Tile, seed: u32, time: f32, n: &Neighbors) {
    let w = 0.16 + rand01(seed, 300) * 0.02;
    let mut conn = [false; 4];
    for (e, c) in conn.iter_mut().enumerate() {
        *c = connects_river(n.edges[e]);
    }
    let any = conn.iter().any(|&c| c);
    let bank = with_alpha(mix(MUD, SAND, 0.3), 0.9);
    let wet = shade(MUD, -0.1);
    let water = RIVER_WATER;
    if !any {
        tile.blob(0.5, 0.5, 0.42, bank);
        tile.blob(0.5, 0.5, 0.34, water);
    } else {
        // banks, damp edge, water, deeper core
        for (ww, c) in [(w + 0.07, bank), (w + 0.025, wet), (w, water), (w * 0.45, shade(water, -0.2))] {
            tile.rect(0.5 - ww, 0.5 - ww, 0.5 + ww, 0.5 + ww, c);
            for e in 0..4 {
                if conn[e] {
                    tile.channel(e, ww, c);
                }
            }
        }
    }
    // drifting glints along the water
    for i in 0..3 {
        let ph = rand01(seed, 310 + i) * 6.283;
        let o = (time * 0.5 + ph).sin() * 0.05;
        let q = tile.p(0.5 + o, 0.5 - o + (i as f32 - 1.0) * 0.08);
        let alpha = 0.12 + 0.1 * (time * 1.1 + ph).sin().max(0.0);
        draw_line(q.x - tile.hw * 0.06, q.y, q.x + tile.hw * 0.06, q.y, tile.hh * 0.04, with_alpha(HIGHLIGHT_TINT, alpha));
    }
}

// ---------------------------------------------------------------------------
// Features
// ---------------------------------------------------------------------------

fn cast_shadow(x: f32, y: f32, w: f32, h: f32) {
    draw_ellipse(x + w * 0.25, y + h * 0.2, w, h, 0.0, CAST_SHADOW);
}

/// Vertical-split triangle: left half lit, right half shadowed.
fn lit_triangle(apex: Vec2, bl: Vec2, br: Vec2, c: Color, lit: f32, dark: f32) {
    let mid = vec2(apex.x, (bl.y + br.y) * 0.5);
    draw_triangle(apex, bl, mid, shade(c, lit));
    draw_triangle(apex, mid, br, shade(c, dark));
}

fn conifer(x: f32, y: f32, s: f32, seed: u32, i: u32) {
    let h = (30.0 + rand01(seed, i) * 14.0) * s;
    let w = h * 0.42;
    let c = jitter(mix(FOLIAGE, SHADOW_TINT, 0.15), seed, i + 1, 0.06);
    cast_shadow(x, y, w * 0.6, w * 0.22);
    draw_rectangle(x - 1.2 * s, y - h * 0.18, 2.4 * s, h * 0.18, shade(MUD, -0.2));
    for k in 0..3 {
        let kf = k as f32;
        let base_y = y - h * (0.12 + kf * 0.27);
        let ww = w * (1.0 - kf * 0.25) * 0.5;
        let apex = vec2(x, base_y - h * 0.45);
        lit_triangle(apex, vec2(x - ww, base_y), vec2(x + ww, base_y + ww * 0.1), c, 0.10 + kf * 0.04, -0.35);
    }
}

fn broadleaf(x: f32, y: f32, s: f32, seed: u32, i: u32) {
    let h = (24.0 + rand01(seed, i) * 10.0) * s;
    let r = h * 0.3;
    let c = jitter(mix(FOLIAGE, HILL_GRASS, 0.3), seed, i + 1, 0.06);
    cast_shadow(x, y, r * 1.1, r * 0.4);
    draw_rectangle(x - 1.5 * s, y - h * 0.45, 3.0 * s, h * 0.45, shade(MUD, -0.1));
    let cy = y - h * 0.6;
    draw_circle(x + r * 0.2, cy + r * 0.15, r, shade(c, -0.35));
    draw_circle(x - r * 0.1, cy - r * 0.05, r * 0.85, c);
    draw_circle(x - r * 0.35, cy - r * 0.35, r * 0.5, shade(c, 0.15));
}

fn rock(x: f32, y: f32, r: f32, c: Color) {
    cast_shadow(x, y, r * 1.1, r * 0.45);
    draw_circle(x, y - r * 0.4, r, shade(c, -0.3));
    draw_circle(x - r * 0.25, y - r * 0.6, r * 0.65, shade(c, 0.12));
}

/// Pass 2: upright features (trees, hill mounds, peaks, reeds, ice ridges).
/// Called back-to-front, interleaved with units by depth. Anchored at tile centre.
pub fn draw_feature(t: Terrain, cx: f32, cy: f32, scale: f32, seed: u32, time: f32) {
    let _ = time;
    let s = scale;
    let tile = Tile {
        cx,
        cy,
        hw: TILE_W * 0.5 * scale,
        hh: TILE_H * 0.5 * scale,
    };
    match t {
        Terrain::Hills => {
            let k = 2 + (rand01(seed, 1) > 0.5) as u32;
            let mut spots = [(0.35, 0.40), (0.62, 0.55), (0.45, 0.68)];
            spots.sort_by(|a, b| (a.0 + a.1).partial_cmp(&(b.0 + b.1)).unwrap());
            for i in 0..k as usize {
                let (a, b) = spots[i];
                let p = tile.p(a + (rand01(seed, 5 + i as u32) - 0.5) * 0.1, b);
                let w = (22.0 + rand01(seed, 10 + i as u32) * 8.0) * s;
                let h = w * 0.55;
                let c = jitter(HILL_GRASS, seed, 20 + i as u32, 0.05);
                cast_shadow(p.x, p.y, w * 1.05, h * 0.45);
                draw_ellipse(p.x, p.y - h * 0.35, w, h, 0.0, shade(c, -0.28));
                draw_ellipse(p.x - w * 0.18, p.y - h * 0.48, w * 0.78, h * 0.8, 0.0, c);
                draw_ellipse(p.x - w * 0.35, p.y - h * 0.7, w * 0.4, h * 0.4, 0.0, with_alpha(shade(c, 0.18), 0.8));
                // ground contact
                draw_ellipse(p.x, p.y, w * 0.95, h * 0.18, 0.0, with_alpha(shade(c, -0.2), 0.5));
            }
        }
        Terrain::Mountain => {
            let peaks = [(-0.32, 0.05, 0.75), (0.25, 0.10, 0.85), (-0.02, -0.02, 1.0)];
            cast_shadow(cx + 6.0 * s, cy, 44.0 * s, 14.0 * s);
            for (i, &(ox, oy, hs)) in peaks.iter().enumerate() {
                let iu = i as u32;
                let h = (52.0 + rand01(seed, 40 + iu) * 18.0) * s * hs;
                let w = h * 0.62;
                let bx = cx + ox * tile.hw * 1.2;
                let by = cy + oy * tile.hh + 6.0 * s;
                let ax = bx + (rand01(seed, 50 + iu) - 0.5) * w * 0.3;
                let apex = vec2(ax, by - h);
                let c = jitter(ROCK, seed, 60 + iu, 0.06);
                let mid = vec2(ax + w * 0.08, by + 2.0 * s);
                draw_triangle(apex, vec2(bx - w, by), mid, shade(c, 0.12));
                draw_triangle(apex, mid, vec2(bx + w, by), shade(c, -0.38));
                // a mid-slope facet for structure
                let fp = vec2(ax - w * 0.45, by - h * 0.35);
                draw_triangle(apex, fp, vec2(ax - w * 0.15, by - h * 0.25), shade(c, 0.22));
                // snow cap
                let sh = 0.32;
                let l = apex.lerp(vec2(bx - w, by), sh);
                let r = apex.lerp(vec2(bx + w, by), sh);
                let m = apex.lerp(mid, sh * 1.15);
                draw_triangle(apex, l, m, SNOW);
                draw_triangle(apex, m, r, shade(SNOW, -0.3));
            }
        }
        Terrain::Forest => {
            let k = 3 + (hash(seed) % 4);
            let mut pts: Vec<(f32, f32, u32)> = (0..k)
                .map(|i| (0.2 + rand01(seed, 100 + i) * 0.6, 0.2 + rand01(seed, 120 + i) * 0.6, i))
                .collect();
            pts.sort_by(|a, b| (a.0 + a.1).partial_cmp(&(b.0 + b.1)).unwrap());
            let mostly_conifer = rand01(seed, 140) > 0.4;
            for (a, b, i) in pts {
                let p = tile.p(a, b);
                let con = (rand01(seed, 150 + i) > 0.3) == mostly_conifer;
                if con {
                    conifer(p.x, p.y, s, seed, 200 + i * 3);
                } else {
                    broadleaf(p.x, p.y, s, seed, 200 + i * 3);
                }
            }
        }
        Terrain::Tundra => {
            for i in 0..3 {
                let q = tile.p(0.2 + rand01(seed, 30 + i) * 0.6, 0.2 + rand01(seed, 40 + i) * 0.6);
                if rand01(seed, 50 + i) > 0.5 {
                    rock(q.x, q.y, (2.5 + rand01(seed, 60 + i) * 2.0) * s, ROCK);
                } else {
                    let c = mix(FOLIAGE, TUNDRA, 0.4);
                    draw_ellipse(q.x, q.y - 1.5 * s, 4.0 * s, 2.5 * s, 0.0, shade(c, -0.2));
                    draw_ellipse(q.x - 1.0 * s, q.y - 2.2 * s, 2.5 * s, 1.6 * s, 0.0, shade(c, 0.1));
                }
            }
        }
        Terrain::Arctic => {
            for i in 0..2 {
                let q = tile.p(0.3 + rand01(seed, 30 + i) * 0.4, 0.3 + rand01(seed, 40 + i) * 0.4);
                let w = (14.0 + rand01(seed, 50 + i) * 8.0) * s;
                let h = w * 0.45;
                cast_shadow(q.x, q.y, w * 0.8, h * 0.3);
                let apex = vec2(q.x - w * 0.15, q.y - h);
                lit_triangle(apex, vec2(q.x - w, q.y), vec2(q.x + w * 0.8, q.y), SNOW, 0.05, -0.28);
                draw_ellipse(q.x, q.y, w * 0.9, h * 0.2, 0.0, with_alpha(shade(SNOW, -0.15), 0.6));
            }
        }
        Terrain::Desert => {
            let q = tile.p(0.45, 0.45);
            let w = (24.0 + rand01(seed, 1) * 8.0) * s;
            let h = w * 0.22;
            draw_ellipse(q.x + w * 0.1, q.y, w, h, 0.0, shade(SAND, -0.15));
            draw_ellipse(q.x - w * 0.15, q.y - h * 0.3, w * 0.75, h * 0.75, 0.0, shade(SAND, 0.1));
            if rand01(seed, 2) > 0.6 {
                let r = tile.p(0.7, 0.65);
                rock(r.x, r.y, 3.5 * s, mix(ROCK, SAND, 0.3));
            }
        }
        Terrain::Grassland => {
            let k = hash(seed) % 4;
            for i in 0..k {
                let q = tile.p(0.2 + rand01(seed, 30 + i) * 0.6, 0.2 + rand01(seed, 40 + i) * 0.6);
                let c = jitter(shade(GRASS, -0.1), seed, 50 + i, 0.1);
                for j in 0..3 {
                    let dx = (j as f32 - 1.0) * 1.5 * s;
                    draw_line(q.x, q.y, q.x + dx * 1.4, q.y - 4.0 * s, 1.0 * s, if j == 0 { shade(c, 0.15) } else { c });
                }
                if rand01(seed, 60 + i) > 0.75 {
                    draw_circle(q.x + 2.0 * s, q.y - 3.0 * s, 0.9 * s, Color::new(0.78, 0.72, 0.45, 0.9));
                }
            }
        }
        _ => {}
    }
}

/// Movement cost multiplier (1.0 = normal). f32::INFINITY = impassable for land units.
pub fn move_cost(t: Terrain) -> f32 {
    match t {
        Terrain::DeepOcean | Terrain::CoastShallows => f32::INFINITY,
        Terrain::Mountain => 3.0,
        Terrain::Hills | Terrain::Forest => 1.8,
        Terrain::River => 1.5,
        _ => 1.0,
    }
}
