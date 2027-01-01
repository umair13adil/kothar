/* The files that chats made, the kinds of file that Kothar opens, and the way
   to ask for more kinds. Loaded before main.js, whose helpers it uses. */

// Scripts and programs would run, so the Rust side only shows those in their folder.
const openable = /\.(pdf|docx|xlsx|csv|tsv|txt|md|html|svg|json|png|jpe?g|gif|webp)$/i;
const finder = () => (setup?.computer.kind.startsWith("Mac") ? "Show in Finder" : "Show in folder");
const folderOf = (path) => path.slice(0, path.length - leaf(path).length - 1);

function madeButtons(path) {
  const go = (text, cls, show) => {
    const b = button(text, cls, () => invoke("open_made", { path, show }).catch(problem));
    b.setAttribute("aria-label", `${text}: ${leaf(path)}`);
    return b;
  };
  return [...(openable.test(path) ? [go("Open", "tint", false)] : []), go(finder(), "plain", true)];
}

/** In the chat, right after the files were made. */
function madeCard(files) {
  const card = add(el("section", "card made"));
  card.append(el("h2", "", files.length === 1 ? "Your file is ready" : `${files.length} files are ready`));
  for (const path of files) {
    const row = el("div", "made-row");
    const text = el("div");
    text.append(el("b", "", leaf(path)), el("span", "", folderOf(path)));
    row.append(text, ...madeButtons(path));
    card.append(row);
  }
  down();
}

async function refreshMade() {
  const id = opened;
  if (!thread || !id) return;
  const made = await invoke("made", { id }).catch(() => null);
  if (!made || opened !== id || !thread) return;
  thread.made = made;
  drawMade();
}

/** In the panel next to the chat. */
function drawMade() {
  const made = thread?.made ?? [];
  $("made-what").hidden = $("made").hidden = !made.length;
  $("made").replaceChildren(...made.map((m) => {
    const row = el("li", "reach");
    const text = el("div");
    text.append(el("b", "", leaf(m.path)), el("span", "", m.size === null ? "Not there any more" : folderOf(m.path)));
    row.append(text);
    if (m.size !== null) {
      const buttons = el("div", "row");
      buttons.append(...madeButtons(m.path));
      text.append(buttons);
    }
    return row;
  }));
}

/** The page with the files of all chats. */
async function drawFiles() {
  let all;
  try {
    all = await invoke("made", { id: null });
  } catch (e) {
    return problem(e);
  }
  const rows = all.map((m) => {
    const row = el("div", "saved");
    const text = el("div", "folder");
    text.append(el("b", "", leaf(m.path)), el("span", "", m.size === null ? `${folderOf(m.path)}. Not there any more` : `${folderOf(m.path)}, ${when(m.changed)}`));
    const from = button("Go to its chat", "plain", () => openSaved(m.id));
    from.title = m.title;
    from.setAttribute("aria-label", `Go to the chat "${m.title}" that made ${leaf(m.path)}`);
    row.append(text, ...(m.size === null ? [] : madeButtons(m.path)), from);
    return row;
  });
  $("made-all").replaceChildren(...(rows.length ? rows : [el("p", "muted", "Nothing yet. Ask for a file in a chat with a project folder, such as \"Create a PDF with the main points\".")]));
}

/* Kinds of file */

const can = { write: "Opens and changes", make: "Opens, and makes new ones", read: "Opens", no: "Not yet" };
let formats = null;

async function showFormats() {
  try {
    formats ??= await invoke("formats");
  } catch (e) {
    return problem(e);
  }
  drawFormats();
  $("formats-search").value = "";
  drawFormats();
  $("formats-dialog").showModal();
}

function drawFormats() {
  const want = $("formats-search").value.trim().toLowerCase().replace(/^\./, "");
  const fits = formats.filter((f) => !want || f.name.toLowerCase().includes(want) || f.endings.split(" ").some((e) => e.startsWith(want)));
  const out = [];
  for (const group of new Set(fits.map((f) => f.group))) {
    out.push(el("h3", "", group));
    for (const f of fits.filter((x) => x.group === group)) {
      const row = el("div", "format");
      const text = el("div");
      text.append(el("b", "", f.name), el("span", "", f.endings.split(" ").map((e) => `.${e}`).join(" ")));
      row.append(text);
      if (f.can === "no") {
        const b = button("Ask for it", "tint", () => {
          $("formats-dialog").close();
          const ending = f.endings.split(" ").find((e) => e === want) ?? f.endings.split(" ")[0];
          askSupport([{ ending, name: f.name, needs: f.needs }]);
        });
        b.setAttribute("aria-label", `Ask for ${f.name}`);
        row.append(b);
      } else row.append(el("span", "using", can[f.can]));
      out.push(row);
    }
  }
  $("formats-list").replaceChildren(...(out.length ? out : [el("p", "muted", "Not in the list. If it is plain text, Kothar opens it anyway: just drop it on a chat.")]));
}

/** For the kinds of file that Kothar can't open, one after the other. */
function askSupport(unknown) {
  const [u, ...rest] = unknown;
  if (!u) return;
  const what = u.ending ? `.${u.ending} files` : "this kind of file";
  $("support-title").textContent = `Kothar can't open ${what} yet`;
  $("support-what").textContent = `${u.name ? `${u.name}: it` : "It"} would need ${u.needs}.`;
  $("support-send").onclick = async () => {
    try {
      await invoke("ask_for_format", { ending: u.ending });
      $("support-dialog").close();
    } catch (e) {
      $("support-dialog").close();
      problem(e);
    }
  };
  $("support-dialog").onclose = () => askSupport(rest);
  $("support-dialog").showModal();
}

function startFiles() {
  $("to-files").onclick = () => show("files");
  $("privacy").onclick = () => invoke("privacy").catch(problem);
  $("report").onclick = () => invoke("report_answer").catch(problem);
  $("formats-open").onclick = $("formats-open-2").onclick = showFormats;
  $("formats-close").onclick = () => $("formats-dialog").close();
  $("formats-search").oninput = drawFormats;
  $("support-close").onclick = () => $("support-dialog").close();
}
