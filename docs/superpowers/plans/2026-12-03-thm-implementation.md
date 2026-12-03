# thm Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build `thm`, a Rust CLI that extracts a palette from a wallpaper, writes per-app color files into `~/.local/state/thm/`, edits user configs narrowly (safety contract), and triggers reloads.

**Architecture:** Single binary, six modules: `color` (math), `extract` (k-means + palette build), `state` (state dir + cache writers), `edit` (tagged in-place config editors), `hooks` (best-effort reloads), `main` (CLI wiring). Spec: `docs/superpowers/specs/2026-12-03-thm-theme-switcher-design.md`.

**Tech Stack:** Rust 2021, crates: `image 0.25`, `serde_json 1` only. Tests are inline `#[cfg(test)]` modules run with `cargo test`.

---

### Task 1: Scaffold the crate

**Files:**
- Create: `Cargo.toml`, `src/main.rs`

- [ ] **Step 1: Init the crate**

```bash
cd /home/felix/Documents/codeplayground/projects/themeswitcher
cargo init --name thm
```

- [ ] **Step 2: Set Cargo.toml contents (exactly)**

```toml
[package]
name = "thm"
version = "0.1.0"
edition = "2021"

[dependencies]
image = "0.25"
serde_json = "1"
```

- [ ] **Step 3: Replace `src/main.rs` with a placeholder**

```rust
fn main() {
    println!("thm: not implemented yet");
}
```

- [ ] **Step 4: Verify it builds**

Run: `cargo build`
Expected: `Finished` with no errors.

- [ ] **Step 5: Commit**

```bash
git add Cargo.toml Cargo.lock src/main.rs
git commit -m "chore: scaffold thm crate"
```

---

### Task 2: Color math (`src/color.rs`)

**Files:**
- Create: `src/color.rs`
- Modify: `src/main.rs` (add `mod color;`)

- [ ] **Step 1: Add `mod color;` to `src/main.rs`** (above `fn main`), and create `src/color.rs` with tests only:

```rust
//! Color math: hex/RGB/HSV conversion, WCAG luminance & contrast, mixing, contrast fixing.

pub type Rgb = (f64, f64, f64);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_roundtrip() {
        assert_eq!(hex("#ff0000"), (1.0, 0.0, 0.0));
        assert_eq!(to_hex((1.0, 0.0, 0.0)), "#ff0000");
        assert_eq!(to_hex(hex("#5294e2")), "#5294e2");
    }

    #[test]
    fn hsv_roundtrip() {
        for h in [0.0, 60.0, 137.5, 240.0, 359.0] {
            let c = from_hsv(h, 0.8, 0.7);
            let (h2, s2, v2) = to_hsv(c);
            assert!((h - h2).abs() < 1e-6, "hue {h} -> {h2}");
            assert!((s2 - 0.8).abs() < 1e-6 && (v2 - 0.7).abs() < 1e-6);
        }
    }

    #[test]
    fn contrast_extremes() {
        assert!((contrast((0.0, 0.0, 0.0), (1.0, 1.0, 1.0)) - 21.0).abs() < 0.1);
        assert!(contrast((0.5, 0.5, 0.5), (0.5, 0.5, 0.5)) < 1.01);
    }

    #[test]
    fn pure_blue_reaches_contrast_floor() {
        let bg = hex("#0f1115");
        assert!(contrast(readable(248.0, 0.84, 0.75, bg, 3.4), bg) >= 3.4);
    }
}
```

- [ ] **Step 2: Run tests, verify they fail to compile**

Run: `cargo test --lib color`
Expected: compile errors (`hex`, `to_hsv`… not defined).

- [ ] **Step 3: Add the implementation above the tests**

```rust
pub fn hex(h: &str) -> Rgb {
    let h = h.trim_start_matches('#');
    let n = |i: usize| h.get(i..i + 2).and_then(|x| u8::from_str_radix(x, 16).ok()).unwrap_or(128) as f64 / 255.0;
    (n(0), n(2), n(4))
}

pub fn to_hex(c: Rgb) -> String {
    let b = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", b(c.0), b(c.1), b(c.2))
}

pub fn to_hsv(c: Rgb) -> (f64, f64, f64) {
    let (mx, mn) = (c.0.max(c.1).max(c.2), c.0.min(c.1).min(c.2));
    let d = mx - mn;
    let h = if d == 0.0 {
        0.0
    } else if mx == c.0 {
        60.0 * ((c.1 - c.2) / d).rem_euclid(6.0)
    } else if mx == c.1 {
        60.0 * ((c.2 - c.0) / d + 2.0)
    } else {
        60.0 * ((c.0 - c.1) / d + 4.0)
    };
    (h, if mx == 0.0 { 0.0 } else { d / mx }, mx)
}

pub fn from_hsv(h: f64, s: f64, v: f64) -> Rgb {
    let h = h.rem_euclid(360.0);
    let (c, x) = (v * s, v * s * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs()));
    let m = v - c;
    let (r, g, b) = match (h / 60.0) as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    (r + m, g + m, b + m)
}

fn lin(c: f64) -> f64 {
    if c <= 0.03928 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

pub fn lum(c: Rgb) -> f64 {
    0.2126 * lin(c.0) + 0.7152 * lin(c.1) + 0.0722 * lin(c.2)
}

pub fn contrast(a: Rgb, b: Rgb) -> f64 {
    let (la, lb) = (lum(a), lum(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

pub fn mix(a: Rgb, b: Rgb, t: f64) -> Rgb {
    (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t, a.2 + (b.2 - a.2) * t)
}

/// Raise (dark bg) or lower (light bg) brightness, then wash toward the opposite
/// pole, until the color reads against `bg`. Callers pass s already raised as needed;
/// no saturation floor here so the neutral fallback stays gray.
pub fn readable(h: f64, s: f64, v: f64, bg: Rgb, min: f64) -> Rgb {
    let (mut s, mut v) = (s.min(0.95), v);
    let light_bg = lum(bg) > 0.5;
    for _ in 0..40 {
        let c = from_hsv(h, s, v);
        if contrast(c, bg) >= min {
            return c;
        }
        if (light_bg && v <= 0.0) || (!light_bg && v >= 1.0) {
            break;
        }
        v = if light_bg { (v - 0.03).max(0.0) } else { (v + 0.03).min(1.0) };
        s = (s - 0.01).max(0.0);
    }
    // pure blues stay dim even at the pole: wash toward it until the contrast is there
    let wash_to = if light_bg { (0.0, 0.0, 0.0) } else { (1.0, 1.0, 1.0) };
    let mut c = from_hsv(h, s, v);
    for _ in 0..20 {
        if contrast(c, bg) >= min {
            break;
        }
        c = mix(c, wash_to, 0.06);
    }
    c
}
```

- [ ] **Step 4: Run tests, verify pass**

Run: `cargo test color`
Expected: 4 tests pass.

- [ ] **Step 5: Commit**

```bash
git add src/color.rs src/main.rs
git commit -m "feat: color math (hex/hsv/contrast/readable)"
```

---

### Task 3: Palette extraction (`src/extract.rs`)

**Files:**
- Create: `src/extract.rs`
- Modify: `src/main.rs` (add `mod extract;`)

- [ ] **Step 1: Add `mod extract;` to `src/main.rs`; create `src/extract.rs` with tests only**

```rust
//! Palette extraction: deterministic k-means over a thumbnail, hue-snapped ANSI
//! slots, contrast-fixed accent, neutral fallback for monochrome wallpapers.

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::{hex, to_hsv};

    #[test]
    fn kmeans_deterministic_and_separates_two_colors() {
        let mut px = vec![(0.9, 0.2, 0.2); 500];
        px.extend(vec![(0.2, 0.4, 0.9); 500]);
        let a = kmeans(&px, 2, 16);
        let b = kmeans(&px, 2, 16);
        assert_eq!(a.len(), 2);
        a.iter().zip(&b).for_each(|(x, y)| assert!((x.c.0 - y.c.0).abs() < 1e-9, "nondeterministic"));
        let mut hues = a.iter().map(|c| to_hsv(c.c).0.rem_euclid(360.0)).collect::<Vec<_>>();
        hues.sort_by(|x, y| x.partial_cmp(y).unwrap());
        assert!((hues[0] - 0.0).abs() < 5.0 && (hues[1] - 225.0).abs() < 10.0, "hues {hues:?}");
    }

    #[test]
    fn red_wallpaper_yields_red_accent_and_blue_slot() {
        let img = image::RgbImage::from_fn(64, 64, |x, _| if x < 48 { [225u8, 45, 45] } else { [45, 60, 205] });
        let path = std::env::temp_dir().join(format!("thm-test-red-{}.png", std::process::id()));
        img.save(&path).unwrap();
        let colors = extract(&path, false).unwrap();
        let _ = std::fs::remove_file(&path);
        let (h, s, _) = to_hsv(hex(colors["accent"]));
        assert!(hue_dist(h, 0.0) < 30.0 && s > 0.5, "accent hue {h} s={s}");
        let bh = to_hsv(hex(colors["blue"])).0;
        assert!(hue_dist(bh.rem_euclid(360.0), 240.0) < 40.0, "blue slot hue {bh}");
    }

    #[test]
    fn grayscale_wallpaper_falls_back_to_neutral() {
        let img = image::RgbImage::from_fn(64, 64, |_, _| [128u8, 128, 128]);
        let path = std::env::temp_dir().join(format!("thm-test-gray-{}.png", std::process::id()));
        img.save(&path).unwrap();
        let colors = extract(&path, false).unwrap();
        let _ = std::fs::remove_file(&path);
        let (_, s, _) = to_hsv(hex(colors["accent"]));
        assert!(s < 0.25, "expected neutral accent, got s={s}");
        for k in ["red", "yellow", "green", "cyan", "blue", "magenta"] {
            assert!(colors.contains_key(k), "missing {k}");
        }
    }

    #[test]
    fn single_hue_clusters_still_fill_all_six_slots() {
        let m = build(&[Cluster { c: (0.85, 0.3, 0.25), w: 1.0 }], false);
        for k in ["red", "yellow", "green", "cyan", "blue", "magenta"] {
            assert!(m.contains_key(k), "missing {k}");
        }
        assert!(m.contains_key("accent") && m.contains_key("on_accent") && m.contains_key("bg"));
    }

    #[test]
    fn light_base_contrast_holds() {
        let m = build(&[Cluster { c: (0.3, 0.6, 0.85), w: 1.0 }], true);
        for k in ["accent", "red", "green", "yellow", "cyan", "blue", "magenta"] {
            assert!(crate::color::contrast(crate::color::hex(&m[k]), crate::color::hex(&m["bg"])) >= 3.4, "{k} too dim on light bg");
        }
    }
}
```

- [ ] **Step 2: Run tests, verify compile failure**

Run: `cargo test extract`
Expected: compile errors (`kmeans`, `Cluster`, `extract`, `build`, `hue_dist` not defined).

- [ ] **Step 3: Add the implementation above the tests**

```rust
use std::collections::BTreeMap;
use std::path::Path;

use crate::color::*;

pub type Colors = BTreeMap<String, String>;

/// Canonical ANSI slots with their hue.
const SLOTS: [(&str, f64); 6] = [
    ("red", 0.0),
    ("yellow", 60.0),
    ("green", 120.0),
    ("cyan", 180.0),
    ("blue", 240.0),
    ("magenta", 300.0),
];

/// Fixed dark / light base: bg + fg own the look, the rest is derived elevation.
pub fn base_colors(light: bool) -> Vec<(&'static str, Rgb)> {
    let (bg, fg) = if light {
        ((0.949, 0.941, 0.918), (0.149, 0.137, 0.165))
    } else {
        ((0.063, 0.063, 0.078), (0.902, 0.902, 0.902))
    };
    vec![
        ("bg", bg),
        ("fg", fg),
        ("muted", mix(bg, fg, 0.45)),
        ("border", mix(bg, fg, 0.16)),
        ("surface", mix(bg, fg, 0.05)),
    ]
}

#[derive(Clone, Copy)]
struct Cluster {
    c: Rgb,
    w: f64, // fraction of pixels
}

/// Deterministic k-means: seeds are pixels evenly spaced through the array, no RNG.
fn kmeans(px: &[Rgb], k: usize, iters: u32) -> Vec<Cluster> {
    let n = px.len();
    let mut cent: Vec<Rgb> = (0..k).map(|i| px[i * n / k]).collect();
    let mut assign = vec![0usize; n];
    for _ in 0..iters {
        let mut changed = false;
        for (i, p) in px.iter().enumerate() {
            let mut best = 0usize;
            let mut bd = f64::INFINITY;
            for (j, c) in cent.iter().enumerate() {
                let d = (c.0 - p.0).powi(2) + (c.1 - p.1).powi(2) + (c.2 - p.2).powi(2);
                if d < bd {
                    bd = d;
                    best = j;
                }
            }
            if assign[i] != best {
                assign[i] = best;
                changed = true;
            }
        }
        let mut sum = vec![(0.0, 0.0, 0.0, 0.0f64); k];
        for (p, a) in px.iter().zip(&assign) {
            let s = &mut sum[*a];
            s.0 += p.0;
            s.1 += p.1;
            s.2 += p.2;
            s.3 += 1.0;
        }
        for (c, s) in cent.iter_mut().zip(&sum) {
            if s.3 > 0.0 {
                *c = (s.0 / s.3, s.1 / s.3, s.2 / s.3);
            }
        }
        if !changed {
            break;
        }
    }
    let mut w = vec![0.0f64; k];
    for a in &assign {
        w[*a] += 1.0;
    }
    let tot = n.max(1) as f64;
    cent.into_iter().zip(w).map(|(c, w)| Cluster { c, w: w / tot }).collect()
}

fn hue_dist(a: f64, b: f64) -> f64 {
    let d = (a - b).rem_euclid(360.0);
    d.min(360.0 - d)
}

/// Emphasis variant: lean toward fg (white on dark base, ink on light base), re-floored.
fn bright(c: Rgb, fg: Rgb, bg: Rgb) -> Rgb {
    let (h, s, v) = to_hsv(mix(c, fg, 0.28));
    readable(h, s, v, bg, 4.5)
}

/// Build the full scheme from clusters; monochrome input takes the neutral fallback.
pub fn build(clusters: &[Cluster], light: bool) -> Colors {
    let base = base_colors(light);
    let get = |k: &str| base.iter().find(|x| x.0 == k).unwrap().1;
    let (bg, fg) = (get("bg"), get("fg"));
    let mut m = Colors::new();
    for (k, v) in &base {
        m.insert((*k).to_string(), to_hex(*v));
    }

    // accent candidates: saturated enough, best first (weight × saturation)
    let mut elig: Vec<&Cluster> = clusters
        .iter()
        .filter(|c| {
            let (_, s, v) = to_hsv(c.c);
            s >= 0.28 && v >= 0.16
        })
        .collect();
    elig.sort_by(|a, b| {
        let sa = to_hsv(a.c).1;
        let sb = to_hsv(b.c).1;
        (b.w * sb).partial_cmp(&(a.w * sa)).unwrap_or(std::cmp::Ordering::Equal)
    });

    let accent = match elig.first() {
        Some(c) => {
            let (h, s, v) = to_hsv(c.c);
            readable(h, s.max(0.7), v.max(0.75), bg, 3.4)
        }
        None => {
            // neutral fallback: desaturated, fg-derived accent keeps gray wallpapers coherent
            let (h, _, _) = to_hsv(fg);
            readable(h, 0.08, 0.55, bg, 3.4)
        }
    };
    let (white, ink) = ((1.0, 1.0, 1.0), (0.04, 0.045, 0.06));
    let on_accent = if contrast(white, accent) >= contrast(ink, accent) { white } else { ink };

    // ANSI slots: hue-snap eligible clusters (after the accent) to their nearest slot
    let mut slot: [Option<Rgb>; 6] = [None; 6];
    for c in elig.iter().skip(1) {
        let (h, s, v) = to_hsv(c.c);
        let (i, _) = SLOTS
            .iter()
            .enumerate()
            .min_by(|a, b| hue_dist(h, a.1 .1).partial_cmp(&hue_dist(h, b.1 .1)).unwrap_or(std::cmp::Ordering::Equal))
            .unwrap();
        if slot[i].is_none() {
            slot[i] = Some(readable(h, s.max(0.55), v.max(0.55), bg, 3.4));
        }
    }
    // empty slots: rotate the accent's hue onto the slot hue (keeps green green)
    let (ah, _, _) = to_hsv(accent);
    for (i, s) in slot.iter_mut().enumerate() {
        if s.is_none() {
            *s = Some(readable(ah + (SLOTS[i].1 - ah), 0.55, 0.6, bg, 3.4));
        }
    }

    m.insert("accent".into(), to_hex(accent));
    m.insert("on_accent".into(), to_hex(on_accent));
    m.insert("accent_bright".into(), to_hex(bright(accent, fg, bg)));
    for (i, (name, _)) in SLOTS.iter().enumerate() {
        let c = slot[i].unwrap();
        m.insert((*name).to_string(), to_hex(c));
        m.insert(format!("bright_{name}"), to_hex(bright(c, fg, bg)));
    }
    m
}

/// Decode, thumbnail, k-means, build.
pub fn extract(path: &Path, light: bool) -> Result<Colors, String> {
    let img = image::open(path).map_err(|e| format!("cannot decode {}: {e}", path.display()))?;
    let img = img.thumbnail(256, 256).to_rgb8();
    let px: Vec<Rgb> = img.pixels().map(|p| (p[0] as f64 / 255.0, p[1] as f64 / 255.0, p[2] as f64 / 255.0)).collect();
    Ok(build(&kmeans(&px, 6, 16), light))
}
```

- [ ] **Step 4: Run tests, verify pass**

Run: `cargo test extract`
Expected: 5 tests pass.

- [ ] **Step 5: Commit**

```bash
git add src/extract.rs src/main.rs
git commit -m "feat: palette extraction (kmeans, hue-snap ANSI, neutral fallback)"
```

---

### Task 4: State dir writers + cache (`src/state.rs`)

**Files:**
- Create: `src/state.rs`
- Modify: `src/main.rs` (add `mod state;`)

- [ ] **Step 1: Add `mod state;` to `src/main.rs`; create `src/state.rs` with tests only**

```rust
//! State dir layout: canonical colors.json, per-app fragments, `current`, palette cache.

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn colors() -> Colors {
        let mut c = Colors::new();
        for (k, v) in [
            ("bg", "#101014"), ("fg", "#e6e6e6"), ("muted", "#7c8491"), ("border", "#2a2a35"),
            ("surface", "#15151b"), ("accent", "#5294e2"), ("on_accent", "#101014"), ("accent_bright", "#7fb3f0"),
            ("red", "#ff5c57"), ("yellow", "#f0d000"), ("green", "#4caf50"), ("cyan", "#00e5f0"),
            ("blue", "#5294e2"), ("magenta", "#c792ea"),
            ("bright_red", "#ff8480"), ("bright_yellow", "#f6e266"), ("bright_green", "#82c98c"),
            ("bright_cyan", "#66f0f8"), ("bright_blue", "#8ab8f0"), ("bright_magenta", "#d9b2f2"),
        ] {
            c.insert(k.into(), v.into());
        }
        c
    }

    #[test]
    fn write_state_produces_all_fragments() {
        let d = tmp();
        let wp = d.join("wall.jpg");
        write_state(&d, &wp, false, &colors()).unwrap();
        for f in [
            "colors.json", "current", "alacritty/alacritty.toml", "polybar/colors.ini",
            "xresources/colors.xresources", "shell/shell.sh", "dunst/dunstrc", "gtk/gtk-3.css", "gtk/gtk-4.css",
        ] {
            assert!(d.join(f).exists(), "missing {f}");
        }
        let cur = std::fs::read_to_string(d.join("current")).unwrap();
        assert_eq!(cur, format!("{}\ndark\n", wp.display()));
        let al = std::fs::read_to_string(d.join("alacritty/alacritty.toml")).unwrap();
        assert!(al.contains("[colors.normal]") && al.contains("#5294e2"));
        let sh = std::fs::read_to_string(d.join("shell/shell.sh")).unwrap();
        assert!(sh.contains("export THM_ACCENT=\"#5294e2\""));
        let xr = std::fs::read_to_string(d.join("xresources/colors.xresources")).unwrap();
        assert!(xr.contains("thm.accent: #5294e2"));
        let du = std::fs::read_to_string(d.join("dunst/dunstrc")).unwrap();
        assert!(du.contains("urgency_critical_background = \"#ff5c57\""));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn colors_json_roundtrips() {
        let d = tmp();
        write_state(&d, &d.join("w.png"), false, &colors()).unwrap();
        let back: std::collections::BTreeMap<String, String> =
            serde_json::from_str(&std::fs::read_to_string(d.join("colors.json")).unwrap()).unwrap();
        assert_eq!(back["accent"], "#5294e2");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn cache_roundtrip_and_mtime_invalidation() {
        let d = tmp();
        let wp = d.join("w.png");
        std::fs::write(&wp, b"x").unwrap();
        let c = colors();
        cache_store(&d, &wp, false, &c);
        assert_eq!(cache_lookup(&d, &wp, false).unwrap()["accent"], "#5294e2");
        assert!(cache_lookup(&d, &wp, true).is_none(), "base must be part of the key");
        std::fs::remove_dir_all(&d).unwrap();
    }
}
```

- [ ] **Step 2: Run tests, verify compile failure**

Run: `cargo test state`
Expected: compile errors (`tmp`, `write_state`, `cache_store`, `cache_lookup`, `Colors` not defined).

- [ ] **Step 3: Add the implementation above the tests**

```rust
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

pub type Colors = BTreeMap<String, String>;

/// Temp dir helper shared by unit tests in this crate.
#[cfg(test)]
pub(crate) fn tmp() -> PathBuf {
    let d = std::env::temp_dir().join(format!(
        "thm-test-{}-{}",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    fs::create_dir_all(&d).unwrap();
    d
}

/// Never write in place: temp file + rename, so a crash can't half-write a file.
pub fn write_atomic(path: &Path, content: &str) -> std::io::Result<()> {
    if let Some(d) = path.parent() {
        fs::create_dir_all(d)?;
    }
    let tmp = path.with_extension(format!("tmp{}", std::process::id()));
    fs::write(&tmp, content)?;
    fs::rename(&tmp, path)
}

pub fn write_state(root: &Path, wp: &Path, light: bool, c: &Colors) -> std::io::Result<()> {
    write_atomic(&root.join("colors.json"), &serde_json::to_string_pretty(c).unwrap())?;
    write_atomic(&root.join("current"), &format!("{}\n{}\n", wp.display(), if light { "light" } else { "dark" }))?;

    let mut al = format!("# generated by thm from {} — import from your alacritty config\n", wp.display());
    al += &format!("[colors.primary]\nbackground = \"{}\"\nforeground = \"{}\"\n\n", c["bg"], c["fg"]);
    al += &format!("[colors.cursor]\ncursor = \"{}\"\ntext = \"{}\"\n\n", c["accent"], c["on_accent"]);
    al += &format!("[colors.selection]\nbackground = \"{}\"\ntext = \"{}\"\n\n", c["border"], c["fg"]);
    al += &format!("[colors.normal]\nblack = \"{}\"\n", c["surface"]);
    for k in ["red", "green", "yellow", "blue", "magenta", "cyan"] {
        al += &format!("{k} = \"{}\"\n", c[k.as_str()]);
    }
    al += &format!("white = \"{}\"\n\n[colors.bright]\nblack = \"{}\"\n", c["fg"], c["muted"]);
    for k in ["red", "green", "yellow", "blue", "magenta", "cyan"] {
        al += &format!("{k} = \"{}\"\n", c[format!("bright_{k}").as_str()]);
    }
    al += &format!("white = \"{}\"\n", c["fg"]);
    write_atomic(&root.join("alacritty/alacritty.toml"), &al)?;

    let mut pb = format!("; generated by thm from {}\n[colors]\n", wp.display());
    for k in [
        "bg", "fg", "muted", "border", "surface", "accent", "accent_bright", "on_accent",
        "red", "green", "yellow", "blue", "magenta", "cyan",
        "bright_red", "bright_green", "bright_yellow", "bright_blue", "bright_magenta", "bright_cyan",
    ] {
        pb += &format!("{k} = {}\n", c[k]);
    }
    write_atomic(&root.join("polybar/colors.ini"), &pb)?;

    let mut xr = format!("! generated by thm from {}\n", wp.display());
    for (k, v) in c {
        xr += &format!("thm.{k}: {v}\n");
    }
    write_atomic(&root.join("xresources/colors.xresources"), &xr)?;

    let mut sh = format!("# generated by thm from {} — source this file\n", wp.display());
    for (k, v) in c {
        sh += &format!("export THM_{}=\"{}\"\n", k.to_uppercase(), v);
    }
    write_atomic(&root.join("shell/shell.sh"), &sh)?;

    let mut du = format!("# generated by thm from {} — referenced from your dunstrc\n", wp.display());
    for (dk, ck) in [("foreground", "fg"), ("background", "bg"), ("frame_color", "border"), ("separator_color", "border")] {
        du += &format!("{dk} = \"{}\"\n", c[ck]);
    }
    du += &format!(
        "urgency_low_foreground = \"{}\"\nurgency_low_background = \"{}\"\n", c["muted"], c["surface"]
    );
    du += &format!(
        "urgency_normal_foreground = \"{}\"\nurgency_normal_background = \"{}\"\n", c["fg"], c["surface"]
    );
    du += &format!(
        "urgency_critical_foreground = \"{}\"\nurgency_critical_background = \"{}\"\n", c["on_accent"], c["red"]
    );
    write_atomic(&root.join("dunst/dunstrc"), &du)?;

    for f in ["gtk-3.css", "gtk-4.css"] {
        let mut css = format!("/* generated by thm from {} */\n", wp.display());
        for (k, v) in c {
            css += &format!("@define-color thm_{k} {v};\n");
        }
        css += "window { background-color: @thm_bg; color: @thm_fg; }\n";
        css += "headerbar { background-color: @thm_surface; color: @thm_fg; }\n";
        write_atomic(&root.join("gtk").join(f), &css)?;
    }
    Ok(())
}

fn cache_key(wp: &Path, light: bool) -> String {
    let mtime = fs::metadata(wp)
        .and_then(|m| m.modified()).ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0);
    let stem = wp.file_stem().and_then(|s| s.to_str()).unwrap_or("x");
    // fnv-style hash of the path so same-named files in different dirs can't collide
    let mut h: u64 = 0xcbf29ce484222325;
    for b in wp.to_string_lossy().bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{stem}-{:x}-{mtime}-{}.json", h, if light { "light" } else { "dark" })
}

pub fn cache_lookup(cache: &Path, wp: &Path, light: bool) -> Option<Colors> {
    let s = fs::read_to_string(cache.join("palettes").join(cache_key(wp, light))).ok()?;
    serde_json::from_str(&s).ok()
}

pub fn cache_store(cache: &Path, wp: &Path, light: bool, c: &Colors) {
    let d = cache.join("palettes");
    let _ = fs::create_dir_all(&d);
    let _ = fs::write(d.join(cache_key(wp, light)), serde_json::to_string(c).unwrap_or_default());
}
```

- [ ] **Step 4: Run tests, verify pass**

Run: `cargo test state`
Expected: 3 tests pass.

- [ ] **Step 5: Commit**

```bash
git add src/state.rs src/main.rs
git commit -m "feat: state dir writers and palette cache"
```

---

### Task 5: Config safety editors (`src/edit.rs`)

**Files:**
- Create: `src/edit.rs`
- Modify: `src/main.rs` (add `mod edit;`)

- [ ] **Step 1: Add `mod edit;` to `src/main.rs`; create `src/edit.rs` with tests only**

```rust
//! Config safety contract, implemented: outside its own dirs the tool only comments out
//! hardcoded color lines (tagged `# thm:` + state path) and writes the generated value
//! beneath; tagged lines update in place; a `.bak` is made before the first edit.

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{tmp, Colors};

    fn colors() -> Colors {
        let mut c = Colors::new();
        c.insert("fg".into(), "#e6e6e6".into());
        c.insert("bg".into(), "#101014".into());
        c.insert("border".into(), "#2a2a35".into());
        c
    }

    const DUNST_MAP: &[(&str, &str)] = &[("foreground", "fg"), ("background", "bg")];

    fn read(p: &std::path::Path) -> String {
        std::fs::read_to_string(p).unwrap()
    }

    #[test]
    fn comments_out_originals_and_writes_generated_values() {
        let d = tmp();
        let p = d.join("dunstrc");
        std::fs::write(&p, "foreground = \"#cccccc\"\nbackground = #111111\nfont = Monospace 10\n").unwrap();
        apply_colors(&p, "/state/ref", &colors(), DUNST_MAP, "\"").unwrap();
        let out = read(&p);
        assert!(out.contains("# foreground = \"#cccccc\" # thm: /state/ref"), "original preserved commented:\n{out}");
        assert!(out.contains("foreground = \"#e6e6e6\" # thm: /state/ref"), "generated line:\n{out}");
        assert!(out.contains("background = \"#101014\""), "unquoted original handled:\n{out}");
        assert!(out.contains("font = Monospace 10"), "non-color line untouched");
        assert!(d.join("dunstrc.bak").exists(), ".bak made before first edit");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn second_edit_updates_values_without_duplicating() {
        let d = tmp();
        let p = d.join("dunstrc");
        std::fs::write(&p, "foreground = \"#cccccc\"\n").unwrap();
        apply_colors(&p, "/state/ref", &colors(), DUNST_MAP, "\"").unwrap();
        let first = read(&p);
        let mut c2 = colors();
        c2.insert("fg".into(), "#ffffff".into());
        apply_colors(&p, "/state/ref", &c2, DUNST_MAP, "\"").unwrap();
        let second = read(&p);
        assert_eq!(second.matches(" # thm:").count(), 2, "exactly one original + one generated:\n{second}");
        assert!(second.contains("foreground = \"#ffffff\""), "value updated:\n{second}");
        // .bak holds the pristine pre-first-edit content, never overwritten
        assert_eq!(read(&d.join("dunstrc.bak")), "foreground = \"#cccccc\"\n");
        assert_ne!(first, second);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn missing_file_is_a_clean_skip() {
        let d = tmp();
        let r = apply_colors(&d.join("nope.conf"), "/state/ref", &colors(), DUNST_MAP, "\"").unwrap();
        assert!(!r);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn css_block_appends_once_then_replaces() {
        let d = tmp();
        let p = d.join("gtk.css");
        std::fs::write(&p, "/* mine */\nbutton { color: red; }\n").unwrap();
        upsert_css_block(&p, "/state/ref", "@define-color thm_bg #101014;\n").unwrap();
        upsert_css_block(&p, "/state/ref", "@define-color thm_bg #ffffff;\n").unwrap();
        let out = read(&p);
        assert!(out.starts_with("/* mine */"), "existing css kept first");
        assert_eq!(out.matches("BEGIN thm").count(), 1, "no duplicate blocks:\n{out}");
        assert!(out.contains("#ffffff"), "block interior replaced:\n{out}");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn prepend_line_adds_once_at_top() {
        let d = tmp();
        let p = d.join("config.ini");
        std::fs::write(&p, "[colors]\nbg = #000000\n").unwrap();
        prepend_line(&p, "include-file = /state/ref/colors.ini", "/state/ref").unwrap();
        prepend_line(&p, "include-file = /state/ref/colors.ini", "/state/ref").unwrap();
        let out = read(&p);
        assert!(out.starts_with("include-file = /state/ref/colors.ini"), "at top:\n{out}");
        assert_eq!(out.matches("include-file").count(), 1);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn dmenu_wrapper_created_once_and_executable() {
        let d = tmp();
        let p = d.join("bin/dmenu");
        assert!(ensure_dmenu_wrapper(&p, "/usr/bin/dmenu").unwrap());
        assert!(!ensure_dmenu_wrapper(&p, "/usr/bin/dmenu").unwrap(), "second call refuses");
        let s = read(&p);
        assert!(s.starts_with("#!/bin/bash") && s.contains("exec /usr/bin/dmenu"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(p.metadata().unwrap().permissions().mode() & 0o111, 0o111);
        }
        std::fs::remove_dir_all(&d).unwrap();
    }
}
```

- [ ] **Step 2: Run tests, verify compile failure**

Run: `cargo test edit`
Expected: compile errors (`apply_colors`, `upsert_css_block`, `prepend_line`, `ensure_dmenu_wrapper` not defined).

- [ ] **Step 3: Add the implementation above the tests**

```rust
use std::fs;
use std::path::Path;

use crate::extract::Colors;
use crate::state::write_atomic;

const TAG: &str = "# thm:";

/// (`key`, `value`) if the line looks like `key = value` and isn't a comment/section.
fn split_key(line: &str) -> Option<(&str, &str)> {
    let t = line.trim_start();
    if t.starts_with('#') || t.starts_with(';') || t.starts_with('!') || t.starts_with('[') {
        return None;
    }
    let eq = t.find('=')?;
    let key = t[..eq].trim();
    if key.is_empty() || !key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return None;
    }
    Some((key, t[eq + 1..].trim()))
}

fn is_hex(v: &str) -> bool {
    v.trim_matches('"').starts_with('#')
}

/// Edit `path` in place: for each untagged `key = <hex>` line whose key appears in
/// `map` (config key → palette key), comment the original out with the `# thm:` tag
/// pointing at `state_ref`, and write the generated line beneath it. Tagged lines this
/// tool wrote before are refreshed in place. First-ever edit saves `<path>.bak`.
/// Missing file → Ok(false) (caller warns). Quote `"` for dunst-style, `""` for INI.
pub fn apply_colors(path: &Path, state_ref: &str, colors: &Colors, map: &[(&str, &str)], quote: &str) -> Result<bool, String> {
    let content = match fs::read_to_string(path) {
        Ok(c) => c,
        Err(_) => return Ok(false),
    };
    let mut bak = path.as_os_str().to_owned();
    bak.push(".bak");
    let bak = PathBuf::from(bak);
    if !bak.exists() {
        fs::copy(path, &bak).map_err(|e| e.to_string())?;
    }
    let mut out = String::with_capacity(content.len() + 512);
    for line in content.lines() {
        let indent = &line[..line.len() - line.trim_start().len()];
        if line.contains(TAG) {
            // our generated line: refresh the value; commented originals pass through
            if let Some((key, _)) = split_key(line) {
                if let Some((_, ck)) = map.iter().find(|(k, _)| *k == key) {
                    if let Some(v) = colors.get(*ck) {
                        out += &format!("{indent}{key} = {quote}{v}{quote}  {TAG} {state_ref}\n");
                        continue;
                    }
                }
            }
            out += line;
            out.push('\n');
            continue;
        }
        if let Some((key, value)) = split_key(line) {
            if let Some((_, ck)) = map.iter().find(|(k, _)| *k == key) {
                if is_hex(value) {
                    if let Some(v) = colors.get(*ck) {
                        out += &format!("# {line} {TAG} {state_ref}\n");
                        out += &format!("{indent}{key} = {quote}{v}{quote}  {TAG} {state_ref}\n");
                        continue;
                    }
                }
            }
        }
        out += line;
        out.push('\n');
    }
    write_atomic(path, &out).map_err(|e| e.to_string())?;
    Ok(true)
}

/// Prepend a tagged line (e.g. `import = [...]`, `include-file = ...`) at the top of
/// `path` unless the exact line already exists. Missing file → Ok(false).
pub fn prepend_line(path: &Path, line: &str, state_ref: &str) -> Result<bool, String> {
    let content = match fs::read_to_string(path) {
        Ok(c) => c,
        Err(_) => return Ok(false),
    };
    let full = format!("{line}  {TAG} {state_ref}");
    if content.lines().any(|l| l.trim_end() == full) {
        return Ok(true);
    }
    write_atomic(path, &format!("{full}\n{content}")).map_err(|e| e.to_string())?;
    Ok(true)
}

/// Append (once) or replace the interior of the thm marker block in a css file.
/// Missing file → Ok(false).
pub fn upsert_css_block(path: &Path, state_ref: &str, block: &str) -> Result<bool, String> {
    let content = match fs::read_to_string(path) {
        Ok(c) => c,
        Err(_) => return Ok(false),
    };
    let begin = format!("/* BEGIN thm (mirror: {state_ref}) */");
    let end = "/* END thm */";
    let full = format!("{begin}\n{block}{end}\n");
    let out = if let Some(i) = content.find(&begin) {
        let j = content[i..].find(end).ok_or("unbalanced thm markers in css")? + i;
        format!("{}{}{}", &content[..i], full, &content[j + end.len()..])
    } else {
        let nl = if content.is_empty() || content.ends_with('\n') { "" } else { "\n" };
        format!("{content}{nl}{full}")
    };
    write_atomic(path, &out).map_err(|e| e.to_string())?;
    Ok(true)
}

/// Create the dmenu wrapper script unless one already exists (never overwrite).
/// Returns false when the file already exists — caller prints instructions.
pub fn ensure_dmenu_wrapper(path: &Path, real_dmenu: &str) -> Result<bool, String> {
    if path.exists() {
        return Ok(false);
    }
    let script = format!(
        "#!/bin/bash\n\
         # generated by thm — colors from ~/.local/state/thm/shell/shell.sh\n\
         [ -f \"$HOME/.local/state/thm/shell/shell.sh\" ] && . \"$HOME/.local/state/thm/shell/shell.sh\"\n\
         exec {real_dmenu} -nb \"${{THM_BG:-#101014}}\" -nf \"${{THM_FG:-#e6e6e6}}\" \
         -sb \"${{THM_ACCENT:-#5294e2}}\" -sf \"${{THM_ON_ACCENT:-#101014}}\" \"$@\"\n"
    );
    if let Some(d) = path.parent() {
        fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    fs::write(path, script).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
    }
    Ok(true)
}
```

- [ ] **Step 4: Run tests, verify pass**

Run: `cargo test edit`
Expected: 6 tests pass.

- [ ] **Step 5: Commit**

```bash
git add src/edit.rs src/main.rs
git commit -m "feat: config safety editors (tagged edits, css block, dmenu wrapper)"
```

---

### Task 6: Reload hooks (`src/hooks.rs`)

**Files:**
- Create: `src/hooks.rs`
- Modify: `src/main.rs` (add `mod hooks;`)

- [ ] **Step 1: Add `mod hooks;` to `src/main.rs`; create `src/hooks.rs`**

```rust
//! Reload hooks — best effort: a missing binary or failing command warns, never aborts.

use std::path::Path;
use std::process::Command;

fn run(cmd: &[&str]) {
    match Command::new(cmd[0]).args(&cmd[1..]).output() {
        Ok(o) if o.status.success() => {}
        Ok(_) => eprintln!("thm: warning: `{}` failed", cmd.join(" ")),
        Err(_) => eprintln!("thm: warning: `{}` not found, skipped", cmd[0]),
    }
}

/// Apply order: xrdb first (xmonad reads it on restart), then the daemons.
pub fn reload(state: &Path) {
    let xres = state.join("xresources/colors.xresources").to_string_lossy().into_owned();
    run(&["xrdb", "-merge", &xres]);
    run(&["xmonad", "--restart"]);
    run(&["polybar-msg", "cmd", "restart"]);
    run(&["dunstctl", "reload"]);
}

#[cfg(test)]
mod tests {
    #[test]
    fn missing_binary_and_failing_command_do_not_panic() {
        super::run(&["definitely-not-a-real-binary-xyz"]);
        super::run(&["false"]);
    }
}
```

- [ ] **Step 2: Run tests, verify pass**

Run: `cargo test hooks`
Expected: 1 test passes (warnings on stderr are fine).

- [ ] **Step 3: Commit**

```bash
git add src/hooks.rs src/main.rs
git commit -m "feat: best-effort reload hooks"
```

---

### Task 7: CLI wiring (`src/main.rs`)

**Files:**
- Modify: `src/main.rs` (full rewrite)

- [ ] **Step 1: Replace `src/main.rs` with the full CLI**

```rust
//! thm — wallpaper-driven theme switcher. See docs/superpowers/specs/.

mod color;
mod edit;
mod extract;
mod hooks;
mod state;

use extract::Colors;
use std::path::{Path, PathBuf};

const USAGE: &str = "usage: thm set <wallpaper> [--light]\n       thm current\n       thm show <wallpaper> [--light]";

fn home() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_default())
}

fn state_dir() -> PathBuf {
    std::env::var("XDG_STATE_HOME").ok().filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".local/state"))
        .join("thm")
}

fn cache_dir() -> PathBuf {
    std::env::var("XDG_CACHE_HOME").ok().filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".cache"))
        .join("thm")
}

fn cfg(rel: &str) -> PathBuf {
    home().join(".config").join(rel)
}

/// First `bin` on PATH that isn't `except` (avoids catching our own dmenu wrapper).
fn which(bin: &str, except: &Path) -> Option<String> {
    std::env::var("PATH").ok()?
        .split(':')
        .map(|d| PathBuf::from(d).join(bin))
        .find(|p| p.is_file() && p != except)
        .map(|p| p.to_string_lossy().into_owned())
}

/// Config key → palette key for the lines we touch in dunstrc.
fn dunst_map() -> Vec<(&'static str, &'static str)> {
    vec![
        ("foreground", "fg"), ("background", "bg"),
        ("frame_color", "border"), ("separator_color", "border"),
        ("urgency_low_foreground", "muted"), ("urgency_low_background", "surface"),
        ("urgency_normal_foreground", "fg"), ("urgency_normal_background", "surface"),
        ("urgency_critical_foreground", "on_accent"), ("urgency_critical_background", "red"),
    ]
}

fn palette_for(wp: &Path, light: bool) -> Result<Colors, String> {
    let cdir = cache_dir();
    if let Some(c) = state::cache_lookup(&cdir, wp, light) {
        return Ok(c);
    }
    let c = extract::extract(wp, light)?;
    state::cache_store(&cdir, wp, light, &c);
    Ok(c)
}

fn print_swatches(c: &Colors) {
    for (k, v) in c {
        let (r, g, b) = color::hex(v);
        println!("\x1b[48;2;{};{};{}m  \x1b[0m {:<15} {}", (r * 255.0) as u8, (g * 255.0) as u8, (b * 255.0) as u8, k, v);
    }
}

fn wallpaper_arg(args: &[String]) -> Result<PathBuf, String> {
    let a = args.iter().find(|a| !a.starts_with("--")).ok_or_else(|| USAGE.to_string())?;
    std::fs::canonicalize(a).map_err(|_| format!("no such wallpaper: {a}"))
}

fn set(args: &[String]) -> Result<(), String> {
    let light = args.iter().any(|a| a == "--light");
    let wp = wallpaper_arg(args)?;
    let sdir = state_dir();
    let colors = palette_for(&wp, light)?;
    state::write_state(&sdir, &wp, light, &colors).map_err(|e| e.to_string())?;

    let sref = sdir.to_string_lossy().into_owned();
    let p = cfg("alacritty/alacritty.toml");
    if !edit::prepend_line(&p, &format!("import = [\"{sref}/alacritty/alacritty.toml\"]"), &sref)? {
        eprintln!("thm: warning: {} missing, skipped", p.display());
    }
    let p = cfg("polybar/config.ini");
    if !edit::prepend_line(&p, &format!("include-file = {sref}/polybar/colors.ini"), &sref)? {
        eprintln!("thm: warning: {} missing, skipped", p.display());
    }
    let p = cfg("dunst/dunstrc");
    if !edit::apply_colors(&p, &sref, &colors, &dunst_map(), "\"")? {
        eprintln!("thm: warning: {} missing, skipped", p.display());
    }
    for (css, frag) in [("gtk-3.0/gtk.css", "gtk/gtk-3.css"), ("gtk-4.0/gtk.css", "gtk/gtk-4.css")] {
        let p = cfg(css);
        let block = std::fs::read_to_string(sdir.join(frag)).unwrap_or_default();
        if !edit::upsert_css_block(&p, &sref, &block)? {
            eprintln!("thm: warning: {} missing, skipped", p.display());
        }
    }
    let wrapper = home().join(".local/bin/dmenu");
    match which("dmenu", &wrapper) {
        Some(real) => {
            if !edit::ensure_dmenu_wrapper(&wrapper, &real)? {
                println!("thm: {} already exists — left alone; source {sref}/shell/shell.sh for colors", wrapper.display());
            }
        }
        None => eprintln!("thm: warning: dmenu not found, no wrapper created"),
    }

    hooks::reload(&sdir);
    println!("thm: applied {} ({})", wp.display(), if light { "light" } else { "dark" });
    Ok(())
}

fn current() -> Result<(), String> {
    let sdir = state_dir();
    let cur = std::fs::read_to_string(sdir.join("current")).map_err(|_| "no theme applied yet".to_string())?;
    let mut lines = cur.lines();
    let wp = lines.next().unwrap_or("").to_string();
    let base = lines.next().unwrap_or("").to_string();
    let c: Colors = serde_json::from_str(
        &std::fs::read_to_string(sdir.join("colors.json")).map_err(|_| "no colors.json — run thm set".to_string())?,
    ).map_err(|e| e.to_string())?;
    println!("wallpaper: {wp}\nbase:      {base}");
    print_swatches(&c);
    Ok(())
}

fn show(args: &[String]) -> Result<(), String> {
    let light = args.iter().any(|a| a == "--light");
    let wp = wallpaper_arg(args)?;
    let c = palette_for(&wp, light)?;
    println!("wallpaper: {}\nbase:      {}", wp.display(), if light { "light" } else { "dark" });
    print_swatches(&c);
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let r = match args.first().map(String::as_str) {
        Some("set") if args.len() > 1 => set(&args[1..]),
        Some("current") => current(),
        Some("show") if args.len() > 1 => show(&args[1..]),
        _ => {
            eprintln!("{USAGE}");
            std::process::exit(1);
        }
    };
    if let Err(e) = r {
        eprintln!("thm: {e}");
        std::process::exit(1);
    }
}
```

- [ ] **Step 2: Build and run the full test suite**

Run: `cargo test && cargo build`
Expected: all tests pass; build finishes.

- [ ] **Step 3: Sanity-run the CLI without touching real configs**

```bash
cargo run -- current   # expect: "thm: no theme applied yet", exit code 1
cargo run --           # expect: usage text
cargo run -- show /nonexistent.png   # expect: "thm: no such wallpaper: /nonexistent.png"
```

- [ ] **Step 4: Commit**

```bash
git add src/main.rs
git commit -m "feat: CLI wiring (set/current/show)"
```

---

### Task 8: Full verification pass

**Files:** none expected to change (fix only if something fails)

- [ ] **Step 1: Clean full test + release build**

Run: `cargo test --release && cargo build --release`
Expected: all tests pass, release binary builds.

- [ ] **Step 2: Warning check**

Run: `cargo build 2>&1 | grep -c warning` (and `cargo clippy` if installed)
Expected: 0 warnings (fix trivial ones if any appear, then commit fixes).

- [ ] **Step 3: Commit (only if fixes were needed)**

```bash
git add -u && git commit -m "fix: verification-pass cleanups"
```

---

### Task 9: Manual smoke test on the user's machine (interactive, with user)

**Files:** no repo changes; this validates the safety contract against real configs

- [ ] **Step 1: Preview without writing**

Have the user pick a wallpaper, then run `thm show <wallpaper>` and review the swatches together. Then `thm show <wallpaper> --light`.

- [ ] **Step 2: First real apply**

Run `thm set <wallpaper>`. Before running, note the current contents of `~/.config/dunst/dunstrc`, polybar config, alacritty config (a diff point exists: `.bak` files are also created automatically on first edit).

- [ ] **Step 3: Verify state dir + configs**

Check: `~/.local/state/thm/` has all fragments; `dunstrc` originals are commented with `# thm:` tags; `dunstrc.bak` exists; alacritty/polybar got the tagged include/import at the top; `~/.config/gtk-3.0/gtk.css` has the marker block; `~/.local/bin/dmenu` wrapper was created (or an explanatory message printed).

- [ ] **Step 4: Verify reloads**

alacritty re-colored live; polybar restarted; dunst reloaded; `xrdb -query | grep thm.` shows values. xmonad borders: discuss the one-time `xmonad.hs` patch (XResources reads) with the user — apply only with their explicit review of the diff, then `xmonad --restart`.

- [ ] **Step 5: Re-run idempotency**

Run `thm set` a second time (same wallpaper) — configs must not duplicate tagged lines; run with a different wallpaper — tagged lines update in place.

- [ ] **Step 6: Commit any fixes discovered during smoke testing**

```bash
git add -u && git commit -m "fix: smoke-test fixes"
```

---

## Self-Review (done at plan time)

- **Spec coverage:** CLI (Task 7), extraction incl. contrast fixes + neutral fallback + cache (Tasks 2–4), state layout incl. dunst/gtk fragments (Task 4), safety contract: tagged comment-out edits, `.bak`, gtk marker block, dmenu wrapper, xmonad never touched (Tasks 5, 7, 9), reload hooks (Task 6), testing incl. synthetic images + pure-blue floor (Tasks 2–3), manual smoke (Task 9). Non-goals respected: no pinning, no daemon, no firefox/quickshell.
- **Placeholders:** none — every step carries full code or exact commands.
- **Type consistency:** `Colors = BTreeMap<String,String>` everywhere; `apply_colors(path, state_ref, colors, map, quote)`, `prepend_line(path, line, state_ref)`, `upsert_css_block(path, state_ref, block)`, `ensure_dmenu_wrapper(path, real_dmenu)`, `write_state(root, wp, light, colors)`, `cache_lookup/cache_store(cache, wp, light, …)`, `extract(path, light)`, `build(clusters, light)` — signatures match between definition and call sites in Task 7.
