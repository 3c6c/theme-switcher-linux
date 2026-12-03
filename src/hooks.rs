//! Reload hooks — best effort: a missing binary or failing command warns, never aborts.

use std::path::Path;
use std::process::{Command, Stdio};

fn run(cmd: &[&str]) {
    match Command::new(cmd[0]).args(&cmd[1..]).output() {
        Ok(o) if o.status.success() => {}
        Ok(_) => eprintln!("thm: warning: `{}` failed", cmd.join(" ")),
        Err(_) => eprintln!("thm: warning: `{}` not found, skipped", cmd[0]),
    }
}

/// polybar: IPC restart when a bar is listening, else the conventional launch script.
/// The script is fire-and-forget with null stdio: polybar daemonizes behind it and
/// would otherwise hold our pipes open forever (Command::output would never see EOF).
fn polybar() {
    match Command::new("polybar-msg").args(["cmd", "restart"]).output() {
        Ok(o) if o.status.success() => {}
        _ => {
            let l = std::path::PathBuf::from(std::env::var("HOME").unwrap_or_default())
                .join(".config/polybar/launch.sh");
            if !l.exists() {
                eprintln!("thm: warning: polybar-msg failed and no launch.sh found");
                return;
            }
            match Command::new("bash")
                .arg(&l)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
            {
                Ok(_) => {}
                Err(_) => eprintln!("thm: warning: polybar restart via {} failed", l.display()),
            }
        }
    }
}

/// Apply order: xrdb first (xmonad reads it on restart), then the daemons.
pub fn reload(state: &Path) {
    let xres = state.join("xresources/colors.xresources").to_string_lossy().into_owned();
    run(&["xrdb", "-merge", &xres]);
    run(&["xmonad", "--restart"]);
    polybar();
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
