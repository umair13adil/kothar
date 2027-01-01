//! A small agent of Kothar's own, for the App Store edition. It speaks the
//! same protocol as goose (ACP on its input and output) and uses the same file
//! tools, so [`crate::agent`] treats both alike. goose can only reach a model
//! server through the network, and this one uses [`crate::socket`].
//!
//! It decides nothing: it asks before each tool, and the app says yes or no.
#![cfg(unix)]

use crate::socket;
use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::time::Duration;

/// Rounds of the model in one turn. The app stops loops earlier.
const ROUNDS: usize = 50;
/// The name of the socket file for this program.
pub const SOCKET: &str = "KOTHAR_SOCKET";
/// In place of old text that no longer fits in the model's memory.
const OLD: &str = "(This was left out, because the chat got long. Read it again if you need it.)";

/// The body of `kothar-helper acp`.
pub fn main() -> Result<()> {
    let env = |name: &str| std::env::var(name).with_context(|| format!("{name} is missing"));
    let prompt = PathBuf::from(env("GOOSE_PATH_ROOT")?).join("config/prompts/system.md");
    let (tx, input) = channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(|l| l.ok()) {
            if serde_json::from_str(&line).is_ok_and(|m: Value| tx.send(m).is_err()) {
                break;
            }
        }
    });
    let mut agent = OwnAgent {
        input,
        socket: env(SOCKET)?.into(),
        key: env("OPENAI_API_KEY")?,
        model: env("GOOSE_MODEL")?,
        context: env("GOOSE_CONTEXT_LIMIT")?.parse()?,
        messages: vec![json!({ "role": "system", "content": std::fs::read_to_string(prompt)? })],
        tools: None,
        next: 1,
    };
    while let Ok(msg) = agent.input.recv() {
        let Some(id) = msg.get("id").cloned() else { continue };
        let result = match msg["method"].as_str() {
            Some("initialize") => Ok(json!({ "protocolVersion": 1, "agentCapabilities": {} })),
            Some("session/new") => agent.open(&msg["params"]).map(|()| json!({ "sessionId": "own" })),
            Some("session/prompt") => agent.prompt(&msg["params"]["prompt"]).map(|done| json!({ "stopReason": if done { "end_turn" } else { "cancelled" } })),
            _ => continue,
        };
        say(&match result {
            Ok(r) => json!({ "jsonrpc": "2.0", "id": id, "result": r }),
            Err(e) => json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32603, "message": format!("{e:#}") } }),
        })?;
    }
    Ok(())
}

struct OwnAgent {
    input: Receiver<Value>,
    socket: PathBuf,
    key: String,
    model: String,
    context: u64,
    messages: Vec<Value>,
    tools: Option<Tools>,
    next: u64,
}

/// What came of one answer of the model.
struct Said {
    text: String,
    /// Id, name and arguments as text.
    calls: Vec<(String, String, String)>,
}

impl OwnAgent {
    fn open(&mut self, params: &Value) -> Result<()> {
        if let Some(server) = params["mcpServers"].get(0) {
            self.tools = Some(Tools::start(server)?);
        }
        Ok(())
    }

    /// False if the user stopped it.
    fn prompt(&mut self, prompt: &Value) -> Result<bool> {
        let text = prompt.as_array().into_iter().flatten().filter_map(|p| p["text"].as_str()).collect::<Vec<_>>().join("\n");
        self.messages.push(json!({ "role": "user", "content": text }));
        for _ in 0..ROUNDS {
            let Some(said) = self.ask()? else { return Ok(false) };
            let calls: Vec<Value> = said.calls.iter().map(|(id, name, args)| {
                // The server cannot read a history with broken arguments.
                let args = if serde_json::from_str::<Value>(args).is_ok_and(|a| a.is_object()) { args } else { "{}" };
                json!({ "id": id, "type": "function", "function": { "name": name, "arguments": args } })
            }).collect();
            let mut message = json!({ "role": "assistant", "content": said.text });
            if !calls.is_empty() {
                message["tool_calls"] = calls.into();
                if said.text.is_empty() {
                    message["content"] = Value::Null;
                }
            }
            self.messages.push(message);
            if said.calls.is_empty() {
                return Ok(true);
            }
            let round = self.next;
            let mut stopped = false;
            for (id, name, args) in said.calls {
                let out = if stopped { None } else { self.call(&id, &name, &args, round)? };
                stopped = out.is_none();
                // Each call needs an answer in the history, also a stopped one.
                let out = out.unwrap_or_else(|| "The user stopped this.".into());
                self.messages.push(json!({ "role": "tool", "tool_call_id": id, "content": out }));
            }
            if stopped {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Runs a tool, if the app allows it. `None` if the user stopped the turn.
    fn call(&mut self, id: &str, name: &str, args: &str, round: u64) -> Result<Option<String>> {
        let args: Value = serde_json::from_str(args).unwrap_or(Value::Null);
        update(json!({
            "sessionUpdate": "tool_call", "toolCallId": id, "title": name, "rawInput": args,
            "_meta": { "goose": { "toolCall": { "toolName": name }, "messageId": round.to_string() } },
        }))?;
        let (text, ok) = if !args.is_object() {
            ("The arguments were not valid JSON, so nothing was done. Call the tool again.".into(), false)
        } else {
            let ask = self.next;
            self.next += 1;
            say(&json!({ "jsonrpc": "2.0", "id": ask, "method": "session/request_permission", "params": {
                "sessionId": "own", "toolCall": { "toolCallId": id, "rawInput": args },
                "options": [{ "optionId": "allow_once", "name": "Allow", "kind": "allow_once" }, { "optionId": "reject_once", "name": "Don't allow", "kind": "reject_once" }],
            } }))?;
            let outcome = loop {
                let msg = self.input.recv().context("the app is gone")?;
                if msg["method"] == "session/cancel" {
                    return Ok(None);
                }
                if msg["id"] == ask {
                    break msg["result"]["outcome"].clone();
                }
            };
            if outcome["outcome"] == "cancelled" {
                return Ok(None);
            }
            match (&mut self.tools, outcome["optionId"] == "allow_once") {
                (Some(tools), true) => tools.call(name, &args)?,
                _ => ("The user did not allow this, so nothing was done.".into(), false),
            }
        };
        update(json!({
            "sessionUpdate": "tool_call_update", "toolCallId": id, "status": if ok { "completed" } else { "failed" },
            "content": [{ "type": "content", "content": { "type": "text", "text": text } }],
        }))?;
        Ok(Some(text))
    }

    /// One answer of the model. `None` if the user stopped it.
    fn ask(&mut self) -> Result<Option<Said>> {
        shorten(&mut self.messages, self.context as usize * 3 / 4 * 3);
        let mut body = json!({ "model": self.model, "messages": self.messages, "stream": true, "stream_options": { "include_usage": true } });
        if let Some(t) = &self.tools {
            body["tools"] = t.list.clone();
            body["tool_choice"] = "auto".into();
        }
        let (tx, parts) = channel();
        let (send_stop, stop) = channel();
        let (socket, key) = (self.socket.clone(), self.key.clone());
        std::thread::spawn(move || {
            let answer = match socket::request(&socket, &key, "/v1/chat/completions", Some(&body), None) {
                Ok(a) => a,
                Err(e) => return drop(tx.send(Err(e))),
            };
            let _ = answer.stream().map(|s| send_stop.send(s));
            for line in BufReader::new(answer).lines() {
                let part = match line {
                    Ok(l) => match l.strip_prefix("data: ") {
                        Some("[DONE]") => break,
                        Some(t) => serde_json::from_str::<Value>(t).map_err(Into::into),
                        None => continue,
                    },
                    Err(e) => Err(e.into()),
                };
                if tx.send(part).is_err() {
                    break; // Closes the connection, and the server stops too.
                }
            }
        });
        let mut said = Said { text: String::new(), calls: Vec::new() };
        loop {
            match parts.recv_timeout(Duration::from_millis(50)) {
                Ok(part) => {
                    let part = part?;
                    if let Some(e) = part["error"]["message"].as_str() {
                        bail!("{e}");
                    }
                    if let Some(used) = part["usage"]["total_tokens"].as_u64() {
                        update(json!({ "sessionUpdate": "usage_update", "used": used, "size": self.context }))?;
                    }
                    self.take(&part["choices"][0]["delta"], &mut said)?;
                }
                Err(RecvTimeoutError::Disconnected) => return Ok(Some(said)),
                Err(RecvTimeoutError::Timeout) => {}
            }
            while let Ok(msg) = self.input.try_recv() {
                if msg["method"] == "session/cancel" {
                    if let Ok(s) = stop.try_recv() {
                        let _ = s.shutdown(std::net::Shutdown::Both);
                    }
                    if !said.text.is_empty() {
                        self.messages.push(json!({ "role": "assistant", "content": said.text }));
                    }
                    return Ok(None);
                }
            }
        }
    }

    fn take(&mut self, delta: &Value, said: &mut Said) -> Result<()> {
        if let Some(t) = delta["content"].as_str().filter(|t| !t.is_empty()) {
            said.text += t;
            update(json!({ "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": t } }))?;
        }
        for c in delta["tool_calls"].as_array().into_iter().flatten() {
            let at = c["index"].as_u64().unwrap_or(0) as usize;
            if at > 100 {
                bail!("the model called too many tools at once");
            }
            while said.calls.len() <= at {
                // Its own ids, because some models give each call the same one.
                said.calls.push((format!("call-{}", self.next), String::new(), String::new()));
                self.next += 1;
            }
            said.calls[at].1 += c["function"]["name"].as_str().unwrap_or("");
            said.calls[at].2 += c["function"]["arguments"].as_str().unwrap_or("");
        }
        Ok(())
    }
}

/// Makes room in the model's memory: first the oldest results of tools go, then
/// the oldest long messages. `most` is in letters. The instructions and the
/// last question with all after it stay.
fn shorten(messages: &mut [Value], most: usize) {
    let size = |m: &Value| m["content"].as_str().map_or(0, str::len) + m["tool_calls"].as_array().map_or(0, |c| c.iter().map(|c| c["function"]["arguments"].as_str().map_or(0, str::len)).sum());
    let mut all: usize = messages.iter().map(size).sum();
    let last = messages.iter().rposition(|m| m["role"] == "user").unwrap_or(0);
    let old = |m: &Value, tool: bool| (m["role"] == "tool") == tool && m["content"].as_str().is_some_and(|t| t.len() > OLD.len());
    // The newest result stays also in a long turn, or the model reads in circles.
    let newest = messages.len().saturating_sub(1);
    let order: Vec<usize> = (1..newest).filter(|i| old(&messages[*i], true)).chain((1..last).filter(|i| old(&messages[*i], false))).collect();
    for i in order {
        if all <= most {
            break;
        }
        all -= messages[i]["content"].as_str().map_or(0, str::len) - OLD.len();
        messages[i]["content"] = OLD.into();
    }
}

fn say(msg: &Value) -> Result<()> {
    let mut out = std::io::stdout().lock();
    writeln!(out, "{msg}")?;
    Ok(out.flush()?)
}

fn update(what: Value) -> Result<()> {
    say(&json!({ "jsonrpc": "2.0", "method": "session/update", "params": { "sessionId": "own", "update": what } }))
}

/// Kothar's file tools, a program of their own that speaks MCP.
struct Tools {
    child: Child,
    to: Option<ChildStdin>,
    from: BufReader<ChildStdout>,
    /// As the model gets them.
    list: Value,
    /// The model's name for a tool to the real one.
    names: HashMap<String, String>,
    next: u64,
}

impl Tools {
    fn start(server: &Value) -> Result<Self> {
        let texts = |v: &Value| v.as_array().into_iter().flatten().filter_map(|a| a.as_str().map(str::to_owned)).collect::<Vec<_>>();
        let env = server["env"].as_array().into_iter().flatten().filter_map(|e| Some((e["name"].as_str()?, e["value"].as_str()?)));
        let mut child = Command::new(server["command"].as_str().context("no program for the tools")?)
            .args(texts(&server["args"]))
            .envs(env)
            .env_remove("OPENAI_API_KEY")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .context("could not start the file tools")?;
        let (to, from) = (child.stdin.take(), BufReader::new(child.stdout.take().expect("piped")));
        let mut tools = Self { child, to, from, list: json!([]), names: HashMap::new(), next: 1 };
        tools.request("initialize", json!({ "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "kothar", "version": env!("CARGO_PKG_VERSION") } }))?;
        let list = tools.request("tools/list", json!({}))?;
        let prefix = server["name"].as_str().unwrap_or("kothar");
        let mut out = Vec::new();
        for t in list["tools"].as_array().into_iter().flatten() {
            let real = t["name"].as_str().context("a tool without a name")?;
            let name = format!("{prefix}__{real}");
            out.push(json!({ "type": "function", "function": { "name": name, "description": t["description"], "parameters": t["inputSchema"] } }));
            tools.names.insert(name, real.to_owned());
        }
        // Small models are sensitive to the order. Qwen3 4B copies text for a
        // change correctly with this one, which is also goose's.
        out.sort_by(|a, b| a["function"]["name"].as_str().cmp(&b["function"]["name"].as_str()));
        tools.list = out.into();
        Ok(tools)
    }

    fn request(&mut self, method: &str, params: Value) -> Result<Value> {
        let id = self.next;
        self.next += 1;
        let to = self.to.as_mut().context("the file tools stopped")?;
        writeln!(to, "{}", json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))?;
        to.flush()?;
        loop {
            let mut line = String::new();
            if self.from.read_line(&mut line)? == 0 {
                bail!("the file tools stopped");
            }
            let Ok(msg) = serde_json::from_str::<Value>(&line) else { continue };
            if msg["id"] == id {
                if let Some(e) = msg.get("error") {
                    bail!("file tools: {}", e["message"].as_str().unwrap_or("unknown error"));
                }
                return Ok(msg["result"].clone());
            }
        }
    }

    /// The text for the model, and whether it worked.
    fn call(&mut self, name: &str, args: &Value) -> Result<(String, bool)> {
        let Some(real) = self.names.get(name).cloned() else {
            return Ok((format!("There is no tool called {name}."), false));
        };
        let got = self.request("tools/call", json!({ "name": real, "arguments": args }))?;
        let text = got["content"].as_array().into_iter().flatten().filter_map(|c| c["text"].as_str()).collect::<Vec<_>>().join("\n");
        Ok((text, got["isError"] != true))
    }
}

impl Drop for Tools {
    fn drop(&mut self) {
        // They stop when their input closes.
        self.to.take();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn makes_room_from_the_oldest() {
        let long = "x".repeat(1000);
        let m = |role: &str| json!({ "role": role, "content": long });
        let mut all = vec![m("system"), m("user"), m("tool"), m("assistant"), m("user"), m("tool"), m("tool")];
        shorten(&mut all, 7_000);
        assert!(all.iter().all(|m| m["content"] == long));
        shorten(&mut all, 5_500);
        let left: Vec<bool> = all.iter().map(|m| m["content"] == long).collect();
        assert_eq!(left, [true, true, false, true, true, false, true]);
        shorten(&mut all, 1);
        let left: Vec<bool> = all.iter().map(|m| m["content"] == long).collect();
        assert_eq!(left, [true, false, false, false, true, false, true], "the instructions, the question and the newest result stay");
    }
}
