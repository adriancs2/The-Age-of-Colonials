# The Age of Colonials — Unified Art Guideline (PoC)

All terrain and unit art is drawn procedurally in Rust with macroquad 2D primitives,
but must *read as 3D*: lit volumes, cast shadows, depth. Every artist/agent follows this.

## Tone
- Grounded, historical, painterly-realistic. Think 18th-century oil paintings and
  period military maps, not mobile games.
- **No cartoon / childish look**: no thick black outlines, no oversized heads,
  no big round eyes, no candy colours, no bouncy squash-and-stretch.
- Realistic proportions: a human figure is ~7–7.5 heads tall.

## Projection
- Isometric 2:1 ("45° view"). Tile diamond: width `TILE_W` = 96 px, height `TILE_H` = 48 px
  at zoom 1.0. All drawing functions receive a `scale` (zoom) and must multiply sizes by it.
- Tile functions receive the diamond **centre** in screen pixels.
- Upright objects (trees, peaks, figures) are anchored at their **ground contact point**.

## Light
- One light source for everything: from the **upper-left (north-west), high sun**.
  Use `art::LIGHT_DIR` (screen-space direction the light travels toward: right & down).
- Lit faces: left/top. Shadow faces: right/bottom. Shade = base colour mixed toward
  `art::SHADOW_TINT` (cool, bluish-dark), never pure black.
- Cast shadows: soft, semi-transparent (`art::CAST_SHADOW` alpha ~0.30), flattened
  ellipses/polygons offset toward lower-right.
- Highlights: base colour mixed toward `art::HIGHLIGHT_TINT` (warm), subtle.

## Palette
- Muted, slightly desaturated, earthy. Use the constants in `src/art.rs` as anchors;
  derive variations with `art::mix`, `art::shade`, `art::jitter`.
- Saturation ceiling: avoid any channel combo that looks neon. Uniform colours (French blue,
  British red) should be deep and dyed-wool-like, not primary.

## Texture & detail
- Build texture from many small, low-contrast marks (grass tufts, sand ripples, rock
  strata, wave glints), placed with deterministic pseudo-random from `art::hash`
  so tiles don't flicker frame to frame.
- Edges: no outlines. If separation is needed use a slightly darker tone of the same hue,
  1 px, low alpha.
- Animation (water, flags, walking) is gentle and slow.

## Tech rules
- macroquad 0.4 only (`draw_triangle`, `draw_circle`, `draw_ellipse`, `draw_poly`,
  `draw_line`, `draw_rectangle`, `draw_triangle_lines` ...). No image files.
- Must stay fast: a tile should cost at most a few dozen draw calls at zoom 1.
- Only use helpers from `src/art.rs` plus your own private helpers in your file.
