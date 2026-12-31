/* Skills: the gallery, and the ones that are on. Loaded before main.js, whose
   helpers it uses, so nothing here may run before the page is there. */

let skills = []; // The gallery, from the Rust side.
let on = []; // Ids of the skills that are on in the open thread.
let later = []; // The same for the thread that is opened next.
const untried = new Set(); // Added, and nothing was said to them yet.
let forNext = true; // The Skills page adds to the next thread, not the open one.
let group = "All"; // The tab that is open.

/** Drawn with the chisel mark of the logo: background, mark, and its shape. */
const seals = {
  "invoice-sorter": ["#0b5c76", "#fff", "M9.0 18.5L9.0 9.5L16.6 12.7L39.0 12.7L39.0 15.3L16.6 15.3ZM9.0 28.5L9.0 19.5L16.6 22.7L39.0 22.7L39.0 25.3L16.6 25.3ZM9.0 38.5L9.0 29.5L16.6 32.7L29.0 32.7L29.0 35.3L16.6 35.3Z"],
  "meeting-notes": ["#ff8e72", "#0f2f46", "M10.5 9.0L19.5 9.0L16.3 16.6L16.3 39.0L13.7 39.0L13.7 16.6ZM19.5 9.0L28.5 9.0L25.3 16.6L25.3 39.0L22.7 39.0L22.7 16.6ZM28.5 9.0L37.5 9.0L34.3 16.6L34.3 27.0L31.7 27.0L31.7 16.6Z"],
  "table-maker": ["#0f2f46", "#c5e8e2", "M11.5 8.0L20.5 8.0L17.3 15.6L17.3 23.0L14.7 23.0L14.7 15.6ZM27.5 8.0L36.5 8.0L33.3 15.6L33.3 23.0L30.7 23.0L30.7 15.6ZM11.5 26.0L20.5 26.0L17.3 33.6L17.3 41.0L14.7 41.0L14.7 33.6ZM27.5 26.0L36.5 26.0L33.3 33.6L33.3 41.0L30.7 41.0L30.7 33.6Z"],
  "code-reviewer": ["#1e7f78", "#fff", "M23.2 20.8L16.8 27.2L13.7 19.5L7.1 12.9L8.9 11.1L15.5 17.7ZM16.8 20.8L23.2 27.2L15.5 30.3L8.9 36.9L7.1 35.1L13.7 28.5ZM42.5 38.0L33.5 38.0L36.7 30.4L36.7 10.0L39.3 10.0L39.3 30.4Z"],
  "file-namer": ["#f7b7a5", "#0f2f46", "M6.8 13.2L13.2 6.8L16.3 14.5L23.6 21.8L21.8 23.6L14.5 16.3ZM34.8 6.8L41.2 13.2L33.5 16.3L26.2 23.6L24.4 21.8L31.7 14.5ZM28.5 40.0L19.5 40.0L22.7 32.4L22.7 23.0L25.3 23.0L25.3 32.4Z"],
  "test-fixer": ["#1e7f78", "#fff", "M13.9 41.9L6.1 34.1L15.7 30.5L36.0 10.2L37.8 12.0L17.5 32.3ZM41.2 34.8L34.8 41.2L31.7 33.5L27.2 29.0L29.0 27.2L33.5 31.7ZM6.8 13.2L13.2 6.8L16.3 14.5L20.8 19.0L19.0 20.8L14.5 16.3Z"],
  "agent-readable-logs": ["#1e7f78", "#fff", "M7.0 8.0L16.0 8.0L12.8 15.6L12.8 40.0L10.2 40.0L10.2 15.6ZM20.0 18.5L20.0 9.5L27.6 12.7L41.0 12.7L41.0 15.3L27.6 15.3ZM20.0 28.5L20.0 19.5L27.6 22.7L35.0 22.7L35.0 25.3L27.6 25.3ZM20.0 38.5L20.0 29.5L27.6 32.7L41.0 32.7L41.0 35.3L27.6 35.3Z"],
  "contract-reader": ["#0f2f46", "#c5e8e2", "M8.5 9.0L17.5 9.0L14.3 16.6L14.3 39.0L11.7 39.0L11.7 16.6ZM21.0 18.5L21.0 9.5L28.6 12.7L41.0 12.7L41.0 15.3L28.6 15.3ZM21.0 28.5L21.0 19.5L28.6 22.7L41.0 22.7L41.0 25.3L28.6 25.3ZM21.0 38.5L21.0 29.5L28.6 32.7L34.0 32.7L34.0 35.3L28.6 35.3Z"],
  "plain-words": ["#ff8e72", "#0f2f46", "M9.0 19.5L9.0 10.5L16.6 13.7L39.0 13.7L39.0 16.3L16.6 16.3ZM19.5 20.0L28.5 20.0L25.3 27.6L25.3 40.0L22.7 40.0L22.7 27.6Z"],
  "compare-documents": ["#8fcfe8", "#0f2f46", "M12.5 8.0L21.5 8.0L18.3 15.6L18.3 39.0L15.7 39.0L15.7 15.6ZM35.5 40.0L26.5 40.0L29.7 32.4L29.7 9.0L32.3 9.0L32.3 32.4Z"],
  "readme-writer": ["#0b5c76", "#fff", "M7.5 9.0L16.5 9.0L13.3 16.6L13.3 39.0L10.7 39.0L10.7 16.6ZM20.0 16.5L20.0 7.5L27.6 10.7L38.0 10.7L38.0 13.3L27.6 13.3ZM31.5 20.0L40.5 20.0L37.3 27.6L37.3 39.0L34.7 39.0L34.7 27.6Z"],
  "email-writer": ["#f7b7a5", "#0f2f46", "M5.8 16.9L10.2 9.1L15.3 15.7L25.1 21.4L23.8 23.6L14.0 18.0ZM37.8 9.1L42.2 16.9L34.0 18.0L24.2 23.6L22.9 21.4L32.7 15.7ZM9.0 40.5L9.0 31.5L16.6 34.7L39.0 34.7L39.0 37.3L16.6 37.3Z"],
  "quote-finder": ["#8fcfe8", "#0f2f46", "M9.5 9.0L18.5 9.0L15.3 16.6L15.3 23.0L12.7 23.0L12.7 16.6ZM18.5 9.0L27.5 9.0L24.3 16.6L24.3 23.0L21.7 23.0L21.7 16.6ZM9.0 40.5L9.0 31.5L16.6 34.7L39.0 34.7L39.0 37.3L16.6 37.3Z"],
};

/** An icon for a skill of the user's, always the same for the same number:
    a few strokes of the chisel, in colours of the app. */
function carve(seed) {
  let a = seed >>> 0;
  const random = () => { // Mulberry32: small, and even enough for this.
    a = (a + 0x6d2b79f5) >>> 0;
    let t = Math.imul(a ^ (a >>> 15), a | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
  const pick = (list) => list[Math.floor(random() * list.length)];
  const [ground, ink] = pick([["#0b5c76", "#fff"], ["#ff8e72", "#0f2f46"], ["#0f2f46", "#c5e8e2"], ["#1e7f78", "#fff"], ["#f7b7a5", "#0f2f46"], ["#8fcfe8", "#0f2f46"]]);
  // One stroke: a wide head that runs into a thin line.
  const stroke = (x, y, angle, length) => [[0, -4.5], [7.6, -1.3], [length, -1.3], [length, 1.3], [7.6, 1.3], [0, 4.5]]
    .map(([u, v]) => [x + u * Math.cos(angle) - v * Math.sin(angle), y + u * Math.sin(angle) + v * Math.cos(angle)].map((n) => n.toFixed(1)).join(" "))
    .join("L");
  const turn = pick([0, 1, 2, 3]) * (Math.PI / 2);
  const about = (x, y, angle, length) => { // Turns the whole picture around its middle.
    const [u, v] = [x - 24, y - 24];
    return `M${stroke(24 + u * Math.cos(turn) - v * Math.sin(turn), 24 + u * Math.sin(turn) + v * Math.cos(turn), angle + turn, length)}Z`;
  };
  const long = () => 17 + random() * 14;
  const slant = pick([-1, 1]) * (Math.PI / 4);
  const shape = pick([
    () => [13, 24, 35].map((y) => about(9, y, 0, long())), // Lines of writing.
    () => [14, 24, 34].map((x) => about(x, 9, Math.PI / 2, long())),
    () => [about(9, 13, 0, 30), about(pick([14, 24, 34]), 19, Math.PI / 2, 20), about(pick([14, 34]), 19, Math.PI / 2, 20)],
    () => [about(24 - 11, 24 - 11 * Math.sign(slant), slant, 31), about(9, slant > 0 ? 37 : 11, 0, 18), about(39, slant > 0 ? 11 : 37, Math.PI, 14)],
    () => [0, 1, 2, 3].slice(0, pick([3, 4])).map((n) => about(24 + 5 * Math.cos(n * Math.PI / 2 + slant), 24 + 5 * Math.sin(n * Math.PI / 2 + slant), n * Math.PI / 2 + slant, 13)), // A star.
  ])().join("");
  return [ground, ink, shape];
}
/** For a skill that came without a number for its icon. */
const seedOf = (id) => [...id].reduce((h, c) => Math.imul(h ^ c.codePointAt(0), 16777619), 2166136261) >>> 0;

function seal(id, seed = skill(id)?.icon ?? seedOf(id)) {
  const [ground, ink, shape] = seals[id] ?? carve(seed);
  const make = (tag, attributes) => {
    const n = document.createElementNS("http://www.w3.org/2000/svg", tag);
    for (const [k, v] of Object.entries(attributes)) n.setAttribute(k, v);
    return n;
  };
  const svg = make("svg", { viewBox: "0 0 48 48", class: "seal", "aria-hidden": "true" });
  svg.append(make("rect", { width: 48, height: 48, rx: 16.5, fill: ground }), make("path", { d: shape, fill: ink }));
  return svg;
}

const skill = (id) => skills.find((s) => s.id === id);
const chosen = () => (forNext || !thread ? later : on);

async function loadSkills() {
  skills = await invoke("list_skills");
  on = on.filter(skill);
  later = later.filter(skill);
  drawSkills();
  drawChips();
}

/* The page */

function openSkills(from) {
  if (from === "thread") forNext = false;
  if (from === "home" || !thread) forNext = true;
  calm();
  drawSkills();
  show("skills");
}

function toggleSkill(id) {
  const list = chosen();
  const at = list.indexOf(id);
  if (at < 0) list.push(id), untried.add(id);
  else list.splice(at, 1), untried.delete(id);
  drawSkills();
  drawChips();
  return at < 0;
}

/** What a skill may touch. What it may not is struck out. */
function touches({ access }) {
  const box = el("ul", "touches");
  const files = !access.change && [access.rename && "Rename files", access.create && "Make new files"].filter(Boolean);
  for (const [name, can] of [["Read files", true], ...(files?.length ? files.map((f) => [f, true]) : [["Change files", access.change]]), ["Commands", access.commands], [access.commands ? "Internet, only for installs you allow" : "Internet", access.commands]]) {
    const n = el("li");
    n.append(el(can ? "b" : "s", "", name));
    if (!can) n.append(el("span", "unseen", " not possible"));
    box.append(n);
  }
  return box;
}

function skillCard(s) {
  const card = el("article", "card");
  const top = el("div", "row");
  const has = chosen().includes(s.id);
  const b = button(has ? "✓ On" : "+ Add", has ? "tint" : "", () => {
    toggleSkill(s.id);
    document.querySelector(`[data-skill="${s.id}"]`)?.focus();
  });
  b.dataset.skill = s.id;
  b.setAttribute("aria-pressed", has);
  b.setAttribute("aria-label", `${has ? "On, tap to turn off" : "Add"}: ${s.title}`);
  top.append(seal(s.id), el("span", "gap"));
  const own = el("div", "row own");
  if (s.own) {
    const r = button("Remove", "plain", async () => {
      try {
        await invoke("remove_skill", { id: s.id });
        await loadSkills();
      } catch (e) {
        problem(e);
      }
    });
    r.setAttribute("aria-label", `Remove ${s.title} from Kothar`);
    const change = button("Edit", "plain", () => writeSkill({ id: s.id, name: s.title, about: s.about, text: s.text, icon: s.icon ?? seedOf(s.id), access: s.access.commands ? "read change commands" : s.access.change ? "read change" : "read" }));
    change.setAttribute("aria-label", `Edit ${s.title}`);
    own.append(change, r);
  }
  top.append(b);
  card.append(top, el("h2", "", s.title), el("p", "", s.about));
  if (s.own) card.append(el("p", "muted", s.mine ? "Made by you." : "Added by you. Nobody reviewed it."));
  card.append(touches(s));
  if (s.own) card.append(own);
  return card;
}

function drawSkills() {
  const next = forNext || !thread;
  const what = el("strong", "", next ? "your next thread" : $("title").textContent);
  $("skills-for").replaceChildren("One tap adds a skill to ", what, ". Another tap takes it out.");
  const groups = ["All", "Documents", "Writing", "Research", "Code"];
  if (skills.some((s) => s.own)) groups.push("My Skills");
  else if (group === "My Skills") group = "All";
  $("groups").replaceChildren(...groups.map((g) => {
    const b = button(g, g === group ? "" : "soft", () => {
      group = g;
      drawSkills();
      [...$("groups").children].find((n) => n.textContent === g).focus();
    });
    b.setAttribute("aria-pressed", g === group);
    return b;
  }));
  const words = $("skill-search").value.toLowerCase().split(/\s+/).filter(Boolean);
  const some = skills.filter((s) => {
    const text = `${s.title} ${s.about} ${s.group}`.toLowerCase();
    return (group === "All" || (group === "My Skills" ? s.own : s.group === group)) && words.every((w) => text.includes(w));
  });
  $("gallery").replaceChildren(...some.map(skillCard));
  $("no-skill").hidden = some.length > 0;
  const n = chosen().length;
  $("skills-done").hidden = !n;
  $("skills-done").textContent = next ? "Start a thread" : "Back to the thread";
}

/* The ones that are on, at the message box and on the start page */

function turnOff(id, list) {
  untried.delete(id);
  list.splice(list.indexOf(id), 1);
  drawChips();
  drawSkills();
  skillIdeas();
}

function chip(id, list) {
  const s = skill(id);
  const b = button("", "chip", () => turnOff(id, list));
  b.append(seal(id), s.title, el("span", "", "×"));
  b.setAttribute("aria-label", `Turn off ${s.title}`);
  return b;
}

function drawChips() {
  const add = (from) => button("+ Skill", "chip", () => openSkills(from));
  $("chips").replaceChildren(...on.filter(skill).map((id) => chip(id, on)), add("thread"));
  $("home-skills").replaceChildren(...later.filter(skill).map((id) => chip(id, later)), add("home"));
  $("home-skills-what").textContent = later.length ? "Your next thread starts with:" : "Give your next thread a skill:";
  drawContext();
}

/** Something to say for each skill that is on, until the user writes. */
function skillIdeas() {
  const has = new Set([...($("ideas")?.children ?? [])].map((b) => b.dataset.skill));
  for (const b of [...($("ideas")?.querySelectorAll("[data-skill]") ?? [])]) if (!on.includes(b.dataset.skill)) b.remove();
  for (const s of on.map(skill)) {
    if (s?.try && untried.has(s.id) && !has.has(s.id)) idea(s.try, s.id);
  }
  if ($("ideas") && !$("ideas").children.length) $("ideas").remove();
}

/* Writing one */

let draft = {}; // The parts of the form that are not in a field: { id, icon }.
const newIcon = () => crypto.getRandomValues(new Uint32Array(1))[0];

function drawIcon() {
  $("write-seal").replaceChildren(seal(null, draft.icon));
}
function fillIn(d) {
  $("write-name").value = d.name ?? "";
  $("write-about").value = d.about ?? "";
  $("write-text").value = d.text ?? "";
  $("write-access").value = d.access || "read change";
}
function writeSkill(d = {}) {
  draft = { id: d.id ?? null, icon: d.icon || newIcon() };
  fillIn(d);
  $("write-title").textContent = d.id ? "Edit your skill" : "Create a skill";
  $("write-problem").textContent = "";
  drawIcon();
  if (!$("write-dialog").open) $("write-dialog").showModal();
  $("write-name").focus();
}
/** The text of a Markdown file, to look at and change before it is saved. */
async function skillFile(path) {
  if (!$("write-dialog").open) writeSkill();
  try {
    const d = await invoke("read_skill_file", { path });
    // What the user has typed already stays.
    fillIn({ ...d, name: $("write-name").value.trim() || d.name, about: $("write-about").value.trim() || d.about });
    if (d.icon && !draft.id) draft.icon = d.icon;
    drawIcon();
    $("write-problem").textContent = "";
  } catch (e) {
    $("write-problem").textContent = String(e);
  }
}
async function saveSkill() {
  try {
    const { id, icon } = draft;
    const saved = await invoke("save_skill", { draft: { id, icon, name: $("write-name").value, about: $("write-about").value, text: $("write-text").value, access: $("write-access").value } });
    $("write-dialog").close();
    group = "My Skills";
    $("skill-search").value = "";
    await loadSkills();
    document.querySelector(`[data-skill="${saved}"]`)?.focus();
  } catch (e) {
    $("write-problem").textContent = String(e);
  }
}

/* Adding one that is not in the gallery */

async function lookAt(from) {
  const say = (node) => $("skill-found").replaceChildren(node);
  $("skill-look").disabled = true;
  say(el("p", "muted", "Reading the skill…"));
  try {
    const { skill: s, others, doubt } = await invoke("look_at_skill", { from });
    const box = el("div", "found");
    box.append(el("h3", "", s.title), el("p", "", s.about), touches(s));
    const extra = others ? `${others === 1 ? "1 other file comes" : `${others} other files come`} with it. ` : "";
    box.append(el("p", "muted", `${extra}Kothar uses only the instructions. If the skill needs programs of its own, those are left out.`));
    if (doubt) box.append(el("p", "wrong", `Careful: this skill has a line that could turn the model against you: "${doubt}". Add it only if you know who wrote it.`));
    const text = el("pre", "", s.text);
    text.tabIndex = 0;
    text.setAttribute("aria-label", "What it tells the model");
    const add = button("Add this skill", "", async () => {
      add.disabled = true;
      try {
        const id = await invoke("add_skill");
        await loadSkills();
        if (!chosen().includes(id)) toggleSkill(id);
        $("skill-dialog").close();
      } catch (e) {
        say(el("p", "wrong", String(e)));
      }
    });
    box.append(el("p", "muted", "This is what it tells the model:"), text, add);
    say(box);
    add.focus();
  } catch (e) {
    say(el("p", "wrong", String(e)));
  }
  $("skill-look").disabled = false;
}

function startSkills() {
  $("to-skills").onclick = () => openSkills(!$("home").hidden ? "home" : !$("desk").hidden ? "thread" : null);
  $("skill-search").oninput = drawSkills;
  $("skills-done").onclick = () => (forNext || !thread ? show("home") : show("thread"));
  $("skill-new").onclick = () => writeSkill();
  $("write-shuffle").onclick = () => { draft.icon = newIcon(); drawIcon(); };
  $("write-close").onclick = () => $("write-dialog").close();
  $("write-form").onsubmit = (ev) => { ev.preventDefault(); saveSkill(); };
  $("write-file").onclick = async () => {
    const path = await open({ title: "Markdown file", filters: [{ name: "Markdown", extensions: ["md", "markdown", "txt"] }] });
    if (path) skillFile(path);
  };
  $("skill-own").onclick = () => {
    $("skill-from").value = "";
    $("skill-found").replaceChildren();
    $("skill-dialog").showModal();
  };
  $("skill-form").onsubmit = (ev) => { ev.preventDefault(); lookAt($("skill-from").value); };
  $("skill-close").onclick = () => $("skill-dialog").close();
  $("skill-folder").onclick = async () => {
    const dir = await open({ directory: true, title: "Folder of the skill" });
    if (!dir) return;
    $("skill-from").value = dir;
    lookAt(dir);
  };
  loadSkills().catch(problem);
}
