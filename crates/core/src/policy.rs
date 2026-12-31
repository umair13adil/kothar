//! Decides what happens when the agent wants to use a tool: go ahead, ask the
//! user, or refuse. That depends on the mode of the chat and on its skills.

use crate::skills::Access;
use crate::sources::Reach;
use crate::tools::{self, Change};
use serde_json::Value;
use std::path::Path;

#[derive(Clone, Debug, serde::Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Proposal {
    Files { tool: String, changes: Vec<Change> },
    /// `internet` only for an install that Kothar itself runs.
    Command { command: String, internet: bool },
}

/// What the user lets a chat do. It can change at any time, also while the
/// model works.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// Changes files without asking, with undo. Asks before each command.
    Auto,
    /// Asks before each change and command.
    #[default]
    Write,
    /// Only reads and answers.
    Read,
    /// Only reads, and says what it would do.
    Plan,
}

impl Mode {
    pub fn access(self) -> Access {
        match self {
            Mode::Auto | Mode::Write => Access::ALL,
            Mode::Read | Mode::Plan => Access::default(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum No {
    /// There is no project folder.
    Folder,
    Mode,
    /// None of the skills at work may do this.
    Skills,
}

pub enum Decision {
    /// Reading, or a call that the tool itself will refuse.
    Allow,
    Ask(Proposal),
    /// The user chose the Auto mode, and Kothar can undo this.
    Go(Proposal),
    /// Not allowed in this chat as it is set now.
    No(No),
    /// Not one of Kothar's tools, or it makes no sense. No need to ask.
    Refuse,
}

pub fn decide(reach: &Reach, mode: Mode, access: Access, tool: &str, args: &Value) -> Decision {
    let changes = matches!(tool, "edit_file" | "move_file" | "write_file" | "run_command");
    if changes && !reach.works {
        return Decision::No(No::Folder);
    }
    if changes && mode.access() == Access::default() {
        return Decision::No(No::Mode);
    }
    match tool {
        "edit_file" if !access.change => Decision::No(No::Skills),
        "move_file" if !access.rename => Decision::No(No::Skills),
        // New files only, if it may not change the ones that are there.
        "write_file" if !access.create || !access.change && exists(&reach.root, args) => Decision::No(No::Skills),
        "run_command" if !access.commands => Decision::No(No::Skills),
        "list_files" | "read_file" | "search_files" => match reach.find(args["path"].as_str().unwrap_or(".")) {
            Ok(_) => Decision::Allow,
            Err(_) => Decision::Refuse,
        },
        "write_file" | "edit_file" | "move_file" => match reach.plan(tool, args) {
            Ok(changes) => {
                // A new document in place of an old one loses its pictures and look.
                let over = |c: &Change| c.before.is_some() && crate::make::is_made(&c.path.to_string_lossy());
                let go = mode == Mode::Auto && !changes.iter().any(|c| hidden(&reach.root, &c.path) || over(c));
                let proposal = Proposal::Files { tool: tool.into(), changes };
                if go { Decision::Go(proposal) } else { Decision::Ask(proposal) }
            }
            // Let the call run, so that the model is told what was wrong. It
            // cannot change anything, because no approval was recorded.
            Err(_) => Decision::Allow,
        },
        // Also in Auto: Kothar cannot undo what a command does.
        "run_command" => match args["command"].as_str() {
            Some(c) => Decision::Ask(match crate::install::read(c) {
                // The user sees the line that really runs.
                Some(i) => Proposal::Command { command: i.command(&reach.root), internet: true },
                None => Proposal::Command { command: c.into(), internet: false },
            }),
            None => Decision::Refuse,
        },
        _ => Decision::Refuse,
    }
}

/// Settings of programs, such as .git/hooks or .env. Some of them run by
/// themselves later, so the user sees each change to them in any mode.
fn hidden(root: &Path, path: &Path) -> bool {
    path.strip_prefix(root).map_or(true, |p| p.components().any(|c| c.as_os_str().to_string_lossy().starts_with('.')))
}

/// Also true if the path is no good, to be safe.
fn exists(root: &Path, args: &Value) -> bool {
    tools::inside(root, args["path"].as_str().unwrap_or_default()).map_or(true, |p| p.symlink_metadata().is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn holds_the_agent_to_its_skills() {
        let t = tempfile::tempdir().unwrap();
        let root = tools::canonical_root(t.path()).unwrap();
        let reach = Reach::project(root.clone());
        let try_in = |reach: &Reach, mode, access| {
            let calls = [
                ("read_file", json!({ "path": "a.txt" })),
                ("write_file", json!({ "path": "a.txt", "content": "x" })),
                ("edit_file", json!({ "path": "a.txt", "find": "x", "replace": "y" })),
                ("move_file", json!({ "from": "a.txt", "to": "b.txt" })),
                ("run_command", json!({ "command": "ls" })),
            ];
            calls.map(|(tool, args)| match decide(reach, mode, access, tool, &args) {
                Decision::Allow => 'a',
                Decision::Ask(_) => '?',
                Decision::Go(_) => '!',
                Decision::No(No::Skills) => '-',
                Decision::No(No::Mode) => 'm',
                Decision::No(No::Folder) => 'f',
                Decision::Refuse => 'x',
            })
        };
        let try_all = |access| try_in(&reach, Mode::Write, access);
        // The edit and the move fit no file, so the tool itself says so.
        assert_eq!(try_all(Access::ALL), ['a', '?', 'a', 'a', '?']);
        assert_eq!(try_all(Access::default()), ['a', '-', '-', '-', '-']);
        assert_eq!(try_all(Access { commands: false, ..Access::ALL }), ['a', '?', 'a', 'a', '-']);
        assert_eq!(try_all(Access { rename: true, ..Default::default() }), ['a', '-', '-', 'a', '-']);
        let create = Access { create: true, ..Default::default() };
        assert_eq!(try_all(create), ['a', '?', '-', '-', '-']);
        std::fs::write(root.join("a.txt"), "mine").unwrap();
        assert_eq!(try_all(create), ['a', '-', '-', '-', '-'], "it may not write over a file");
        for mode in [Mode::Read, Mode::Plan] {
            assert_eq!(try_in(&reach, mode, Access::ALL), ['a', 'm', 'm', 'm', 'm']);
        }
        assert_eq!(try_in(&reach, Mode::Auto, Access::ALL), ['a', '!', 'a', '!', '?'], "a command always asks");
        assert_eq!(try_in(&reach, Mode::Auto, create), ['a', '-', '-', '-', '-']);
        let hook = json!({ "path": ".git/hooks/pre-commit", "content": "x" });
        assert!(matches!(decide(&reach, Mode::Auto, Access::ALL, "write_file", &hook), Decision::Ask(_)));
        let chat = Reach { works: false, ..reach };
        assert_eq!(try_in(&chat, Mode::Auto, Access::ALL), ['a', 'f', 'f', 'f', 'f']);
    }
}
