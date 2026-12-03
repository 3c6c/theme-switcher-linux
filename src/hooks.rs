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
