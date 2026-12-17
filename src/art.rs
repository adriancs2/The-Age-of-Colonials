//! Shared art-style helpers. See ART_GUIDELINE.md.
#![allow(dead_code)]
use macroquad::prelude::*;

pub const TILE_W: f32 = 96.0;
pub const TILE_H: f32 = 48.0;

/// Direction light travels in screen space (from upper-left toward lower-right).
pub const LIGHT_DIR: Vec2 = Vec2::new(0.6, 0.8);

pub const SHADOW_TINT: Color = Color::new(0.10, 0.12, 0.20, 1.0);
pub const HIGHLIGHT_TINT: Color = Color::new(1.00, 0.95, 0.80, 1.0);
pub const CAST_SHADOW: Color = Color::new(0.05, 0.06, 0.10, 0.30);

// Palette anchors (muted, earthy)
pub const GRASS: Color = Color::new(0.38, 0.47, 0.24, 1.0);
pub const HILL_GRASS: Color = Color::new(0.45, 0.48, 0.27, 1.0);
pub const FOREST_FLOOR: Color = Color::new(0.24, 0.30, 0.16, 1.0);
pub const FOLIAGE: Color = Color::new(0.20, 0.30, 0.16, 1.0);
pub const ROCK: Color = Color::new(0.47, 0.45, 0.42, 1.0);
pub const SNOW: Color = Color::new(0.88, 0.90, 0.92, 1.0);
pub const SAND: Color = Color::new(0.78, 0.68, 0.48, 1.0);
pub const DEEP_WATER: Color = Color::new(0.10, 0.20, 0.30, 1.0);
pub const SHALLOW_WATER: Color = Color::new(0.24, 0.42, 0.45, 1.0);
pub const RIVER_WATER: Color = Color::new(0.22, 0.36, 0.42, 1.0);
pub const SWAMP: Color = Color::new(0.27, 0.30, 0.19, 1.0);
pub const MARSH: Color = Color::new(0.40, 0.45, 0.30, 1.0);
pub const TUNDRA: Color = Color::new(0.55, 0.55, 0.47, 1.0);
pub const MUD: Color = Color::new(0.30, 0.25, 0.18, 1.0);

// Uniform / material anchors
pub const FRENCH_BLUE: Color = Color::new(0.12, 0.18, 0.38, 1.0);
pub const WHITE_WOOL: Color = Color::new(0.86, 0.84, 0.78, 1.0);
pub const GOLD_BRAID: Color = Color::new(0.74, 0.60, 0.30, 1.0);
pub const LEATHER_BLACK: Color = Color::new(0.10, 0.09, 0.08, 1.0);
pub const SKIN: Color = Color::new(0.80, 0.64, 0.52, 1.0);
pub const HORSE_BAY: Color = Color::new(0.42, 0.25, 0.15, 1.0);

/// Linear mix a→b by t (alpha from a).
pub fn mix(a: Color, b: Color, t: f32) -> Color {
    Color::new(
        a.r + (b.r - a.r) * t,
        a.g + (b.g - a.g) * t,
        a.b + (b.b - a.b) * t,
        a.a,
    )
}

/// amount > 0 = lighter (toward warm highlight), < 0 = darker (toward cool shadow).
pub fn shade(c: Color, amount: f32) -> Color {
    if amount >= 0.0 {
        mix(c, HIGHLIGHT_TINT, amount.min(1.0))
    } else {
        mix(c, SHADOW_TINT, (-amount).min(1.0))
    }
}

pub fn with_alpha(c: Color, a: f32) -> Color {
    Color::new(c.r, c.g, c.b, a)
}

/// Deterministic hash → u32.
pub fn hash(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^= x >> 16;
    x
}

pub fn hash2(a: u32, b: u32) -> u32 {
    hash(a.wrapping_mul(0x9E37_79B1) ^ b)
}

/// Deterministic float in [0,1).
pub fn rand01(seed: u32, i: u32) -> f32 {
    (hash2(seed, i) & 0x00FF_FFFF) as f32 / 16_777_216.0
}

/// Small brightness variation of a colour, deterministic.
pub fn jitter(c: Color, seed: u32, i: u32, amount: f32) -> Color {
    shade(c, (rand01(seed, i) - 0.5) * 2.0 * amount)
}
