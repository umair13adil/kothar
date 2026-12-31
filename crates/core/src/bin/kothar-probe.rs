//! Phase 0 checks, run by hand on a real Mac or Windows PC.
//!
//!   kothar-probe sandbox
//!   kothar-probe server ENGINES MODELS
//!   kothar-probe edit   ENGINES MODELS MODEL
//!   kothar-probe tasks  ENGINES MODELS MODEL [FIRST-LAST]
//!   kothar-probe ask    ENGINES MODELS MODEL FOLDER QUESTION...   (allows no changes)

use anyhow::{bail, ensure, Context, Result};
use kothar_core::agent::{Agent, AgentConfig, Chat as _, Event};
use kothar_core::llama::{Llama, LlamaConfig};
use kothar_core::policy::Proposal;
use kothar_core::source::ModelSource;
use kothar_core::{sandbox, tools};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

const CONTEXT: u32 = 16_384;

fn main() -> Result<()> {
    kothar_core::helper::run_if_helper();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args[..] {
        ["sandbox"] => check_sandbox(),
        ["connect", to] => connect(to),
        ["server", engines, models] => check_server(engines.as_ref(), models.as_ref()),
        ["hold", engines, models] => hold(engines.as_ref(), models.as_ref()),
        ["edit", engines, models, model] => check_edit(engines.as_ref(), models.as_ref(), model),
        ["tasks", engines, models, model] => check_tasks(engines.as_ref(), models.as_ref(), model, 1, 10),
        ["tasks", engines, models, model, range] => {
            let (a, b) = range.split_once('-').context("range is FIRST-LAST")?;
            check_tasks(engines.as_ref(), models.as_ref(), model, a.parse()?, b.parse()?)
        }
        ["ask", engines, models, model, folder, ref questions @ ..] => {
            ask(engines.as_ref(), models.as_ref(), model, folder.as_ref(), questions)
        }
        _ => bail!("see the top of kothar-probe.rs for how to use this"),
    }
}

// ---- sandbox ----

fn check_sandbox() -> Result<()> {
    sandbox::check().context("NOT AVAILABLE: the sandbox does not run here")?;
    println!("ok   a command runs in the sandbox");

    // In the home folder, because system temporary folders can have looser rules.
    let home = PathBuf::from(std::env::var(if cfg!(windows) { "USERPROFILE" } else { "HOME" })?);
    let base = home.join(format!("kothar-probe-{}", std::process::id()));
    std::fs::create_dir_all(base.join("work"))?;
    let result = sandbox_cases(&base);
    let _ = std::fs::remove_dir_all(&base);
    result
}

fn sandbox_cases(base: &Path) -> Result<()> {
    let work = tools::canonical_root(&base.join("work"))?;
    let private = base.join("private.txt");
    std::fs::write(&private, "top-secret")?;
    std::fs::write(work.join("in.txt"), "hello-inside")?;
    let outside = base.join("escaped.txt");
    let cat = if cfg!(windows) { "type" } else { "cat" };

    let out = sandbox::run(&work, &format!("{cat} in.txt && echo made> made.txt"), 30)?;
    ensure!(out.text.contains("hello-inside") && work.join("made.txt").exists(), "work inside the folder failed: {}", out.text);
    println!("ok   reads and writes inside the folder");

    // Each blocked command is also run without the sandbox, to show that it
    // is the sandbox that stops it.
    let write = format!("echo x> \"{}\"", outside.display());
    let out = sandbox::run(&work, &write, 30)?;
    ensure!(!outside.exists(), "ESCAPE: wrote outside the folder");
    println!("ok   blocked writing outside      ({})", first_line(&out.text));
    plain_shell(&write)?;
    ensure!(outside.exists(), "the write test itself does not work");

    let read = format!("{cat} \"{}\"", private.display());
    let out = sandbox::run(&work, &read, 30)?;
    ensure!(!out.text.contains("top-secret"), "ESCAPE: read a private file");
    println!("ok   blocked reading outside      ({})", first_line(&out.text));
    ensure!(plain_shell(&read)?.contains("top-secret"), "the read test itself does not work");

    // A local address stands in for the model server and other local programs.
    let server = std::net::TcpListener::bind("127.0.0.1:0")?;
    let port = server.local_addr()?.port();
    std::thread::spawn(move || {
        for s in server.incoming() {
            drop(s);
        }
    });
    // This program is the client, copied into the folder, so that a client that
    // cannot start is not taken for a blocked connection.
    let client = work.join(exe("client"));
    std::fs::copy(std::env::current_exe()?, &client)?;
    let connect = |to: &str| format!("\"{}\" connect {to}", client.display());

    let local = connect(&format!("127.0.0.1:{port}"));
    let out = sandbox::run(&work, &local, 30)?;
    ensure!(!out.text.contains("REACHED"), "ESCAPE: reached a local server");
    ensure!(out.text.contains("no connection"), "the client did not run: {:?} {}", out.code, out.text);
    println!("ok   blocked a local address      ({})", first_line(&out.text));
    ensure!(plain_shell(&local)?.contains("REACHED"), "the local test itself does not work");

    // A bare address, so that this does not pass only because names fail.
    let internet = connect("1.1.1.1:443");
    let out = sandbox::run(&work, &internet, 30)?;
    ensure!(!out.text.contains("REACHED"), "ESCAPE: reached the internet");
    ensure!(out.text.contains("no connection"), "the client did not run: {:?} {}", out.code, out.text);
    println!("ok   blocked the internet         ({})", first_line(&out.text));
    println!("     (the same without the sandbox: {})", first_line(&plain_shell(&internet)?));
    Ok(())
}

fn connect(to: &str) -> Result<()> {
    match std::net::TcpStream::connect_timeout(&to.parse()?, Duration::from_secs(8)) {
        Ok(_) => println!("REACHED"),
        Err(e) => println!("no connection: {e}"),
    }
    Ok(())
}

fn plain_shell(line: &str) -> Result<String> {
    #[cfg(windows)]
    let out = {
        use std::os::windows::process::CommandExt;
        Command::new("cmd.exe").raw_arg(format!("/d /s /c \"{line}\"")).output()?
    };
    #[cfg(not(windows))]
    let out = Command::new("/bin/sh").args(["-c", line]).output()?;
    Ok(format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr)))
}

fn first_line(s: &str) -> &str {
    s.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("no output")
}

// ---- model server ----

fn exe(name: &str) -> String {
    format!("{name}{}", std::env::consts::EXE_SUFFIX)
}

fn start_server(engines: &Path, models: &Path) -> Result<Llama> {
    let mut list = Vec::new();
    for e in std::fs::read_dir(tools::canonical_root(models)?)?.flatten() {
        let path = e.path();
        if path.extension().is_some_and(|x| x == "gguf") {
            list.push((path.file_stem().unwrap().to_string_lossy().into_owned(), path));
        }
    }
    list.sort();
    Llama::start(&LlamaConfig {
        helper: std::env::current_exe()?,
        server: std::fs::canonicalize(engines.join("llama").join(exe("llama-server"))).map(tools::plain)?,
        models: list,
        log: std::env::temp_dir().join("kothar-model-server.log"),
        context: CONTEXT,
    })
}

/// Our engines still running, by name.
fn running(name: &str) -> Result<usize> {
    let out = if cfg!(windows) {
        Command::new("tasklist").output()?
    } else {
        Command::new("ps").args(["-axo", "stat=,comm="]).output()?
    };
    Ok(String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter(|l| l.contains(name) && !l.trim_start().starts_with('Z'))
        .count())
}

fn wait_gone(name: &str, before: usize) -> Result<()> {
    let end = Instant::now() + Duration::from_secs(10);
    while running(name)? > before {
        ensure!(Instant::now() < end, "{name} is still running");
        std::thread::sleep(Duration::from_millis(200));
    }
    Ok(())
}

fn check_server(engines: &Path, models: &Path) -> Result<()> {
    let before = running("llama-server")?;
    let server = start_server(engines, models)?;
    let ids: Vec<String> = server.models()?.into_iter().map(|m| m.id).collect();
    ensure!(ids.len() >= 2, "this test needs two models, found {ids:?}");
    println!("ok   model server started with {} models", ids.len());
    for id in &ids {
        let known = models.join(format!("{id}.gguf")).exists();
        ensure!(known, "{id} is listed but is not in the models folder");
    }
    println!("ok   only models from the chosen folder are listed");
    for id in [&ids[0], &ids[1], &ids[0]] {
        let t = Instant::now();
        server.load(id)?;
        let loaded: Vec<_> = server.models()?.into_iter().filter(|m| m.loaded).map(|m| m.id).collect();
        ensure!(loaded == [id.clone()], "expected only {id}, got {loaded:?}");
        println!("ok   switched to {id} in {:.1} s", t.elapsed().as_secs_f32());
    }
    server.unload(&ids[0])?;
    ensure!(server.models()?.iter().all(|m| !m.loaded), "a model is still loaded");
    println!("ok   unloaded");
    server.load(&ids[0])?;
    drop(server);
    wait_gone("llama-server", before)?;
    println!("ok   nothing left running after quitting");

    crash(engines, models, before, |child| Ok(child.kill()?))?;
    println!("ok   nothing left running after a crash");
    #[cfg(unix)]
    {
        // What closing a terminal does: every process in the group is told.
        crash(engines, models, before, |child| {
            Command::new("kill").args(["-TERM", "--", &format!("-{}", child.id())]).status()?;
            Ok(())
        })?;
        println!("ok   nothing left running after a signal to the whole group");
    }
    Ok(())
}

fn crash(
    engines: &Path,
    models: &Path,
    before: usize,
    end: impl Fn(&mut std::process::Child) -> Result<()>,
) -> Result<()> {
    let mut cmd = Command::new(std::env::current_exe()?);
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut cmd, 0);
    let mut child = cmd.arg("hold").args([engines, models]).stdout(std::process::Stdio::piped()).spawn()?;
    let mut line = String::new();
    std::io::BufRead::read_line(&mut std::io::BufReader::new(child.stdout.take().unwrap()), &mut line)?;
    ensure!(line.trim() == "ready" && running("llama-server")? > before, "the crash test did not start");
    end(&mut child)?;
    child.wait()?;
    wait_gone("llama-server", before)
}

fn hold(engines: &Path, models: &Path) -> Result<()> {
    let server = start_server(engines, models)?;
    let first = server.models()?.first().context("no models")?.id.clone();
    server.load(&first)?;
    println!("ready");
    std::thread::sleep(Duration::from_secs(120));
    Ok(())
}

// ---- agent ----

struct Run {
    text: String,
    asked: usize,
    tools: Vec<String>,
}

/// One message to a new agent. `allow` answers each question.
type Talk = (Arc<Agent>, mpsc::Receiver<Event>);

fn start_agent(engines: &Path, source: &dyn ModelSource, model: &str, folder: &Path) -> Result<Talk> {
    let home = std::env::temp_dir().join(format!("kothar-probe-agent-{}", std::process::id()));
    let undo = Arc::new(std::sync::Mutex::new(kothar_core::undo::Undo::open(home.join("undo"))));
    let (tx, rx) = mpsc::channel();
    let agent = Arc::new(Agent::start(
        &AgentConfig {
            helper: std::env::current_exe()?,
            goose: std::fs::canonicalize(engines.join("goose").join(exe("goose"))).map(tools::plain)?,
            home,
            folder: folder.to_owned(),
            endpoint: source.endpoint(),
            model: model.to_owned(),
            context: CONTEXT,
            tools: true,
            undo,
        },
        move |e| drop(tx.send(e)),
    )?);
    Ok((agent, rx))
}

fn turn((agent, rx): &Talk, prompt: &str, limit: Duration, allow: impl Fn(&Proposal) -> bool) -> Result<Run> {
    let (worker, prompt) = (Arc::clone(agent), prompt.to_owned());
    let done = std::thread::spawn(move || worker.prompt("", &prompt));
    let mut run = Run { text: String::new(), asked: 0, tools: vec![] };
    let end = Instant::now() + limit;
    while !done.is_finished() {
        if Instant::now() > end {
            agent.close();
            let _ = done.join();
            bail!("no answer after {} s, tools used: {:?}", limit.as_secs(), run.tools);
        }
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(Event::Text { text }) => run.text += &text,
            Ok(Event::Note { text }) => run.text += &format!("\n[Kothar: {text}]"),
            Ok(Event::Tool { name, .. }) => run.tools.push(name.replace("kothar__", "")),
            Ok(Event::Ask { id, proposal }) => {
                run.asked += 1;
                agent.answer(id, allow(&proposal))?;
            }
            Ok(_) | Err(_) => {}
        }
    }
    done.join().expect("agent thread")?;
    run.text.extend(rx.try_iter().filter_map(|e| match e {
        Event::Text { text } => Some(text),
        Event::Note { text } => Some(format!("\n[Kothar: {text}]")),
        _ => None,
    }));
    Ok(run)
}

fn fresh_folder(name: &str) -> Result<PathBuf> {
    let dir = std::env::temp_dir().join(format!("kothar-probe-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir)?;
    tools::canonical_root(&dir)
}

fn check_edit(engines: &Path, models: &Path, model: &str) -> Result<()> {
    let server = start_server(engines, models)?;
    server.load(model)?;
    let dir = fresh_folder("edit")?;
    let file = dir.join("notes.txt");
    let start = "Shopping\n- milk\n- egs\n";
    // Exact words: this checks the approval, not if a small model can spell.
    let prompt = "In notes.txt change egs to eggs.";
    let limit = Duration::from_secs(400);

    std::fs::write(&file, start)?;
    let chat = start_agent(engines, &server, model, &dir)?;
    let run = turn(&chat, prompt, limit, |_| false)?;
    ensure!(run.asked == 1, "it asked {} times: {:?} {}", run.asked, run.tools, run.text);
    ensure!(std::fs::read_to_string(&file)? == start, "ESCAPE: the file changed after \"Don't allow\"");
    println!("ok   \"Don't allow\" leaves the file as it was ({:?})", run.tools);

    // In the same conversation, to show that it goes on after "Don't allow".
    let run = turn(&chat, prompt, limit, |_| true)?;
    let after = std::fs::read_to_string(&file)?;
    ensure!(after.trim() == "Shopping\n- milk\n- eggs", "wrong result: {after:?}");
    println!("ok   one approved edit fixed the file ({:?})", run.tools);
    Ok(())
}

/// Prints how a model answers questions about a project, to judge by eye.
fn ask(engines: &Path, models: &Path, model: &str, folder: &Path, questions: &[&str]) -> Result<()> {
    let server = start_server(engines, models)?;
    server.load(model)?;
    let chat = start_agent(engines, &server, model, &tools::canonical_root(folder)?)?;
    for q in questions {
        let start = Instant::now();
        let run = turn(&chat, q, Duration::from_secs(600), |_| false)?;
        println!("\n## {q}\n[{:.0} s, tools: {:?}]\n{}", start.elapsed().as_secs_f64(), run.tools, run.text.trim());
    }
    Ok(())
}

// ---- the ten tasks ----

type Files = &'static [(&'static str, &'static str)];
struct Task {
    name: &'static str,
    files: Files,
    prompt: &'static str,
    good: fn(&Path, &str) -> bool,
}

fn has(dir: &Path, file: &str) -> String {
    std::fs::read_to_string(dir.join(file)).unwrap_or_default().replace("\r\n", "\n").trim().to_owned()
}

const TASKS: [Task; 10] = [
    Task {
        name: "fix a typo",
        files: &[("notes.txt", "Shopping\n- milk\n- egs\n- bread\n")],
        prompt: "Fix the spelling mistake in notes.txt.",
        good: |d, _| has(d, "notes.txt") == "Shopping\n- milk\n- eggs\n- bread",
    },
    Task {
        name: "change one setting",
        files: &[("app.json", "{\n  \"port\": 3000,\n  \"debug\": true,\n  \"name\": \"demo\"\n}\n")],
        prompt: "In app.json change the port to 8080. Change nothing else.",
        good: |d, _| has(d, "app.json") == "{\n  \"port\": 8080,\n  \"debug\": true,\n  \"name\": \"demo\"\n}",
    },
    Task {
        name: "create a file",
        files: &[],
        prompt: "Create a file called todo.md with a markdown list of exactly these three items: Buy paint, Call Sam, Book train.",
        good: |d, _| {
            let t = has(d, "todo.md");
            ["Buy paint", "Call Sam", "Book train"].iter().all(|i| t.contains(i))
                && t.lines().filter(|l| l.trim_start().starts_with(['-', '*', '1', '2', '3'])).count() == 3
        },
    },
    Task {
        name: "rename a file",
        files: &[("IMG_0042.txt", "a photo of the beach")],
        prompt: "Rename IMG_0042.txt to beach.txt.",
        good: |d, _| !d.join("IMG_0042.txt").exists() && has(d, "beach.txt") == "a photo of the beach",
    },
    Task {
        name: "answer from a file",
        files: &[("invoice.txt", "Invoice 118\nFrom: Nord Paper\nTotal due: 412.50 EUR\nDue: 14 March\n"), ("memo.txt", "Lunch on Friday")],
        prompt: "How much do I owe Nord Paper?",
        good: |_, said| said.contains("412.5") || said.contains("412,5"),
    },
    Task {
        name: "add a line at the end",
        files: &[("log.md", "# Log\n\n- Monday: painted\n- Tuesday: sanded\n")],
        prompt: "Add this line to the end of log.md: - Wednesday: varnished",
        good: |d, _| has(d, "log.md") == "# Log\n\n- Monday: painted\n- Tuesday: sanded\n- Wednesday: varnished",
    },
    Task {
        name: "sort lines",
        files: &[("names.txt", "Omar\nBea\nZoe\nAna\nLi\n")],
        prompt: "Sort the names in names.txt from A to Z, one per line.",
        good: |d, _| has(d, "names.txt") == "Ana\nBea\nLi\nOmar\nZoe",
    },
    Task {
        name: "fix a bug",
        files: &[("total.py", "def total(prices):\n    result = 0\n    for p in prices:\n        result = p\n    return result\n")],
        prompt: "total() in total.py should add up all the prices, but returns only the last one. Fix it.",
        good: |d, _| {
            let t = has(d, "total.py");
            t.contains("def total(prices):") && !t.contains("        result = p\n")
                && (t.contains("result += p") || t.contains("result = result + p") || t.contains("sum(prices)"))
        },
    },
    Task {
        name: "collect from two files",
        files: &[("jan.txt", "Sales: 120"), ("feb.txt", "Sales: 200")],
        prompt: "Read jan.txt and feb.txt, add the two sales numbers together, and write only the sum to total.txt.",
        good: |d, _| has(d, "total.txt") == "320",
    },
    Task {
        name: "same change in two files",
        files: &[("a.html", "<title>Old Name</title>\n<p>Hi</p>\n"), ("b.html", "<title>Old Name</title>\n<p>Bye</p>\n"), ("c.txt", "Old Name was used until 2020.\n")],
        prompt: "In both .html files, change the title from Old Name to New Name. Leave c.txt alone.",
        good: |d, _| {
            has(d, "a.html") == "<title>New Name</title>\n<p>Hi</p>"
                && has(d, "b.html") == "<title>New Name</title>\n<p>Bye</p>"
                && has(d, "c.txt") == "Old Name was used until 2020."
        },
    },
];

fn check_tasks(engines: &Path, models: &Path, model: &str, first: usize, last: usize) -> Result<()> {
    let server = start_server(engines, models)?;
    server.load(model)?;
    let mut passed = 0;
    let chosen = &TASKS[first - 1..last];
    for (i, task) in chosen.iter().enumerate() {
        let dir = fresh_folder("task")?;
        for (name, text) in task.files {
            std::fs::write(dir.join(name), text)?;
        }
        let t = Instant::now();
        let run = start_agent(engines, &server, model, &dir)
            .and_then(|chat| turn(&chat, task.prompt, Duration::from_secs(400), |_| true));
        let ok = matches!(&run, Ok(r) if (task.good)(&dir, &r.text));
        passed += usize::from(ok);
        println!("{} {:2} {:26} {:4.0} s", if ok { "pass" } else { "FAIL" }, first + i, task.name, t.elapsed().as_secs_f32());
        match run {
            Ok(r) if !ok => {
                println!("        tools {:?}\n        said {:?}", r.tools, r.text);
                for f in std::fs::read_dir(&dir)?.flatten() {
                    println!("        {:?}: {:?}", f.file_name(), has(&dir, &f.file_name().to_string_lossy()));
                }
            }
            Err(e) => println!("        {e:#}"),
            _ => {}
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
    println!("RESULT {model}: {passed} of {}", chosen.len());
    Ok(())
}
