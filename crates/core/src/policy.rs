//! Decides what happens when the agent wants to use a tool: go ahead, ask the
//! user, or refuse. This is the "Ask first" mode.

use crate::skills::Access;
use crate::tools::{self, Change};
use serde_json::Value;
use std::path::Path;

#[derive(Clone, Debug, serde::Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Proposal {
    Files { tool: String, changes: Vec<Change> },
    Command { command: String },
}

pub enum Decision {
    /// Reading inside the folder.
    Allow,
    Ask(Proposal),
    /// None of the skills that are on may do this.
    NotWithSkills,
    /// The tool would fail or is not one of Kothar's. No need to ask.
    Refuse,
}

pub fn decide(root: &Path, access: Access, tool: &str, args: &Value) -> Decision {
    match tool {
        "write_file" | "edit_file" | "move_file" if !access.change => Decision::NotWithSkills,
        "run_command" if !access.commands => Decision::NotWithSkills,
        "list_files" | "read_file" | "search_files" => {
            match tools::inside(root, args["path"].as_str().unwrap_or(".")) {
                Ok(_) => Decision::Allow,
                Err(_) => Decision::Refuse,
            }
        }
        "write_file" | "edit_file" | "move_file" => match tools::plan(root, tool, args) {
            Ok(changes) => Decision::Ask(Proposal::Files { tool: tool.into(), changes }),
            // Let the call run, so that the model is told what was wrong. It
            // cannot change anything, because no approval was recorded.
            Err(_) => Decision::Allow,
        },
        "run_command" => match args["command"].as_str() {
            Some(c) => Decision::Ask(Proposal::Command { command: c.into() }),
            None => Decision::Refuse,
        },
        _ => Decision::Refuse,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn holds_the_agent_to_its_skills() {
        let t = tempfile::tempdir().unwrap();
        let root = tools::canonical_root(t.path()).unwrap();
        let try_all = |access| {
            let calls = [
                ("read_file", json!({ "path": "a.txt" })),
                ("write_file", json!({ "path": "a.txt", "content": "x" })),
                ("edit_file", json!({ "path": "a.txt", "find": "x", "replace": "y" })),
                ("move_file", json!({ "from": "a.txt", "to": "b.txt" })),
                ("run_command", json!({ "command": "ls" })),
            ];
            calls.map(|(tool, args)| match decide(&root, access, tool, &args) {
                Decision::Allow => 'a',
                Decision::Ask(_) => '?',
                Decision::NotWithSkills => '-',
                Decision::Refuse => 'x',
            })
        };
        // The edit and the move fit no file, so the tool itself says so.
        assert_eq!(try_all(Access::ALL), ['a', '?', 'a', 'a', '?']);
        assert_eq!(try_all(Access { change: false, commands: false }), ['a', '-', '-', '-', '-']);
        assert_eq!(try_all(Access { change: true, commands: false }), ['a', '?', 'a', 'a', '-']);
    }
}
