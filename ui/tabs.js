// Only the active tab renders. Keep draft text in memory; never write it to the session file.
const tabs = [];
let activeTab = null,
  quitting = false,
  sessionReady = false;
const pathKey = (p) => p.replaceAll("/", "\\").toLowerCase();
const tabFor = (p) => tabs.find((t) => pathKey(t.path) === pathKey(p));
const supported = (p) => typeof p === "string" && /\.(epub|pdf|md|markdown)$/i.test(p);
function addTab(path) {
  let t = tabFor(path);
  if (!t) {
    t = { path };
    tabs.push(t);
  }
  return t;
}
function renderTabs() {
  $("tabs").hidden = !tabs.length;
  $("shelfTab").classList.toggle("active", !activeTab);
  const list = $("tabList");
  const left = list.scrollLeft;
  list.replaceChildren();
  for (const tab of tabs) {
    const entry = node("tabEntry", list);
    entry.classList.toggle("current", activeTab === tab);
    const b = node("tabName", entry, "button");
    b.role = "tab";
    b.setAttribute("aria-selected", String(activeTab === tab));
    b.title = tab.path + "\n横拖排序 · 拖出标签栏新建窗口 · 右键查看更多";
    b.onpointerdown = (e) => beginTabDrag(e, tab, entry);
    entry.oncontextmenu = (e) => tabMenu(e, tab);
    b.innerHTML = icon(
      { md: "file-pen-line", pdf: "file-text", epub: "book-open" }[kind(tab.path)],
    );
    node("", b, "span").textContent = (tab.dirty ? "● " : "") + filename(tab.path);
    b.onclick = () => {
      if (activeTab !== tab) openDoc(tab.path);
    };
    const x = node("closeTab", entry, "button");
    x.title = "关闭 " + filename(tab.path);
    x.setAttribute("aria-label", x.title);
    x.innerHTML = icon("x");
    x.onclick = () => closeTab(tab);
    entry.onauxclick = (e) => {
      if (e.button === 1) closeTab(tab);
    };
    tab.element = entry;
  }
  list.scrollLeft = left;
  activeTab?.element?.scrollIntoView({ block: "nearest", inline: "nearest" });
}
function sessionData(active = activeTab) {
  return prefs.restoreTabs
    ? { paths: tabs.map((t) => t.path), active: active?.path ?? null }
    : { paths: [], active: null };
}
function saveSession(active = activeTab) {
  if (!sessionReady || quitting) return;
  return ask("session", { data: sessionData(active) });
}
function stateOfDoc() {
  const { index, ratio, zoom, progress } = doc;
  const state = { index, ratio, zoom, progress };
  if (is("pdf"))
    Object.assign(state, { continuous: prefs.continuous, dual: prefs.dual, pan: doc.pan ?? 0.5 });
  if (is("md")) Object.assign(state, { caret: editor.selectionStart, end: editor.selectionEnd });
  return state;
}
function stash() {
  if (!activeTab) return;
  activeTab.state = stateOfDoc();
  activeTab.dirty = !!doc.dirty;
  if (activeTab.dirty) {
    activeTab.draft = editor.value;
    activeTab.resume = doc.token;
  } else {
    delete activeTab.draft;
    delete activeTab.resume;
  }
}
function canSwitch() {
  return (
    !transferring &&
    !cancelMarkDrag &&
    !cancelTabDrag &&
    !busy &&
    !saving &&
    !markSaving &&
    !closing &&
    !document.querySelector("dialog[open]")
  );
}
async function openDoc(path, internal = false) {
  if (!canSwitch() || (quitting && !internal)) return false;
  busy = true;
  const tab = tabFor(path);
  if (tab) path = tab.path;
  try {
    stash();
    const writing = remember();
    editor.readOnly = true;
    await writing;
    const keep = !!doc?.dirty && tab !== activeTab;
    if (tab === activeTab && tab?.dirty) return true;
    const meta = await ask("open", { path, keep, resume: tab?.resume, baseline: tab?.baseline });
    activeTab = tab || addTab(path);
    const old = activeTab.state || shelf[path] || {};
    if (meta.type === "md") meta.text = meta.text.replace(/\r\n?/g, "\n");
    if (meta.type === "pdf") {
      for (const key of ["dual", "continuous"])
        if (typeof old[key] === "boolean") prefs[key] = old[key];
    }
    doc = {
      ...meta,
      path,
      title: meta.title || stem(path),
      index: clamp(old.index || 0, 0, (meta.count || 1) - 1),
      zoom: old.zoom || 100,
      ratio: old.ratio || 0,
      progress: old.progress || 0,
      pan: old.pan ?? 0.5,
      dirty: !!activeTab.dirty,
    };
    shelfEpoch++;
    observer?.disconnect();
    resetPages();
    clearTimeout(previewTimer);
    chapterSeq++;
    pdf.replaceChildren();
    epub.replaceChildren();
    previewBox.replaceChildren();
    editor.scrollTop = previewBox.scrollTop = 0;
    $("home").hidden = $("search").hidden = true;
    $("reader").hidden = false;
    $("toc").hidden = true;
    for (const k of ["pdf", "md", "epub"]) $(k).hidden = !is(k);
    editor.value = activeTab.draft ?? meta.text ?? "";
    delete activeTab.draft;
    delete activeTab.baseline;
    delete activeTab.resume;
    renderTabs();
    if (is("pdf")) await initStudy(doc);
    typography();
    await refresh();
    // WebView2 can normalize selection when the textarea becomes editable.
    if (is("md")) {
      editor.readOnly = false;
      editor.setSelectionRange(old.caret ?? 0, old.end ?? old.caret ?? 0);
    }
    await Promise.all([remember(), saveSession()]);
    return true;
  } finally {
    editor.readOnly = false;
    busy = false;
  }
}
async function showHome(internal = false) {
  if (!canSwitch() || !doc || (quitting && !internal)) return;
  busy = true;
  try {
    stash();
    const writing = remember();
    editor.readOnly = true;
    await writing;
    await ask("release", { keep: !!activeTab.dirty });
    activeTab = doc = null;
    resetPages();
    clearTimeout(previewTimer);
    chapterSeq++;
    for (const id of ["pdf", "chapter", "preview", "toc"]) $(id).replaceChildren();
    editor.value = "";
    renderTabs();
    renderShelf();
    await saveSession();
  } finally {
    editor.readOnly = false;
    busy = false;
  }
}
async function guard() {
  if (!doc?.dirty) return true;
  const box = $("confirm");
  box.querySelector("p").textContent = filename(doc.path);
  box.returnValue = "cancel";
  box.showModal();
  await new Promise((ok) => (box.onclose = ok));
  return box.returnValue === "discard" || (box.returnValue === "save" && (await save()));
}
async function closeTab(tab) {
  if (!tab || !canSwitch() || quitting) return;
  const prior = activeTab;
  if (tab.dirty && tab !== activeTab && !(await openDoc(tab.path))) return;
  if (tab === activeTab) {
    if (!(await guard())) return;
    const i = tabs.indexOf(tab);
    const next = prior !== tab ? prior : tabs[i + 1] || tabs[i - 1];
    doc.dirty = false;
    await showHome();
    tabs.splice(i, 1);
    renderTabs();
    await saveSession();
    if (next) await openDoc(next.path);
  } else {
    tabs.splice(tabs.indexOf(tab), 1);
    renderTabs();
    await saveSession();
  }
}
async function leave(quit) {
  if (!quit) return showHome();
  if (quitting || closing || $("confirm").open) return;
  if ($("about").open) $("about").close();
  if ($("annotation").open) {
    $("noteBody").focus();
    return;
  }
  if (transferring || busy || saving || markSaving) {
    toast("正在处理文档，请稍候再关闭");
    return;
  }
  quitting = true;
  const original = activeTab;
  try {
    for (const tab of tabs.filter((t) => t.dirty)) {
      if (activeTab !== tab && !(await openDoc(tab.path, true))) return;
      if (!(await guard())) return;
    }
    closing = true;
    clearTimeout(saveTimer);
    clearTimeout(progressTimer);
    post("hide");
    await Promise.all([
      remember(),
      writePreferences(),
      ask("session", { data: sessionData(original) }),
    ]);
    post("quit");
  } catch (e) {
    if (closing) post("restore", prefs);
    closing = false;
    toast("保存阅读状态失败，" + e.message);
  } finally {
    quitting = false;
  }
}
async function openFiles(paths) {
  const valid = [...new Set(paths.filter(supported))];
  if (!valid.length) return;
  for (const p of valid) addTab(p);
  renderTabs();
  try {
    await openDoc(valid[0]);
  } finally {
    await Promise.all(
      valid
        .slice(1)
        .filter((p) => !shelf[p])
        .map((p) => record(p, {})),
    );
    await saveSession();
  }
}
async function restoreSession(r) {
  if (r.transfer) {
    // Only acknowledge after the new reader and any draft have loaded.
    const incoming = r.transfer;
    const tab = Object.assign(addTab(incoming.path), incoming);
    try {
      if (!(await openDoc(tab.path))) throw Error("文档加载失败");
      sessionReady = true;
      post("accepted", { ok: true });
      await saveSession();
    } catch (error) {
      if (!sessionReady) post("accepted", { ok: false, error: error.message });
      else toast(error.message);
    }
    return;
  }
  if (prefs.restoreTabs && Array.isArray(r.session?.paths)) {
    for (const path of r.session.paths.filter(supported)) addTab(path);
  }
  renderTabs();
  sessionReady = true;
  try {
    if (r.files?.length) await openFiles(r.files);
    else if (r.session?.active && tabs.some((t) => t.path === r.session.active))
      await openDoc(r.session.active);
  } catch (e) {
    toast("暂时无法打开文档，标签已保留。" + e.message);
  }
}
async function pick() {
  if (!canSwitch()) return;
  const files = await ask("pick");
  if (files?.length) await openFiles(files);
}
$("shelfTab").onclick = () => showHome();
$("newTab").onclick = pick;
$("tabList").onwheel = (e) => {
  if (e.deltaY && !e.deltaX) {
    e.preventDefault();
    $("tabList").scrollLeft += e.deltaY;
  }
};
function imageMarkdown(path, md) {
  const pieces = (p) => p.replaceAll("\\", "/").split("/");
  const source = pieces(path),
    base = pieces(md).slice(0, -1);
  const encode = (part) => encodeURIComponent(part).replaceAll("(", "%28").replaceAll(")", "%29");
  let same = 0;
  while (same < base.length && base[same].toLowerCase() === source[same]?.toLowerCase()) same++;
  const dest = same
    ? "../".repeat(base.length - same) + source.slice(same).map(encode).join("/")
    : "file:///" + source[0] + "/" + source.slice(1).map(encode).join("/");
  const label = stem(path).replace(/[\[\]\\]/g, "");
  return "![" + label + "](" + dest + ")";
}
async function insertPictures(paths) {
  if (!prefs.edit) {
    prefs.edit = true;
    persist();
    await refresh();
  }
  editor.focus({ preventScroll: true });
  const at = editor.selectionEnd;
  const code =
    (at && editor.value[at - 1] !== "\n" ? "\n\n" : "") +
    paths.map((p) => imageMarkdown(p, doc.path)).join("\n\n") +
    "\n\n";
  editor.setSelectionRange(at, at);
  if (!document.execCommand("insertText", false, code)) {
    editor.setRangeText(code, at, at, "end");
    editor.oninput();
  }
  toast("已插入 " + paths.length + " 张图片的引用，按 Ctrl+S 保存");
}

let transferring = false,
  cancelTabDrag = null;
function moveTab(tab, index) {
  const from = tabs.indexOf(tab);
  if (!canSwitch() || quitting || from < 0 || from === index || index < 0 || index >= tabs.length)
    return;
  tabs.splice(from, 1);
  tabs.splice(index, 0, tab);
  renderTabs();
  tab.element.scrollIntoView({ block: "nearest", inline: "nearest" });
  return saveSession();
}
async function detachTab(tab) {
  if (!canSwitch() || quitting || !tabs.includes(tab)) return;
  transferring = true;
  const current = tab === activeTab;
  const state = current ? stateOfDoc() : tab.state;
  const writing = current ? remember() : null;
  editor.readOnly = true;
  document.body.inert = true;
  try {
    await writing;
    const data = { path: tab.path, state, dirty: tab.dirty, changes: tab.changes };
    if (data.dirty) {
      data.draft = current ? editor.value : tab.draft;
      data.baseline = await ask("baseline", {
        token: current ? doc.token : tab.resume,
        path: tab.path,
      });
    }
    await ask("detach", { tab: data, prefs });
    if (!current && tab.resume) await ask("forget", { token: tab.resume });
    if (current) doc.dirty = false;
    tab.dirty = false;
  } catch (error) {
    toast(error.message);
    return;
  } finally {
    transferring = false;
    editor.readOnly = false;
    document.body.inert = false;
  }
  await closeTab(tab);
}
const menu = node("tabMenu", document.body);
menu.hidden = true;
function tabMenu(e, tab) {
  e.preventDefault();
  if (!canSwitch()) return;
  menu.replaceChildren();
  const index = tabs.indexOf(tab);
  for (const [name, title, disabled, action] of [
    ["arrow-left", "向左移动", index === 0, () => moveTab(tab, index - 1)],
    ["arrow-right", "向右移动", index === tabs.length - 1, () => moveTab(tab, index + 1)],
    ["external-link", "移至新窗口", false, () => detachTab(tab)],
    ["x", "关闭标签", false, () => closeTab(tab)],
  ]) {
    const b = node("", menu, "button");
    b.innerHTML = icon(name) + title;
    b.disabled = disabled;
    b.onclick = () => {
      menu.hidden = true;
      action();
    };
  }
  menu.hidden = false;
  menu.style.left = clamp(e.clientX, 4, innerWidth - menu.offsetWidth - 4) + "px";
  menu.style.top = clamp(e.clientY, 4, innerHeight - menu.offsetHeight - 4) + "px";
}
document.addEventListener(
  "pointerdown",
  (e) => {
    if (!menu.contains(e.target)) menu.hidden = true;
  },
  true,
);
window.addEventListener("blur", () => {
  menu.hidden = true;
  cancelTabDrag?.();
});
window.addEventListener(
  "keydown",
  (e) => {
    if (!menu.hidden) {
      menu.hidden = true;
      if (e.key === "Escape") e.stopImmediatePropagation();
    }
  },
  true,
);
function beginTabDrag(e, tab, entry) {
  if (e.button || !e.isPrimary || !canSwitch() || quitting || cancelTabDrag) return;
  const b = e.currentTarget,
    list = $("tabList"),
    strip = $("tabs").getBoundingClientRect();
  const range = list.getBoundingClientRect(),
    start = tabs.indexOf(tab);
  let ghost,
    raf,
    index = start,
    detach = false,
    x = e.clientX,
    y = e.clientY;
  b.setPointerCapture(e.pointerId);
  function update() {
    cancelAnimationFrame(raf);
    detach = y < strip.top - 22 || y > strip.bottom + 32 || x < 0 || x >= innerWidth;
    ghost.textContent = detach ? "↗  松开以新建窗口" : filename(tab.path);
    ghost.style.left = clamp(x - 60, 6, innerWidth - 190) + "px";
    ghost.style.top = clamp(y - 16, 5, innerHeight - 40) + "px";
    ghost.classList.toggle("outside", detach);
    if (!detach) {
      const old = list.scrollLeft;
      if (x < range.left + 20) list.scrollLeft -= 10;
      if (x > range.right - 20) list.scrollLeft += 10;
      if (old !== list.scrollLeft) raf = requestAnimationFrame(update);
    }
    index = 0;
    for (const item of tabs) {
      item.element.classList.remove("beforeDrop", "afterDrop");
      const r = item.element.getBoundingClientRect();
      if (item !== tab && x > r.left + r.width / 2) index++;
    }
    if (!detach && index !== start)
      tabs[index].element.classList.add(index < start ? "beforeDrop" : "afterDrop");
  }
  b.onpointermove = (ev) => {
    if (ev.pointerId !== e.pointerId) return;
    x = ev.clientX;
    y = ev.clientY;
    if (!ghost) {
      if (Math.hypot(x - e.clientX, y - e.clientY) < 6) return;
      ghost = node("tabGhost", document.body);
      entry.classList.add("dragging");
    }
    update();
  };
  function done() {
    cancelAnimationFrame(raf);
    cancelTabDrag =
      b.onpointerup =
      b.onpointermove =
      b.onpointercancel =
      b.onlostpointercapture =
        null;
    if (!ghost) return;
    if (b.hasPointerCapture(e.pointerId)) b.releasePointerCapture(e.pointerId);
    ghost.remove();
    for (const item of tabs) item.element.classList.remove("beforeDrop", "afterDrop", "dragging");
    // Pointer capture can synthesize a click even after dropping outside.
    const suppress = (ev) => {
      ev.preventDefault();
      ev.stopImmediatePropagation();
    };
    b.addEventListener("click", suppress, { once: true, capture: true });
    setTimeout(() => b.removeEventListener("click", suppress, true), 0);
  }
  cancelTabDrag = b.onpointercancel = b.onlostpointercapture = done;
  b.onpointerup = (ev) => {
    if (ghost) {
      x = ev.clientX;
      y = ev.clientY;
      update();
    }
    done();
    if (ghost) detach ? detachTab(tab) : moveTab(tab, index);
  };
}
