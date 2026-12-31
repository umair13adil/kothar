//! Where models come from.
//!
//! The agent only needs an OpenAI-style address, a key and a model name, so
//! that is all a source provides. llama.cpp is the first source. Apple
//! Intelligence can be a second one: a small Mac helper that answers on a
//! local address in the same format.

use anyhow::Result;
use serde_json::Value;
use std::path::PathBuf;
use std::time::Duration;

#[derive(Clone, Debug)]
pub struct Endpoint {
    /// Ends in `/v1`.
    pub base_url: String,
    pub key: String,
    /// The file to talk through instead of the network, see `socket`.
    pub socket: Option<PathBuf>,
}

impl Endpoint {
    /// Sends JSON to a path such as `/chat/completions`, and reads JSON.
    pub fn post(&self, path: &str, body: &Value, limit: Duration) -> Result<Value> {
        #[cfg(unix)]
        if let Some(s) = &self.socket {
            return crate::socket::request(s, &self.key, &format!("/v1{path}"), Some(body), Some(limit))?.json();
        }
        let http = ureq::Agent::new_with_config(ureq::Agent::config_builder().proxy(None).timeout_global(Some(limit)).build());
        Ok(http.post(format!("{}{path}", self.base_url)).header("Authorization", format!("Bearer {}", self.key)).send_json(body)?.body_mut().read_json()?)
    }
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct Model {
    pub id: String,
    pub loaded: bool,
}

pub trait ModelSource: Send + Sync {
    fn name(&self) -> &'static str;
    fn endpoint(&self) -> Endpoint;
    fn models(&self) -> Result<Vec<Model>>;
    /// Makes `model` ready to answer. Returns once it is.
    fn load(&self, model: &str) -> Result<()>;
    /// Frees the memory `model` uses.
    fn unload(&self, model: &str) -> Result<()>;
}
