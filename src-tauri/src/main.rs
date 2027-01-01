#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod access;
mod settings;
mod threads;

use kothar_core::agent::{Agent, AgentConfig, Chat, Event};
use kothar_core::apple::{self, Apple};
use kothar_core::archive;
use kothar_core::catalog;
use kothar_core::computer::{self, Computer};
use kothar_core::download;
use kothar_core::formats;
use kothar_core::library::{self, Local};
use kothar_core::llama::{Llama, LlamaConfig};
use kothar_core::next;
use kothar_core::project;
use kothar_core::policy::{Mode, Proposal};
use kothar_core::skills::{self, Skill};
use kothar_core::source::ModelSource;
use kothar_core::sources::{self, Source};
use kothar_core::undo::{Restored, Undo};
use settings::Settings;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{Emitter, Manager, State};
use threads::{Part, Thread, Turn};

#[derive(Default)]
struct App {
    // Listed first so that it is dropped first: the agent uses the server.
    chat: Mutex<Option<Arc<dyn Chat>>>,
    server: Mutex<Option<Server>>,
    /// The zips of the open chat.
    unpacked: Mutex<Option<archive::Unpacked>>,
    /// The model in use, by id.
    model: Mutex<Option<String>>,
    /// Found on this computer at the last look.
    local: Mutex<Vec<Local>>,
    talk: Mutex<Talk>,
    /// Set to true to stop the download that is running.
    download: Mutex<Option<Arc<AtomicBool>>>,
    /// The skill the user looks at, so that exactly this one is added.
    found: Mutex<Option<skills::Found>>,
    /// Held while the model or thread changes, so that changes come one by one.
    changing: Mutex<()>,
}

struct Server {
    llama: Arc<Llama>,
    /// The models it was started with.
    ids: Vec<String>,
}

/// The open thread.
#[derive(Default)]
struct Talk {
    thread: Thread,
    /// The model has not seen the turns of the thread yet.
    recap: bool,
    /// Counts how often a thread was opened, to know late words of an old one.
    opened: u64,
    undo: Arc<Mutex<Undo>>,
    /// Files that the user put back, which the model does not know yet.
    undone: Vec<String>,
    /// Questions to the user that are open, with what they are about.
    asks: HashMap<u64, String>,
    /// The names the model knows the sources by.
    names: Vec<String>,
}

type Reply<T> = Result<T, String>;

fn text(e: impl Into<anyhow::Error>) -> String {
    format!("{:#}", e.into())
}

struct Places {
    helper: PathBuf,
    llama: PathBuf,
    goose: PathBuf,
    apple: PathBuf,
    data: PathBuf,
    models: PathBuf,
    threads: PathBuf,
    /// The user's own skills.
    skills: PathBuf,
}

fn places(app: &tauri::AppHandle) -> anyhow::Result<Places> {
    let engines = app.path().resource_dir()?.join("engines");
    let data = app.path().app_local_data_dir()?;
    let models = data.join("models");
    std::fs::create_dir_all(&models)?;
    let exe = std::env::consts::EXE_SUFFIX;
    Ok(Places {
        helper: kothar_core::edition::helper()?,
        llama: engines.join("llama").join(format!("llama-server{exe}")),
        // The App Store edition has its own agent instead, see `own_agent`.
        goose: if kothar_core::edition::store() { kothar_core::edition::helper()? } else { engines.join("goose").join(format!("goose{exe}")) },
        apple: engines.join("apple").join("kothar-apple"),
        threads: data.join("threads"),
        skills: data.join("skills"),
        data,
        models,
    })
}

#[derive(serde::Serialize)]
struct Setup {
    computer: Computer,
    /// Already on this computer.
    local: Vec<Local>,
    /// To download, the ones that are not here yet.
    offers: Vec<Offer>,
    /// The recommended model and a smaller one, by catalog id.
    best: Option<&'static str>,
    smaller: Option<&'static str>,
    apple: apple::State,
    /// The model to start with: the last one used, or the best one here.
    start: Option<String>,
    /// No model was ever chosen, so show the welcome screen.
    first: bool,
    folders: Vec<PathBuf>,
    /// The App Store edition, without commands.
    store: bool,
}

#[derive(serde::Serialize)]
struct Offer {
    #[serde(flatten)]
    entry: &'static catalog::Entry,
    fits: bool,
    /// Bytes of a stopped download.
    started: u64,
}

// Every command that waits is `async`, which keeps it off the window's thread.

#[tauri::command(async)]
fn setup(app: tauri::AppHandle, state: State<App>) -> Reply<Setup> {
    let p = places(&app).map_err(text)?;
    let s = Settings::read(&p.data);
    let computer = computer::detect();
    let (local, apple) = std::thread::scope(|t| {
        let apple = t.spawn(|| apple::state(&p.apple));
        (library::scan(&p.models, &s.files), apple.join().unwrap_or(apple::State::Unsupported))
    });
    let (best, smaller) = catalog::best(computer.memory_gb);
    let used = s.model.clone().filter(|id| {
        local.iter().any(|m| m.id == *id) || (id == apple::ID && apple == apple::State::Ready)
    });
    let start = used.or_else(|| library::preselect(&local, computer.memory_gb).map(|m| m.id.clone()));
    let offers = catalog::MODELS
        .iter()
        .filter(|m| !local.iter().any(|l| l.id == m.id))
        .map(|entry| Offer {
            entry,
            fits: entry.ram_gb <= catalog::budget_gb(computer.memory_gb),
            started: download::started(&p.models, entry),
        })
        .collect();
    *state.local.lock().unwrap() = local.clone();
    Ok(Setup {
        local,
        offers,
        best: best.map(|m| m.id),
        smaller: smaller.map(|m| m.id),
        apple,
        start,
        first: s.model.is_none(),
        folders: s.folders.into_iter().filter(|f| f.is_dir()).collect(),
        store: kothar_core::edition::store(),
        computer,
    })
}

/// Makes a model ready. Ends the open thread: call `open_thread` next.
#[tauri::command(async)]
fn use_model(app: tauri::AppHandle, state: State<App>, id: String) -> Reply<()> {
    let _one = state.changing.lock().unwrap();
    let p = places(&app).map_err(text)?;
    close_chat(&state);
    *state.model.lock().unwrap() = None;
    if id == apple::ID {
        if apple::state(&p.apple) != apple::State::Ready {
            return Err("Apple Intelligence is not ready on this computer.".into());
        }
        state.server.lock().unwrap().take(); // Frees the other model's memory.
    } else {
        let local = state.local.lock().unwrap().clone();
        if !local.iter().any(|m| m.id == id) {
            return Err("That model is no longer on this computer.".into());
        }
        let mut server = state.server.lock().unwrap();
        if !server.as_ref().is_some_and(|s| s.ids.contains(&id)) {
            server.take(); // Stops the old server before the new one starts.
            let llama = Llama::start(&LlamaConfig {
                helper: p.helper,
                server: p.llama,
                models: local.iter().map(|m| (m.id.clone(), m.path.clone())).collect(),
                log: p.data.join("model-server.log"),
                context: context(),
                socket: kothar_core::edition::store(),
            })
            .map_err(text)?;
            *server = Some(Server { llama: Arc::new(llama), ids: local.into_iter().map(|m| m.id).collect() });
        }
        let llama = server.as_ref().expect("just set").llama.clone();
        drop(server);
        llama.load(&id).map_err(text)?;
    }
    *state.model.lock().unwrap() = Some(id.clone());
    Settings::change(&p.data, |s| s.model = Some(id)).map_err(text)
}

/// Longer threads where there is memory for it.
fn context() -> u32 {
    if computer::detect().memory_gb >= 16.0 { 32_768 } else { 16_384 }
}

#[derive(serde::Serialize)]
struct Opened {
    /// Of the thread.
    id: String,
    /// Whether it can use files.
    tools: bool,
    /// What to offer the user to ask in this folder. Empty if it is empty.
    questions: Vec<&'static str>,
    /// Files of the last turn that can be put back.
    undo: usize,
    /// The folder of a saved thread is gone.
    missing: bool,
    #[serde(flatten)]
    context: Context,
    mode: Mode,
    parent: Option<String>,
    /// What could not be added, in words for the user.
    said: Vec<String>,
    /// Kinds of file that Kothar cannot open.
    unknown: Vec<formats::Unknown>,
    made: Vec<threads::Made>,
}

/// What the open thread can reach.
#[derive(serde::Serialize)]
struct Context {
    folder: Option<PathBuf>,
    sources: Vec<Shown>,
}

#[derive(serde::Serialize)]
struct Shown {
    #[serde(flatten)]
    source: Source,
    /// It is not where it was.
    gone: bool,
}

impl Context {
    fn of(t: &Thread) -> Self {
        let sources = sources::named(t.folder.as_deref(), &t.sources);
        Self { folder: t.folder.clone(), sources: sources.into_iter().map(|source| Shown { gone: !source.path.exists(), source }).collect() }
    }
}

/// How a new thread starts. The page sends only what applies.
#[derive(Default, serde::Deserialize)]
#[serde(default)]
struct Start {
    folder: Option<PathBuf>,
    sources: Vec<PathBuf>,
    /// Go on with the open thread, with another model or context.
    keep: bool,
    /// Go on with this saved one.
    id: Option<String>,
    /// Start a side chat from this one.
    beside: Option<String>,
}

/// Opens a thread, and starts the model on it.
#[tauri::command(async)]
fn open_thread(app: tauri::AppHandle, state: State<App>, start: Start) -> Reply<Opened> {
    let _one = state.changing.lock().unwrap();
    let p = places(&app).map_err(text)?;
    let model = state.model.lock().unwrap().clone().ok_or("Choose a model first.")?;
    close_chat(&state);
    access::keep(&p.data, start.folder.iter().chain(&start.sources));
    let unknown = unknown(&start.sources);
    let (opened, thread, undo, said) = {
        let mut talk = state.talk.lock().unwrap();
        let mut said = Vec::new();
        // An answer may have been on its way. Keep the part that is here.
        talk.thread.save(&p.threads).map_err(text)?;
        if let Some(id) = start.id {
            talk.thread = threads::read(&p.threads, &id).map_err(text)?;
        } else if let Some(id) = start.beside {
            talk.thread = Thread::beside(&threads::read(&p.threads, &id).map_err(text)?);
        } else if !start.keep {
            talk.thread = Thread::new(start.folder);
            said = change(&mut talk.thread, &start.sources, &[], None);
        }
        talk.thread.model = model.clone();
        talk.recap = !talk.thread.turns.is_empty() || talk.thread.from.is_some();
        talk.opened += 1;
        talk.undone.clear();
        talk.asks.clear();
        talk.names = sources::named(talk.thread.folder.as_deref(), &talk.thread.sources).into_iter().map(|s| s.name).collect();
        if !start.keep {
            let dir = threads::place(&p.threads, &talk.thread.id).map_err(text)?;
            talk.undo = Arc::new(Mutex::new(Undo::open(dir.join("undo"))));
        }
        (talk.opened, Thread { turns: Vec::new(), ..talk.thread.clone() }, talk.undo.clone(), said)
    };
    let reach = Context::of(&thread);
    let missing = thread.folder.as_ref().is_some_and(|f| !f.is_dir());
    let folder = thread.folder.clone().filter(|_| !missing);
    let sources: Vec<Source> = reach.sources.iter().filter(|s| !s.gone).map(|s| s.source.clone()).collect();
    let (sources, unpacked) = archive::open(sources, &p.data.join("unpacked")).map_err(text)?;
    *state.unpacked.lock().unwrap() = Some(unpacked);
    let window = app.clone();
    let on_event = move |e: Event| {
        let state = window.state::<App>();
        let mut talk = state.talk.lock().unwrap();
        // The last words of a thread that was closed do not belong in this one.
        if talk.opened != opened {
            return;
        }
        if let Event::Ask { id, proposal, .. } = &e {
            let what = about(proposal, talk.thread.folder.as_deref());
            talk.asks.insert(*id, what);
        }
        let (names, folder_of) = (talk.names.clone(), talk.thread.folder.clone());
        if let Event::Made { files, moved } = &e {
            talk.thread.note_made(files, moved);
        }
        if let Some(turn) = talk.thread.turns.last_mut() {
            match &e {
                Event::Text { text } => turn.add_text(text),
                Event::Replace { text } => turn.replace_text(text.clone()),
                Event::Note { text } => turn.parts.push(Part::Note { text: text.clone() }),
                Event::Made { files, .. } if files.is_empty() => {}
                Event::Made { files, .. } => turn.parts.push(Part::Made { files: files.clone() }),
                // The other tools are in the thread as something to decide on.
                Event::Tool { name, args } if ["list_files", "read_file", "search_files", "skill"].iter().any(|t| name.ends_with(t)) => {
                    turn.parts.push(Part::Tool { name: name.clone(), args: args.clone() });
                }
                Event::Auto { proposal } => turn.parts.push(Part::Decided { what: about(proposal, folder_of.as_deref()), allowed: true, auto: true }),
                Event::Step { step } => turn.set_step(step, &names),
                Event::Tool { .. } | Event::Ask { .. } | Event::Plan { .. } | Event::Memory { .. } | Event::Context { .. } => {}
            }
        }
        drop(talk);
        let _ = window.emit("agent", e);
    };
    let (chat, tools): (Arc<dyn Chat>, bool) = if model == apple::ID {
        (Arc::new(Apple::start(&p.apple, sources, on_event).map_err(text)?), false)
    } else {
        let can = state.local.lock().unwrap().iter().any(|m| m.id == model && m.tools);
        let tools = can && (folder.is_some() || !sources.is_empty());
        let endpoint = {
            let server = state.server.lock().unwrap();
            server.as_ref().ok_or("Choose a model first.")?.llama.endpoint()
        };
        let agent = Agent::start(
            &AgentConfig {
                helper: p.helper,
                goose: p.goose,
                home: p.data.join("agent"),
                folder: folder.clone(),
                sources,
                mode: thread.mode,
                endpoint,
                model,
                context: context(),
                tools,
                undo: undo.clone(),
                made: thread.made.clone(),
            },
            on_event,
        )
        .map_err(text)?;
        (Arc::new(agent), tools)
    };
    // The mode may have changed meanwhile.
    chat.set_mode(state.talk.lock().unwrap().thread.mode);
    *state.chat.lock().unwrap() = Some(chat);
    let mut questions = Vec::new();
    if let (Some(f), true) = (folder, tools) {
        questions = project::skill_for(&f).map(|s| s.questions).unwrap_or_default();
        Settings::change(&p.data, |s| {
            s.folders.retain(|x| *x != f);
            s.folders.insert(0, f);
            s.folders.truncate(5);
        })
        .map_err(text)?;
    }
    if questions.is_empty() {
        questions = project::questions_about(&thread.sources);
    }
    let undo = undo.lock().unwrap().len();
    let made = threads::Made::of(&thread);
    Ok(Opened { unknown, made, id: thread.id, tools, questions, undo, missing, context: reach, mode: thread.mode, parent: thread.parent, said })
}

/// The kinds of file among these that Kothar cannot open, each once.
fn unknown(paths: &[PathBuf]) -> Vec<formats::Unknown> {
    let mut out: Vec<formats::Unknown> = Vec::new();
    for u in paths.iter().filter_map(|p| formats::unknown(p)) {
        if !out.contains(&u) {
            out.push(u);
        }
    }
    out
}

/// Adds and takes away what a thread can reach. Returns what could not be
/// added, in words for the user.
fn change(t: &mut Thread, add: &[PathBuf], remove: &[PathBuf], work_in: Option<PathBuf>) -> Vec<String> {
    t.sources.retain(|s| !remove.contains(s));
    if t.folder.as_ref().is_some_and(|f| remove.contains(f)) {
        t.folder = None;
    }
    let mut said = Vec::new();
    let mut checked = |path: &PathBuf| sources::check(path).map_err(|e| said.push(text(e))).ok();
    let work_in = work_in.and_then(|f| checked(&f)).filter(|f| f.is_dir());
    let added: Vec<PathBuf> = add.iter().filter_map(checked).collect();
    if let Some(f) = work_in {
        // The old one stays, for reading.
        t.sources.retain(|s| !s.starts_with(&f));
        if let Some(old) = t.folder.replace(f).filter(|old| Some(old) != t.folder.as_ref()) {
            t.sources.push(old);
        }
    }
    for path in added {
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if t.folder.iter().chain(&t.sources).any(|have| path.starts_with(have)) {
            said.push(format!("This chat can already read {name}."));
        } else if t.folder.is_none() && path.is_dir() {
            t.sources.retain(|s| !s.starts_with(&path));
            t.folder = Some(path);
        } else if t.sources.len() >= sources::MAX_SOURCES {
            said.push(format!("{name} was not added. {} is the most.", sources::MAX_SOURCES));
        } else {
            t.sources.retain(|s| !s.starts_with(&path));
            t.sources.push(path);
        }
    }
    said
}

#[derive(serde::Serialize)]
struct Changed {
    #[serde(flatten)]
    context: Context,
    said: Vec<String>,
    unknown: Vec<formats::Unknown>,
    /// The model was stopped. Call `open_thread` with `keep` next.
    stopped: bool,
}

/// Changes what the open thread can reach. The model is stopped at once, so
/// that it forgets what was taken away: only a new start does that for sure.
#[tauri::command(async)]
fn change_context(app: tauri::AppHandle, state: State<App>, add: Vec<PathBuf>, remove: Vec<PathBuf>, work_in: Option<PathBuf>) -> Reply<Changed> {
    let _one = state.changing.lock().unwrap();
    let p = places(&app).map_err(text)?;
    access::keep(&p.data, add.iter().chain(&work_in));
    let (context, said, stopped) = {
        let mut talk = state.talk.lock().unwrap();
        let before = (talk.thread.folder.clone(), talk.thread.sources.clone());
        let said = change(&mut talk.thread, &add, &remove, work_in);
        let stopped = before != (talk.thread.folder.clone(), talk.thread.sources.clone());
        talk.thread.save(&p.threads).map_err(text)?;
        (Context::of(&talk.thread), said, stopped)
    };
    if stopped {
        close_chat(&state);
    }
    Ok(Changed { unknown: unknown(&add), context, said, stopped })
}

/// Counts at once, also for an answer that is on its way.
#[tauri::command(async)]
fn set_mode(app: tauri::AppHandle, state: State<App>, mode: Mode) -> Reply<()> {
    if let Some(chat) = &*state.chat.lock().unwrap() {
        chat.set_mode(mode);
    }
    let mut talk = state.talk.lock().unwrap();
    talk.thread.mode = mode;
    talk.thread.save(&places(&app).map_err(text)?.threads).map_err(text)
}

/// The main chat of the open thread, with its side chats.
#[tauri::command(async)]
fn family(app: tauri::AppHandle, id: String) -> Reply<Option<threads::Head>> {
    Ok(threads::family(&places(&app).map_err(text)?.threads, &id))
}

/// A change in one line, for the saved thread.
fn about(p: &Proposal, folder: Option<&std::path::Path>) -> String {
    let short = |f: &std::path::Path| folder.and_then(|root| f.strip_prefix(root).ok()).unwrap_or(f).display().to_string();
    match p {
        Proposal::Command { command, .. } => command.clone(),
        Proposal::Files { changes, .. } => changes.iter().map(|c| short(&c.path)).collect::<Vec<_>>().join(" to "),
    }
}

fn close_chat(state: &App) {
    // Not just dropped: a message in progress still holds it.
    if let Some(chat) = state.chat.lock().unwrap().take() {
        let _ = chat.cancel();
        chat.close();
    }
    state.unpacked.lock().unwrap().take();
}

fn chat(state: &State<App>) -> Reply<Arc<dyn Chat>> {
    state.chat.lock().unwrap().clone().ok_or_else(|| "Start a chat first.".into())
}

/// The end of a conversation, with the newest turns that fit.
fn said(turns: &[Turn], limit: usize) -> String {
    let mut parts = Vec::new();
    let mut size = 0;
    for t in turns.iter().rev() {
        let user = t.user.as_ref().map_or(String::new(), |u| format!("User: {u}\n"));
        let undone = if t.undone() { "(The user then undid the changes to files of this answer.)\n" } else { "" };
        let part = format!("{user}Assistant: {}\n{undone}", t.reply());
        size += part.len();
        if size > limit {
            break;
        }
        parts.push(part);
    }
    parts.reverse();
    parts.join("\n")
}

/// What a model that has not seen a conversation is told of it. `before` is
/// from the chat that this one was started from. Apple Intelligence, the
/// `small` one, repeats the message if it is called "the user's new message".
fn recap(before: &str, turns: &[Turn], limit: usize, small: bool) -> String {
    let now = said(turns, limit);
    let before = if before.is_empty() { String::new() } else { format!("This is a new chat on the side of another one. This was said in the other one, for you to know:\n\n{before}\n") };
    match (before.is_empty(), now.is_empty()) {
        (true, true) => String::new(),
        _ if small => format!("(This was said before, only for you to know:)\n\n{before}{now}\n(That is the end of it. Answer the following yourself, and do not repeat it.)\n\n"),
        (false, true) => format!("{before}\nThe user's first message in the new chat:\n\n"),
        _ => format!("{before}This is the conversation so far:\n\n{now}\nGo on with it. The user's new message:\n\n"),
    }
}

/// Returns how many files can be put back. Without `text` the model says what
/// the folder is about, or with `look`, what the user just added. `skills` are
/// the ones that are on, by id.
#[tauri::command(async)]
fn send(app: tauri::AppHandle, state: State<App>, text: Option<String>, skills: Vec<String>, look: bool) -> Reply<usize> {
    let p = places(&app).map_err(self::text)?;
    let chat = chat(&state)?;
    let on = skills::chosen(&p.skills, &skills);
    let small = state.model.lock().unwrap().as_deref() == Some(apple::ID);
    let (earlier, opened, undo) = {
        let mut talk = state.talk.lock().unwrap();
        let undone = std::mem::take(&mut talk.undone);
        let earlier = if std::mem::take(&mut talk.recap) {
            let room = if small { 3_000 } else { 16_000 };
            let from = talk.thread.from.as_ref().and_then(|(id, n)| Some((threads::read(&p.threads, id).ok()?, *n)));
            let before = from.map_or(String::new(), |(t, n)| said(&t.turns[..n.min(t.turns.len())], room / 2));
            recap(&before, &talk.thread.turns, if before.is_empty() { room } else { room / 2 }, small)
        } else if !undone.is_empty() {
            format!("(From the app: the user undid your last changes. These files are as they were before: {}. Read a file again before you use what is in it.)\n\n", undone.join(", "))
        } else {
            String::new()
        };
        talk.thread.turns.push(Turn { user: text.clone(), ..Default::default() });
        talk.thread.updated = threads::now();
        if text.is_some() {
            talk.thread.skills = skills;
        }
        // Before the answer too, so that a crash does not lose the question.
        talk.thread.save(&p.threads).map_err(self::text)?;
        (earlier, talk.opened, talk.undo.clone())
    };
    let result = chat.prompt(&earlier, &on, text.as_deref().unwrap_or(if look { project::LOOK } else { project::INTRODUCE })).map_err(self::text);
    {
        let mut talk = state.talk.lock().unwrap();
        // Not if another thread was opened meanwhile. Then it was saved there.
        if talk.opened == opened {
            talk.thread.save(&p.threads).map_err(self::text)?;
        }
    }
    result?;
    let files = undo.lock().unwrap().len();
    Ok(files)
}

/// What the user could ask next, if that helps now. Mostly nothing.
#[tauri::command(async)]
fn next_questions(state: State<App>, past: next::Past) -> Reply<Vec<String>> {
    let Some(model) = state.model.lock().unwrap().clone().filter(|m| m != apple::ID) else { return Ok(Vec::new()) };
    let Some(at) = state.server.lock().unwrap().as_ref().map(|s| s.llama.endpoint()) else { return Ok(Vec::new()) };
    let (question, answer, asked, files) = {
        let talk = state.talk.lock().unwrap();
        let asked: Vec<String> = talk.thread.turns.iter().filter_map(|t| t.user.clone()).collect();
        let Some(last) = talk.thread.turns.last() else { return Ok(Vec::new()) };
        // After a "no" or a plan there are other buttons.
        let no = last.parts.iter().any(|p| matches!(p, Part::Decided { allowed: false, .. }));
        // Text that turned the model could also put its orders into a button.
        let fooled = talk.thread.turns.iter().flat_map(|t| &t.parts).any(|p| matches!(p, Part::Note { text } if text.starts_with(kothar_core::guard::NOTE)));
        let no = no || fooled;
        let Some(question) = last.user.clone().filter(|_| !no && talk.thread.mode != Mode::Plan) else { return Ok(Vec::new()) };
        (question, last.reply(), asked, talk.thread.folder.is_some() && talk.thread.mode != Mode::Read)
    };
    if !next::help(&question, &answer, past) {
        return Ok(Vec::new());
    }
    // Only an extra. Without it nothing is wrong.
    Ok(next::ask(&at, &model, &question, &answer, &asked, files).unwrap_or_default())
}

#[tauri::command(async)]
fn answer(state: State<App>, id: u64, allow: bool) -> Reply<()> {
    chat(&state)?.answer(id, allow).map_err(text)?;
    let mut talk = state.talk.lock().unwrap();
    if let Some(what) = talk.asks.remove(&id) {
        if let Some(turn) = talk.thread.turns.last_mut() {
            turn.parts.push(Part::Decided { what, allowed: allow, auto: false });
        }
    }
    Ok(())
}

#[tauri::command(async)]
fn stop(state: State<App>) -> Reply<()> {
    chat(&state)?.cancel().map_err(text)
}

/// Puts the files of the last turn back. If they were changed since, it only
/// says so, unless `anyway`.
#[tauri::command(async)]
fn undo(app: tauri::AppHandle, state: State<App>, anyway: bool) -> Reply<Restored> {
    let undo = state.talk.lock().unwrap().undo.clone();
    let (done, files) = {
        let mut undo = undo.lock().unwrap();
        let files = undo.paths();
        (undo.restore(anyway).map_err(text)?, files)
    };
    if let Restored::Done { .. } = done {
        let mut talk = state.talk.lock().unwrap();
        let folder = talk.thread.folder.clone().unwrap_or_default();
        talk.undone.extend(files.iter().map(|f| f.strip_prefix(&folder).unwrap_or(f).display().to_string()));
        if let Some(turn) = talk.thread.turns.last_mut() {
            turn.parts.push(Part::Note { text: threads::UNDONE.into() });
        }
        talk.thread.made.retain(|f| f.exists());
        talk.thread.save(&places(&app).map_err(text)?.threads).map_err(text)?;
    }
    Ok(done)
}

/// Files that chats made: of one chat, or of all.
#[tauri::command(async)]
fn made(app: tauri::AppHandle, state: State<App>, id: Option<String>) -> Reply<Vec<threads::Made>> {
    let Some(id) = id else { return Ok(threads::made(&places(&app).map_err(text)?.threads)) };
    let talk = state.talk.lock().unwrap();
    Ok(if talk.thread.id == id { threads::Made::of(&talk.thread) } else { Vec::new() })
}

/// Opens a file that a chat made, or shows it in its folder. No other files:
/// the path comes from the page.
#[tauri::command(async)]
fn open_made(app: tauri::AppHandle, state: State<App>, path: PathBuf, show: bool) -> Reply<()> {
    let known = state.talk.lock().unwrap().thread.made.contains(&path) || threads::made(&places(&app).map_err(text)?.threads).iter().any(|m| m.path == path);
    if !known || !path.symlink_metadata().is_ok_and(|m| m.is_file()) {
        return Err("That file is not there any more.".into());
    }
    if !show && !threads::opens(&path) {
        return Err("Kothar only shows this kind of file in its folder.".into());
    }
    let mut cmd = std::process::Command::new(if cfg!(target_os = "macos") { "open" } else if cfg!(windows) { "explorer" } else { "xdg-open" });
    if !show {
        cmd.arg(&path);
    } else if cfg!(target_os = "macos") {
        cmd.arg("-R").arg(&path);
    } else if cfg!(windows) {
        let mut select = std::ffi::OsString::from("/select,");
        select.push(&path);
        cmd.arg(select);
    } else {
        cmd.arg(path.parent().unwrap_or(&path));
    }
    cmd.spawn().map(drop).map_err(text)
}

/// The kinds of file that Kothar knows of.
#[tauri::command]
fn formats() -> &'static [formats::Format] {
    formats::FORMATS
}

/// Asks the developer for a kind of file, on GitHub. This opens the page in the
/// browser with the text filled in, and the user sends it there or not. Only
/// the ending goes in, never anything else about the file.
#[tauri::command(async)]
fn ask_for_format(ending: String) -> Reply<()> {
    let link = request_link(&ending);
    let mut cmd = std::process::Command::new(if cfg!(target_os = "macos") { "open" } else if cfg!(windows) { "explorer" } else { "xdg-open" });
    cmd.arg(link).spawn().map(drop).map_err(text)
}

fn request_link(ending: &str) -> String {
    let it = formats::describe(&formats::ending(std::path::Path::new(&format!("a.{ending}"))));
    let what = if it.ending.is_empty() { "a file without an ending".into() } else { format!(".{} files", it.ending) };
    let name = if it.name.is_empty() { String::new() } else { format!(" ({})", it.name) };
    let system = if cfg!(target_os = "macos") { "macOS" } else if cfg!(windows) { "Windows" } else { "Linux" };
    let body = format!(
        "Please let Kothar open {what}{name}.\n\nIt would need: {}.\nKothar {} on {system}.\n\nWhat I want to do with such a file:\n",
        it.needs, env!("CARGO_PKG_VERSION")
    );
    let code = |t: &str| t.bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect::<String>();
    format!("https://github.com/umair13adil/kothar-local-ai-agent/issues/new?title={}&body={}", code(&format!("Open {what}{name}")), code(&body))
}

/// Saved threads with these words in them, or all.
#[tauri::command(async)]
fn list_threads(app: tauri::AppHandle, search: String) -> Reply<Vec<threads::Head>> {
    Ok(threads::list(&places(&app).map_err(text)?.threads, &search))
}

#[tauri::command(async)]
fn read_thread(app: tauri::AppHandle, id: String) -> Reply<Thread> {
    threads::read(&places(&app).map_err(text)?.threads, &id).map_err(text)
}

#[tauri::command(async)]
fn rename_thread(app: tauri::AppHandle, state: State<App>, id: String, title: String) -> Reply<()> {
    let p = places(&app).map_err(text)?;
    let title: String = title.trim().chars().take(120).collect();
    if title.is_empty() {
        return Err("A thread needs a name.".into());
    }
    let mut talk = state.talk.lock().unwrap();
    if talk.thread.id == id {
        talk.thread.title = title;
        return talk.thread.save(&p.threads).map_err(text);
    }
    let mut t = threads::read(&p.threads, &id).map_err(text)?;
    t.title = title;
    t.save(&p.threads).map_err(text)
}

/// Also deletes its side chats, and ends the open one if it goes too.
#[tauri::command(async)]
fn delete_thread(app: tauri::AppHandle, state: State<App>, id: String) -> Reply<()> {
    let _one = state.changing.lock().unwrap();
    let p = places(&app).map_err(text)?;
    let open = {
        let talk = state.talk.lock().unwrap();
        talk.thread.id == id || talk.thread.parent.as_ref() == Some(&id)
    };
    if open {
        {
            let mut talk = state.talk.lock().unwrap();
            talk.opened += 1; // A late answer must not save it again.
            talk.thread = Thread::default();
        }
        close_chat(&state);
    }
    threads::delete(&p.threads, &id).map_err(text)
}

/// Writes a thread as Markdown to a place the user picked.
#[tauri::command(async)]
fn export_thread(app: tauri::AppHandle, id: String, path: PathBuf) -> Reply<()> {
    let t = threads::read(&places(&app).map_err(text)?.threads, &id).map_err(text)?;
    std::fs::write(path, t.as_markdown()).map_err(text)
}

/// Returns true once the model is here, and false if the user stopped it.
#[tauri::command(async)]
fn get_model(app: tauri::AppHandle, state: State<App>, id: String) -> Reply<bool> {
    let p = places(&app).map_err(text)?;
    let entry = catalog::find(&id).ok_or("Kothar does not know that model.")?;
    let stop = Arc::new(AtomicBool::new(false));
    {
        let mut slot = state.download.lock().unwrap();
        if slot.is_some() {
            return Err("Another download is still running. Stop it first.".into());
        }
        *slot = Some(stop.clone());
    }
    let done = download::run(&p.models, entry, &stop, |progress| {
        let _ = app.emit("download", (&id, progress));
    });
    state.download.lock().unwrap().take();
    Ok(done.map_err(text)?.is_some())
}

#[tauri::command]
fn stop_download(state: State<App>) {
    if let Some(stop) = &*state.download.lock().unwrap() {
        stop.store(true, Ordering::Relaxed);
    }
}

/// Remembers a model file that is somewhere else on the computer.
#[tauri::command(async)]
fn add_model(app: tauri::AppHandle, path: PathBuf) -> Reply<String> {
    let p = places(&app).map_err(text)?;
    let m = library::describe(&path, None, "Your file")
        .ok_or("Kothar cannot chat with this file. It needs a chat model in the GGUF format.")?;
    access::keep(&p.data, [&path]);
    Settings::change(&p.data, |s| {
        if !s.files.contains(&path) {
            s.files.push(path);
        }
    })
    .map_err(text)?;
    Ok(m.name)
}

/// The gallery, with the user's own skills first.
#[tauri::command(async)]
fn list_skills(app: tauri::AppHandle) -> Reply<Vec<Skill>> {
    Ok(skills::all(&places(&app).map_err(text)?.skills))
}

/// Reads a skill from a folder or a link to GitHub, to show it to the user.
#[tauri::command(async)]
fn look_at_skill(state: State<App>, from: String) -> Reply<skills::Found> {
    state.found.lock().unwrap().take();
    let found = skills::look(&from).map_err(text)?;
    *state.found.lock().unwrap() = Some(found.clone());
    Ok(found)
}

/// Adds the skill that was shown last. Returns its id.
#[tauri::command(async)]
fn add_skill(app: tauri::AppHandle, state: State<App>) -> Reply<String> {
    let found = state.found.lock().unwrap().take().ok_or("Look at the skill first.")?;
    skills::add(&places(&app).map_err(text)?.skills, &found).map_err(text)
}

/// Fills in the form for a skill of the user's from a Markdown file.
#[tauri::command(async)]
fn read_skill_file(path: PathBuf) -> Reply<skills::Draft> {
    skills::from_file(&path).map_err(text)
}

/// Keeps a skill the user wrote. Returns its id.
#[tauri::command(async)]
fn save_skill(app: tauri::AppHandle, draft: skills::Draft) -> Reply<String> {
    skills::save(&places(&app).map_err(text)?.skills, &draft).map_err(text)
}

#[tauri::command(async)]
fn remove_skill(app: tauri::AppHandle, id: String) -> Reply<()> {
    skills::remove(&places(&app).map_err(text)?.skills, &id).map_err(text)
}

/// Opens the page of System Settings where Apple Intelligence is turned on.
#[tauri::command(async)]
fn apple_settings() -> Reply<()> {
    let page = "x-apple.systempreferences:com.apple.Siri-Settings.extension";
    std::process::Command::new("open").arg(page).status().map(drop).map_err(text)
}

/// Opens the privacy policy in the browser. Apple asks for a way to it in the app.
#[tauri::command(async)]
fn privacy() -> Reply<()> {
    let page = "https://www.seednseeds.com/kothar/privacy/";
    let mut cmd = std::process::Command::new(if cfg!(target_os = "macos") { "open" } else if cfg!(windows) { "explorer" } else { "xdg-open" });
    cmd.arg(page).spawn().map(drop).map_err(text)
}

fn main() {
    kothar_core::helper::run_if_helper();
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(App::default())
        .setup(|app| {
            access::reopen(&places(app.handle())?.data);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            setup, use_model, open_thread, change_context, set_mode, family, list_threads, read_thread, rename_thread, delete_thread, export_thread, send, next_questions, answer, stop, undo, made, open_made, formats, ask_for_format, get_model, stop_download, add_model, apple_settings,
            privacy, list_skills, look_at_skill, add_skill, remove_skill, read_skill_file, save_skill
        ])
        .build(tauri::generate_context!())
        .expect("could not start Kothar");
    app.run(|app, event| {
        if let tauri::RunEvent::Exit = event {
            // Tauri does not drop managed state on exit, so stop them here.
            let state = app.state::<App>();
            close_chat(&state);
            if let Ok(p) = places(app) {
                let _ = state.talk.lock().unwrap().thread.save(&p.threads);
            }
            state.server.lock().unwrap().take();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::{change, recap, request_link, said, Thread, Turn};

    #[test]
    fn a_request_has_only_the_kind_of_file() {
        let link = request_link("heic");
        assert!(link.contains("Open%20%2Eheic%20files%20%28Photos%20and%20pictures%29") && !link.contains(' '), "{link}");
        assert!(request_link("a/../secret name&x=1").contains("a%20file%20without%20an%20ending"));
    }

    #[test]
    fn recap_keeps_the_newest_turns() {
        let turn = |user: &str, reply: &str| {
            let mut t = Turn { user: Some(user.into()), ..Default::default() };
            t.add_text(reply);
            t
        };
        let r = recap("", &[turn(&"old".repeat(50), "a"), turn("new", "b")], 60, false);
        assert!(r.contains("User: new\nAssistant: b") && !r.contains("old"));
        assert_eq!(recap("", &[], 60, true), "");
        let mut undone = turn("new", "b");
        undone.parts.push(super::Part::Note { text: super::threads::UNDONE.into() });
        let r = recap("", &[undone], 200, true);
        assert!(r.contains("undid the changes") && !r.contains("new message"), "{r}");
        let side = recap(&said(&[turn("main", "b")], 60), &[], 60, false);
        assert!(side.contains("User: main") && side.contains("first message in the new chat") && !side.contains("so far"));
    }

    #[test]
    fn context_is_added_and_taken_away() {
        let base = std::env::temp_dir().join(format!("kothar-context-{}", std::process::id()));
        for d in ["work/src", "book"] {
            std::fs::create_dir_all(base.join(d)).unwrap();
        }
        let base = kothar_core::tools::canonical_root(&base).unwrap();
        std::fs::write(base.join("memo.txt"), "x").unwrap();
        std::fs::write(base.join("work/a.txt"), "x").unwrap();
        let (work, book, memo) = (base.join("work"), base.join("book"), base.join("memo.txt"));
        let mut t = Thread::new(None);
        assert!(change(&mut t, &[memo.clone(), work.clone(), book.clone()], &[], None).is_empty());
        assert_eq!((t.folder.as_ref(), &t.sources), (Some(&work), &vec![memo.clone(), book.clone()]), "the first folder is the project");
        assert_eq!(change(&mut t, &[work.join("a.txt"), memo.clone(), base.join("gone")], &[], None).len(), 3);
        change(&mut t, &[], &[], Some(book.clone()));
        assert_eq!((t.folder.as_ref(), &t.sources), (Some(&book), &vec![memo.clone(), work.clone()]), "they changed places");
        change(&mut t, &[], &[book, memo], None);
        assert_eq!((t.folder, t.sources), (None, vec![work]));
        std::fs::remove_dir_all(base).unwrap();
    }
}
