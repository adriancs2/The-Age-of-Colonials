# The Age of Colonials

![Game Cover Image - The Age of Colonials](https://raw.githubusercontent.com/adriancs2/The-Age-of-Colonials/refs/heads/main/website/hero-poster.jpg)

A turn-based colonial-era battle game written in Rust. Two armies of infantry, cavalry and
artillery meet on a grid of blocks: march, mass your fire into volleys, manage a shared gunpowder
reserve and a food supply, and fight through the fog of war.

**Play it in the browser:** https://ageofcolonials.com (Battle Simulator, Phase 1)

The same code builds two ways:

- **Windows native app** (`battle.exe`)
- **WebAssembly** (`battle.wasm`), the version on the website

## Features (Phase 1: battle simulator)

- Block-based battlefield with movement, ranges and straight-line artillery lanes
- Coordinated volleys: every extra shooter adds accuracy and damage
- One gunpowder reserve per army (muskets and carbines 1, cannon 10 per shot), never refilled;
  without powder, infantry and cavalry fight on with bayonet and saber
- Food: every soldier eats each turn; an army that runs out of food loses
- Fog of war, with blind artillery fire into hidden rows
- Ten nations, each with its own battle modifiers
- Eight AI commanders (Greedy, Aggressor, Gunline, Flanker, Attrition, Opportunist, General,
  Marshal), from a simple greedy player to a planner that looks two rounds ahead
- Per-nation and war music, sound effects, deployment phase with reserves

The full rules are on the website and in [docs/BATTLE.md](docs/BATTLE.md).

## Building

Requires Rust (the version is pinned in `rust-toolchain.toml`).

```powershell
# Windows app
cargo run --release --bin battle

# WebAssembly build for the website
rustup target add wasm32-unknown-unknown
cargo build --release --bin battle --target wasm32-unknown-unknown
Copy-Item target\wasm32-unknown-unknown\release\battle.wasm website\play\battle.wasm
```

The website is plain HTML in `website/`; serve that folder with any static web server and open
`play/index.html`. The browser version loads its sounds over HTTP from `website/play/sounds/`
and keeps settings in the browser's localStorage.

Tests:

```powershell
cargo test --bin battle
cargo test --lib
```

## Project layout

| Path | What it is |
|---|---|
| `src/bin/battle/` | The battle simulator: rules (`sim.rs`), AI scripts (`ai/`), drawing, sound, music |
| `src/engine/` | Engine for the future campaign (map) game |
| `src/bin/battle_ai_lab.rs` | Tool that pits AI scripts against each other |
| `assets/`, `sounds/` | Fonts, sound effects and music for the desktop build |
| `website/` | Website and the browser build (`website/play/`) |
| `docs/` | Design notes: rules, AI strategy study, balance, logistics |

## Credits

| Role | |
|---|---|
| Director | adriancs |
| Research Assistant | Gemini 4 Neon · Gemini 4 Hydrogen · Opus 5.5 · Sonnet 5.5 |
| Tech Stack | Rust → Windows native app (EXE) · Rust → WebAssembly (WASM) · Plain HTML, CSS & JavaScript (Website) |
| Tools | Claude Desktop · Google Antigravity · mcp-browser |
| Programming | Opus 5.5, Gemini 4 Neon, Sonnet 5.5 |
| Visual Art Programming | Opus 5.5 · Gemini 4 Neon |
| Music | Google Flow Music · automated by Gemini 4 Neon and Opus 5.5 |
| Sound Effects | [Myinstants](https://www.myinstants.com/) · [Pixabay](https://pixabay.com/) |
| Website | Gemini 4 Neon · Opus 5.5 |
| Website Arts | Google Nano Banana 3 · automated by Gemini 4 Neon |

## License

**Public domain**, under [The Unlicense](LICENSE): use, copy, modify, publish or sell any of
it, for any purpose, with no conditions and no attribution required. This covers the code, the
game's sounds, music and art, the website and the documents in this repository.

Exceptions (they keep their own licenses):

- `assets/fonts/PTSerif-Regular.ttf`: PT Serif by ParaType, under the SIL Open Font License 1.1
  (see `assets/fonts/PTSerif-OFL.txt`).
- The Rust libraries the game is built with (macroquad and others, listed in `Cargo.toml` /
  `Cargo.lock`) are downloaded at build time and stay under their own licenses.
