# theme-switcher-linux

`thm` — a wallpaper-driven theme switcher for Linux (X11 window-manager setups).

Give it a wallpaper:

```
thm set ~/pictures/wall.jpg
```

and it extracts a color palette from the image, writes per-app color files into
`~/.local/state/thm/`, and reloads your running programs. Your terminal, bar, launcher,
window-manager borders, GTK apps and notifications all pick up a scheme derived from
that wallpaper — with colors contrast-checked so they stay readable on every image.

## How it works

1. **Extract** — the wallpaper is downscaled and clustered (k-means). Prominent,
   saturated clusters become your `accent` and the six ANSI colors; everything is
   WCAG-contrast-corrected against a fixed base (dark by default, `--light` for a light
   base), so a pure dark-blue wallpaper still produces a usable accent and a grayscale
   one still yields a coherent neutral scheme. Extracted palettes are cached, so
   re-applying the same wallpaper is instant.
2. **Write state** — one directory per program under `$XDG_STATE_HOME/thm/`
   (`~/.local/state/thm/`), plus a canonical `colors.json`:
   ```
   ~/.local/state/thm/
   ├── colors.json                 # canonical name → hex map (source of truth)
   ├── current                     # active wallpaper + base
   ├── alacritty/alacritty.toml    # imported by alacritty
   ├── polybar/colors.ini          # included by polybar
   ├── xresources/colors.xresources # merged via xrdb (xmonad, …)
   ├── shell/shell.sh              # THM_* variables for scripts/wrappers
   ├── dunst/dunstrc               # rendered dunst colors
   └── gtk/gtk-3.css, gtk-4.css    # copied into ~/.config/gtk-3.0|4.0/gtk.css
   ```
3. **Reload** — `feh --bg-fill` sets the wallpaper itself (and rewrites `~/.fehbg`, so
   the choice survives reboots), then `xrdb -merge`, `xmonad --restart`,
   `polybar-msg cmd restart` / your `launch.sh`, `dunstctl reload`. alacritty
   live-reloads its import; GTK apps pick the colors up on their next launch; dmenu
   reads colors at each invocation.

## Supported programs

| Program | Mechanism |
|---|---|
| alacritty | `import` of the generated TOML fragment (live reload) |
| polybar | color lines in your config edited in place (tagged); restart via `polybar-msg` or your `launch.sh` |
| dmenu | `~/.local/bin/dmenu` wrapper passing colors from `shell.sh` |
| xmonad | XResources + `xmonad --restart` (config reads XRDB at startup) |
| GTK 3/4 | managed block in `~/.config/gtk-3.0|4.0/gtk.css` (created if absent) |
| dunst | color lines in `dunstrc` edited in place, `dunstctl reload` |

Programs you don't use can be ignored — `thm set` warns and continues if a program or
config is missing.

## Your configs are safe

The tool only ever creates/rewrites files under `~/.local/state/thm/` and `~/.cache/thm/`.
Your existing configs are edited narrowly, never overwritten wholesale and never
deleted:

- Hardcoded color lines in your configs are **commented out, not removed** — tagged
  `# thm:` with the state-file path the color moved to — and the generated value or
  include path is written right beneath them, so every config shows exactly what changed
  and where the colors now come from.
- Lines tagged `# thm:` are updated in place on later runs; they are never duplicated.
- A one-time `dunstrc.bak` backup is made before dunst's config is first edited.
- `xmonad.hs` is never touched by the tool.

## Usage

```
thm set <wallpaper> [--light]   # extract, write state files, reload everything
thm current                     # show the active wallpaper + palette swatches
thm show <wallpaper> [--light]  # preview the palette without applying it
thm-picker [--show]             # resident GUI: tray icon toggles a thumbnail grid
```

### Wallpaper picker (`thm-picker`)

A small daemon that puts an icon in your tray (XEmbed — works with polybar's tray
module). Left-click toggles a thumbnail grid of every image in your wallpaper
directory; clicking a wallpaper applies it — palette, desktop background and reloads —
via `thm set`. `Change…` opens a directory picker (the choice is remembered in
`~/.config/thm/picker.toml`); `Refresh` rescans. Closing the window hides it (the
process stays resident, so it reopens instantly); `killall thm-picker` quits.

Typical one-time setup: point alacritty at the import, polybar at the include, patch
`xmonad.hs` once to read XResources, add `~/.local/bin/thm-picker &` to your xinitrc,
and make sure `~/.local/bin` is on your `PATH` for the binaries and the dmenu wrapper.
See the docs for the exact lines.

## Building

Requires only a Rust toolchain (`cargo`); the resulting binary is self-contained.

```
cargo build --release
install -Dm755 target/release/thm ~/.local/bin/thm
```

## Status

Under active development. The design document lives in
`docs/superpowers/specs/`.
