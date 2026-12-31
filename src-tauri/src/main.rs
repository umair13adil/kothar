#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use kothar_core::agent::{Agent, AgentConfig, Event};
use kothar_core::llama::{Llama, LlamaConfig};
use kothar_core::source::{Model, ModelSource};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tauri::{Emitter, Manager, State};

const CONTEXT: u32 = 16_384;

#[derive(Default)]
struct App {
    // Listed first so that it is dropped first: the agent uses the server.
    agent: Mutex<Option<Arc<Agent>>>,
    source: Mutex<Option<Arc<dyn ModelSource>>>,
}

type Reply<T> = Result<T, String>;

fn text(e: impl Into<anyhow::Error>) -> String {
    format!("{:#}", e.into())
}

struct Places {
    helper: PathBuf,
    llama: PathBuf,
    goose: PathBuf,
    data: PathBuf,
}

fn places(app: &tauri::AppHandle) -> anyhow::Result<Places> {
    let engines = app.path().resource_dir()?.join("engines");
    let data = app.path().app_local_data_dir()?;
    std::fs::create_dir_all(&data)?;
    let exe = std::env::consts::EXE_SUFFIX;
    Ok(Places {
        helper: std::env::current_exe()?,
        llama: engines.join("llama").join(format!("llama-server{exe}")),
        goose: engines.join("goose").join(format!("goose{exe}")),
        data,
    })
}

/// DeepSeek's R1 distills never see the tool list, so they only chat.
fn can_use_tools(model: &str) -> bool {
    !model.to_lowercase().contains("deepseek-r1")
}

// Every command that waits is `async`, which keeps it off the window's thread.

#[tauri::command(async)]
fn open_models(app: tauri::AppHandle, state: State<App>, folder: PathBuf) -> Reply<Vec<Model>> {
    let p = places(&app).map_err(text)?;
    close_agent(&state);
    let mut slot = state.source.lock().unwrap();
    slot.take(); // Stops the old server before the new one starts.
    let llama = Llama::start(&LlamaConfig {
        helper: p.helper,
        server: p.llama,
        models_dir: folder,
        log: p.data.join("model-server.log"),
        context: CONTEXT,
    })
    .map_err(text)?;
    let models = llama.models().map_err(text)?;
    *slot = Some(Arc::new(llama));
    Ok(models)
}

#[tauri::command(async)]
fn open_thread(app: tauri::AppHandle, state: State<App>, folder: PathBuf, model: String) -> Reply<bool> {
    let p = places(&app).map_err(text)?;
    let source = state.source.lock().unwrap().clone().ok_or("Choose a model folder first.")?;
    close_agent(&state);
    source.load(&model).map_err(text)?;
    let tools = can_use_tools(&model);
    let window = app.clone();
    let agent = Agent::start(
        &AgentConfig {
            helper: p.helper,
            goose: p.goose,
            home: p.data.join("agent"),
            folder,
            endpoint: source.endpoint(),
            model,
            context: CONTEXT,
            tools,
        },
        move |e: Event| {
            let _ = window.emit("agent", e);
        },
    )
    .map_err(text)?;
    *state.agent.lock().unwrap() = Some(Arc::new(agent));
    Ok(tools)
}

fn close_agent(state: &App) {
    // Not just dropped: a message in progress still holds the agent.
    if let Some(agent) = state.agent.lock().unwrap().take() {
        let _ = agent.cancel();
        agent.close();
    }
}

fn agent(state: &State<App>) -> Reply<Arc<Agent>> {
    state.agent.lock().unwrap().clone().ok_or_else(|| "Open a folder first.".into())
}

/// Returns how many files can be put back.
#[tauri::command(async)]
fn send(state: State<App>, text: String) -> Reply<usize> {
    let agent = agent(&state)?;
    agent.prompt(&text).map_err(self::text)?;
    Ok(agent.undo_count())
}

#[tauri::command(async)]
fn answer(state: State<App>, id: u64, allow: bool) -> Reply<()> {
    agent(&state)?.answer(id, allow).map_err(text)
}

#[tauri::command(async)]
fn stop(state: State<App>) -> Reply<()> {
    agent(&state)?.cancel().map_err(text)
}

#[tauri::command(async)]
fn undo(state: State<App>) -> Reply<usize> {
    agent(&state)?.undo().map_err(text)
}

fn main() {
    kothar_core::helper::run_if_helper();
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(App::default())
        .invoke_handler(tauri::generate_handler![open_models, open_thread, send, answer, stop, undo])
        .build(tauri::generate_context!())
        .expect("could not start Kothar");
    app.run(|app, event| {
        if let tauri::RunEvent::Exit = event {
            // Tauri does not drop managed state on exit, so stop them here.
            let state = app.state::<App>();
            close_agent(&state);
            state.source.lock().unwrap().take();
        }
    });
}
