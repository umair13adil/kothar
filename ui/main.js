const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const { open } = window.__TAURI__.dialog;

const $ = (id) => document.getElementById(id);
const chat = $("chat");
let folder = null;
let bubble = null; // The reply being written.

// Text only ever goes in through textContent: file and model text is not trusted.
function el(tag, cls, text) {
  const n = document.createElement(tag);
  if (cls) n.className = cls;
  if (text !== undefined) n.textContent = text;
  return n;
}

function add(node) {
  chat.append(node);
  node.scrollIntoView({ block: "end" });
  return node;
}

function problem(e) {
  bubble = null;
  const card = add(el("div", "card ask"));
  card.append(el("h2", "", "Something went wrong"), el("div", "", String(e)));
}

function busy(on) {
  $("text").disabled = $("send").disabled = on || !folder;
  $("stop").hidden = !on;
  if (!on) $("text").focus();
}

function name(path) {
  return path.split(/[\\/]/).pop();
}

/** The changed lines, with everything that stays the same left out. */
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

function ask({ id, proposal }) {
  bubble = null;
  const card = add(el("section", "card ask"));
  const tile = el("div", "tile");
  if (proposal.kind === "command") {
    card.append(el("h2", "", "Run this command in the folder?"));
    tile.append(el("pre", "", proposal.command));
  } else if (proposal.tool === "move_file") {
    card.append(el("h2", "", "Rename this file?"));
    for (const c of proposal.changes) tile.append(el("div", c === proposal.changes[0] ? "del" : "add", c.path));
  } else {
    const c = proposal.changes[0];
    card.append(el("h2", "", c.before === null ? "Create this file?" : "Change this file?"));
    tile.append(el("strong", "", c.path), lines(c.before, c.after));
  }
  const row = el("div", "row");
  const reply = async (allow) => {
    for (const b of row.children) b.disabled = true;
    try {
      await invoke("answer", { id, allow });
      card.replaceWith(el("div", "step", allow
        ? `Allowed: ${tile.firstChild.textContent}`
        : `Not allowed: ${tile.firstChild.textContent}. Kothar stopped. You can tell it what to do instead.`));
    } catch (e) {
      problem(e);
    }
  };
  const yes = el("button", "", "Allow");
  const no = el("button", "no", "Don't allow");
  yes.onclick = () => reply(true);
  no.onclick = () => reply(false);
  row.append(yes, no);
  card.append(tile, row);
  card.scrollIntoView({ block: "end" });
}

listen("agent", ({ payload: e }) => {
  if (e.type === "text") {
    bubble ??= add(el("div", "bubble agent", ""));
    bubble.textContent += e.text;
    bubble.scrollIntoView({ block: "end" });
  } else if (e.type === "tool") {
    bubble = null;
    const about = { list_files: "Looked at the files", read_file: `Read ${e.args?.path}` }[e.name.replace("kothar__", "")];
    if (about) add(el("div", "step", about));
  } else if (e.type === "ask") {
    ask(e);
  }
});

async function openModels(dir) {
  $("title").textContent = "Starting the model server";
  try {
    const models = await invoke("open_models", { folder: dir });
    const box = $("model");
    box.replaceChildren(...models.map((m) => new Option(m.id, m.id)));
    box.hidden = $("pick-folder").hidden = models.length === 0;
    folder = null;
    busy(false);
    $("title").textContent = models.length ? "Now choose a folder to work in" : "No models in that folder";
    $("where").textContent = models.length ? "Kothar can only change files inside it, and asks first." : dir;
  } catch (e) {
    $("title").textContent = "Pick a model to start";
    problem(e);
  }
}

$("pick-models").onclick = async () => {
  const dir = await open({ directory: true, title: "Folder with your .gguf models" });
  if (dir) openModels(dir);
};

async function openThread(dir) {
  busy(true);
  $("stop").hidden = true;
  $("title").textContent = "Loading the model";
  try {
    const tools = await invoke("open_thread", { folder: dir, model: $("model").value });
    folder = dir;
    chat.replaceChildren();
    $("title").textContent = name(dir);
    $("where").textContent = `${dir} · On this computer only${tools ? "" : " · Chat only: this model cannot use tools"}`;
  } catch (e) {
    folder = null;
    $("title").textContent = "The model did not load";
    problem(e);
  }
  busy(false);
}

$("pick-folder").onclick = async () => {
  const dir = await open({ directory: true, title: "Folder to work in" });
  if (dir) openThread(dir);
};
// A new model starts a new conversation for now.
$("model").onchange = () => folder && openThread(folder);

$("composer").onsubmit = async (ev) => {
  ev.preventDefault();
  const text = $("text").value.trim();
  if (!text) return;
  $("text").value = "";
  add(el("div", "bubble user", text));
  bubble = null;
  busy(true);
  try {
    const n = await invoke("send", { text });
    if (n) {
      const card = add(el("div", "card"));
      const b = el("button", "", "Undo this turn");
      b.onclick = async () => {
        b.disabled = true;
        try {
          await invoke("undo");
          card.replaceChildren(el("div", "", "Undone. The files are as they were."));
        } catch (e) {
          b.disabled = false;
          problem(e);
        }
      };
      for (const old of chat.querySelectorAll(".card button.undo")) old.closest(".card").remove();
      b.className = "undo";
      card.append(b);
    }
  } catch (e) {
    problem(e);
  }
  for (const open of chat.querySelectorAll(".ask .row")) open.closest(".ask").remove();
  busy(false);
};
$("stop").onclick = () => invoke("stop").catch(problem);
