/* What a chat can reach: the Context panel, the drop area, the modes, and the
   side chats. Loaded before main.js, whose helpers it uses. */

let held = new Map(); // Path of a source, and what the model has of it.
let looked = new Set(); // Files that the model opened in this thread.
let waitingFor = []; // Paths to add once the answer that runs is done.

/* The panel next to the chat, with the context or the map */

function showPanel(name) {
  $("map").hidden = !name;
  $("context-box").hidden = name !== "context";
  $("map-box").hidden = name !== "map";
  $("panel-title").textContent = name === "map" ? "Live map" : "Context";
  $("map").setAttribute("aria-label", name === "map" ? "Map of the steps" : "What this chat can reach");
  $("to-map").setAttribute("aria-pressed", name === "map");
  $("to-context").setAttribute("aria-pressed", name === "context");
  localStorage.setItem("panel", name ?? "closed");
  if (name === "context") drawContext();
}
const panel = () => ($("map").hidden ? null : $("map-box").hidden ? "context" : "map");

/** One thing the chat can reach, with a way to take it away. */
function reachRow(title, note, buttons, bad) {
  const row = el("li", "reach");
  const text = el("div");
  text.append(el("b", "", title), ...note.filter(Boolean).map((n) => el("span", bad ? "wrong" : "", n)));
  row.append(text, ...buttons);
  return row;
}
function away(name, onclick) {
  const b = button("Remove", "plain", onclick);
  b.setAttribute("aria-label", `Remove ${name} from this chat`);
  return b;
}

/** What the model has of a source now. */
function holds(s) {
  if (s.gone) return "Not there any more";
  const h = held.get(s.path);
  if (h?.problem) return h.problem;
  if (!h) return "Loads with your next message";
  if (h.whole) return `In memory, about ${h.tokens.toLocaleString()} tokens`;
  if (/\.zip$/i.test(s.path)) return "List of files in memory. Unpacked only while this chat is open";
  return `${s.folder ? "List of files" : "First part"} in memory. Kothar looks up the rest for each question`;
}

function drawContext() {
  if (!thread) return;
  const { folder, sources, mode } = thread;
  const n = sources.length + (folder ? 1 : 0) + on.filter(skill).length;
  $("to-context").replaceChildren("Context", ...(n ? [el("span", "count", n)] : []));
  $("to-context").setAttribute("aria-label", `Context, ${n === 1 ? "1 thing" : `${n} things`}`);

  const can = { auto: "Can change files here without asking", write: "Can change files here after you say yes", read: "Only reads here", plan: "Only reads here" };
  $("reach-folder").replaceChildren(folder
    ? reachRow(leaf(folder), [folder, thread.missing ? "Not there any more" : can[mode]], [away(leaf(folder), () => changeContext({ remove: [folder] }))], thread.missing)
    : reachRow("No project folder", ["This chat can't change or make files."], [button("Choose", "tint", pickProject)]));
  $("reach-sources").replaceChildren(...sources.map((s) => {
    const buttons = [away(s.name.slice(1), () => changeContext({ remove: [s.path] }))];
    if (s.folder && !s.gone) {
      const b = button("Work here", "plain", () => changeContext({ workIn: s.path }));
      b.setAttribute("aria-label", `Make ${s.name.slice(1)} the project folder`);
      buttons.unshift(b);
    }
    return reachRow(s.name.slice(1), [s.path, holds(s)], buttons, s.gone || held.get(s.path)?.problem);
  }));
  $("reach-sources").hidden = !sources.length;
  $("reach-skills").replaceChildren(...on.map(skill).filter(Boolean).map((s) => reachRow(s.title, [], [away(s.title, () => turnOff(s.id, on))])));
  $("reach-skills-what").hidden = !$("reach-skills").children.length;
  $("looked").hidden = !looked.size;
  $("looked-what").textContent = looked.size === 1 ? "1 file opened so far" : `${looked.size} files opened so far`;
  $("looked-list").replaceChildren(...[...looked].map((f) => el("li", "", f)));
  drawParts();
}

/** What fills the model's memory. The parts are counted by Kothar, the total by the model. */
function drawParts() {
  const parts = new Map();
  let sum = 0;
  for (const t of trees) for (const { step, gone } of t.steps.values()) {
    if (gone || !step.tokens || !["given", "tool"].includes(step.kind)) continue;
    const what = step.title.startsWith("Context: ") ? "What you added"
      : /^(Skill: |Reminder of the skills|What the skills|A skill )/.test(step.title) ? "Skills"
      : /^(Overview of the folder|How to )/.test(step.title) ? "Instructions and overview of the folder"
      : step.title === "Earlier in this thread" ? "Earlier in this chat"
      : "Files it looked at";
    parts.set(what, (parts.get(what) ?? 0) + step.tokens);
    sum += step.tokens;
  }
  if (memory && memory.used > sum) parts.set("Your messages, answers and tools", memory.used - sum);
  $("parts").hidden = !memory?.used;
  $("parts").replaceChildren(...[...parts].sort((a, b) => b[1] - a[1]).map(([what, n]) => {
    const row = el("li");
    row.append(el("span", "", what), el("b", "", `about ${n.toLocaleString()}`));
    return row;
  }));
}

/** Adds or takes away. The model starts again, so it forgets what was removed. */
async function changeContext({ add: more = [], remove = [], workIn = null }) {
  if (!thread) return;
  // Taking away works at once. Adding waits, so that no answer is lost.
  if (!remove.length && !$("stop").hidden && more.length) {
    waitingFor.push(...more);
    return add(el("p", "note", "Kothar adds this as soon as the answer is done."));
  }
  const names = remove.map(leaf).join(", ");
  try {
    const now = await invoke("change_context", { add: more, remove, workIn });
    for (const s of now.said) add(el("p", "note", s));
    askSupport(now.unknown);
    if (!now.stopped) return;
    const before = thread.folder;
    Object.assign(thread, { folder: now.folder, sources: now.sources });
    const note = remove.length ? `Removed ${names}. Kothar can't open it any more. What was already said about it stays in this chat.`
      : workIn ? `${leaf(workIn)} is now the project folder.`
      : now.folder !== before ? `${leaf(now.folder)} is now the project folder of this chat.`
      : `Added ${more.map(leaf).join(", ")}. Kothar reads it from where it is, each time.`;
    await openThread({ keep: true }, { note, introduce: now.folder !== before, added: more.length > 0 });
  } catch (e) {
    problem(e);
  }
}

/** Called when an answer is done. */
function addWaiting() {
  if (waitingFor.length) changeContext({ add: waitingFor.splice(0) });
}

async function pickProject() {
  const dir = await open({ directory: true, title: "Project folder" });
  if (dir) changeContext({ workIn: dir });
}
async function pickSources(directory) {
  const got = await open({ directory, multiple: true, title: directory ? "Folders to read" : "Files to read" });
  if (got?.length) changeContext({ add: [got].flat() });
}

/* Dropping. The system gives the paths, and nothing is copied. */

const dropsHere = () => !$("desk").hidden || !$("home").hidden || !$("skills").hidden;
function dropping(yes) {
  $("drop-note").textContent = $("skills").hidden ? "Drop to add it. Kothar keeps only the path." : "Drop an .md file to make a skill from it.";
  document.body.classList.toggle("dropping", yes && dropsHere());
}
function dropped(paths) {
  dropping(false);
  if (!paths?.length || !dropsHere()) return;
  if (!$("skills").hidden) return skillFile(paths[0]);
  if ($("desk").hidden) openThread({ sources: paths });
  else {
    showPanel("context");
    changeContext({ add: paths });
  }
}

/* Modes */

const modes = {
  auto: ["Auto", "Changes files in the project folder by itself, and you can undo. It still asks before each command."],
  write: ["Write", "Shows you each change and command, and asks first."],
  read: ["Read", "Reads and answers. Changes nothing."],
  plan: ["Plan", "Reads, and writes down the steps it would take. Changes nothing until you say so."],
};

function drawMode() {
  const now = thread?.mode ?? "write";
  $("mode").textContent = modes[now][0];
  $("mode").setAttribute("aria-label", `Mode: ${modes[now][0]}`);
  $("modes").replaceChildren(...Object.entries(modes).map(([id, [name, about]]) => {
    const b = button("", "option", () => { openModes(false); setMode(id); });
    b.setAttribute("role", "menuitemradio");
    b.setAttribute("aria-checked", id === now);
    const text = el("span");
    text.append(el("b", "", name), el("small", "", about));
    b.append(text);
    return b;
  }), ...(thread?.folder ? [] : [el("p", "muted", "This chat has no project folder, so for now it can only read.")]));
}

function openModes(yes) {
  $("modes").hidden = !yes;
  $("mode").setAttribute("aria-expanded", yes);
  if (yes) $("modes").querySelector("[aria-checked=true]").focus();
  else $("mode").focus();
}

async function setMode(mode) {
  if (!thread) return;
  const old = thread.mode;
  thread.mode = mode;
  drawMode();
  drawContext();
  try {
    await invoke("set_mode", { mode });
  } catch (e) {
    thread.mode = old;
    drawMode();
    drawContext();
    problem(e);
    return false;
  }
  return true;
}

/** After an answer in the Plan mode. */
function offerPlan() {
  if (thread?.mode !== "plan" || !thread.folder) return;
  const row = $("ideas") ?? add(Object.assign(el("div", "row"), { id: "ideas" }));
  row.append(button("Do this plan", "coral", async () => {
    if (!(await setMode("write"))) return;
    $("text").value = "Make the changes in the plan above";
    $("composer").requestSubmit();
  }));
  down();
}

/** A change that the Auto mode made, with the lines behind it. */
function changedAlone({ tool, changes }) {
  const box = el("details", "step");
  const [c, to] = changes;
  if (tool === "move_file") box.append(el("summary", "", `Renamed ${short(c.path)} to ${short(to.path)} in Auto mode`));
  else box.append(el("summary", "", `${c.before === null ? "Made" : "Changed"} ${short(c.path)} in Auto mode`), lines(c.before, c.after));
  add(box);
}

/* Side chats */

let family = null; // The main chat of the open thread, with its side chats.

async function drawTabs() {
  const id = opened;
  if (!thread || !id) return;
  const main = thread.parent ?? id;
  const got = await invoke("family", { id: main }).catch(() => null);
  if (opened !== id || !thread) return;
  family = got;
  const all = got ? [got, ...got.sides] : [];
  if (thread.parent && !all.some((t) => t.id === id)) all.push({ id, title: "New side chat" });
  const tabs = all.length > 1 ? all.map((t) => {
    const b = button(t.id === main ? "Main chat" : t.title, "soft tab", () => openSaved(t.id));
    b.title = t.title;
    if (t.id === id) b.setAttribute("aria-current", "true");
    return b;
  }) : [];
  const more = button("+ Side chat", tabs.length ? "plain" : "soft", () => openThread({ beside: id }, { from: got?.sides.find((s) => s.id === id)?.title ?? got?.title }));
  more.title = "Starts a chat that knows what was said here, and keeps this one as it is";
  more.disabled = !all.some((t) => t.id === id && t.title !== "New side chat");
  $("tabs").replaceChildren(...tabs, more);
  $("tabs").querySelector("[aria-current]")?.scrollIntoView({ block: "nearest", inline: "nearest" });
}

const sidesText = (n) => (n === 1 ? "1 side chat" : `${n} side chats`);

function startContext() {
  $("to-context").onclick = () => showPanel(panel() === "context" ? null : "context");
  $("to-map").onclick = () => showPanel(panel() === "map" ? null : "map");
  $("map-close").onclick = () => { const was = panel(); showPanel(null); $(`to-${was}`).focus(); };
  $("add-files").onclick = () => pickSources(false);
  $("add-folder").onclick = () => pickSources(true);
  $("mode").onclick = () => openModes($("modes").hidden);
  $("modes").onkeydown = (ev) => {
    const all = [...$("modes").querySelectorAll("button")];
    const step = { ArrowDown: 1, ArrowUp: -1 }[ev.key];
    if (step) {
      ev.preventDefault();
      all[(all.indexOf(document.activeElement) + step + all.length) % all.length].focus();
    }
    if (ev.key === "Escape") openModes(false);
  };
  document.addEventListener("pointerdown", (ev) => {
    if (!$("modes").hidden && !ev.target.closest("#modes, #mode")) $("modes").hidden = true, $("mode").setAttribute("aria-expanded", false);
  });
  listen("tauri://drag-enter", () => dropping(true));
  listen("tauri://drag-leave", () => dropping(false));
  listen("tauri://drag-drop", ({ payload }) => dropped(payload.paths));
  drawMode();
  const was = localStorage.getItem("panel") ?? (window.innerWidth > 980 ? "context" : "closed");
  showPanel(was === "closed" ? null : was);
}
