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
    /// The agent file should exist at `plist_path` with `contents`.
    Write { plist_path: PathBuf, contents: String },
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

/// `text` as XML text content.
///
/// The path this ends up in is the one the person installed the app at, and a
/// folder name is allowed to contain `&`, `<`, `>` or a quote. Written raw, any
/// of those makes the property list unparseable — `launchd` then drops the item
/// and the switch is decorative again — so they become character references.
/// A space becomes one too: the requirement names it, and `&#32;` is the same
/// space to every XML reader while being immune to a tool that folds
/// whitespace.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            ' ' => out.push_str("&#32;"),
            other => out.push(other),
        }
    }
    out
}

/// The launch agent that starts `exe` at login, as a property list.
///
/// `LimitLoadToSessionType` is `Aqua` so the item loads in the person's GUI
/// session — the only one a menu-bar accessory app can draw into — and
/// `RunAtLoad` makes logging in start it. The executable is the single program
/// argument: there is no shell, no script, and nothing to quote.
pub fn agent_plist(exe: &Path) -> String {
    format!(
        concat!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n",
            "<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n",
            "<plist version=\"1.0\">\n",
            "<dict>\n",
            "\t<key>Label</key>\n",
            "\t<string>{label}</string>\n",
            "\t<key>ProgramArguments</key>\n",
            "\t<array>\n",
            "\t\t<string>{program}</string>\n",
            "\t</array>\n",
            "\t<key>RunAtLoad</key>\n",
            "\t<true/>\n",
            "\t<key>LimitLoadToSessionType</key>\n",
            "\t<string>Aqua</string>\n",
            "</dict>\n",
            "</plist>\n"
        ),
        label = escape(LABEL),
        program = escape(&exe.to_string_lossy()),
    )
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
        Plan::Write {
            plist_path,
            contents: agent_plist(exe),
        }
    } else {
        Plan::Remove { plist_path }
    }
}

/// What applying a plan did.
///
/// `Unchanged` is an outcome rather than a plan: [`plan`] stays pure (R1), so
/// it cannot know whether the file already says what it would write. Contrary
/// to the plan, applying may look at the disk, and the honest answer when the
/// agent file already holds these exact bytes is to leave it alone — rewriting
/// an identical file would bump its mtime for no reason and race a login.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Applied {
    /// The agent file was written and is now in place.
    Wrote,
    /// The agent file was there and is gone.
    Removed,
    /// Nothing needed changing: the file already said this, or was already
    /// missing when it should be removed.
    Unchanged,
    /// The plan said to skip, so nothing was touched.
    Skipped,
}

/// The temporary file the write goes through, inside `dir`.
///
/// Dot-prefixed and not ending in `.plist`, so a crash between the write and
/// the rename leaves something `launchd` will not try to load, and the process
/// id keeps two instances from writing over each other's half-written file.
fn temp_path(dir: &Path) -> PathBuf {
    dir.join(format!(".{LABEL}.plist.tmp-{}", std::process::id()))
}

/// Make the disk match `plan`.
///
/// The write is atomic — a temporary file in the same directory, then a rename
/// over the agent — so a login that happens mid-write sees the previous agent
/// or the next one, never a truncated file. Only `~/Library/LaunchAgents/
/// <label>.plist` is ever created or removed: the directory holds every other
/// app's login item, and one of those deleted is worse than the switch doing
/// nothing. A removal of a file that is already gone is success, because the
/// person logging in to no item is what the switch asked for.
///
/// The error names the login item and the path, because the caller that saved
/// the setting is the one that shows it.
pub fn apply(plan: &Plan) -> Result<Applied, String> {
    match plan {
        Plan::Skip { .. } => Ok(Applied::Skipped),
        Plan::Write {
            plist_path,
            contents,
        } => {
            if std::fs::read_to_string(plist_path).is_ok_and(|existing| existing == *contents) {
                return Ok(Applied::Unchanged);
            }
            let dir = plist_path.parent().ok_or_else(|| {
                format!(
                    "login item {LABEL}: {} has no parent directory",
                    plist_path.display()
                )
            })?;
            std::fs::create_dir_all(dir).map_err(|error| {
                format!(
                    "login item {LABEL}: cannot create {}: {error}",
                    dir.display()
                )
            })?;

            let temp = temp_path(dir);
            std::fs::write(&temp, contents).map_err(|error| {
                let _ = std::fs::remove_file(&temp);
                format!(
                    "login item {LABEL}: cannot write {}: {error}",
                    temp.display()
                )
            })?;
            std::fs::rename(&temp, plist_path).map_err(|error| {
                let _ = std::fs::remove_file(&temp);
                format!(
                    "login item {LABEL}: cannot install {} at {}: {error}",
                    temp.display(),
                    plist_path.display()
                )
            })?;
            Ok(Applied::Wrote)
        }
        Plan::Remove { plist_path } => match std::fs::remove_file(plist_path) {
            Ok(()) => Ok(Applied::Removed),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Applied::Unchanged),
            Err(error) => Err(format!(
                "login item {LABEL}: cannot remove {}: {error}",
                plist_path.display()
            )),
        },
    }
}

/// Where the login window loads a per-user agent from: `$HOME/Library/LaunchAgents`.
///
/// Resolved from the environment rather than from a new dependency, and
/// returned as an error instead of a guess: a login item written to the wrong
/// directory is a file nobody loads, which is the defect this module removes.
pub fn agents_dir() -> Result<PathBuf, String> {
    let home = std::env::var_os("HOME")
        .filter(|home| !home.is_empty())
        .ok_or_else(|| {
            format!("login item {LABEL}: HOME is not set, so there is no LaunchAgents directory")
        })?;
    Ok(PathBuf::from(home).join("Library").join("LaunchAgents"))
}

/// Make the login item match `enabled` for the app this process is running
/// from — the startup caller, and the one after a saved setting.
///
/// The `?` is the point: an apply that failed is the caller's to report. Only
/// the executable and the agents directory are resolved here; what to do with
/// them is still [`plan`]'s pure decision.
pub fn sync(enabled: bool) -> Result<Applied, String> {
    let exe = std::env::current_exe().map_err(|error| {
        format!("login item {LABEL}: cannot resolve the running executable: {error}")
    })?;
    sync_at(enabled, &exe, &agents_dir()?)
}

/// [`sync`] against an explicit executable and agents directory, so a test
/// needs neither a login nor a home directory.
pub fn sync_at(enabled: bool, exe: &Path, agents_dir: &Path) -> Result<Applied, String> {
    apply(&plan(enabled, exe, agents_dir))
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
                plist_path: agent_file.clone(),
                // R3 gave the write its contents; the decision under test here
                // is still which plan the switch picks.
                contents: agent_plist(installed),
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
                plist_path: agents.join("com.ruoxi.shell.plist"),
                contents: agent_plist(Path::new(INSTALLED)),
            }
        );
        assert!(is_bundled(Path::new(INSTALLED)));
        assert!(!is_bundled(Path::new("target/debug/nova-shell")));
        assert!(agents.join("com.ruoxi.shell.plist").starts_with(agents));
        assert!(!agents.exists());
    }

    /// The entries of `dir`, sorted, so an unexpected temporary file shows up.
    fn entries(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .expect("read the agents directory")
            .map(|entry| {
                entry
                    .expect("read the directory entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        names.sort();
        names
    }

    #[test]
    fn apply_writes_and_removes_only_our_agent() {
        let home = tempfile::tempdir().expect("tempdir");
        let agents = home.path().join("Library/LaunchAgents");
        std::fs::create_dir_all(&agents).expect("create the agents directory");

        // Another app's login item, which must survive every step below.
        let theirs = agents.join("com.example.their-agent.plist");
        std::fs::write(&theirs, "<?xml version=\"1.0\"?><plist/>").expect("write their agent");

        let installed = Path::new(INSTALLED);
        let agent = plist_path(&agents);
        let on = plan(true, installed, &agents);

        // On: the agent is written, with exactly the planned contents, and no
        // half-written temporary file is left beside it.
        assert_eq!(apply(&on), Ok(Applied::Wrote), "the switch on writes the agent");
        assert_eq!(
            std::fs::read_to_string(&agent).expect("read our agent"),
            agent_plist(installed),
            "the installed agent must be the planned property list"
        );
        assert_eq!(
            entries(&agents),
            vec![
                "com.example.their-agent.plist".to_string(),
                "com.ruoxi.shell.plist".to_string(),
            ],
            "writing our agent must leave their file alone and leave no temporary file"
        );

        // Applying the same plan again touches nothing: the file already says
        // this, so it keeps its identity and its modification time.
        let before = std::fs::metadata(&agent).expect("stat our agent");
        let inode_before = {
            use std::os::unix::fs::MetadataExt;
            (before.ino(), before.mtime(), before.mtime_nsec())
        };
        assert_eq!(
            apply(&on),
            Ok(Applied::Unchanged),
            "an identical agent file is not rewritten"
        );
        let after = std::fs::metadata(&agent).expect("stat our agent");
        let inode_after = {
            use std::os::unix::fs::MetadataExt;
            (after.ino(), after.mtime(), after.mtime_nsec())
        };
        assert_eq!(
            inode_before, inode_after,
            "an unchanged agent must not be replaced"
        );
        assert_eq!(
            std::fs::read_to_string(&theirs).expect("read their agent"),
            "<?xml version=\"1.0\"?><plist/>",
            "re-applying must not touch their file"
        );

        // Skip touches nothing, whatever the switch says or the file holds.
        let skipped = plan(true, Path::new("target/debug/nova-shell"), &agents);
        assert_eq!(apply(&skipped), Ok(Applied::Skipped));
        assert_eq!(
            std::fs::read_to_string(&agent).expect("our agent survives a skip"),
            agent_plist(installed)
        );
        assert_eq!(entries(&agents).len(), 2, "a skip leaves no new file");

        // Off: our agent is removed, their file stays byte for byte.
        assert_eq!(
            apply(&plan(false, installed, &agents)),
            Ok(Applied::Removed),
            "the switch off removes the agent"
        );
        assert!(!agent.exists(), "the agent file must be gone");
        assert_eq!(
            entries(&agents),
            vec!["com.example.their-agent.plist".to_string()],
            "only our agent may be removed"
        );
        assert_eq!(
            std::fs::read_to_string(&theirs).expect("read their agent"),
            "<?xml version=\"1.0\"?><plist/>",
            "removing ours must not rewrite theirs"
        );

        // Off again, with nothing to remove: already where the switch wants it.
        assert_eq!(
            apply(&plan(false, installed, &agents)),
            Ok(Applied::Unchanged),
            "a missing agent file is success, not an error"
        );
        assert_eq!(
            entries(&agents),
            vec!["com.example.their-agent.plist".to_string()],
            "a removal of nothing removes nothing"
        );
    }

    /// The `<array>` of `ProgramArguments`, without the other keys.
    fn program_arguments(plist: &str) -> &str {
        plist
            .split("<key>ProgramArguments</key>")
            .nth(1)
            .and_then(|rest| rest.split("</array>").next())
            .expect("the agent must name the program it starts")
    }

    /// The text node the program argument is written into — the only part of
    /// the file a path can break.
    fn program_value(plist: &str) -> &str {
        program_arguments(plist)
            .split("<string>")
            .nth(1)
            .and_then(|rest| rest.split("</string>").next())
            .expect("the program argument must be a string")
    }

    #[test]
    fn the_agent_names_this_app_and_runs_at_load() {
        let plist = agent_plist(Path::new(INSTALLED));

        assert!(
            plist.contains(&format!("<key>Label</key>\n\t<string>{LABEL}</string>")),
            "the agent file must carry the bundle's label, got:\n{plist}"
        );
        assert!(
            plist.contains("<key>RunAtLoad</key>\n\t<true/>"),
            "logging in must start the app, got:\n{plist}"
        );
        assert!(
            plist.contains("<key>LimitLoadToSessionType</key>\n\t<string>Aqua</string>"),
            "the item must load in the GUI session, got:\n{plist}"
        );

        // The executable is the single program argument: no shell, no script,
        // nothing to word-split.
        let arguments = program_arguments(&plist);
        assert_eq!(
            arguments.matches("<string>").count(),
            1,
            "the app must be the only program argument, got:\n{arguments}"
        );
        assert!(
            arguments.contains(&format!("<string>{INSTALLED}</string>")),
            "the agent must start the installed binary, got:\n{arguments}"
        );

        // A folder name is allowed to hold the characters that end an XML text
        // node. Escaped, the plist still parses and still reads back as the
        // same path; raw, `launchd` would drop the item.
        let awkward = Path::new("/Applications/Ruoxi & <Co> App.app/Contents/MacOS/ruoxi-shell");
        let escaped = agent_plist(awkward);
        assert!(
            program_arguments(&escaped)
                .contains("<string>/Applications/Ruoxi&#32;&amp;&#32;&lt;Co&gt;&#32;App.app/Contents/MacOS/ruoxi-shell</string>"),
            "a path with &, < or a space must be XML-escaped, got:\n{escaped}"
        );
        assert!(
            !program_value(&escaped).contains('&') || escaped.contains("&amp;"),
            "the escaped text node must hold no raw ampersand, got:\n{escaped}"
        );
        assert!(
            !program_value(&escaped).contains('<') && !program_value(&escaped).contains(' '),
            "no raw special character may survive into the text node, got:\n{escaped}"
        );

        // Parseable, and the character references are the same path: the proof
        // is the system's own property-list reader, not a substring of ours.
        #[cfg(target_os = "macos")]
        {
            let dir = tempfile::tempdir().expect("tempdir");
            let file = dir.path().join(format!("{LABEL}.plist"));
            std::fs::write(&file, &escaped).expect("write the agent");

            let lint = std::process::Command::new("plutil")
                .arg("-lint")
                .arg("-s")
                .arg(&file)
                .output()
                .expect("run plutil");
            assert!(
                lint.status.success(),
                "plutil rejected the escaped agent: {}",
                String::from_utf8_lossy(&lint.stderr)
            );

            let read_back = std::process::Command::new("plutil")
                .args(["-convert", "json", "-o", "-"])
                .arg(&file)
                .output()
                .expect("run plutil");
            assert!(
                read_back.status.success(),
                "plutil could not read the agent back: {}",
                String::from_utf8_lossy(&read_back.stderr)
            );
            let json = String::from_utf8_lossy(&read_back.stdout);
            assert!(
                json.contains("Ruoxi & <Co> App.app"),
                "the escaped path must read back as the installed path, got: {json}"
            );
            assert!(
                json.contains(&format!("\"Label\":\"{LABEL}\"")) && json.contains("\"RunAtLoad\":true"),
                "the system reader must see the label and RunAtLoad, got: {json}"
            );
        }
    }

    #[test]
    fn sync_applies_the_saved_switch_and_names_the_item_when_it_cannot() {
        let home = tempfile::tempdir().expect("tempdir");
        let agents = home.path().join("Library/LaunchAgents");
        std::fs::create_dir_all(&agents).expect("create the agents directory");
        let installed = Path::new(INSTALLED);
        let agent = plist_path(&agents);

        // On: the saved switch becomes a file on disk, not a return value
        // somebody has to remember to apply.
        assert_eq!(
            sync_at(true, installed, &agents),
            Ok(Applied::Wrote),
            "a saved switch on must install the agent"
        );
        assert_eq!(
            std::fs::read_to_string(&agent).expect("read our agent"),
            agent_plist(installed),
            "the installed agent must be the planned property list"
        );

        // Off: the same call removes it.
        assert_eq!(
            sync_at(false, installed, &agents),
            Ok(Applied::Removed),
            "a saved switch off must remove the agent"
        );
        assert!(!agent.exists(), "the switch off must leave no agent behind");

        // A development binary is skipped rather than installed as a broken
        // login item, and the switch being on does not change that.
        assert_eq!(
            sync_at(true, Path::new("target/debug/nova-shell"), &agents),
            Ok(Applied::Skipped),
            "a dev binary must be skipped, not registered"
        );
        assert!(!agent.exists());

        // The failure the caller must see: the agents directory cannot be
        // created, and the error names the login item that did not happen.
        let blocker = home.path().join("blocker");
        std::fs::write(&blocker, b"not a directory").expect("write the blocking file");
        let error = sync_at(true, installed, &blocker.join("LaunchAgents"))
            .expect_err("an unwritable agents directory must fail, not be reported as applied");
        assert!(
            error.contains(LABEL),
            "the failure must name the login item, got {error:?}"
        );
    }
}
