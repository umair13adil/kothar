//! Where models come from.
//!
//! The agent only needs an OpenAI-style address, a key and a model name, so
//! that is all a source provides. llama.cpp is the first source. Apple
//! Intelligence can be a second one: a small Mac helper that answers on a
//! local address in the same format.

use anyhow::Result;

#[derive(Clone, Debug)]
pub struct Endpoint {
    /// Ends in `/v1`.
    pub base_url: String,
    pub key: String,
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
