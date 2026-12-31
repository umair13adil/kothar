//! Decides what happens when the agent wants to use a tool: go ahead, ask the
//! user, or refuse. This is the "Ask first" mode.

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
    /// The tool would fail or is not one of Kothar's. No need to ask.
    Refuse,
}

pub fn decide(root: &Path, tool: &str, args: &Value) -> Decision {
    match tool {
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
