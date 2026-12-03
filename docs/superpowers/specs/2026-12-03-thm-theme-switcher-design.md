# `thm` — wallpaper-driven theme switcher (design)

Date: 2026-12-03
Status: approved design, pending implementation plan
Repo: `git@github.com:3c6c/theme-switcher-linux.git` (binary name: `thm`)

## Purpose

`thm` is a custom Rust CLI for Linux (X11 window-manager setups — no desktop
environment assumed, no distro-specific assumptions) that takes a wallpaper path as its
argument, generates a color palette from it, writes the palette into per-app state
files, and triggers live reloads. It replaces a pywal-based wrapper script with better
extraction, no venv, and no runtime dependencies beyond the compiled binary.

Targets: alacritty, polybar, dmenu, xmonad, GTK 3/4 apps, dunst. Explicitly **not**
targeted: Firefox, quickshell.

## Requirements

1. `thm set <wallpaper>` extracts a palette and applies it everywhere.
2. Two fixed base families: **dark** (default) and **light** (`--light`). The base owns
   `bg`/surfaces; the wallpaper drives accents and ANSI colors. All generated colors are
   WCAG-contrast-checked against the active base, so every wallpaper yields a readable
   scheme.
3. State lives in `$XDG_STATE_HOME/thm/` (default `~/.local/state/thm/`). Apps include or
   read their state file; the tool's canonical output is `colors.json`.
4. **Config safety contract** (hard rule, see below): the tool never overwrites,
   truncates, or deletes any user config. Outside its own directories it only makes
   narrow, marker-delimited in-place edits.
5. Dark or monochrome wallpapers must still produce a coherent scheme (neutral fallback).

## CLI

```
thm set <wallpaper> [--light]   # extract, write state files, run reload hooks
thm current                     # print active wallpaper + palette as ANSI swatches
thm show <wallpaper> [--light]  # print palette without writing anything
```

- `set` records the wallpaper path + base in `current`, so `thm current` can report state.
- All commands exit 0 on success, 1 on error (bad path, undecodable image) with a message
  on stderr and no state changes.

## Palette extraction

Dependencies: `image`, `serde`, `serde_json` only. TOML/INI fragments are hand-formatted
strings.

1. Decode image, thumbnail to ~256px wide.
2. k-means (k≈6) in RGB over the thumbnail pixels; deterministic initialization
   (seeds from a uniform hue/luminance grid), fixed iteration cap (~16).
3. Rank clusters by `weight × saturation`. Clusters with saturation < 0.28 or value
   < 0.16 are excluded from accent candidacy (near-gray/near-black).
4. **accent** = best cluster, passed through a contrast fixer (`readable()`): raise
   brightness, then wash toward white, until WCAG contrast vs. the base `bg` ≥ 3.4.
   Includes the pure-dark-blue correction (blues stay dim even at V=1 → wash to white).
5. **ANSI six** (red/green/yellow/blue/magenta/cyan) = remaining usable clusters, hue
   preserved, each contrast-floored at ≥ 3.4 vs. the base `bg` (same floor as accent). If
   fewer than six usable clusters exist, fill the remaining slots with hue-rotated
   derivatives of the accent (e.g. ±30°/180°), not muddy averages.
6. **brights** = lightened variants (mix toward white ~25%, re-floored).
7. **on_accent** = white or near-black ink, whichever contrasts more with accent.
8. **muted / border / surfaces** = fixed mixes of the base `bg`/`fg` (elevation model:
   lighter = higher, fixed ratios), independent of wallpaper.
9. **Neutral fallback** (grayscale wallpaper, or no cluster passes the saturation gate):
   accent = desaturated mid-gray derived from `fg`, ANSI = a restrained default set
   derived from that accent's warmth. Still contrast-checked.
10. Cache: extracted palette cached in `~/.cache/thm/palettes/<hash>-<mtime>-<base>.json`;
    hash = std hash of the canonical wallpaper path. Cache hit ⇒ no decode.

## State directory

```
$XDG_STATE_HOME/thm/            (default ~/.local/state/thm/)
├── colors.json                 # canonical name → hex map (source of truth)
├── current                     # wallpaper path + base, for `thm current`
├── alacritty/alacritty.toml    # [colors] fragment for alacritty's import
├── polybar/colors.ini          # [colors] section for polybar's include-file
├── xresources/colors.xresources # for xrdb -merge (xmonad, anything XResource-aware)
├── shell/shell.sh              # shell-exportable THM_* variables (dmenu wrapper sources it)
├── dunst/dunstrc               # fully rendered dunst colors (referenced from your dunstrc)
└── gtk/gtk-3.css, gtk/gtk-4.css # block copied into ~/.config/gtk-3.0/gtk.css etc.
```

All writes here are atomic (temp file + rename).

## Config safety contract

The tool may create and rewrite files **only** inside `~/.local/state/thm/` and
`~/.cache/thm/`. For every other file the rule is: **read it, comment out the hardcoded
color lines (preserving them, tagged `# thm:` with the state file path they moved to),
and write the generated value or include path beneath them.** Nothing else in the file
is modified; the config visibly shows what changed and where the colors now live.

- **alacritty** (`~/.config/alacritty/alacritty.toml`): an `import = ["…/state/thm/alacritty/alacritty.toml"]`
  line (tagged) is added at the top; hardcoded color keys are commented out with the
  `# thm:` tag and regenerated beneath (the import is the custom color path; alacritty
  live-reloads it).
- **polybar** (`~/.config/polybar/config.ini`): hardcoded color lines (any key, via a
  name→role heuristic for custom names like `primary`/`surface0`/`teal`) are commented
  out with the tag and regenerated in place. No include-file: configs that define their
  own `[colors]` section would hit duplicate-key errors against an included section.
  Reload is `polybar-msg cmd restart`, falling back to the conventional
  `~/.config/polybar/launch.sh` (fire-and-forget, null stdio — a daemonized bar must not
  hold our pipes open).
- **Tag placement.** Tag and marker comments sit on their own lines, never trailing a
  generated value: parsers (polybar's `include-file`, dunst's values) reject or misparse
  trailing comments. Generated lines are bare `key = value`, identified by the marker
  `# thm: <state path>` directly above.
- **dunst** (`~/.config/dunst/dunstrc`): color lines (`foreground`, `background`,
  `frame_color`, `separator_color`, urgency colors) commented out with the tag pointing
  at `…/state/thm/dunst/dunstrc` (fully rendered there), and the new values written in
  place of the originals so dunst keeps working without `-conf`. Before the first-ever
  edit, a one-time `dunstrc.bak` is created and never overwritten or deleted afterward.
- **GTK 3/4** (`~/.config/gtk-{3.0,4.0}/gtk.css`): managed block appended between
  `/* BEGIN thm */` / `/* END thm */` markers (the block is last, so it wins the
  cascade); the file is created if absent — it is GTK's only theming mechanism and
  creating it cannot overwrite anything. The block notes the state path it mirrors.
- **xmonad.hs is never touched by the tool.** It receives a one-time manual patch during
  implementation (hardcoded colors commented out, replaced by XResources lookups),
  reviewed with the user before application. `thm set` only runs `xrdb -merge` +
  `xmonad --restart`.
- **dmenu wrapper.** `~/.local/bin/dmenu` is created only if no file exists at that path;
  if one exists, `thm` prints instructions and leaves it alone.
- Global: no `rm`, no truncation, no wholesale rewrites; every edit is read → modify in
  memory → temp file → atomic rename. Lines already tagged `# thm:` are updated in
  place on later runs (never duplicated). If a config file doesn't exist, the tool skips
  that target with a warning (it never creates app configs from scratch, except the
  dmenu wrapper and its own state/cache dirs).

## Reload hooks (run by `thm set`, in order)

| Step | Command | Failure |
|---|---|---|
| wallpaper | `feh --bg-fill <wallpaper> <wallpaper>` (feh also rewrites `~/.fehbg`, which xinitrc re-runs at login for persistence) | warning |
| xrdb merge | `xrdb -merge ~/.local/state/thm/xresources/colors.xresources` | warning |
| xmonad | `xmonad --restart` | warning |
| polybar | `polybar-msg cmd restart` | warning |
| dunst | `dunstctl reload` | warning |

alacritty live-reloads its imported file; GTK apps pick up `gtk.css` on next launch;
dmenu reads `shell.sh` per invocation. No hooks needed for those three.

## Testing

- Unit tests: hex/HSV round-trip, WCAG luminance/contrast, `readable()` floors (incl.
  the pure-dark-blue case), ANSI slot filling from few clusters, neutral fallback
  trigger, k-means determinism (same input → same palette twice).
- One synthetic-image integration test: a generated PNG with dominant red + blue blocks
  extracts red as accent; a gray PNG yields the neutral fallback.
- Reload hooks and app configs are smoke-tested manually on the user's machine.

## Non-goals (skipped deliberately)

- No daemon/IPC/file-watching; `thm` is a one-shot CLI.
- No per-wallpaper pinned overrides (the deskstation `[palettes.<stem>]` feature) — can
  be added later if the auto pick annoys.
- No Firefox/quickshell targets, no waybar/rofi (not in the setup), no GTK theme
  directories (only `gtk.css` blocks), no config generation from scratch.
