"use strict";
const $ = (id) => document.getElementById(id),
  all = (q) => [...document.querySelectorAll(q)],
  root = document.documentElement;
const icon = (name) =>
  `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${icons[name] || ""}</svg>`;
const escapeText = (s) =>
  String(s).replace(
    /[&<>"']/g,
    (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c],
  );
const filename = (path) => path.split(/[\\/]/).pop(),
  stem = (path) => filename(path).replace(/\.[^.]*$/, ""),
  kind = (p) => p.toLowerCase().match(/(pdf|epub)$/)?.[0] || "md";
const clamp = (x, a, b) => Math.max(a, Math.min(x, b)),
  wait = (ms) => new Promise((r) => setTimeout(r, ms)),
  frame = () => new Promise(requestAnimationFrame);
const button = (id, name, hint, text = "", on = false) =>
  `<button id="${id}" class="${on ? "active" : ""}" title="${hint}" aria-label="${hint}">${name ? icon(name) : ""}${text}</button>`;
const split = '<div class="divider"></div>',
  gap = '<div class="grow"></div>';
let seq = 0,
  waiting = new Map(),
  toastTimer;
function post(op, args = {}) {
  window.ipc.postMessage(JSON.stringify({ op, ...args }));
}
function ask(op, args = {}) {
  return new Promise((ok, fail) => {
    const id = ++seq;
    waiting.set(id, { ok, fail });
    post(op, { id, ...args });
  });
}
function toast(s) {
  clearTimeout(toastTimer);
  $("toast").textContent = s;
  $("toast").hidden = false;
  toastTimer = setTimeout(() => ($("toast").hidden = true), 3400);
}
window.onunhandledrejection = (e) => toast(e.reason?.message || String(e.reason));
window.receive = (m) => {
  if (m.id) {
    let p = waiting.get(m.id);
    waiting.delete(m.id);
    if (p) m.error ? p.fail(new Error(m.error)) : p.ok(m.data);
    return;
  }
  if (m.event === "shelf") {
    shelf[m.path] = m.data;
    return;
  }
  $("drop").hidden = m.event !== "drag";
  if (m.event === "close") leave(true);
  if (m.event === "drag")
    $("drop").textContent = is("md") ? "松开以插入图片或打开文档" : "松开以打开文档";
  if (m.event === "drop" || m.event === "launch") queueDrop(m.paths);
};
// Coalesce per-file native events and WebView batches.
const pendingDrops = new Set();
let dropTimer;
function queueDrop(paths) {
  for (const path of paths) pendingDrops.add(path);
  clearTimeout(dropTimer);
  dropTimer = setTimeout(async function flush() {
    if (!sessionReady || quitting || !canSwitch()) {
      dropTimer = setTimeout(flush, 120);
      return;
    }
    const batch = [...pendingDrops];
    pendingDrops.clear();
    const files = batch.filter(supported);
    const pictures = batch.filter(
      (p) => /^[a-z]:[\\/]/i.test(p) && /\.(png|jpe?g|webp|gif|bmp|svg)$/i.test(p),
    );
    if (!$("drawer").hidden) drawer();
    if (files.length) await openFiles(files);
    if (is("md") && pictures.length) await insertPictures(pictures);
    else if (!files.length && batch.length) toast("请拖入文档，或先打开 Markdown 再拖入图片");
  }, 40);
}
const defaults = {
  dark: true,
  autoUpdate: true,
  restoreTabs: true,
  uiFont: "",
  glass: true,
  frost: 55,
  tint: 65,
  saturation: 50,
  refraction: 52,
  wash: 82,
  font: "Microsoft YaHei UI",
  size: 19,
  lh: 1.85,
  ls: 0.5,
  cols: 2,
  dual: false,
  continuous: false,
  anim: true,
  pdfFont: "Microsoft YaHei UI",
  ocrLang: "zh",
  layout: "grid",
  invert: false,
  edit: true,
};
let prefs = { ...defaults },
  installed = false,
  fonts = [],
  doc = null,
  shelf = {},
  samples = [],
  section = "all",
  busy = false,
  saving = false,
  closing = false,
  saveTimer,
  progressTimer;
const is = (type) => doc?.type === type;
const motion = () => prefs.anim && !matchMedia("(prefers-reduced-motion: reduce)").matches;
function engine(st) {
  let live = st.state === "running" || st.state === "starting";
  root.style.setProperty("--wash", live && prefs.glass ? prefs.wash / 100 : 1);
}
async function look() {
  root.classList.toggle("light", !prefs.dark);
  $("theme").innerHTML = icon(prefs.dark ? "sun" : "moon");
  engine(await ask("look", prefs));
}
let persisted = {};
async function writePreferences() {
  const data = { ...prefs };
  const patch = Object.fromEntries(Object.entries(data).filter(([key, v]) => persisted[key] !== v));
  for (const key of Object.keys(persisted)) if (!(key in data)) patch[key] = null;
  await ask("preferences", { data, patch });
  persisted = data;
}
function persist() {
  clearTimeout(saveTimer);
  saveTimer = setTimeout(writePreferences, 180);
}
function interfaceFont() {
  if (prefs.uiFont) root.style.setProperty("--ui", JSON.stringify(prefs.uiFont));
  else root.style.removeProperty("--ui");
}
function typography() {
  const zoom = (doc?.zoom || 100) / 100;
  for (let [k, v] of Object.entries({
    size: prefs.size * zoom + "px",
    lh: prefs.lh,
    ls: prefs.ls + "px",
    font: '"' + prefs.font.replace(/["\\]/g, "") + '"',
    code: 15 * zoom + "px",
    mdsize: 17 * zoom + "px",
  }))
    root.style.setProperty("--" + k, v);
}
async function drawer() {
  const pane = $("drawer");
  if (!pane.hidden) {
    pane.hidden = $("shade").hidden = true;
    return;
  }
  pane.hidden = $("shade").hidden = false;
  const range = (k, name, min = 0, max = 100, step = 1) =>
    `<label><span>${name}</span><input data-opt="${k}" type="range" min="${min}" max="${max}" step="${step}" value="${prefs[k]}"><output>${prefs[k]}</output></label>`;
  const flag = (k, name) =>
    `<label><input type="checkbox" data-opt="${k}" ${prefs[k] ? "checked" : ""}>${name}</label>`;
  const appearance = `<h4>全局界面字体</h4><select data-opt="uiFont" id="uiFont" aria-label="全局界面字体" style="width:100%"></select><h4>外观与玻璃</h4><div class="row">${flag("dark", "深色模式")}${flag("glass", "rf-glass")}</div>
    ${range("frost", "磨砂") + range("tint", "染色") + range("saturation", "饱和度") + range("refraction", "折射") + range("wash", "底色浓度", 0, 100)}
    <p>降低底色浓度可看清玻璃效果。部分系统开启玻璃后，截图会隐藏窗口。</p>`;
  const type = `<h4>EPUB 排版</h4><select data-opt="font" id="font" style="width:100%"></select>
    ${range("size", "字号", 13, 38) + range("lh", "行高", 1.1, 2.6, 0.05) + range("ls", "字间距", 0, 5, 0.1) + range("cols", "每屏栏数", 1, 3)}`;
  pane.innerHTML = `<div class="row"><h3>阅读设置</h3>${gap}${button("reset", "rotate-ccw", "恢复默认偏好")}${button("dismiss", "x", "关闭设置")}</div>
    ${is("epub") ? type + appearance : appearance + type}
    <h4>启动</h4>${flag("restoreTabs", "恢复标签页和阅读位置")}${flag("autoUpdate", "自动检查更新")}
    <h4>交互与系统</h4>${flag("anim", "翻页与缩放动画")}${flag("invert", "PDF 深色纸张")}
    <label><input id="system" type="checkbox" ${installed ? "checked" : ""}>右键菜单与文件缩略图</label>
    <button id="defaults" class="primary">设置默认应用</button>
    <p>在 Windows 中为每种格式选择 GlassReader。关闭系统集成将注销此副本的关联。</p><button id="showAbout">关于与更新</button>`;
  $("showAbout").onclick = () => {
    drawer();
    $("about").showModal();
  };
  pane.scrollTop = 0;
  $("dismiss").onclick = drawer;
  $("defaults").onclick = async () => {
    await ask("defaults");
    toast("在 Windows 默认应用中选择文件类型");
  };
  $("reset").onclick = async () => {
    prefs = { ...defaults };
    interfaceFont();
    saveSession();
    persist();
    await look();
    typography();
    if (doc) refresh();
    else renderShelf();
    drawer();
    drawer();
  };
  $("system").onchange = async (e) => {
    const box = e.target;
    box.disabled = true;
    try {
      installed = await ask("shell", { on: box.checked });
      toast(installed ? "已注册资源管理器集成" : "已撤销资源管理器集成");
    } finally {
      box.checked = installed;
      box.disabled = false;
    }
  };
  for (const el of all("[data-opt]"))
    el.oninput = () => {
      const k = el.dataset.opt;
      prefs[k] = el.type === "checkbox" ? el.checked : el.type === "range" ? +el.value : el.value;
      if (el.type === "range") el.nextElementSibling.textContent = el.value;
      persist();
      if (["glass", "dark", "wash", "tint", "frost", "refraction", "saturation"].includes(k))
        look();
      if (["font", "size", "lh", "ls", "cols"].includes(k)) {
        typography();
        if (is("epub")) {
          toolbar();
          layoutText();
        }
      }
      if (k === "uiFont") interfaceFont();
      if (k === "restoreTabs") saveSession();
      if (k === "autoUpdate" && prefs.autoUpdate) checkAutomatically();
      if (k === "invert") $("pdf").classList.toggle("invert", prefs.invert);
    };
  if (!fonts.length) fonts = await ask("fonts");
  if (!$("uiFont")) return;
  $("uiFont").replaceChildren(
    new Option("系统默认（标题用黑体）", ""),
    ...[...new Set(["Microsoft YaHei UI", "SimHei", "SimSun", "KaiTi", ...fonts])].map(
      (f) => new Option(f, f),
    ),
  );
  $("uiFont").value = prefs.uiFont;
  $("font").replaceChildren(
    ...[...new Set([prefs.font, "Microsoft YaHei UI", "SimSun", "KaiTi", "Georgia", ...fonts])].map(
      (f) => new Option(f, f),
    ),
  );
}
function record(path, item) {
  shelf[path] = item;
  return ask("shelf", { path, data: item });
}
function remember() {
  clearTimeout(progressTimer);
  if (!doc) return;
  const { path, title } = doc;
  const state = stateOfDoc();
  if (activeTab) activeTab.state = state;
  return record(path, {
    ...shelf[path],
    title,
    ...state,
    time: Date.now(),
  });
}
function delayed() {
  clearTimeout(progressTimer);
  progressTimer = setTimeout(remember, 450);
}
const sections = [
  ["all", "全部书籍", "library"],
  ["recent", "最近阅读", "history"],
  ["fav", "我的收藏", "star"],
  ["pdf", "PDF", "file-text"],
  ["epub", "EPUB", "book-open"],
  ["md", "Markdown", "file-pen-line"],
];
const covers = new Map();
function items(key) {
  return Object.keys(shelf)
    .filter(
      (p) =>
        shelf[p] &&
        (key === "all" ||
          (key === "recent" ? shelf[p].time : key === "fav" ? shelf[p].fav : kind(p) === key)),
    )
    .sort((a, b) => (shelf[b].time || 0) - (shelf[a].time || 0));
}
function title(p) {
  return shelf[p]?.title || stem(p);
}
function progress(p) {
  return shelf[p]?.time ? `已读 ${shelf[p].progress || 0}%` : "未读";
}
let shelfEpoch = 0,
  observer;
function renderShelf() {
  const epoch = ++shelfEpoch,
    q = $("query").value.toLowerCase().trim();
  $("home").hidden = false;
  $("reader").hidden = true;
  $("search").hidden = false;
  $("breadcrumbs").replaceChildren();
  post("title", { text: "GlassReader" });
  for (const [area, group] of [
    ["sections", sections.slice(0, 3)],
    ["formats", sections.slice(3)],
  ]) {
    $(area).innerHTML = group
      .map(
        ([key, label, i]) =>
          `<button data-section="${key}" class="${key === section ? "active" : ""}">${icon(i)}${label}<span>${items(key).length}</span></button>`,
      )
      .join("");
  }
  for (const b of all("[data-section]"))
    b.onclick = () => {
      section = b.dataset.section;
      $("query").value = "";
      $("shelf").scrollTop = 0;
      renderShelf();
    };
  const list = items(section).filter((p) => (title(p) + filename(p)).toLowerCase().includes(q));
  let p = list[0],
    recent = shelf[p]?.time;
  $("hero").hidden = !!q || section !== "all";
  if (!p && !$("hero").hidden) {
    $("hero").innerHTML =
      '<div class="eyebrow row">' +
      icon("library") +
      ' 我的书架</div><h1>开始阅读</h1><p>拖入 PDF、EPUB 或 Markdown 文件</p><button id="startReading">打开文件 ' +
      icon("arrow-right") +
      "</button>";
    $("startReading").onclick = pick;
  }
  if (p) {
    $("hero").innerHTML =
      `<div class="eyebrow row">${icon(recent ? "history" : "book-open")}${recent ? "继续阅读" : "书架推荐"}</div>
        <h1>${escapeText(title(p))}</h1><p>${kind(p).toUpperCase()}　·　${recent ? progress(p) : "尚未阅读"}</p>
        <button id="resume">${recent ? "继续阅读" : "开始阅读"}${icon("arrow-right")}</button>`;
    $("resume").onclick = () => openDoc(p);
  }
  $("section").textContent = q ? "搜索结果" : sections.find((r) => r[0] === section)[1];
  $("total").textContent = list.length + " 本";
  $("cards").className = prefs.layout;
  for (let k of ["grid", "list"]) $(k).classList.toggle("active", prefs.layout === k);
  $("cards").innerHTML =
    list
      .map((p) => {
        let t = kind(p);
        return `<div class="item" tabindex="0" role="button" title="${escapeText(p)}"><div class="cover ${t}">${t === "md" ? $("mdicon").innerHTML : icon("book-open")}</div>
        <div class="title">${escapeText(title(p))}</div><div class="meta"><span class="tag ${t}">${t.toUpperCase()}</span>${progress(p)}</div>
        <button class="star ${shelf[p].fav ? "on" : ""}" title="收藏或取消收藏">${icon("star")}</button><button class="remove" title="从书架移除，保留文件">${icon("trash-2")}</button></div>`;
      })
      .join("") + `<button class="add" id="add">${icon("plus")}打开文件</button>`;
  $("add").onclick = pick;
  const cards = all(".item");
  cards.forEach((el, i) => {
    const p = list[i];
    el.onclick = (e) => {
      const b = e.target.closest("button");
      if (b) {
        record(p, b.classList.contains("star") ? { ...shelf[p], fav: !shelf[p].fav } : null);
        renderShelf();
      } else openDoc(p);
    };
    el.onkeydown = (e) => {
      if (e.key === "Enter" && e.target === el) openDoc(p);
    };
  });
  observer?.disconnect();
  observer = new IntersectionObserver(
    (entries) =>
      entries.forEach(async (entry) => {
        if (!entry.isIntersecting || epoch !== shelfEpoch) return;
        const el = entry.target,
          p = list[cards.indexOf(el)];
        observer.unobserve(el);
        if (kind(p) === "md") return;
        if (!covers.has(p)) {
          if (covers.size >= 48) covers.delete(covers.keys().next().value);
          covers.set(
            p,
            ask("cover", { path: p }).catch(() => null),
          );
        }
        let src = await covers.get(p);
        if (src && epoch === shelfEpoch) {
          let image = new Image();
          image.src = src;
          el.firstElementChild.replaceChildren(image);
        }
      }),
    { root: $("shelf") },
  );
  cards.forEach((c) => observer.observe(c));
  $("info").textContent = "拖入 PDF、EPUB 或 Markdown 文件即可阅读";
}
async function refresh() {
  toolbar();
  if (is("pdf")) await pdfPages();
  if (is("epub")) await chapter(doc.index, doc.ratio);
  if (is("md")) {
    const current = doc;
    const desired = doc.ratio;
    $("editor").hidden = !prefs.edit;
    preview();
    await frame();
    if (doc !== current) return;
    doc.ratio = desired;
    for (let el of [$("preview"), $("editor")])
      el.scrollTop = desired * (el.scrollHeight - el.clientHeight);
    mdStatus();
  }
}
const epub = $("chapter"),
  pdf = $("pdf"),
  editor = $("editor"),
  previewBox = $("preview");
function label() {
  if (activeTab && activeTab.dirty !== !!doc.dirty) {
    activeTab.dirty = !!doc.dirty;
    renderTabs();
  }
  let t = (doc.dirty ? "● " : "") + filename(doc.path);
  $("docName").textContent = t;
  $("docName").title = doc.path;
  post("title", { text: t + " — GlassReader" });
}
function toolbar() {
  wheelMode();
  $("breadcrumbs").innerHTML = icon("chevron-right") + '<span id="docName"></span>';
  label();
  let html = is("md")
    ? ""
    : button("side", "panel-left", "目录", "", !$("toc").hidden) +
      split +
      button("prev", "chevron-left", "上一屏 ←") +
      '<input id="pageNo" aria-label="页码或章节号"><span id="pages"></span>' +
      button("next", "chevron-right", "下一屏 →") +
      '<span id="chapterName"></span>';
  if (is("md"))
    html +=
      button("save", "save", "保存 Ctrl+S", "保存") +
      button("saveAs", "file-pen-line", "另存为 Ctrl+Shift+S", "另存为");
  html +=
    gap +
    button("less", "minus", "缩小") +
    button("zoom", "", "恢复默认缩放", doc.zoom + "%") +
    button("more", "plus", "放大") +
    split;
  if (is("md")) html += button("edit", "columns-2", "切换编辑与阅读", "双栏编辑", prefs.edit);
  else
    html += button(
      "dual",
      "book-open",
      "单页 / 双页",
      "双页",
      is("pdf") ? prefs.dual : prefs.cols === 2,
    );
  if (is("epub")) html += button("type", "type", "排版设置", "排版");
  if (is("pdf"))
    html +=
      button("continuous", "rows-3", "连续滚动", "连续", prefs.continuous) +
      button("invert", "contrast", "反转纸张", "", prefs.invert) +
      button("ocr", "scan-text", "在页面上选择和复制中英文", "OCR", !!doc.ocr) +
      button("notes", "notebook-pen", "学习笔记与批注", "笔记", !$("study").hidden);
  $("toolbar").innerHTML = html;
  $("less").onclick = () => zoom(-10);
  $("more").onclick = () => zoom(10);
  $("zoom").onclick = () => zoom(100 - doc.zoom);
  if (is("md")) {
    $("edit").onclick = () => {
      prefs.edit = !prefs.edit;
      persist();
      refresh();
    };
    $("save").onclick = () => save();
    $("saveAs").onclick = () => save(true);
    return;
  }
  $("prev").onclick = () => turn(-1);
  $("next").onclick = () => turn(1);
  $("side").onclick = () => {
    $("toc").hidden = !$("toc").hidden;
    toolbar();
    outline();
  };
  $("pageNo").onkeydown = (e) => {
    if (e.key !== "Enter") return;
    let n = +e.target.value;
    if (Number.isInteger(n) && n >= 1 && n <= doc.count) jump(n - 1);
    else status();
    e.target.blur();
  };
  $("pageNo").onblur = status;
  $("dual").onclick = () => {
    if (is("pdf")) {
      prefs.dual = !prefs.dual;
      doc.index -= prefs.dual ? doc.index % 2 : 0;
      doc.ratio = 0;
    } else prefs.cols = prefs.cols === 2 ? 1 : 2;
    persist();
    toolbar();
    if (is("pdf")) pdfPages();
    else layoutText();
  };
  if (is("epub")) $("type").onclick = drawer;
  if (is("pdf")) {
    $("continuous").onclick = () => {
      prefs.continuous = !prefs.continuous;
      doc.ratio = 0;
      if (prefs.dual) doc.index -= doc.index % 2;
      persist();
      toolbar();
      pdfPages();
    };
    $("invert").onclick = () => {
      prefs.invert = !prefs.invert;
      persist();
      pdf.classList.toggle("invert", prefs.invert);
      toolbar();
    };
    $("ocr").onclick = toggleOcr;
    $("notes").onclick = $("hideStudy").onclick = toggleStudy;
  }
  status();
}
function outline() {
  if ($("toc").hidden || !doc || is("md")) return;
  const rows = is("epub")
    ? doc.toc.length
      ? doc.toc
      : doc.chapters.map((c, i) => ({ ...c, chapter: i }))
    : Array.from({ length: Math.min(doc.count, 201) }, (_, i) => {
        const j = i + clamp(doc.index - 100, 0, Math.max(0, doc.count - 201));
        return { chapter: j, title: "第 " + (j + 1) + " 页" };
      });
  $("toc").innerHTML =
    "<h3>" +
    (is("pdf") ? "页码" : "目录") +
    "</h3>" +
    rows
      .map(
        (r) =>
          `<button style="padding-left:${12 + Math.min(5, r.depth || 0) * 10}px" class="${r.chapter === doc.index ? "active" : ""}">${escapeText(r.title)}</button>`,
      )
      .join("");
  all("#toc button").forEach((b, i) => (b.onclick = () => jump(rows[i].chapter, rows[i].fragment)));
  $("toc").querySelector(".active")?.scrollIntoView({ block: "nearest" });
}
function status() {
  if (!doc || is("md")) return;
  if (document.activeElement !== $("pageNo")) $("pageNo").value = doc.index + 1;
  $("pages").textContent = "/ " + doc.count + (is("epub") ? " 章" : " 页");
  $("chapterName").textContent = is("epub") ? doc.chapters[doc.index].title : "";
  let step = is("pdf") && prefs.dual ? 2 : 1;
  $("prev").disabled = doc.index === 0 && !(is("epub") && doc.spread);
  $("next").disabled = doc.index + step >= doc.count && !(is("epub") && doc.spread < doc.last);
  const prog = is("pdf")
    ? doc.index + step
    : doc.index + ((doc.spread || 0) + 1) / ((doc.last || 0) + 1);
  doc.progress = Math.min(100, Math.round((prog / doc.count) * 100));
  let t = is("pdf")
    ? `第 ${doc.index + 1}${step === 2 && doc.index + 1 < doc.count ? " – " + (doc.index + 2) : ""} 页，共 ${doc.count} 页`
    : `第 ${doc.index + 1} 章　·　本章 ${(doc.spread || 0) + 1} / ${(doc.last || 0) + 1} 屏`;
  $("info").textContent = t + "　　" + doc.progress + "%";
  delayed();
}
function jump(i, fragment) {
  if (i < 0 || i >= doc.count) return;
  if (is("pdf")) {
    clearFocus();
    doc.index = prefs.continuous && prefs.dual ? i - (i % 2) : i;
    doc.ratio = 0;
    return pdfPages().catch((e) => {
      pdf.replaceChildren();
      toast(e.message);
    });
  } else chapter(i, 0, fragment);
}
function turn(d) {
  if (is("pdf")) {
    if (doc.index === 0 && d < 0) return bounce(d);
    jump(Math.max(0, doc.index + d * (prefs.dual ? 2 : 1)));
  }
  if (is("epub")) {
    const n = (doc.spread || 0) + d;
    if (n >= 0 && n <= doc.last) {
      chapterSeq++;
      showSpread(n, true);
      return;
    }
    if (doc.index + d < 0 || doc.index + d >= doc.count) return bounce(d);
    chapter(doc.index + d, d < 0 ? 1 : 0);
  }
}
function bounce(d) {
  if (!motion()) return;
  let el = is("epub") ? epub : $("spread");
  el?.animate([{ translate: "0 0" }, { translate: "0 " + -d * 7 + "px" }, { translate: "0 0" }], {
    duration: 220,
    easing: "ease-out",
  });
}
let chapterSeq = 0;
async function chapter(index, ratio = 0, fragment = null) {
  const request = ++chapterSeq,
    book = doc;
  const html = await ask("chapter", { token: doc.token, index });
  if (request !== chapterSeq || book !== doc) return;
  // Decode before replacing the live chapter and its scroll position.
  const staging = document.createElement("div");
  staging.innerHTML = html;
  const images = [...staging.querySelectorAll("img")];
  // Lazy images outside the visible spread would never resolve decode().
  const decoded = Promise.allSettled(
    images.map((img) => {
      img.loading = "eager";
      return img.decode();
    }),
  );
  if (images.length) await Promise.race([decoded, wait(350)]);
  if (images.some((img) => !img.complete))
    decoded.then(() => {
      if (book === doc && epub.contains(images[0])) layoutText();
    });
  if (request !== chapterSeq || book !== doc) return;
  doc.index = index;
  doc.ratio = ratio;
  epub.replaceChildren(...staging.childNodes);
  epub.scrollTo({ left: 0, top: 0, behavior: "instant" });
  if (motion())
    epub.animate(
      [
        { opacity: 0.4, translate: "10px" },
        { opacity: 1, translate: "0" },
      ],
      { duration: 200, easing: "ease-out" },
    );
  layoutText(fragment);
  outline();
}
function layoutText(fragment) {
  if (!is("epub") || !epub.clientWidth) return;
  const cols = clamp(prefs.cols, 1, Math.max(1, Math.floor($("epub").clientWidth / 310)));
  $("epub").classList.toggle("double", cols === 2);
  epub.classList.toggle("single", cols === 1);
  epub.style.columnCount = cols;
  // Add trailing empty columns so the last spread starts on a full column boundary.
  epub.querySelectorAll(".pad").forEach((n) => n.remove());
  const step = (parseFloat(getComputedStyle(epub).width) + 64) / cols;
  let n = Math.max(cols, Math.round((epub.scrollWidth + 64) / step));
  doc.last = Math.ceil(n / cols) - 1;
  for (let i = n; i < (doc.last + 1) * cols; i++) {
    let pad = document.createElement("div");
    pad.className = "pad";
    pad.style.breakBefore = "column";
    pad.innerHTML = "&nbsp;";
    epub.append(pad);
  }
  let pos = Math.round(doc.ratio * doc.last);
  if (fragment) {
    const dest = document.getElementById(fragment);
    if (dest && epub.contains(dest))
      pos = Math.floor(
        (dest.getBoundingClientRect().left -
          epub.getBoundingClientRect().left +
          epub.scrollLeft +
          2) /
          (parseFloat(getComputedStyle(epub).width) + 64),
      );
  }
  showSpread(clamp(pos, 0, doc.last), false);
}
function showSpread(pos, animate) {
  // A scrollTop assignment cancels WebView2's pending horizontal smooth scroll.
  // Commit the real offset synchronously; animate only the visible layer.
  const step = parseFloat(getComputedStyle(epub).width) + 64;
  const previous = epub.scrollLeft;
  epub.scrollTo({ left: pos * step, top: 0, behavior: "instant" });
  doc.spread = clamp(Math.round(epub.scrollLeft / step), 0, doc.last);
  doc.ratio = doc.spread / Math.max(1, doc.last);
  if (animate && motion()) {
    epub.getAnimations().forEach((a) => a.cancel());
    const x = Math.sign(epub.scrollLeft - previous) * 16;
    epub.animate(
      [
        { translate: x + "px", opacity: 0.74 },
        { translate: "0px", opacity: 1 },
      ],
      { duration: 145, easing: "ease-out" },
    );
  }
  status();
}
epub.onclick = (e) => {
  let a = e.target.closest("a");
  if (a) {
    e.preventDefault();
    if (a.dataset.chapter) jump(+a.dataset.chapter, a.dataset.fragment);
  }
};
let pdfSeq = 0,
  renderTimer,
  rollFrame,
  rollStep = 0,
  rendering = 0;
const pdfCache = new Map(),
  queue = [];
function asset(book, kind, arg) {
  return "http://grasset.localhost/" + book.token + "/" + kind + "/" + arg;
}
function resetPages() {
  pdfSeq++;
  clearTimeout(renderTimer);
  cancelAnimationFrame(rollFrame);

  clearStudy();
  pdfCache.clear();
  for (const job of queue.splice(0)) job.resolve(null);
}
// A bounded full-page preview stays visible while high-resolution tiles arrive.
function pageEdge() {
  return clamp(Math.ceil(((pdf.clientHeight - 36) * devicePixelRatio) / 256) * 256, 768, 1280);
}
function runPages() {
  while (rendering < 2 && queue.length) {
    const job = queue.shift();
    if (doc !== job.book || !pdfCache.has(job.url) || (job.tile && !wanted.has(job.url))) {
      pdfCache.delete(job.url);
      job.resolve(null);
      continue;
    }
    rendering++;
    const img = new Image();
    img.dataset.edge = job.url.split("/").at(-1);
    img.alt = "第 " + (job.i + 1) + " 页";
    img.decoding = "async";
    img.src = job.url;
    img
      .decode()
      .then(
        () => job.resolve(img),
        () => {
          pdfCache.delete(job.url);
          job.resolve(null);
        },
      )
      .finally(() => {
        rendering--;
        runPages();
      });
  }
}
// Keep decoded neighbours, prioritising on-screen pages during fast navigation.
function pageImage(i, priority = true, tile = "") {
  const edge = pageEdge(),
    url = tile ? asset(doc, "tile", i + "/" + tile) : asset(doc, "page", i + "/" + edge);
  let task = pdfCache.get(url);
  if (!task) {
    task = new Promise((resolve) => queue.push({ book: doc, i, url, tile, resolve }));
  }
  pdfCache.delete(url);
  pdfCache.set(url, task);
  const entries = [...pdfCache.keys()].filter((key) => key.includes("/tile/") === !!tile);
  const limit = tile ? 20 : 10;
  while (entries.length > limit) pdfCache.delete(entries.shift());
  const idx = queue.findIndex((j) => j.url === url);
  if (priority && idx > 0) queue.unshift(...queue.splice(idx, 1));
  runPages();
  return task;
}
function pdfSelection() {
  const indexes = [doc.index];
  if (prefs.dual && doc.index + 1 < doc.count) indexes.push(doc.index + 1);
  status();
  outline();
  return indexes;
}
async function pdfPages() {
  if (!is("pdf")) return;
  $("selectionBar").hidden = true;
  const request = ++pdfSeq,
    book = doc;

  cancelAnimationFrame(rollFrame);
  clearTimeout(renderTimer);
  pdf.classList.toggle("continuous", prefs.continuous);
  pdf.classList.toggle("invert", prefs.invert);
  if (prefs.continuous) {
    if (prefs.dual) doc.index -= doc.index % 2;
    pdfSelection();
    const roll = document.createElement("div");
    roll.id = "paperRoll";
    pdf.replaceChildren(roll);
    fitPdf();
    return;
  }
  const indexes = pdfSelection();
  const images = await Promise.all(indexes.map((i) => pageImage(i)));
  if (request !== pdfSeq || book !== doc) return;
  if (images.some((img) => !img)) {
    pdf.replaceChildren();
    toast("页面渲染失败，请重试或降低缩放");
    return;
  }
  const spread = document.createElement("div");
  spread.id = "spread";
  spread.append(...images.map((img, j) => sheet(img, indexes[j])));
  pdf.replaceChildren(spread);
  fitPdf();
  if (motion())
    spread.animate(
      [
        { translate: "0 5px", opacity: 0.82 },
        { translate: "0 0", opacity: 1 },
      ],
      { duration: 110, easing: "ease-out" },
    );
  // Prefetch the next spread immediately. Never serialize left and right pages.
  const ahead = indexes.at(-1) + 1;
  for (let i = ahead; i < Math.min(book.count, ahead + (prefs.dual ? 2 : 1)); i++)
    pageImage(i, false);
}
function fitPdf() {
  if (!is("pdf")) return;
  const roll = $("paperRoll");
  if (prefs.continuous && roll) {
    const cols = prefs.dual ? 2 : 1;

    // For portrait documents keep the pages adjacent, even on wide monitors.
    const aspect = doc.aspect || 0.72;
    const fitted = Math.min(
      (pdf.clientWidth - 34 - 10 * (cols - 1)) / cols,
      (pdf.clientHeight - 34) * aspect,
    );
    roll.style.width = Math.max(60, (cols * fitted * doc.zoom) / 100 + 10 * (cols - 1)) + "px";
    rollStep = Math.max(80, Math.round((fitted * doc.zoom) / 100 / aspect)) + 16;
    roll.style.height = Math.ceil(doc.count / cols) * rollStep + 4 + "px";
    pdf.scrollTop = (Math.floor(doc.index / cols) + doc.ratio) * rollStep;
    pdf.scrollLeft = Math.max(0, (pdf.scrollWidth - pdf.clientWidth) * doc.pan);
    drawRows();
    return;
  }
  const spread = $("spread");
  if (!spread) return;
  let images = [...spread.children],
    gap = images.length === 2 ? 10 : 0;
  let avail = (pdf.clientWidth - 44 - gap) / images.length,
    total = gap;
  for (let img of images) {
    let ratio = +img.dataset.aspect;
    let width = Math.max(24, (Math.min(avail, (pdf.clientHeight - 38) * ratio) * doc.zoom) / 100);
    img.style.width = width + "px";
    total += width;
  }
  spread.style.width = total + "px";
  pdf.scrollLeft = Math.max(0, (pdf.scrollWidth - pdf.clientWidth) * doc.pan);
  pdf.scrollTop = (pdf.scrollHeight - pdf.clientHeight) * doc.ratio;
  scheduleLayers();
}
function drawRows() {
  const roll = $("paperRoll");
  if (!roll || !is("pdf") || !prefs.continuous || !rollStep) return;
  scheduleLayers();
  const cols = prefs.dual ? 2 : 1;
  const count = Math.ceil(doc.count / cols);
  const first = Math.floor(pdf.scrollTop / rollStep);
  const last = Math.min(count - 1, Math.floor((pdf.scrollTop + pdf.clientHeight) / rollStep));
  const active = clamp(
    Math.floor((pdf.scrollTop + Math.min(rollStep, pdf.clientHeight) * 0.5) / rollStep),
    0,
    count - 1,
  );
  if (active * cols !== doc.index) {
    doc.index = active * cols;
    pdfSelection();
  }
  doc.ratio = pdf.scrollTop / rollStep - active;
  delayed();
  // Keep the composited scrolling path free of redundant row writes.
  const layout = [first, last, rollStep, pageEdge(), cols].join("/");
  if (roll.dataset.layout === layout) return;
  roll.dataset.layout = layout;
  for (const row of [...roll.children]) {
    const n = +row.dataset.n;
    if (n < first - 1 || n > last + 1) row.remove();
  }
  const rows = [active];
  for (let n = first; n <= last; n++) if (n !== active) rows.push(n);
  if (last + 1 < count) rows.push(last + 1);
  if (first > 0) rows.push(first - 1);
  for (const n of rows) {
    let row = $("row" + n);
    if (!row) {
      row = document.createElement("div");
      row.id = "row" + n;
      row.className = "sheetRow";
      row.dataset.n = n;
      roll.append(row);
    }
    row.style.top = n * rollStep + 8 + "px";
    row.style.height = rollStep - 16 + "px";
    for (let j = 0; j < cols; j++) {
      const i = n * cols + j;
      if (i >= doc.count) break;
      let slot = row.children[j];
      if (!slot) {
        slot = document.createElement("div");
        slot.className = "pageSlot";
        slot.style.width = cols === 2 ? "calc(50% - 5px)" : "100%";
        slot.innerHTML = "<span>第 " + (i + 1) + " 页</span>";
        row.append(slot);
      }
      const key = pageEdge().toString();
      if (slot.dataset.edge === key) continue;
      slot.dataset.edge = key;
      pageImage(i, n === active).then((img) => {
        if (!slot.isConnected || slot.dataset.edge !== key) return;
        if (img) {
          slot.replaceChildren(sheet(img, i));
          scheduleLayers();
        } else {
          delete slot.dataset.edge;
          const retry = document.createElement("button");
          retry.textContent = "重试第 " + (i + 1) + " 页";
          retry.onclick = () => {
            delete roll.dataset.layout;
            drawRows();
          };
          slot.replaceChildren(retry);
        }
      });
    }
  }
}
pdf.onscroll = () => {
  if (is("pdf") && pdf.scrollWidth > pdf.clientWidth)
    doc.pan = pdf.scrollLeft / (pdf.scrollWidth - pdf.clientWidth);
  $("selectionBar").hidden = true;
  if (!is("pdf")) return;
  if (prefs.continuous) {
    cancelAnimationFrame(rollFrame);
    rollFrame = requestAnimationFrame(drawRows);
  } else if ($("spread")) {
    scheduleLayers();
    doc.ratio = pdf.scrollTop / Math.max(1, pdf.scrollHeight - pdf.clientHeight);
    delayed();
  }
};

function zoom(delta) {
  if (!doc) return;
  const before = doc.zoom;
  doc.zoom = clamp(doc.zoom + delta, is("pdf") ? 40 : 60, is("pdf") ? 400 : 220);
  $("zoom").textContent = doc.zoom + "%";
  typography();
  if (is("epub")) layoutText();
  if (is("pdf")) {
    fitPdf();
    clearTimeout(renderTimer);
    renderTimer = setTimeout(scheduleLayers, 240);
  }
  const el = is("pdf") ? $("spread") : is("md") ? previewBox : epub;
  if (el && motion() && before !== doc.zoom) {
    el.getAnimations().forEach((a) => a.cancel());
    el.animate(
      [
        { scale: String(before / doc.zoom) },
        { scale: delta > 0 ? "1.012" : ".988", offset: 0.79 },
        { scale: "1" },
      ],
      { duration: 220, easing: "ease-out" },
    );
  }
  delayed();
}
// Native WebView2 scrolling. Only intercept at a page boundary or for Ctrl+wheel.
let flipTime = 0,
  travel = 0;
let wheelPassive;
function wheelMode(ctrl = false) {
  const passive = !ctrl && (is("md") || (is("pdf") && prefs.continuous));
  if (wheelPassive === passive) return;
  wheelPassive = passive;
  $("view").removeEventListener("wheel", onWheel);
  $("view").addEventListener("wheel", onWheel, { passive });
}
for (const type of ["keydown", "keyup"])
  window.addEventListener(type, (e) => {
    if (e.key === "Control") wheelMode(e.ctrlKey);
  });
window.addEventListener("blur", () => wheelMode());
function onWheel(e) {
  if (!doc || !e.deltaY || e.defaultPrevented) return;
  let d = Math.sign(e.deltaY);
  if (e.ctrlKey) {
    if (!wheelPassive) e.preventDefault();
    zoom(d * -10);
    return;
  }
  if (is("md")) return;
  const text = e.target.closest(".reflowText");
  if (
    text &&
    (d > 0 ? text.scrollTop + text.clientHeight < text.scrollHeight - 1 : text.scrollTop > 1)
  )
    return;
  if (e.shiftKey && is("pdf")) return;
  if (is("pdf") && prefs.continuous) return;
  if (
    is("pdf") &&
    (d > 0 ? pdf.scrollTop + pdf.clientHeight < pdf.scrollHeight - 2 : pdf.scrollTop > 2)
  ) {
    flipTime = performance.now();
    return;
  }
  e.preventDefault();
  if (performance.now() - flipTime < (is("pdf") ? 105 : 170)) return;
  travel += e.deltaY * (e.deltaMode ? 32 : 1);
  if (Math.abs(travel) < 32) return;
  travel = 0;
  flipTime = performance.now();
  if (
    is("pdf") &&
    ((doc.index === 0 && d < 0) || (d > 0 && doc.index + (prefs.dual ? 2 : 1) >= doc.count))
  )
    return bounce(d);
  turn(d);
}
new ResizeObserver(() => {
  if (is("epub")) layoutText();
  if (is("pdf")) fitPdf();
}).observe($("view"));
// Marked treats a backslash preceding punctuation as a Markdown escape.
// Capture local image destinations (including unescaped spaces) before this happens.
marked.use({
  extensions: [
    {
      name: "diskImage",
      level: "inline",
      start(src) {
        return src.indexOf("![");
      },
      tokenizer(src) {
        const match =
          /^!\[([^\]\n]*)\]\(\s*(?:<([^>\n]+)>|([^)\n]+?))\s*(?:["']([^"'\n]*)["'])?\s*\)/.exec(
            src,
          );
        if (!match) return;
        const path = (match[2] || match[3]).trim();
        if (!/[\\\s]/.test(path) || !/\.(?:png|jpe?g|bmp|webp|gif|svg)$/i.test(path)) return;
        return { type: "diskImage", raw: match[0], path, alt: match[1], title: match[4] || "" };
      },
      renderer(token) {
        return (
          '<img alt="' +
          escapeText(token.alt) +
          '" title="' +
          escapeText(token.title) +
          '" src="' +
          escapeText(token.path.replaceAll("\\", "/")) +
          '">'
        );
      },
    },
  ],
});

let previewTimer;
function preview() {
  clearTimeout(previewTimer);
  if (!is("md")) return;
  const html = marked.parse(editor.value, { gfm: true });
  // Keep original paths as inert data, never as browser-addressable URLs.
  const local = new Map();
  const sizes = new Map();
  DOMPurify.addHook("beforeSanitizeAttributes", (el) => {
    if (el.nodeName !== "IMG") return;
    // Preserve dimensions without admitting arbitrary inline styles or CSS URLs.
    const size = {};
    for (const axis of ["width", "height"]) {
      for (const raw of [el.style[axis], el.getAttribute(axis)]) {
        const m = /^(\d{1,5}(?:\.\d+)?)(px|%)?$/i.exec(raw?.trim() || "");
        if (!m) continue;
        size[axis] = m[1] + (m[2] || "px");
        break;
      }
    }
    sizes.set(el, size);
    const src = el.getAttribute("src") || "";
    if (/^data:image\/(png|gif|webp|jpeg|bmp);base64,/i.test(src)) return;
    el.removeAttribute("src");
    local.set(el, src);
  });
  let safe;
  try {
    safe = DOMPurify.sanitize(html, {
      RETURN_DOM_FRAGMENT: true,
      ALLOWED_TAGS:
        "p h1 h2 h3 h4 h5 h6 hr em strong del sub sup br pre code kbd blockquote a img ul ol li table thead tbody tr td th input details summary".split(
          " ",
        ),
      ALLOWED_ATTR: ["src", "alt", "title", "type", "disabled", "checked", "start", "align"],
      ALLOW_DATA_ATTR: false,
    });
  } finally {
    DOMPurify.removeHook("beforeSanitizeAttributes");
  }
  for (const [img, size] of sizes) {
    if (safe.contains(img)) Object.assign(img.style, size);
  }
  for (const [img, src] of local) {
    if (!safe.contains(img)) continue;
    if (!src || /^(?:https?:|\/\/|data:|javascript:)/i.test(src)) {
      img.replaceWith(document.createTextNode(img.alt || "仅加载本地图片"));
      continue;
    }
    img.loading = "lazy";
    img.decoding = "async";
    img.onerror = () => {
      img.alt = "无法加载图片 · " + (img.alt || src);
      img.title = src;
    };
    img.src = asset(doc, "image", encodeURIComponent(src));
  }
  previewBox.replaceChildren(safe);
  for (const input of previewBox.querySelectorAll("input")) {
    input.type = "checkbox";
    input.disabled = true;
  }
  if (prefs.edit)
    previewBox.scrollTop =
      doc.ratio * Math.max(0, previewBox.scrollHeight - previewBox.clientHeight);
}
function mdStatus() {
  doc.progress = Math.round(
    (previewBox.scrollHeight <= previewBox.clientHeight ? 1 : doc.ratio) * 100,
  );
  $("info").textContent =
    `Markdown　·　${editor.value.length} 字符　·　UTF-8　　${doc.dirty ? "未保存" : "已保存"}`;
}
editor.oninput = () => {
  if (!is("md")) return;
  doc.dirty = editor.value !== doc.text;
  label();
  mdStatus();
  clearTimeout(previewTimer);
  previewTimer = setTimeout(preview, 65);
};
let scrolling = null;
for (let el of [editor, previewBox])
  el.onscroll = () => {
    if (!is("md") || el === scrolling || el.hidden) return;
    const range = el.scrollHeight - el.clientHeight;
    if (range <= 0) return;
    doc.ratio = el.scrollTop / range;
    if (prefs.edit) {
      const other = el === editor ? previewBox : editor;
      scrolling = other;
      other.scrollTop = doc.ratio * (other.scrollHeight - other.clientHeight);
      requestAnimationFrame(() => (scrolling = null));
    }
    mdStatus();
    delayed();
  };
async function save(as = false) {
  if (!is("md") || saving || busy) return false;
  saving = true;
  try {
    let text = editor.value,
      path = await ask("save", {
        as,
        text,
        name: filename(doc.path),
        token: doc.token,
        reserved: as ? tabs.filter((t) => t !== activeTab).map((t) => t.path) : [],
      });
    if (!path) return false;
    const moved = doc.path !== path;
    doc.path = path;
    if (moved) {
      activeTab.path = path;
      renderTabs();
      await saveSession();
      preview();
    }
    doc.title = stem(path);
    doc.text = text;
    doc.dirty = text !== editor.value;
    label();
    mdStatus();
    await remember();
    toast("已保存 " + filename(path));
    return !doc.dirty;
  } finally {
    saving = false;
  }
}
function shortcuts(e) {
  if (document.querySelector("dialog[open]")) return;
  const key = e.key.toLowerCase(),
    ctrl = e.ctrlKey;
  if (cancelTabDrag && key === "escape") cancelTabDrag();
  else if (ctrl && e.shiftKey && activeTab && ["pageup", "pagedown"].includes(key))
    moveTab(activeTab, tabs.indexOf(activeTab) + (key === "pageup" ? -1 : 1));
  else if (ctrl && e.shiftKey && key === "n" && activeTab) detachTab(activeTab);
  else if (ctrl && key === "o") pick();
  else if (ctrl && key === "k" && !doc) $("query").focus();
  else if (ctrl && key === "s" && is("md")) save(e.shiftKey);
  else if (ctrl && key === "w" && doc) closeTab(activeTab);
  else if (ctrl && key === "tab" && tabs.length) {
    const i = tabs.indexOf(activeTab);
    const tab =
      tabs[
        i < 0
          ? e.shiftKey
            ? tabs.length - 1
            : 0
          : (i + tabs.length + (e.shiftKey ? -1 : 1)) % tabs.length
      ];
    if (tab !== activeTab) openDoc(tab.path);
  } else if (ctrl && key === "t") pick();
  else if (key === "escape") {
    if (!$("drawer").hidden) drawer();
    else if (!$("study").hidden) toggleStudy();
    else if (doc?.ocr) toggleOcr();
    else if (doc) leave(false);
    else {
      $("query").value = "";
      renderShelf();
    }
  } else if (!doc) return;
  else if (ctrl && ["=", "+", "-", "0"].includes(key))
    zoom(key === "0" ? 100 - doc.zoom : key === "-" ? -10 : 10);
  else if (e.target.closest("input,select,textarea") || is("md") || !$("drawer").hidden) return;
  else if (["arrowleft", "pageup"].includes(key)) turn(-1);
  else if (["arrowright", "pagedown", " "].includes(key)) turn(1);
  else return;
  e.preventDefault();
}
window.addEventListener("keydown", shortcuts);
function bind() {
  for (let el of all("[data-i]")) el.innerHTML = icon(el.dataset.i);
  $("min").onclick = () => post("min");
  $("max").onclick = () => post("max");
  $("close").onclick = () => leave(true);
  const header = document.querySelector("header");
  header.onmousedown = (e) => {
    if (!e.button && !e.target.closest("button,label")) post(e.detail === 2 ? "max" : "drag");
  };
  for (let dir of ["n", "s", "e", "w", "ne", "nw", "se", "sw"]) {
    const edge = document.createElement("div");
    edge.className = "edge";
    const size = dir.length === 2 ? "8px" : "4px";
    Object.assign(edge.style, {
      cursor: dir + "-resize",
      width: /w|e/.test(dir) ? size : "100%",
      height: /n|s/.test(dir) ? size : "100%",
      top: dir.includes("s") ? "" : "0",
      bottom: dir.includes("s") ? "0" : "",
      left: dir.includes("e") ? "" : "0",
      right: dir.includes("e") ? "0" : "",
    });
    edge.onmousedown = (e) => {
      if (!e.button) post("resize", { dir });
    };
    document.body.append(edge);
  }
  $("theme").onclick = () => {
    prefs.dark = !prefs.dark;
    look();
    persist();
  };
  $("settings").onclick = $("options").onclick = $("shade").onclick = drawer;
  $("choose").onclick = pick;
  $("query").oninput = renderShelf;
  for (let layout of ["grid", "list"])
    $(layout).onclick = () => {
      prefs.layout = layout;
      persist();
      renderShelf();
    };
}
function checkAutomatically() {
  if (prefs.autoUpdate && !$("checkUpdates").disabled && !closing)
    return $("checkUpdates").onclick();
}
async function init() {
  bind();
  const r = await ask("init");
  $("version").textContent = "版本 " + r.version + " · Windows x64";
  $("aboutBtn").onclick = () => $("about").showModal();
  $("available").onclick = $("aboutBtn").onclick;
  $("closeAbout").onclick = () => $("about").close();
  $("homepage").onclick = () => ask("browse");
  $("releases").onclick = () => ask("browse", { releases: true });
  $("checkUpdates").onclick = async () => {
    const button = $("checkUpdates"),
      status = $("updateStatus");
    button.disabled = true;
    $("releases").hidden = true;
    $("releases").textContent = "前往下载";
    status.textContent = "正在检查 GitHub 发布版本…";
    try {
      const result = await Promise.race([
        ask("updates"),
        wait(12000).then(() => {
          throw new Error("连接超时");
        }),
      ]);
      status.textContent = result.newer
        ? "发现新版本 " + result.latest + "，请在浏览器中下载安装包。"
        : "已是最新版本。GitHub 当前发布版本为 " + result.latest + "。";
      $("available").hidden = !result.newer;
      $("available").textContent = "新版 " + result.latest;
      $("releases").textContent = result.newer ? "前往下载" : "发行页";
      $("releases").hidden = false;
    } catch {
      status.textContent = "暂时无法检查更新，请稍后重试或在浏览器中查看发布页。";
      $("releases").hidden = false;
    } finally {
      button.disabled = false;
    }
  };
  samples = r.samples;
  installed = r.shell;
  Object.assign(prefs, r.prefs);
  persisted = { ...prefs };
  interfaceFont();
  for (const path of samples) shelf[path] = {};
  Object.assign(shelf, r.shelf);
  await look();
  window.addEventListener("focus", async () => {
    post("focused");
    engine(await ask("status"));
    if (!doc && !busy && sessionReady) renderShelf();
    if (is("pdf") && canSwitch() && !cancelMarkDrag) {
      const book = doc;
      const previous = book.marks;
      const marks = await ask("marks", { token: doc.token });
      if (
        book === doc &&
        previous === book.marks &&
        canSwitch() &&
        !cancelMarkDrag &&
        JSON.stringify(marks) !== JSON.stringify(previous)
      ) {
        book.marks = marks;
        if (!currentMark()) clearFocus();
        repaint();
        listMarks();
      }
    }
  });
  setInterval(async () => engine(await ask("status")), 1800);
  renderShelf();
  post("painted");
  if (!r.transfer) setTimeout(checkAutomatically, 850);
  setInterval(checkAutomatically, 24 * 60 * 60 * 1000);
  await restoreSession(r);
}
