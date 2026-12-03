//! Config safety contract, implemented: outside its own dirs the tool only comments out
//! hardcoded color lines (tagged `# thm:` + state path) and writes the generated value
//! beneath; tagged lines update in place; a `.bak` is made before the first edit.

use std::fs;
use std::path::{Path, PathBuf};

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
                        out += &format!("{indent}{key} = {quote}{v}{quote} {TAG} {state_ref}\n");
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
                        out += &format!("{indent}{key} = {quote}{v}{quote} {TAG} {state_ref}\n");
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
