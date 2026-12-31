//! What happens with a message, step by step, for the map next to the chat.
//!
//! Every step here really took place. A model picks its next tool only when it
//! gets there, so what it will do cannot be known. Only the steps that must
//! follow are announced, in [`Event::Plan`].

use crate::agent::Event;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// The user's message. It starts a new tree.
    Message,
    /// What Kothar worked out by itself, without the model.
    Kothar,
    /// Text that Kothar gave to the model.
    Given,
    Model,
    Tool,
    /// The user decides.
    You,
    Answer,
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Working,
    Waiting,
    Done,
    Failed,
    Stopped,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Step {
    pub id: u64,
    /// The step it belongs to. `None` for the main line of the tree.
    pub parent: Option<u64>,
    pub kind: Kind,
    pub state: State,
    pub title: String,
    /// What went in and came out.
    pub detail: String,
    /// About how much of the model's memory it takes, in tokens.
    pub tokens: usize,
}

const MAX_DETAIL: usize = 4_000;

/// A token is about four letters of English. Only for the parts: the total
/// comes from the agent.
pub fn tokens(text: &str) -> usize {
    text.chars().count().div_ceil(4)
}

#[derive(Default)]
struct Inner {
    /// Of this message.
    steps: Vec<Step>,
    /// Text the model got before the first message, until it is shown.
    before: Option<(String, String)>,
    /// The model's turn that is running.
    model: Option<u64>,
    /// The newest one, also when it is over.
    latest: Option<u64>,
    /// The one that asked for the last tool, with the id of its message.
    asker: Option<(u64, String)>,
    passes: usize,
    answer: Option<u64>,
    /// Tool call id to step.
    calls: HashMap<String, u64>,
    /// Tools without a result.
    open: usize,
    change: bool,
    asked: bool,
    checked: bool,
    busy: bool,
}

#[derive(Clone)]
pub struct Steps {
    inner: Arc<Mutex<Inner>>,
    emit: Arc<dyn Fn(Event) + Send + Sync>,
}

impl Steps {
    /// `before` is what the model always has in its memory, with a title.
    pub fn new(emit: Arc<dyn Fn(Event) + Send + Sync>, before: Option<(String, String)>) -> Self {
        Self { inner: Arc::new(Mutex::new(Inner { before, ..Default::default() })), emit }
    }

    fn with<T>(&self, f: impl FnOnce(&mut Inner, &dyn Fn(Event)) -> T) -> T {
        let mut i = self.inner.lock().unwrap();
        let before = i.plan();
        let out = f(&mut i, &*self.emit);
        let plan = i.plan();
        if plan != before {
            (self.emit)(Event::Plan { next: plan });
        }
        out
    }

    /// The user's message, and what Kothar gives the model with it.
    pub fn message(&self, title: &str, understood: Option<(&str, String, bool)>, given: &[(String, String)]) {
        self.with(|i, emit| {
            let before = i.before.take();
            *i = Inner { busy: true, ..Default::default() };
            i.add(emit, None, Kind::Message, State::Done, title, title, tokens(title));
            let mut parent = None;
            if let Some((what, why, change)) = understood {
                i.change = change;
                parent = Some(i.add(emit, None, Kind::Kothar, State::Done, what, &why, 0));
            }
            for (title, text) in before.iter().chain(given) {
                i.add(emit, parent, Kind::Given, State::Done, title, text, tokens(text));
            }
        });
    }

    /// The model takes in what is new and decides what to do.
    pub fn model(&self) {
        self.with(|i, emit| i.start_model(emit));
    }

    /// The first words of an answer.
    pub fn writes(&self) {
        self.with(|i, emit| {
            if i.answer.is_none() && i.busy {
                i.end_model(emit);
                i.answer = Some(i.add(emit, None, Kind::Answer, State::Working, "Writes the answer", "", 0));
            }
        });
    }

    pub fn tool(&self, call: &str, message: &str, title: &str, args: &Value) {
        self.with(|i, emit| {
            // Words before a tool are not the answer yet.
            if let Some(a) = i.answer.take() {
                i.change_step(emit, a, |s| {
                    s.state = State::Done;
                    s.title = "Says what it does next".into();
                });
            }
            // One turn of the model can ask for several tools.
            let same = i.asker.as_ref().filter(|m| !message.is_empty() && m.1 == message).map(|m| m.0);
            if same.is_none() {
                i.end_model(emit);
                i.asker = i.latest.map(|m| (m, message.into()));
            }
            let parent = same.or(i.latest);
            let detail = format!("The model asked for:\n{}", clear(args));
            let id = i.add(emit, parent, Kind::Tool, State::Working, title, &detail, 0);
            i.calls.insert(call.into(), id);
            i.open += 1;
        });
    }

    /// The user has to decide about a tool. Returns the step.
    pub fn asks(&self, call: &str, title: &str) -> u64 {
        self.with(|i, emit| {
            i.asked = true;
            let tool = i.calls.get(call).copied();
            if let Some(t) = tool {
                i.change_step(emit, t, |s| s.state = State::Waiting);
            }
            i.add(emit, tool, Kind::You, State::Waiting, title, "", 0)
        })
    }

    pub fn decided(&self, step: u64, allowed: bool) {
        self.settle(step, allowed, if allowed { "You allowed it" } else { "You did not allow it" });
    }

    /// The Auto mode went ahead.
    pub fn by_itself(&self, step: u64) {
        self.settle(step, true, "Allowed by the Auto mode");
    }

    fn settle(&self, step: u64, allowed: bool, title: &str) {
        self.with(|i, emit| {
            i.change_step(emit, step, |s| {
                s.state = if allowed { State::Done } else { State::Failed };
                s.title = title.into();
            });
            let tool = i.steps.iter().find(|s| s.id == step).and_then(|s| s.parent);
            if let (Some(t), true) = (tool, allowed) {
                i.change_step(emit, t, |s| s.state = State::Working);
            }
        });
    }

    /// The tool gave something back. Then it is the model's turn again.
    pub fn result(&self, call: &str, ok: bool, text: &str) {
        self.with(|i, emit| {
            let Some(id) = i.calls.remove(call) else { return };
            i.change_step(emit, id, |s| {
                s.state = if ok { State::Done } else { State::Failed };
                s.tokens = tokens(text);
                s.detail = cut(&format!("{}\n\nIt gave back:\n{text}", s.detail));
            });
            i.open -= 1;
            if i.open == 0 && i.busy {
                i.start_model(emit);
            }
        });
    }

    /// Something Kothar looked at after the model was done.
    pub fn checked(&self, title: &str, ok: bool, detail: &str) {
        self.with(|i, emit| {
            i.end_answer(emit);
            i.checked = ok;
            i.add(emit, None, Kind::Kothar, if ok { State::Done } else { State::Failed }, title, detail, 0);
        });
    }

    /// The model is done for now, but the message may not be.
    pub fn model_ended(&self) {
        self.with(|i, emit| i.end_answer(emit));
    }

    /// Nothing more comes for this message. What is still open was stopped.
    pub fn end(&self) {
        self.with(|i, emit| {
            i.busy = false;
            let open: Vec<u64> =
                i.steps.iter().filter(|s| matches!(s.state, State::Working | State::Waiting)).map(|s| s.id).collect();
            for id in open {
                i.change_step(emit, id, |s| s.state = State::Stopped);
            }
            i.model = None;
            i.answer = None;
        });
    }
}

impl Inner {
    #[allow(clippy::too_many_arguments)]
    fn add(&mut self, emit: &dyn Fn(Event), parent: Option<u64>, kind: Kind, state: State, title: &str, detail: &str, tokens: usize) -> u64 {
        // Never used twice, so that the page can tell steps of all threads apart.
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let step = Step { id, parent, kind, state, title: title.chars().take(200).collect(), detail: cut(detail), tokens };
        emit(Event::Step { step: step.clone() });
        self.steps.push(step);
        id
    }

    fn change_step(&mut self, emit: &dyn Fn(Event), id: u64, f: impl FnOnce(&mut Step)) {
        if let Some(s) = self.steps.iter_mut().find(|s| s.id == id) {
            f(s);
            emit(Event::Step { step: s.clone() });
        }
    }

    fn start_model(&mut self, emit: &dyn Fn(Event)) {
        if self.model.is_some() {
            return;
        }
        self.passes += 1;
        let title = if self.passes == 1 { "Reads all this and decides" } else { "Reads the result and decides" };
        let detail = format!("The model's turn number {} for this message.", self.passes);
        self.model = Some(self.add(emit, None, Kind::Model, State::Working, title, &detail, 0));
        self.latest = self.model;
    }

    fn end_model(&mut self, emit: &dyn Fn(Event)) {
        if let Some(m) = self.model.take() {
            self.change_step(emit, m, |s| s.state = State::Done);
        }
    }

    fn end_answer(&mut self, emit: &dyn Fn(Event)) {
        self.end_model(emit);
        if let Some(a) = self.answer.take() {
            self.change_step(emit, a, |s| {
                s.state = State::Done;
                s.title = "Answer".into();
            });
        }
    }

    /// What must still come. Never a guess at what the model will want.
    fn plan(&self) -> Vec<&'static str> {
        if !self.busy {
            return vec![];
        }
        let answered = self.steps.iter().any(|s| s.kind == Kind::Answer && s.title == "Answer");
        let mut next = Vec::new();
        if self.open > 0 {
            next.push("Model reads the result");
        }
        if self.change && !self.asked && self.answer.is_none() && !answered {
            next.push("You decide about each change");
        }
        if self.answer.is_none() && !answered {
            next.push("Answer");
        }
        if self.change && !self.checked {
            next.push("Kothar checks if a file changed");
        }
        next
    }
}

/// Arguments as "name: value" lines.
fn clear(args: &Value) -> String {
    let Some(map) = args.as_object() else { return args.to_string() };
    let line = |(k, v): (&String, &Value)| format!("{k}: {}", v.as_str().map_or_else(|| v.to_string(), str::to_owned));
    map.iter().map(line).collect::<Vec<_>>().join("\n")
}

fn cut(text: &str) -> String {
    if text.chars().count() <= MAX_DETAIL {
        return text.into();
    }
    text.chars().take(MAX_DETAIL).collect::<String>() + "\n(and more)"
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn follows_a_change_from_message_to_check() {
        let seen = Arc::new(Mutex::new((Vec::<Step>::new(), Vec::new())));
        let log = seen.clone();
        let steps = Steps::new(
            Arc::new(move |e| {
                let (all, plan) = &mut *log.lock().unwrap();
                match e {
                    Event::Step { step } => match all.iter_mut().find(|s| s.id == step.id) {
                        Some(s) => *s = step,
                        None => all.push(step),
                    },
                    Event::Plan { next } => *plan = next,
                    _ => {}
                }
            }),
            Some(("Overview".into(), "x".repeat(400))),
        );
        let plan = || seen.lock().unwrap().1.clone();
        steps.message("Fix it", Some(("A change to files", "why".into(), true)), &[]);
        steps.model();
        assert_eq!(plan(), ["You decide about each change", "Answer", "Kothar checks if a file changed"]);
        steps.writes();
        steps.tool("c1", "m1", "Read a.py", &json!({ "path": "a.py" }));
        steps.tool("c2", "m1", "Change a.py", &json!({ "path": "a.py" }));
        steps.result("c1", true, "text");
        assert_eq!(plan()[0], "Model reads the result");
        let ask = steps.asks("c2", "You decide");
        steps.decided(ask, true);
        steps.result("c2", true, "done");
        steps.writes();
        assert_eq!(plan(), ["Kothar checks if a file changed"]);
        steps.checked("1 file changed", true, "");
        steps.model();
        steps.end();
        assert!(plan().is_empty());

        let all = seen.lock().unwrap().0.clone();
        let show: Vec<_> = all.iter().map(|s| (s.kind, s.state, s.title.as_str())).collect();
        use {Kind::*, State::*};
        assert_eq!(
            show,
            [
                (Message, Done, "Fix it"),
                (Kothar, Done, "A change to files"),
                (Given, Done, "Overview"),
                (Model, Done, "Reads all this and decides"),
                (Answer, Done, "Says what it does next"),
                (Tool, Done, "Read a.py"),
                (Tool, Done, "Change a.py"),
                (You, Done, "You allowed it"),
                (Model, Done, "Reads the result and decides"),
                (Answer, Done, "Answer"),
                (Kothar, Done, "1 file changed"),
                (Model, Stopped, "Reads the result and decides"),
            ]
        );
        assert_eq!(all[2].tokens, 100);
        assert!(all[5].parent == Some(all[3].id) && all[6].parent == all[5].parent && all[7].parent == Some(all[6].id));
        assert!(all[5].detail.contains("path: a.py") && all[5].detail.contains("gave back:\ntext"));
    }
}
