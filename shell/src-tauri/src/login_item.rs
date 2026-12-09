//! Login item: what macOS should start when the person logs in (RFC-0002 §4.2).
//!
//! Ruoxi registers itself through a per-user login-window launch agent —
//! `~/Library/LaunchAgents/<label>.plist` — rather than `SMAppService`, which
//! does not exist below macOS 13 and the bundle declares
//! `minimumSystemVersion` 10.15.
//!
//! The decision is a pure plan: [`plan`] reads no file and makes no OS call, so
//! every rule is a unit test instead of a login. The caller that saved the
//! setting is the one that applies it.

use std::path::{Path, PathBuf};

/// The agent's label, which is also the name of its file.
pub const LABEL: &str = "com.ruoxi.shell";

/// What the login item should be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Plan {
    /// The agent file should exist at `plist_path`.
    Write { plist_path: PathBuf },
    /// The agent file should not exist at `plist_path`.
    Remove { plist_path: PathBuf },
    /// Nothing should change, and the reason is why.
    ///
    /// The honest answer for a binary that cannot be started by the login
    /// window: registering it would create a broken item the person removes by
    /// hand, which is worse than a switch that does nothing.
    Skip { reason: String },
}

/// Whether `exe` is the executable inside a macOS app bundle.
///
/// A bundle is a directory ending in `.app` whose binary lives at
/// `Contents/MacOS/<name>`, so the component pair `Contents`, `MacOS` is the
/// test — `target/debug/nova-shell` and a bare `cargo test` binary have it
/// nowhere in their path.
pub fn is_bundled(exe: &Path) -> bool {
    let mut components = exe.components();
    while let Some(component) = components.next() {
        if component.as_os_str() == "Contents"
            && components
                .clone()
                .next()
                .map(|next| next.as_os_str() == "MacOS")
                .unwrap_or(false)
        {
            return true;
        }
    }
    false
}

/// The agent file inside `agents_dir` — the caller's `~/Library/LaunchAgents`.
pub fn plist_path(agents_dir: &Path) -> PathBuf {
    agents_dir.join(format!("{LABEL}.plist"))
}

/// What the login item should be for a saved `enabled` switch running from
/// `exe`.
///
/// Pure: `exe` and `agents_dir` are arguments, not a home directory or a
/// running-image path read from the environment or the disk, so the same
/// inputs always produce the same plan and a test needs neither a home
/// directory nor a login.
///
/// A binary outside an app bundle — `cargo tauri dev`, `cargo test` — is never
/// registered, whatever the switch says, because the login window would start
/// something the person cannot launch from the Finder and did not install.
pub fn plan(enabled: bool, exe: &Path, agents_dir: &Path) -> Plan {
    if !is_bundled(exe) {
        return Plan::Skip {
            reason: format!(
                "{} is not inside a macOS app bundle, so there is no installed app to start at login",
                exe.display()
            ),
        };
    }
    let plist_path = plist_path(agents_dir);
    if enabled {
        Plan::Write { plist_path }
    } else {
        Plan::Remove { plist_path }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The executable inside an installed app bundle.
    const INSTALLED: &str = "/Applications/Ruoxi.app/Contents/MacOS/ruoxi-shell";

    #[test]
    fn the_plan_follows_the_switch() {
        // A directory that does not exist: the planner must not look at it.
        let agents = Path::new("/nonexistent/Library/LaunchAgents");
        let agent_file = agents.join("com.ruoxi.shell.plist");
        let installed = Path::new(INSTALLED);

        assert_eq!(
            plan(true, installed, agents),
            Plan::Write {
                plist_path: agent_file.clone()
            },
            "the switch on must plan the agent file, not a removal"
        );
        assert_eq!(
            plan(false, installed, agents),
            Plan::Remove {
                plist_path: agent_file
            },
            "the switch off must plan a removal"
        );

        // Pure: the same inputs produce the same plan, with nothing on disk
        // for the answer to depend on.
        assert_eq!(plan(true, installed, agents), plan(true, installed, agents));
        assert_eq!(
            plan(false, installed, agents),
            plan(false, installed, agents)
        );
        assert!(!Path::new("/nonexistent").exists());
    }

    #[test]
    fn a_dev_binary_is_never_registered() {
        // A directory that does not exist: the planner must not look at it.
        let agents = Path::new("/nonexistent/Library/LaunchAgents");

        for dev in [
            "/Users/dev/ruoxi/shell/src-tauri/target/debug/nova-shell",
            "target/debug/deps/nova_shell-0f3a1b2c",
            // A path that names the components the bundle check looks for, but
            // not as a bundle's `Contents/MacOS` pair.
            "/Users/dev/MacOS/Contents/nova-shell",
            "/Users/dev/app.bundle/Contents/Resources/nova-shell",
        ] {
            // The switch being on is not enough: a development build must not
            // become a login item.
            match plan(true, Path::new(dev), agents) {
                Plan::Skip { reason } => {
                    assert!(
                        reason.contains(dev),
                        "the skip reason must name the binary it refused, got {reason:?}"
                    );
                    assert!(
                        reason.contains("bundle"),
                        "the skip reason must say why, got {reason:?}"
                    );
                }
                other => panic!("{dev} must not be registered at login, planned {other:?}"),
            }
        }

        // The bundled binary is unaffected: the switch still decides.
        assert_eq!(
            plan(true, Path::new(INSTALLED), agents),
            Plan::Write {
                plist_path: agents.join("com.ruoxi.shell.plist")
            }
        );
        assert!(is_bundled(Path::new(INSTALLED)));
        assert!(!is_bundled(Path::new("target/debug/nova-shell")));
        assert!(agents.join("com.ruoxi.shell.plist").starts_with(agents));
        assert!(!agents.exists());
    }
}
