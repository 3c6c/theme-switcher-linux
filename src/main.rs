//! thm — wallpaper-driven theme switcher. See docs/superpowers/specs/.

mod color;
mod edit;
mod extract;
mod hooks;
mod state;

use extract::Colors;
use std::path::{Path, PathBuf};
use std::process::Command;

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

/// Config key → palette key for alacritty's color sections.
fn alacritty_map() -> Vec<(&'static str, &'static str)> {
    vec![
        ("background", "bg"), ("foreground", "fg"), ("cursor", "accent"),
        ("black", "surface"), ("white", "fg"),
        ("red", "red"), ("green", "green"), ("yellow", "yellow"),
        ("blue", "blue"), ("magenta", "magenta"), ("cyan", "cyan"),
        ("bright_black", "muted"), ("bright_white", "fg"),
        ("bright_red", "bright_red"), ("bright_green", "bright_green"), ("bright_yellow", "bright_yellow"),
        ("bright_blue", "bright_blue"), ("bright_magenta", "bright_magenta"), ("bright_cyan", "bright_cyan"),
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

/// Set the desktop background with feh (passes the path twice, one image per display,
/// matching the pattern xinitrc used before). feh also rewrites ~/.fehbg, which
/// xinitrc re-runs at login — that is the persistence mechanism.
fn set_wallpaper(wp: &Path) {
    let wps = wp.to_string_lossy().into_owned();
    match Command::new("feh").args(["--bg-fill", &wps, &wps]).output() {
        Ok(o) if o.status.success() => {}
        Ok(_) => eprintln!("thm: warning: feh failed to set the background"),
        Err(_) => eprintln!("thm: warning: feh not found, background not changed"),
    }
}

fn set(args: &[String]) -> Result<(), String> {
    let light = args.iter().any(|a| a == "--light");
    let wp = wallpaper_arg(args)?;
    let sdir = state_dir();
    let colors = palette_for(&wp, light)?;
    state::write_state(&sdir, &wp, light, &colors).map_err(|e| e.to_string())?;

    let sref = sdir.to_string_lossy().into_owned();
    set_wallpaper(&wp);
    let p = cfg("alacritty/alacritty.toml");
    if !edit::prepend_line(&p, &format!("import = [\"{sref}/alacritty/alacritty.toml\"]"), &sref)? {
        eprintln!("thm: warning: {} missing, skipped", p.display());
    } else if !edit::apply_colors(&p, &sref, &colors, &alacritty_map(), "\"")? {
        eprintln!("thm: warning: {} missing, skipped", p.display());
    }
    let p = cfg("polybar/config.ini");
    if !edit::apply_colors_auto(&p, &sref, &colors, "")? {
        eprintln!("thm: warning: {} missing, skipped", p.display());
    }
    // configs with their own [colors] section would hit duplicate keys against the
    // included section — in-place editing is the mechanism; retract any include we added
    edit::remove_marked_line(&p, &format!("include-file = {sref}/polybar/colors.ini"), &sref)?;
    let p = cfg("dunst/dunstrc");
    if !edit::apply_colors(&p, &sref, &colors, &dunst_map(), "\"")? {
        eprintln!("thm: warning: {} missing, skipped", p.display());
    }
    for (css, frag) in [("gtk-3.0/gtk.css", "gtk/gtk-3.css"), ("gtk-4.0/gtk.css", "gtk/gtk-4.css")] {
        let p = cfg(css);
        let block = std::fs::read_to_string(sdir.join(frag)).unwrap_or_default();
        // gtk.css is auto-loaded by GTK; creating it when absent can't overwrite anything
        if !edit::upsert_css_block(&p, &sref, &block, true)? {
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
