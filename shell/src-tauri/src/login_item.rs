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
}

/// The agent file inside `agents_dir` — the caller's `~/Library/LaunchAgents`.
pub fn plist_path(agents_dir: &Path) -> PathBuf {
    agents_dir.join(format!("{LABEL}.plist"))
}

/// What the login item should be for a saved `enabled` switch.
///
/// Pure: `agents_dir` is an argument, not a home directory read from the
/// environment or the disk, so the same inputs always produce the same plan and
/// a test needs neither a home directory nor a login.
pub fn plan(enabled: bool, agents_dir: &Path) -> Plan {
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

    #[test]
    fn the_plan_follows_the_switch() {
        // A directory that does not exist: the planner must not look at it.
        let agents = Path::new("/nonexistent/Library/LaunchAgents");
        let agent_file = agents.join("com.ruoxi.shell.plist");

        assert_eq!(
            plan(true, agents),
            Plan::Write {
                plist_path: agent_file.clone()
            },
            "the switch on must plan the agent file, not a removal"
        );
        assert_eq!(
            plan(false, agents),
            Plan::Remove {
                plist_path: agent_file
            },
            "the switch off must plan a removal"
        );

        // Pure: the same inputs produce the same plan, with nothing on disk
        // for the answer to depend on.
        assert_eq!(plan(true, agents), plan(true, agents));
        assert_eq!(plan(false, agents), plan(false, agents));
        assert!(!Path::new("/nonexistent").exists());
    }
}
