//! llama.cpp's `llama-server` in router mode: one local address in front of
//! one child process per loaded model.

use crate::process::{spawn_guarded, Guarded};
use crate::source::{Endpoint, Model, ModelSource};
use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use std::fs::File;
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub struct LlamaConfig {
    pub helper: PathBuf,
    pub server: PathBuf,
    /// Names and files. The files can be anywhere on the computer.
    pub models: Vec<(String, PathBuf)>,
    pub log: PathBuf,
    pub context: u32,
}

pub struct Llama {
    endpoint: Endpoint,
    root: String,
    process: Mutex<Guarded>,
    http: ureq::Agent,
}

impl Llama {
    pub fn start(cfg: &LlamaConfig) -> Result<Self> {
        // The port is chosen first and could be taken before the server binds
        // it, so try again with another one if the server exits at once.
        let mut last = None;
        for _ in 0..3 {
            match Self::start_once(cfg) {
                Ok(s) => return Ok(s),
                Err(e) => last = Some(e),
            }
        }
        Err(last.expect("at least one try"))
    }

    fn start_once(cfg: &LlamaConfig) -> Result<Self> {
        let port = TcpListener::bind("127.0.0.1:0")?.local_addr()?.port();
        let key = random_key()?;
        let log = File::create(&cfg.log).context("could not create the model server log")?;
        let preset = cfg.log.with_file_name("models.ini");
        std::fs::write(&preset, preset_text(&cfg.models)?)?;
        let args = [
            "--host".into(),
            "127.0.0.1".into(),
            "--port".into(),
            port.to_string(),
            "--models-preset".into(),
            preset.to_string_lossy().into_owned(),
            "--models-max".into(),
            "1".into(),
            "--ctx-size".into(),
            cfg.context.to_string(),
            "--parallel".into(),
            "1".into(),
            "--jinja".into(),
            // Long thinking made small models several times slower at file work.
            "--reasoning".into(),
            "off".into(),
            "--offline".into(),
        ];
        let process = spawn_guarded(&cfg.helper, &cfg.server, &args, |c| {
            for (name, _) in std::env::vars_os() {
                if name.to_string_lossy().starts_with("LLAMA_") {
                    c.env_remove(&name);
                }
            }
            // Through the environment, because other users can read arguments.
            c.env("LLAMA_API_KEY", &key)
                // It also lists models other programs downloaded to the Hugging
                // Face cache. A folder that does not exist keeps those out.
                .env("LLAMA_CACHE", cfg.log.with_file_name("no-model-cache"))
                .stdout(log.try_clone().map(Into::into).unwrap_or_else(|_| std::process::Stdio::null()))
                .stderr(log);
        })?;
        let root = format!("http://127.0.0.1:{port}");
        let http = ureq::Agent::new_with_config(
            ureq::Agent::config_builder()
                .proxy(None)
                .timeout_global(Some(Duration::from_secs(20)))
                .build(),
        );
        let server = Self {
            endpoint: Endpoint { base_url: format!("{root}/v1"), key },
            root,
            process: Mutex::new(process),
            http,
        };
        server.wait_ready()?;
        Ok(server)
    }

    fn wait_ready(&self) -> Result<()> {
        let end = Instant::now() + Duration::from_secs(60);
        while Instant::now() < end {
            if self.process.lock().unwrap().exited() {
                bail!("the model server stopped while starting");
            }
            // Needs the key, so another program on this port cannot pass.
            if self.get("/models").is_ok() {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        bail!("the model server did not start in time")
    }

    fn get(&self, path: &str) -> Result<Value> {
        Ok(self
            .http
            .get(format!("{}{path}", self.root))
            .header("Authorization", format!("Bearer {}", self.endpoint.key))
            .call()?
            .body_mut()
            .read_json()?)
    }

    fn post(&self, path: &str, body: Value) -> Result<Value> {
        Ok(self
            .http
            .post(format!("{}{path}", self.root))
            .header("Authorization", format!("Bearer {}", self.endpoint.key))
            .send_json(body)?
            .body_mut()
            .read_json()?)
    }

    fn status(&self, model: &str) -> Result<String> {
        let list = self.get("/models")?;
        let entry = list["data"]
            .as_array()
            .and_then(|a| a.iter().find(|m| m["id"] == model))
            .with_context(|| format!("no model called {model}"))?;
        if entry["status"]["failed"] == true {
            bail!("{model} failed to load. See the model server log.");
        }
        Ok(entry["status"]["value"].as_str().unwrap_or("").to_owned())
    }

    fn wait_status(&self, model: &str, want: &str, limit: Duration) -> Result<()> {
        let end = Instant::now() + limit;
        while Instant::now() < end {
            if self.status(model)? == want {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        bail!("{model} was not {want} in time")
    }
}

impl ModelSource for Llama {
    fn name(&self) -> &'static str {
        "llama.cpp"
    }

    fn endpoint(&self) -> Endpoint {
        self.endpoint.clone()
    }

    fn models(&self) -> Result<Vec<Model>> {
        let list = self.get("/models")?;
        Ok(list["data"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|m| Model {
                id: m["id"].as_str().unwrap_or("").to_owned(),
                loaded: m["status"]["value"] == "loaded",
            })
            .collect())
    }

    fn load(&self, model: &str) -> Result<()> {
        if self.status(model)? != "loaded" {
            // Only one model is kept in memory, so make room first.
            for other in self.models()? {
                if other.loaded && other.id != model {
                    self.unload(&other.id)?;
                }
            }
            self.post("/models/load", json!({ "model": model }))?;
        }
        self.wait_status(model, "loaded", Duration::from_secs(300))
    }

    fn unload(&self, model: &str) -> Result<()> {
        self.post("/models/unload?wait=1", json!({ "model": model }))?;
        self.wait_status(model, "unloaded", Duration::from_secs(20))
    }
}

/// The list of models, in the format llama-server reads.
fn preset_text(models: &[(String, PathBuf)]) -> Result<String> {
    let mut text = String::from("version = 1\n");
    for (name, path) in models {
        let path = path.to_str().context("the model's path has unusual characters")?;
        // Both would end the value or start a new line in this format.
        if path.contains([';', '#', '\n', '\r']) || name.contains([']', '[', '\n', '\r']) {
            bail!("{path}: move this model to a folder without ; or # in its name");
        }
        // The usual 0.8 is for stories. Small models need less chance to copy
        // file text exactly and to use the tools.
        text += &format!("\n[{name}]\nmodel = {path}\ntemp = 0.2\n");
    }
    Ok(text)
}

fn random_key() -> Result<String> {
    let mut bytes = [0u8; 24];
    getrandom::fill(&mut bytes).map_err(|e| anyhow::anyhow!("no random numbers: {e}"))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}
