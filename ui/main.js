const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const { open, save: saveAs } = window.__TAURI__.dialog;

const APPLE = "apple-intelligence";
const $ = (id) => document.getElementById(id);
const chat = $("chat");

let setup = null; // What the computer has, from the Rust side.
let model = null; // The id of the model in use, or being loaded.
let ready = Promise.resolve(false); // Settles once the model is loaded.
let thread = null; // { folder, sources, mode, parent, tools, missing }, or null when none is open.
let download = null; // { id, got, total, checking } while one runs.
let after = null; // What to do when the download is done.
let opened = null; // The id of the open thread.
let picked = null; // The choice on the welcome page.
let bubble = null; // The reply being written.
let getting = null; // Settles when the model has said what the folder is about.
let turn = 0; // Counts messages and threads, to know when an answer is late.

// Text only ever goes in through textContent: file and model text is not trusted.
function el(tag, cls, text) {
  const n = document.createElement(tag);
  if (cls) n.className = cls;
  if (text !== undefined) n.textContent = text;
  return n;
}
function button(text, cls, onclick) {
  const b = el("button", cls, text);
  b.type = "button";
  b.onclick = onclick;
  return b;
}
const gb = (bytes) => `${(bytes / 1e9).toFixed(1)} GB`;
const leaf = (path) => path.split(/[\\/]/).filter(Boolean).pop() ?? path;
const here = () => `this ${setup.computer.kind}`;
const local = (id) => setup.local.find((m) => m.id === id);
const offer = (id) => setup.offers.find((m) => m.id === id);
const nameOf = (id) => (id === APPLE ? "Apple Intelligence" : (local(id) ?? offer(id))?.name ?? id);

/* Pages */

function show(page) {
  for (const id of ["welcome", "home", "threads", "files", "skills", "models"]) $(id).hidden = id !== page;
  $("desk").hidden = page !== "thread";
  $("to-map").hidden = $("to-context").hidden = page !== "thread";
  $("bar").hidden = page === "welcome";
  $("to-chat").hidden = $("new").hidden = !thread;
  for (const [id, p] of [["to-chat", "thread"], ["to-threads", "threads"], ["to-files", "files"], ["to-skills", "skills"], ["to-models", "models"]]) {
    if (p === page) $(id).setAttribute("aria-current", "page");
    else $(id).removeAttribute("aria-current");
  }
  if (page === "thread") {
    $("text").focus();
    if (opened && !$("send").disabled) skillIdeas();
  }
  if (page === "home") drawLatest();
  if (page === "threads") drawThreads();
  if (page === "files") drawFiles();
}

const pages = { welcome: "welcome-problem", home: "home-problem", models: "models-problem", skills: "skills-problem", threads: "threads-problem", files: "files-problem" };

function problem(e) {
  const card = el("div", "card ask");
  card.append(el("h2", "", "Something went wrong"), el("div", "", String(e)));
  const page = Object.keys(pages).find((p) => !$(p).hidden);
  if (page) return $(pages[page]).replaceChildren(card);
  bubble = null;
  add(card);
}
const calm = () => Object.values(pages).forEach((id) => $(id).replaceChildren());

/* What this computer has */

async function look() {
  setup = await invoke("setup");
  document.body.classList.toggle("is-store", setup.store);
  if (setup.store) storeEdition();
  drawWelcome();
  drawModels();
  drawPicker();
  drawFolders();
}

/** The App Store edition has no commands and no links to skills. */
function storeEdition() {
  document.querySelector('#write-access option[value="read change commands"]')?.remove();
  $("skill-from").placeholder = "";
  $("skill-own").textContent = "Add from a folder";
  modes.auto[1] = "Changes files in the project folder by itself, and you can undo.";
  modes.write[1] = "Shows you each change, and asks first.";
}

function drawFolders() {
  $("recent").hidden = !setup.folders.length;
  $("folders").replaceChildren(...setup.folders.map((f) => {
    const b = button("", "folder", () => openThread({ folder: f }));
    b.append(leaf(f), el("span", "", f));
    return b;
  }));
}

/* Saved threads */

function when(seconds) {
  const d = new Date(seconds * 1000);
  const days = Math.round((new Date().setHours(0, 0, 0, 0) - new Date(d).setHours(0, 0, 0, 0)) / 864e5);
  if (days === 0) return `today, ${d.toLocaleTimeString([], { hour: "numeric", minute: "2-digit" })}`;
  if (days === 1) return "yesterday";
  return d.toLocaleDateString([], { day: "numeric", month: "short", year: "numeric" });
}

function threadButton(t) {
  const b = button("", "folder", () => openSaved(t.id));
  b.append(el("b", "", t.title), el("span", "", `${t.folder ? leaf(t.folder) : "Chat"}, ${when(t.updated)}`));
  if (t.found) b.append(el("span", "", t.found));
  if (t.sides.length) {
    const n = el("span", "count", t.sides.length);
    n.title = sidesText(t.sides.length);
    n.setAttribute("aria-label", sidesText(t.sides.length));
    b.firstChild.append(" ", n);
  }
  return b;
}

async function drawLatest() {
  const all = await invoke("list_threads", { search: "" }).catch(() => []);
  $("latest").hidden = !all.length;
  $("last-threads").replaceChildren(...all.slice(0, 4).map(threadButton));
}

let looking = 0;
async function drawThreads() {
  const mine = ++looking;
  const search = $("search").value.trim();
  let all;
  try {
    all = await invoke("list_threads", { search });
  } catch (e) {
    return problem(e);
  }
  if (mine !== looking) return; // Typed on meanwhile.
  const none = search ? `No thread has "${search}" in it.` : "No threads yet. They are saved here as soon as you write something.";
  $("found").replaceChildren(...(all.length ? all.map(savedRow) : [el("p", "muted", none)]));
}
$("search").oninput = drawThreads;

function savedRow(t) {
  const row = el("div", "saved");
  const small = (text, onclick) => {
    const b = button(text, "plain", onclick);
    b.setAttribute("aria-label", `${text}: ${t.title}`);
    return b;
  };
  const sides = el("div", "sides");
  sides.hidden = !$("search").value.trim();
  sides.append(...t.sides.map(savedRow));
  const more = small(sidesText(t.sides.length), () => { sides.hidden = !sides.hidden; more.setAttribute("aria-expanded", !sides.hidden); });
  more.setAttribute("aria-expanded", !sides.hidden);
  const normal = () => row.replaceChildren(threadButton(t), ...(t.sides.length ? [more] : []), small("Rename", rename), small("Export", () => exportThread(t)), small("Delete", remove), ...(t.sides.length ? [sides] : []));
  const rename = () => {
    const name = el("input");
    name.value = t.title;
    name.setAttribute("aria-label", "New name");
    const save = async () => {
      if (!name.value.trim()) return;
      try {
        await invoke("rename_thread", { id: t.id, title: name.value });
        t.title = name.value.trim();
        normal();
        drawTabs();
      } catch (e) {
        problem(e);
      }
    };
    name.onkeydown = (ev) => {
      if (ev.key === "Enter" && !ev.isComposing) save();
      if (ev.key === "Escape") normal();
    };
    row.replaceChildren(name, button("Save", "", save), button("Cancel", "plain", normal));
    name.select();
  };
  const remove = () => {
    const yes = button("Delete for good", "", async () => {
      try {
        await invoke("delete_thread", { id: t.id });
        if (opened === t.id || thread?.parent === t.id) closeThread();
        else drawTabs();
        drawThreads();
      } catch (e) {
        problem(e);
      }
    });
    row.replaceChildren(el("div", "folder", `Delete "${t.title}"${t.sides.length ? ` and its ${sidesText(t.sides.length)}` : ""}? The files in your folder stay.`), yes, button("Keep it", "plain", normal));
    yes.focus();
  };
  normal();
  return row;
}

async function exportThread(t) {
  const name = t.title.replace(/[\\/:*?"<>|\n]+/g, " ").trim() || "Thread";
  try {
    const path = await saveAs({ title: "Export this thread", defaultPath: `${name}.md`, filters: [{ name: "Markdown", extensions: ["md"] }] });
    if (path) await invoke("export_thread", { id: t.id, path });
  } catch (e) {
    problem(e);
  }
}

/** Shows a saved thread at once, and makes it ready to go on with. */
async function openSaved(id) {
  if (thread && opened === id) return show("thread");
  calm();
  try {
    const t = await invoke("read_thread", { id });
    openThread({ id, folder: t.folder }, { saved: t });
  } catch (e) {
    problem(e);
  }
}

function drawSaved(t) {
  for (const turn of t.turns) {
    for (const s of turn.steps) mapStep(s);
    mapDone();
    if (turn.user !== null) add(el("div", "bubble user", turn.user));
    bubble = null;
    for (const p of turn.parts) {
      if (p.type === "decided") {
        bubble = null;
        add(el("div", "step", p.auto ? `Changed ${p.what} in Auto mode` : decided(p.allowed, p.what)));
      } else hear(p);
    }
  }
  bubble = null;
}

function closeThread() {
  turn++;
  loading(false);
  thread = opened = null;
  waitingFor = [];
  mapClear();
  chat.replaceChildren();
  $("to-chat").hidden = $("new").hidden = true;
}

/** The model menu next to the message box. */
function drawPicker() {
  const ids = setup.local.map((m) => m.id);
  if (setup.apple === "ready") ids.push(APPLE);
  $("model").replaceChildren(...ids.map((id) => new Option(nameOf(id), id)), new Option("Get another model…", ""));
  $("model").value = model ?? "";
}

/* Welcome */

function drawWelcome() {
  const { computer: c, apple, best, smaller } = setup;
  $("about").textContent = `No account and no tracking. This ${c.kind} has ${/^[AEIOU]/.test(c.chip) ? "an" : "a"} ${c.chip} and ${Math.round(c.memory_gb)} GB of memory, so these will run well.`;
  const list = [];
  const mine = setup.start !== APPLE && local(setup.start);
  if (mine) list.push([mine.id, `Already on ${here()}, ready now`, "Ready"]);
  const get = (id, why) => {
    const m = offer(id);
    if (m) list.push([id, why, m.started ? `${percent(m.started, m.bytes)}% here` : gb(m.bytes)]);
  };
  get(best, `Best for ${here()}, strong at files and code`);
  if (!mine || !offer(best)) get(smaller, "Smaller, leaves more memory free");
  if (apple === "ready") list.push([APPLE, "Best for short chats, nothing to download", "Built in"]);
  if (apple === "off") list.push([APPLE, "Built into this Mac, but turned off", "Turn on"]);
  if (apple === "preparing") list.push([APPLE, "Your Mac is still getting it ready", "Not yet"]);
  if (!list.some(([id]) => id === picked)) picked = list[0]?.[0] ?? null;
  $("options").replaceChildren(...list.map(([id, why, right]) => {
    const b = button("", "option", () => { picked = id; drawWelcome(); });
    b.setAttribute("role", "radio");
    b.setAttribute("aria-checked", id === picked);
    const text = el("span");
    text.append(el("span", "name", nameOf(id)), why);
    b.append(text, el("b", "", right));
    return b;
  }));
  if (!list.length) $("about").textContent = `${here()[0].toUpperCase()}${here().slice(1)} has little memory for a model. You can still pick a small one from the list.`;
  const m = offer(picked);
  $("start").hidden = !list.length;
  $("start").textContent = m ? `${m.started ? "Go on with" : "Download"} ${m.name}, ${gb(m.bytes - m.started)}`
    : picked === APPLE && apple === "off" ? "Turn it on in System Settings"
    : picked === APPLE && apple === "preparing" ? "Check again"
    : `Start with ${nameOf(picked)}`;
  $("choose").hidden = !!download;
  $("getting").hidden = !download;
  $("meanwhile").hidden = apple !== "ready";
}

$("start").onclick = async () => {
  calm();
  if (offer(picked)) {
    getModel(picked, true);
  } else if (picked === APPLE && setup.apple !== "ready") {
    if (setup.apple === "off") invoke("apple_settings").catch(problem);
    await look().catch(problem);
  } else {
    useModel(picked);
    show("home");
  }
};
$("see-all").onclick = () => show("models");
$("meanwhile").onclick = () => { after = null; useModel(APPLE); show("home"); };
$("give-up").onclick = () => invoke("stop_download");
// Back from System Settings, perhaps with Apple Intelligence turned on.
window.addEventListener("focus", () => {
  if (setup && ["off", "preparing"].includes(setup.apple)) look().catch(() => {});
});

/* Downloads */

const percent = (got, total) => Math.floor((got / total) * 100);

/** With `use`, the model is used as soon as it is here. */
async function getModel(id, use) {
  const m = offer(id);
  calm();
  download = { id, got: m.started, total: m.bytes, checking: false };
  after = use ? id : null;
  $("download").classList.remove("coral");
  drawWelcome();
  drawModels();
  drawDownload();
  let done = false;
  let error = null;
  try {
    done = await invoke("get_model", { id });
  } catch (e) {
    error = e;
  }
  download = null;
  $("download").hidden = true;
  await look().catch(problem);
  if (error) return problem(error);
  if (!done) return;
  if (after === id && !thread) {
    const first = !$("welcome").hidden;
    useModel(id);
    if (first) show("home");
  } else {
    $("download").textContent = `${nameOf(id)} is ready. Use it`;
    $("download").classList.add("coral");
    $("download").hidden = false;
    $("download").onclick = () => { $("download").hidden = true; switchTo(id); };
  }
}

function drawDownload() {
  if (!download) return;
  const { id, got, total, checking } = download;
  const p = percent(got, total);
  const amount = checking ? "Checking the file" : `${gb(got)} of ${gb(total)}`;
  $("getting-what").textContent = `Downloading ${nameOf(id)}. This happens once. After that, Kothar works without the internet.`;
  $("download").textContent = `${nameOf(id)}, ${p}%`;
  $("download").hidden = false;
  $("download").onclick = () => show("models");
  for (const n of document.querySelectorAll(".amount")) n.textContent = amount;
  for (const n of document.querySelectorAll(".meter")) {
    if (!n.firstChild) n.append(el("i"));
    n.firstChild.style.width = `${p}%`;
    n.setAttribute("role", "progressbar");
    n.setAttribute("aria-label", "Download");
    n.setAttribute("aria-valuenow", p);
  }
  for (const n of document.querySelectorAll(".halt")) n.textContent = `Stop, ${p}%`;
}
listen("download", ({ payload: [id, p] }) => {
  if (download?.id !== id) return;
  Object.assign(download, p);
  drawDownload();
});

/* Models page */

function action(id) {
  const m = offer(id);
  if (download?.id === id) return button("", "tint halt", () => invoke("stop_download"));
  if (m) {
    const text = !m.fits ? "Get anyway" : m.started ? `Go on, ${percent(m.started, m.bytes)}%` : `Get, ${gb(m.bytes)}`;
    const b = button(text, m.fits ? "tint" : "plain", () => getModel(id, !model));
    b.disabled = !!download;
    b.setAttribute("aria-label", `${text}: ${m.name}`);
    return b;
  }
  if (id === model) return el("span", "using", "In use");
  const b = button("Use now", "", () => switchTo(id));
  b.setAttribute("aria-label", `Use ${nameOf(id)} now`);
  return b;
}

function drawModels() {
  const { computer: c, best, apple } = setup;
  const memory = Math.round(c.memory_gb);
  const cards = [];
  if (best) {
    const m = offer(best) ?? local(best);
    const card = el("section", "card best");
    const row = el("div", "row");
    const b = action(best);
    if (b.tagName === "BUTTON" && download?.id !== best) b.className = "coral";
    if (offer(best) && !download && !m.started) b.textContent = `Download, ${gb(m.bytes)}`;
    if (download?.id === best) row.append(el("div", "meter"));
    row.append(b);
    card.append(el("div", "", `Best for ${here()}: ${c.chip}, ${memory} GB of memory`), el("h2", "", m.name),
      el("p", "", `The most capable model that fits comfortably. It needs about ${m.ram_gb} GB of memory while it works.`), row);
    cards.push(card);
  }
  if (apple !== "unsupported") {
    const card = el("section", "card");
    const row = el("div", "row");
    if (apple === "ready") row.append(action(APPLE));
    if (apple === "off") row.append(button("Turn it on in System Settings", "tint", () => invoke("apple_settings").catch(problem)));
    if (apple === "preparing") row.append(el("span", "using", "Your Mac is still getting it ready"));
    card.append(el("div", "muted", "Built into this Mac"), el("h2", "", "Apple Intelligence"),
      el("p", "", "Nothing to download. Best for short chats: it can't work with project files or hold a long thread. Kothar uses only the part that runs on this Mac."), row);
    cards.push(card);
  }
  $("cards").replaceChildren(...cards);

  const rows = [
    ...setup.local.map((m) => ({ ...m, note: `${m.from === "Kothar" ? "Downloaded" : m.from === "Your file" ? "Your file" : `On ${here()}, from ${m.from}`}${m.tools ? "" : ". Chat only"}` })),
    ...setup.offers.filter((m) => m.id !== best),
  ];
  const most = Math.max(c.memory_gb * 1.25, ...rows.map((m) => m.ram_gb));
  const lines = rows.map((m) => {
    const line = el("div", "line");
    const what = el("div");
    what.append(el("div", "name", m.name), el("div", "muted", m.note));
    const scale = el("div", "scale");
    const bar = el("span", m.ram_gb > c.memory_gb ? "over" : m.id === model ? "now" : "", `${m.ram_gb.toFixed(1)} GB`);
    bar.style.width = `${(m.ram_gb / most) * 100}%`;
    bar.style.setProperty("--room", `${(c.memory_gb / m.ram_gb) * 100}%`);
    const limit = el("hr");
    limit.style.left = `${(c.memory_gb / most) * 100}%`;
    scale.append(bar, limit);
    line.append(what, scale, action(m.id));
    return line;
  });
  const foot = el("div", "line");
  const limit = el("div", "limit", `${here()[0].toUpperCase()}${here().slice(1)}, ${memory} GB`);
  limit.style.paddingRight = `${(1 - c.memory_gb / most) * 100}%`;
  foot.append(el("span"), limit, el("span"));
  $("list").replaceChildren(el("h2", "", "All models"), el("p", "muted", "Each bar is the memory a model needs for a long thread."), ...lines, foot);
  drawDownload();
}

$("add-file").onclick = async () => {
  const path = await open({ title: "Model file", filters: [{ name: "GGUF model", extensions: ["gguf"] }] });
  if (!path) return;
  calm();
  try {
    await invoke("add_model", { path });
    await look();
  } catch (e) {
    problem(e);
  }
};

/* Using a model */

/** Starts loading a model. `ready` tells whether it worked. */
function useModel(id) {
  calm();
  model = id;
  drawModels();
  drawPicker();
  $("home-model").textContent = `Getting ${nameOf(id)} ready. You can already choose.`;
  const mine = invoke("use_model", { id }).then(
    () => {
      if (ready === mine) $("home-model").textContent = `${nameOf(id)} is ready.`;
      return true;
    },
    (e) => {
      if (ready !== mine) return false;
      model = null;
      drawModels();
      drawPicker();
      $("home-model").textContent = "No model is ready. Choose one under Models.";
      problem(e);
      return false;
    },
  );
  ready = mine;
  return mine;
}

/** Another model, in the same thread if one is open. */
function switchTo(id) {
  const old = model;
  useModel(id);
  if (!thread) return show("home");
  show("thread");
  if (id !== old) openThread({ keep: true });
}

$("model").onchange = () => {
  const id = $("model").value;
  if (id) return switchTo(id);
  $("model").value = model ?? "";
  show("models");
};

/* Threads */

/** `start` says which one, as the Rust side takes it. `saved` is a thread from
    the list. `from` is the name of the chat that a side chat starts from. */
async function openThread(start, { saved = null, note = null, introduce: again = false, added = false, from = null } = {}) {
  const mine = ++turn;
  Object.assign(offered, { since: null, ignored: 0 });
  if (!model) return show("models");
  const { keep = false, beside = null } = start;
  const folder = keep || beside ? thread.folder : (start.folder ?? null);
  // Steps of the closed thread can no longer be answered or taken back.
  for (const n of chat.querySelectorAll(".ask, .undo")) n.remove();
  bubble = null;
  mapNewModel();
  if (!keep) {
    const old = beside ? thread : null;
    thread = { folder, sources: old?.sources ?? [], mode: saved?.mode ?? old?.mode ?? "write", parent: saved?.parent ?? null, tools: false };
    mapClear();
    chat.replaceChildren();
    $("tabs").replaceChildren();
    opened = null;
    looked = new Set();
    waitingFor = [];
    // A saved thread has its own. A new one takes those chosen for it.
    if (!beside) on = saved ? [...saved.skills] : later;
    if (!saved && !beside) later = [];
    forNext = false;
    drawChips();
  }
  if (from) add(el("p", "note", `A side chat of "${from}". It knows what was said there so far. What you write here stays here.`));
  if (saved) drawSaved(saved);
  named();
  show("thread");
  loading(true);
  let got;
  try {
    if (!(await ready)) throw "The model did not start. Choose another one under Models.";
    if (mine !== turn) return;
    got = await invoke("open_thread", { start });
  } catch (e) {
    if (mine !== turn) return;
    loading(false);
    busy(false);
    $("send").disabled = true;
    if (!chat.querySelector(".ask")) problem(e);
    return;
  }
  if (mine !== turn) return;
  loading(false);
  Object.assign(thread, { folder: got.folder, sources: got.sources, mode: got.mode, parent: got.parent, made: got.made, tools: got.tools, missing: got.missing });
  opened = got.id;
  named();
  drawTabs();
  if (keep) {
    add(el("p", "note", note ?? `Now using ${nameOf(model)}. ${model === APPLE ? "It remembers less, so it works from the latest part of this thread." : "The thread carries on from here."}`));
  }
  for (const s of got.said) add(el("p", "note", s));
  if (got.missing) add(el("p", "note", "The folder of this thread is not there any more, so Kothar can't work in it."));
  else if (got.folder && !got.tools) chatOnly(got.folder);
  if (got.undo) offerUndo();
  drawMade();
  askSupport(got.unknown);
  const news = got.sources.length > 0 && (added || !!start.sources?.length);
  const fresh = got.folder && got.tools && got.questions.length && !chat.querySelector(".user") && !got.parent && (!keep || again);
  if (news) getting = introduce(mine, got.questions, true);
  else if (fresh) getting = introduce(mine, got.questions);
  else {
    busy(false);
    skillIdeas();
  }
  look().catch(() => {}); // For the list of recent folders.
}

/** The names of the open thread and its folder, wherever they are shown. */
function named() {
  const { folder, sources } = thread;
  $("title").textContent = $("to-chat").textContent = folder ? leaf(folder) : "Chat";
  $("where").textContent = folder ? `${folder} · On this computer only` : "On this computer only";
  $("text").placeholder = folder ? "Ask about the folder, or say what to change" : sources.length ? "Ask about what you added" : "Ask anything";
  drawMode();
  drawContext();
}

/** This model cannot open files, so offer one that can. */
function chatOnly(folder) {
  const card = add(el("div", "card ask"));
  card.append(el("h2", "", `${nameOf(model)} can't open project files`));
  const other = setup.local.find((m) => m.tools);
  const get = offer(setup.best) ?? offer(setup.smaller);
  card.append(el("div", "tile", `It can only chat. To ask about ${leaf(folder)} or change its files, use ${other ? other.name : "another model"}.`));
  const row = el("div", "row");
  if (other) row.append(button(`Use ${other.name}`, "", () => switchTo(other.id)));
  else if (get && !download) row.append(button(`Download ${get.name}, ${gb(get.bytes - get.started)}`, "", () => { card.remove(); getModel(get.id, false); }));
  row.append(button("See all models", "no", () => show("models")));
  card.append(row);
}

/** Says what a folder is about before the user asks. Typing stays possible. */
async function introduce(mine, questions, look = false) {
  busy(true, look ? "Looking at what you added" : `Getting to know ${leaf(thread.folder)}`);
  $("send").hidden = $("send").disabled = false;
  try {
    await invoke("send", { skills: [], look });
  } catch {
    // Only a welcome. The user can ask all the same.
  }
  getting = null;
  if (mine !== turn) return;
  if (!on.length || look) for (const t of questions) idea(t);
  skillIdeas();
  busy(false);
  addWaiting();
}

/** Something to say, as a button. One that ends in ":" waits for more words. */
function idea(text, skill) {
  const row = $("ideas") ?? add(Object.assign(el("div", "row"), { id: "ideas" }));
  const shown = text.endsWith(":") ? text.replace(/:$/, "…") : text;
  if ([...row.children].some((b) => b.textContent === shown)) return;
  const b = button(shown, "soft", () => {
    $("text").value = text.endsWith(":") ? `${text} ` : text;
    if (!text.endsWith(":")) return $("composer").requestSubmit();
    $("text").oninput();
    $("text").focus();
  });
  if (skill) b.dataset.skill = skill;
  row.append(b);
  down();
}

$("open-project").onclick = async () => {
  const dir = await open({ directory: true, title: "Project folder" });
  if (dir) openThread({ folder: dir });
};
$("just-chat").onclick = () => openThread({});
$("to-home").onclick = $("new").onclick = () => show("home");
$("to-chat").onclick = () => show("thread");
$("to-models").onclick = () => show("models");
$("to-threads").onclick = () => show("threads");
startSkills();
startContext();
startFiles();

function add(node) {
  chat.append(node);
  down();
  return node;
}
const down = () => { $("thread").scrollTop = $("thread").scrollHeight; };

/** The logo, carved stroke by stroke. The strokes are those of mark.svg. */
function carveLoader(box) {
  if (box.firstChild) return;
  const make = (tag, attributes) => {
    const n = document.createElementNS("http://www.w3.org/2000/svg", tag);
    for (const [k, v] of Object.entries(attributes)) n.setAttribute(k, v);
    return n;
  };
  const svg = make("svg", { viewBox: "0 0 24 24" });
  const strokes = ["M3 2h7L7.6 8v14H5.4V8z", "M22 3v7l-5.5-2.3L9.5 13l-1.200-1.800 7-4.700z", "M22 21v-7l-5.500 2.300L11 12.600l-1.300 1.700 5.600 3.900z"];
  svg.append(...strokes.map((d) => make("path", { d, class: "ghost" })), ...strokes.map((d, i) => make("path", { d, class: `cut cut${i}` })),
    ...[[5, 1.5], [21, 2.5], [21, 21.5]].map(([x, y], i) => make("path", { d: `M${x} ${y}l1.6.5-1.200 1.100z`, class: `chip-off cut${i}` })));
  box.append(svg);
}

/** The model is on its way. The user can write, and sends once it is here. */
let since = 0;
function loading(on) {
  busy(false);
  $("send").disabled = on;
  $("send").classList.toggle("loading", on);
  $("send").setAttribute("aria-busy", on);
  $("send").title = on ? "Works as soon as the model is ready" : "";
  $("loader").hidden = !on;
  if (!on) return;
  since = performance.now();
  $("loader-what").textContent = `Getting ${nameOf(model)} ready`;
  $("loader-note").textContent = "You can write already. Send works as soon as it is ready.";
  carveLoader($("carving"));
  down();
}
setInterval(() => {
  const s = Math.round((performance.now() - since) / 1000);
  if (!$("loader").hidden && s >= 8) $("loader-note").textContent = `You can write already. A large model takes a while the first time: ${s} s so far.`;
}, 1000);

/** What goes on now, for as long as the answer is not complete. */
let job = null;
function drawWorking() {
  if (!job || $("working").hidden) return;
  const now = performance.now();
  const s = Math.round((now - job.since) / 1000);
  const quiet = now - job.heard > 8000;
  $("working-what").textContent = `${job.step ?? job.what}, ${s} s`;
  $("working-note").textContent = quiet ? "Still at work. A long text or file shows up only when it is complete, and that can take a few minutes." : "";
  $("working-note").hidden = !quiet;
}
setInterval(drawWorking, 1000);

function busy(on, what = "Thinking") {
  $("send").disabled = on;
  $("send").hidden = on;
  $("stop").hidden = !on;
  $("working").hidden = !on;
  if (on) {
    job = { what, since: performance.now(), heard: performance.now(), step: null };
    carveLoader($("working-mark"));
    drawWorking();
    down();
  }
  // Not if the user is at work somewhere else on the page.
  else if (!$("desk").hidden && [document.body, $("send"), $("stop")].includes(document.activeElement)) $("text").focus();
}

/** Shows the changed lines, with everything that stays the same left out. */
function lines(before, after) {
  const a = before === null ? [] : before.split("\n");
  const b = after.split("\n");
  let top = 0;
  while (top < a.length && top < b.length && a[top] === b[top]) top++;
  let end = 0;
  while (end < a.length - top && end < b.length - top && a[a.length - 1 - end] === b[b.length - 1 - end]) end++;
  const pre = el("pre");
  for (const l of a.slice(top, a.length - end)) pre.append(el("span", "del", l));
  for (const l of b.slice(top, b.length - end)) pre.append(el("span", "add", l));
  return pre;
}

const decided = (allowed, what) => allowed ? `Allowed: ${what}` : `Not allowed: ${what}. Kothar stopped. You can tell it what to do instead.`;

function ask({ id, proposal, warn }) {
  bubble = null;
  const card = add(el("section", "card ask"));
  const tile = el("div", "tile");
  if (proposal.kind === "command") {
    card.append(el("h2", "", proposal.internet ? "Install this from the internet?" : "Run this command in the folder?"));
    if (proposal.internet) card.append(el("p", "", "Only this install gets the internet. The packages go into this folder, and nothing in them runs yet. Check that the names are spelled right."));
    tile.append(el("pre", "", proposal.command));
  } else if (proposal.tool === "move_file") {
    card.append(el("h2", "", "Rename this file?"));
    for (const c of proposal.changes) tile.append(el("div", c === proposal.changes[0] ? "del" : "add", short(c.path)));
  } else {
    const c = proposal.changes[0];
    card.append(el("h2", "", c.before === null ? "Create this file?" : "Change this file?"));
    tile.append(el("strong", "", short(c.path)), lines(c.before, c.after));
    const kind = c.path.match(/\.(pdf|docx|xlsx)$/i)?.[1].toLowerCase();
    if (kind) {
      const name = { pdf: "a PDF", docx: "a Word file", xlsx: "an Excel file" }[kind];
      card.append(el("p", "", `Kothar makes ${name} from this text.${c.before === null ? "" : " It replaces the whole file, with its pictures and layout."}`));
    }
  }
  if (warn) card.append(el("p", "warn", warn));
  const row = el("div", "row");
  const reply = async (allow) => {
    for (const b of row.children) b.disabled = true;
    try {
      await invoke("answer", { id, allow });
      card.replaceWith(el("div", "step", decided(allow, tile.firstChild.textContent)));
      $("working").hidden = $("stop").hidden;
    } catch (e) {
      problem(e);
    }
  };
  row.append(button("Allow", "", () => reply(true)), button("Don't allow", "no", () => reply(false)));
  card.append(tile, row);
  $("working").hidden = true; // It waits for the user now.
  down();
}

/** Bold and `code` inside a line. */
function inline(node, text) {
  for (const part of text.split(/(`[^`\n]+`|\*\*[^*\n]+\*\*)/)) {
    if (/^`.+`$/.test(part)) node.append(el("code", "", part.slice(1, -1)));
    else if (/^\*\*.+\*\*$/.test(part)) node.append(el("strong", "", part.slice(2, -2)));
    else if (part) node.append(part);
  }
  return node;
}

/** The small part of Markdown that models use most. */
function draw(node, text) {
  const out = [];
  let code = null, list = null, para = null;
  for (const line of text.split("\n")) {
    const item = line.match(/^\s*(?:[-*•]|(\d+)[.)])\s+(.*)$/);
    if (/^\s*```/.test(line)) {
      if (code) code = null;
      else out.push((code = el("pre")));
      list = para = null;
    } else if (code) {
      code.textContent += (code.textContent ? "\n" : "") + line;
    } else if (!line.trim()) {
      para = null;
    } else if (/^#{1,6}\s/.test(line)) {
      out.push(inline(el("h3"), line.replace(/^#+\s+/, "")));
      list = para = null;
    } else if (item) {
      const tag = item[1] ? "OL" : "UL";
      if (list?.tagName !== tag) {
        out.push((list = el(tag)));
        if (item[1]) list.start = item[1];
      }
      list.append(inline(el("li"), item[2]));
      para = null;
    } else if (para) {
      inline(para, "\n" + line);
    } else {
      out.push((para = inline(el("p"), line)));
      list = null;
    }
  }
  node.replaceChildren(...out);
}

let waiting = false;
function write(text) {
  bubble ??= Object.assign(add(el("div", "bubble agent")), { said: "" });
  bubble.said = text(bubble.said);
  if (waiting) return;
  waiting = true;
  // At most once for each picture on the screen, however fast the words come.
  requestAnimationFrame(() => {
    waiting = false;
    for (const b of chat.querySelectorAll(".agent")) {
      if (b.said === b.drawn) continue;
      draw(b, b.said);
      b.drawn = b.said;
    }
    down();
  });
}

/** A path as seen from the project folder. */
const short = (path = "") => (thread?.folder && path.startsWith(thread.folder) ? path.slice(thread.folder.length + 1) : path);
const did = {
  list_files: () => "Looked at the files",
  read_file: (a) => `Read ${short(a?.path)}`,
  skill: (a) => `Used the skill ${a?.title}`,
  search_files: (a) => `Searched for "${a?.text ?? a?.query ?? ""}"`,
};
/* The map of the steps */

let trees = []; // One for each message: { box, list, steps: Map(id, step and its nodes), next }.
let memory = null; // { used, size }

const signs = { working: "", waiting: "?", done: "✓", failed: "×", stopped: "–" };
const seconds = (ms) => (ms < 950 ? "under 1 s" : `${Math.round(ms / 1000)} s`);

function mapClear() {
  trees = [];
  $("trees").replaceChildren();
  $("map-help").hidden = false;
  mapNewModel();
}

/** Another model has not seen what the last one had in its memory. */
function mapNewModel() {
  memory = null;
  held = new Map();
  $("memory").hidden = true;
  forgotten(trees);
}
function forgotten(some) {
  for (const t of some) for (const s of t.steps.values()) s.gone = true, drawStep(s);
}

function mapStep(step) {
  if (step.kind === "message") {
    const box = el("section", "tree");
    const tree = { box, list: el("ul"), steps: new Map(), next: [] };
    box.append(tree.list);
    for (const t of trees) t.box.classList.add("closed");
    trees.push(tree);
    $("trees").append(box);
    $("map-help").hidden = true;
  }
  const tree = trees.at(-1);
  if (!tree) return;
  let s = tree.steps.get(step.id);
  if (!s) {
    s = { tree, item: el("li"), dot: el("span", "dot"), branch: el("ul"), began: performance.now(), took: null };
    s.dot.setAttribute("aria-hidden", "true");
    s.box = button("", "step-box", () => openStep(s));
    s.item.append(s.dot, s.box, s.branch);
    const parent = tree.steps.get(step.parent);
    const list = parent?.branch ?? tree.list;
    list.insertBefore(s.item, [...list.children].find((n) => n.classList.contains("next")) ?? null);
    tree.steps.set(step.id, s);
  }
  const was = s.step?.state;
  s.step = step;
  if (["working", "waiting"].includes(was) && was !== step.state) s.took = performance.now() - s.began;
  drawStep(s);
  mapDown(s.item);
  if (job && step.state === "working") {
    job.step = step.kind === "tool" ? step.title : step.kind === "answer" ? "Writes the answer" : null;
    job.heard = performance.now();
    drawWorking();
  }
}

/** The words under the title of a step. */
function stepNote({ step, began, took, gone }) {
  const now = seconds(performance.now() - began);
  if (step.state === "working") return step.kind === "tool" ? `Running, ${now}` : `Working now, ${now}`;
  if (step.state === "waiting") return step.kind === "tool" ? "Not done yet" : `Waiting for you, ${now}`;
  const parts = [];
  if (step.state === "failed" && step.kind === "tool") parts.push("Did not work");
  if (step.state === "stopped") parts.push("Stopped");
  if (took !== null) parts.push(seconds(took));
  if (step.tokens) parts.push(gone ? "no longer in memory" : `in memory, about ${step.tokens.toLocaleString()} tokens`);
  return parts.join(", ");
}

function drawStep(s) {
  const { step } = s;
  s.item.className = `${step.kind} ${step.state}`;
  s.dot.textContent = signs[step.state];
  const title = el("span", step.tokens && !s.gone ? "in-memory" : "", step.title);
  const note = stepNote(s);
  s.box.replaceChildren(title, ...(note ? [el("small", "", note)] : []));
  if (s.text) s.text.textContent = step.detail;
  if (step.kind !== "message") s.box.setAttribute("aria-expanded", !!s.text);
  else s.box.setAttribute("aria-expanded", !s.tree.box.classList.contains("closed"));
}

/** Shows what is in a step. The message opens and closes its whole tree. */
function openStep(s) {
  if (s.step.kind === "message") {
    s.tree.box.classList.toggle("closed");
  } else if (s.text) {
    s.text.remove();
    s.text = null;
  } else {
    s.text = el("pre");
    s.text.tabIndex = 0;
    s.box.after(s.text);
    if (!s.step.detail) s.step.detail = "There is nothing more to show for this step.";
  }
  drawStep(s);
}

/** What must still come, as dashed steps at the end. */
function mapNext(titles) {
  const tree = trees.at(-1);
  if (!tree) return;
  for (const n of tree.next) n.remove();
  tree.next = titles.map((t) => {
    const n = el("li", "next");
    const dot = el("span", "dot");
    dot.setAttribute("aria-hidden", "true");
    const box = el("div", "step-box", t);
    box.append(el("small", "", "Still to come"));
    n.append(dot, box);
    tree.list.append(n);
    return n;
  });
  if (tree.next.length) mapDown(tree.next.at(-1));
}

/** The tree of a saved thread. Its times are not known, and its model is gone. */
function mapDone() {
  const tree = trees.at(-1);
  if (!tree) return;
  for (const s of tree.steps.values()) {
    if (["working", "waiting"].includes(s.step.state)) s.step.state = "stopped";
    s.took = null;
  }
  forgotten([tree]);
}

function mapMemory({ used, size }) {
  // It gets smaller only when old parts were cut to make room.
  if (memory && used && used < memory.used * 0.75) forgotten(trees.slice(0, -1));
  memory = { used, size };
  const full = Math.min(100, Math.round((used / size) * 100));
  $("memory").hidden = !used;
  $("memory-text").textContent = `Model's memory: ${used.toLocaleString()} of ${size.toLocaleString()} tokens, ${full}% full`;
  $("memory").querySelector("i").style.width = `${Math.max(full, 1)}%`;
  if (panel() === "context") drawParts();
}

/** Follows the newest step, unless the user looks at something else. */
function mapDown(node) {
  if ($("map").hidden || $("map-box").hidden || $("map").matches(":hover") || $("map").contains(document.activeElement)) return;
  node.scrollIntoView({ block: "nearest" });
}

// The clock on the steps that run.
setInterval(() => {
  for (const s of trees.at(-1)?.steps.values() ?? []) {
    if (!["working", "waiting"].includes(s.step.state)) continue;
    const small = s.box.querySelector("small");
    if (small) small.textContent = stepNote(s);
  }
}, 1000);

/** One thing that happened, from the model now or from a saved thread. */
function hear(e) {
  if (e.type === "step") {
    mapStep(e.step);
  } else if (e.type === "plan") {
    mapNext(e.next);
  } else if (e.type === "memory") {
    mapMemory(e);
  } else if (e.type === "text") {
    if (job) job.heard = performance.now();
    if (bubble || e.text.trim()) write((said) => said + e.text);
  } else if (e.type === "replace") {
    write(() => e.text);
  } else if (e.type === "note") {
    bubble = null;
    add(el("p", "note", e.text));
  } else if (e.type === "tool") {
    bubble = null;
    const about = did[e.name.replace("kothar__", "")]?.(e.args);
    if (about) add(el("div", "step", about));
    if (e.name.endsWith("read_file") && e.args?.path) {
      looked.add(short(e.args.path));
      if (panel() === "context") drawContext();
    }
  } else if (e.type === "made") {
    bubble = null;
    if (e.files.length) madeCard(e.files);
    refreshMade();
  } else if (e.type === "auto") {
    bubble = null;
    changedAlone(e.proposal);
  } else if (e.type === "context") {
    held = new Map(e.held.map((h) => [h.path, h]));
    drawContext();
  } else if (e.type === "ask") {
    ask(e);
  }
}
listen("agent", ({ payload }) => hear(payload));

$("text").oninput = () => {
  $("text").style.height = "46px";
  $("text").style.height = `${$("text").scrollHeight}px`;
};
$("text").onkeydown = (ev) => {
  // Not while an input method is choosing a character.
  if (ev.key !== "Enter" || ev.shiftKey || ev.isComposing) return;
  ev.preventDefault();
  $("composer").requestSubmit();
};
$("composer").onsubmit = async (ev) => {
  ev.preventDefault();
  const text = $("text").value.trim();
  if (!text || $("send").disabled) return;
  const mine = ++turn;
  $("text").value = "";
  $("text").oninput();
  if ($("ideas")?.dataset.next) {
    const used = [...$("ideas").children].some((b) => b.textContent === text);
    offered.ignored = used ? 0 : offered.ignored + 1;
  }
  $("ideas")?.remove();
  untried.clear();
  add(el("div", "bubble user", text));
  bubble = null;
  busy(true);
  if (getting) {
    // The question is more important than the introduction.
    invoke("stop").catch(() => {});
    await getting;
    bubble = null;
  }
  let files = 0;
  let failed = false;
  const began = performance.now();
  try {
    files = await invoke("send", { text, skills: on, look: false });
  } catch (e) {
    failed = true;
    if (mine === turn) problem(e);
  }
  if (mine !== turn) return; // Another model or thread took over.
  for (const n of chat.querySelectorAll(".ask .row")) n.closest(".ask").remove();
  if (!failed) add(el("div", "step", `Finished in ${seconds(performance.now() - began)}`));
  if (files) offerUndo();
  offerPlan();
  busy(false);
  drawTabs();
  addWaiting();
  if (!failed && stopped !== mine) offerNext(mine);
};

/** What to ask next, after an answer where that helps. The app decides. */
const offered = { since: null, ignored: 0 };
let stopped = 0; // The turn that the user stopped.
async function offerNext(mine) {
  if (offered.since !== null) offered.since += 1;
  const list = await invoke("next_questions", { past: { ...offered } }).catch(() => []);
  // The user may have gone on, or be writing.
  if (mine !== turn || !list.length || $("ideas") || $("text").value.trim()) return;
  for (const t of list) idea(t);
  $("ideas").dataset.next = "yes";
  Object.assign(offered, { since: 0 });
}
$("stop").onclick = () => {
  stopped = turn;
  invoke("stop").catch(problem);
};

function offerUndo() {
  for (const old of chat.querySelectorAll(".undo")) old.remove();
  const card = add(el("div", "card undo"));
  const put = async (b, anyway) => {
    b.disabled = true;
    try {
      const done = await invoke("undo", { anyway });
      if (done.type === "changed") return later(done.files);
      card.replaceWith(el("div", "step", "Undone. The files are as they were."));
      refreshMade();
    } catch (e) {
      b.disabled = false;
      problem(e);
    }
  };
  // Someone worked on the files after the turn. That work would be lost.
  const later = (files) => {
    const row = el("div", "row");
    const b = button("Undo it anyway", "", () => put(b, true));
    row.append(b, button("Keep the files", "no", () => card.remove()));
    card.className = "card ask undo";
    card.replaceChildren(el("h2", "", "These files were changed after that"), el("div", "tile", files.map(short).join(", ")),
      el("p", "", "Undo would also remove the later changes."), row);
    down();
  };
  const b = button("Undo the last turn", "tint", () => put(b, false));
  card.append(b);
}

/* Start */

// The first look can take a moment, and the window must not stay empty.
const slow = setTimeout(() => {
  $("about").textContent = "Looking at what this computer has…";
  $("start").hidden = $("see-all").hidden = true;
  show("welcome");
}, 250);
look().finally(() => { clearTimeout(slow); $("see-all").hidden = false; }).then(() => {
  if (setup.first || !setup.start) return show("welcome");
  useModel(setup.start);
  show("home");
}).catch((e) => { show("home"); problem(e); });
