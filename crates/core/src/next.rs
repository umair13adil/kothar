//! Up to three things the user could ask next, written by the model that
//! gave the answer, but outside of the conversation, so that they take no
//! room in its memory.
//!
//! Mostly there are none. A row of buttons after each answer is noise, so the
//! app first decides from the question and the answer if they can help.

use crate::source::Endpoint;
use anyhow::{Context, Result};
use serde_json::{json, Value};
use std::time::Duration;

const MOST: usize = 3;
const LONG: usize = 90;
const ASKS: &str = "^[^?\\n]{8,85}[?؟？]$";

/// How the user took to the last ones.
#[derive(Clone, Copy, Debug, Default, serde::Deserialize)]
pub struct Past {
    /// Answers since suggestions were last shown. `None` if they never were.
    pub since: Option<usize>,
    /// How often in a row the user went on without one of them.
    pub ignored: u32,
}

/// Questions that open a subject, where a next step is often not clear.
const OPEN: &[&str] = &[
    "why", "how", "explain", "explore", "cause", "root", "summary", "summarize", "overview", "analyze", "analyse", "analysis", "review", "compare", "wrong", "issue", "issues", "problem",
    "problems", "error", "errors", "bug", "report", "plan", "improve", "risks", "find", "research", "understand", "investigate", "difference", "logs",
];
/// Short replies to the model, and not questions.
const REPLIES: &[&str] = &["thanks", "thank", "ok", "okay", "yes", "no", "great", "good", "nice", "cool", "perfect", "stop", "done", "hi", "hello", "hey", "bye"];

/// Whether suggestions help here.
pub fn help(question: &str, answer: &str, past: Past) -> bool {
    let lower = question.to_lowercase();
    let words: Vec<&str> = lower.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let answer = answer.trim();
    if words.len() <= 4 && words.iter().any(|w| REPLIES.contains(w)) {
        return false;
    }
    // A fact in a line needs nothing more, and a question from the model comes first.
    if answer.chars().count() < 160 || answer.ends_with('?') {
        return false;
    }
    // After a change the best next step is to look at it.
    if crate::project::asks_for_a_change(question) {
        return false;
    }
    let open = words.iter().any(|w| OPEN.contains(w)) || answer.chars().count() > 1_200;
    let Some(since) = past.since else { return open };
    // Someone who used one likes to go on this way. Someone who did not sees fewer.
    let every = if open { 2 } else { 5 };
    since >= if past.ignored == 0 { every / 2 } else { every << (past.ignored - 1).min(3) }
}

/// Asks the model. An error or an empty list means that nothing is shown.
/// `asked` are the user's questions so far.
pub fn ask(at: &Endpoint, model: &str, question: &str, answer: &str, asked: &[String], files: bool) -> Result<Vec<String>> {
    let cut = |t: &str, n: usize| t.chars().take(n).collect::<String>();
    let can = if files { "It can read the user's files, change them, and make PDF, Word and Excel files." } else { "It can only answer in the chat. It cannot make files." };
    let text = format!(
        "A user asked an assistant this:\n{}\n\nThe assistant answered:\n{}\n\n{can}\n\n\
         What would this user type next? Write two questions and one request to the assistant, each at most 10 words, in the language of the user. \
         A question asks for something that the answer leaves open: a cause that it only guesses, a detail that it skips, or how to fix or check something. \
         The request begins with a verb and names a thing for the assistant to do or make with this, right here in the chat. \
         Name the exact thing each time, never \"it\" or \"this\". Do not ask what the answer already says.",
        cut(question, 600),
        cut(answer, 3_500)
    );
    let http = ureq::Agent::new_with_config(ureq::Agent::config_builder().proxy(None).timeout_global(Some(Duration::from_secs(40))).build());
    let mut got = http
        .post(format!("{}/chat/completions", at.base_url))
        .header("Authorization", format!("Bearer {}", at.key))
        .send_json(json!({
            "model": model, "temperature": 0.4, "max_tokens": 200,
            "messages": [{ "role": "user", "content": text }],
            "response_format": { "type": "json_schema", "json_schema": { "name": "next", "strict": true, "schema": {
                "type": "object", "required": ["question", "other_question", "request"], "additionalProperties": false,
                // Without the mark at the end, small models write headlines.
                "properties": { "question": { "type": "string", "pattern": ASKS }, "other_question": { "type": "string", "pattern": ASKS }, "request": { "type": "string" } },
            } } },
        }))?;
    let got: Value = got.body_mut().read_json()?;
    let list = got["choices"][0]["message"]["content"].as_str().context("no answer")?;
    let list: Value = serde_json::from_str(list)?;
    let list = ["question", "other_question", "request"].iter().filter_map(|k| list[k].as_str().map(str::to_owned)).collect();
    Ok(clean(list, asked, &format!("{question} {answer}")))
}

/// Leaves out what is too long for a button, twice there, or asked before.
fn clean(list: Vec<String>, asked: &[String], chat: &str) -> Vec<String> {
    let same = |a: &str, b: &str| {
        let (a, b) = (crate::project::stems(a), crate::project::stems(b));
        !a.is_empty() && a.iter().filter(|w| b.contains(w)).count() * 5 >= a.len().max(b.len()) * 4
    };
    // Small models at times slip into another language for a word.
    let strange = |t: &str| t.chars().any(|c| c.is_alphabetic() && c > '\u{24f}' && !chat.contains(c));
    let mut out: Vec<String> = Vec::new();
    for t in list {
        let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
        let t = t.trim_matches(['"', '-', '*', ' ']).to_owned();
        let short = (8..=LONG).contains(&t.chars().count());
        // A ":" at the end would wait for more words.
        if short && !strange(&t) && !t.ends_with(':') && !out.iter().chain(asked).any(|o| same(&t, o)) {
            out.push(t);
        }
    }
    out.truncate(MOST);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comes_only_now_and_then() {
        let long = "The server could not be found nine times. ".repeat(8);
        let past = |since, ignored| Past { since: Some(since), ignored };
        assert!(help("What went wrong?", &long, Past::default()));
        for (q, a) in [("thanks, great", long.as_str()), ("What went wrong?", "Nothing."), ("Which port is it?", &long), ("Explain it", &format!("{long} Which one do you mean?"))] {
            assert!(!help(q, a, Past::default()), "{q}");
        }
        // Used: with the next answer. Ignored: later each time.
        assert!(help("Explain more", &long, past(1, 0)) && !help("Explain more", &long, past(1, 1)) && help("Explain more", &long, past(2, 1)));
        assert!(!help("Explain more", &long, past(3, 2)) && help("Explain more", &long, past(4, 2)) && !help("Which port is it?", &long, past(4, 1)));
    }

    #[test]
    fn shows_nothing_twice() {
        let list = ["What is the root cause?", " \"How can I fix the broken JSON?\" ", "How do I fix the broken JSON?", "Next:", "x", "What does 错误 mean here?"].map(str::to_owned).to_vec();
        assert_eq!(clean(list, &["But what is the root cause?????".into()], ""), ["How can I fix the broken JSON?"]);
        assert!(clean(vec!["a ".repeat(80)], &[], "").is_empty());
    }
}
