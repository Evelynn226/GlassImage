// Each layer uses the same normalized coordinates as the source page.
let layerFrame,
  markSaving = false,
  editing = null,
  selected = null;
const wanted = new Set(),
  wordsCache = new Map();
const pct = (n) => 100 * n + "%";
function position(el, [x, y, w, h]) {
  Object.assign(el.style, { left: pct(x), top: pct(y), width: pct(w), height: pct(h) });
}
function node(cls, parent, tag = "div") {
  const el = document.createElement(tag);
  el.className = cls;
  parent.append(el);
  return el;
}
function clearStudy() {
  cancelAnimationFrame(layerFrame);
  clearFocus();
  wanted.clear();
  wordsCache.clear();
  $("study").hidden = $("selectionBar").hidden = true;
  pdf.classList.remove("drawing", "readingText", "selecting");
  $("markList").replaceChildren();
  selected = editing = null;
}
async function initStudy(book) {
  book.marks = [];
  book.changes = activeTab.changes ??= { undo: [], redo: [] };
  $("searchMarks").value = "";
  book.tool = "";
  book.ocr = false;
  $("language").value = prefs.ocrLang;
  try {
    book.marks = await ask("marks", { token: book.token });
  } catch (e) {
    toast(e.message);
  }
  listMarks();
  toolsState();
}
function sheet(img, i) {
  const el = document.createElement("div");
  el.className = "sheet";
  el.dataset.page = i;
  const ratio = img.naturalWidth / img.naturalHeight;
  el.dataset.aspect = ratio;
  el.style.aspectRatio = ratio;
  el.style.setProperty("--ratio", ratio);
  img.className = "base";
  img.draggable = false;
  el.append(img);
  node("tiles", el);
  node("words", el);
  node("annotations", el);
  paintMarks(el);
  el.onpointerdown = (e) => beginMark(el, e);
  return el;
}
function scheduleLayers() {
  cancelAnimationFrame(layerFrame);
  layerFrame = requestAnimationFrame(updateLayers);
}
function updateLayers() {
  if (!is("pdf")) return;
  placeBar();
  wanted.clear();
  const view = pdf.getBoundingClientRect();
  for (const el of all(".sheet")) {
    const r = el.getBoundingClientRect();
    const visible =
      r.bottom > view.top && r.top < view.bottom && r.right > view.left && r.left < view.right;
    const i = +el.dataset.page,
      base = el.firstElementChild;
    const detail = Math.max(el.offsetWidth, el.offsetHeight) * devicePixelRatio;
    // Windows applies additional scaling on some displays. Measure it per page.
    const natural = Math.max(base.naturalWidth, base.naturalHeight);
    const outputScale = natural / Number(base.dataset.edge);
    const edge = clamp(Math.ceil(detail / outputScale / 256) * 256, 1024, 8192);
    const grid = edge <= 2048 ? 2 : edge <= 4096 ? 4 : 8;
    const layer = el.querySelector(".tiles");
    if (visible && doc.ocr) loadWords(el);
    if (visible && !doc.reflow && detail > natural * 1.04) {
      // Resolve only intersecting tiles. Keep the low-resolution preview underneath.
      for (let y = 0; y < grid; y++)
        for (let x = 0; x < grid; x++) {
          const left = r.left + (x * r.width) / grid,
            top = r.top + (y * r.height) / grid;
          if (
            left > view.right ||
            top > view.bottom ||
            left + r.width / grid < view.left ||
            top + r.height / grid < view.top
          )
            continue;
          const key = [edge, grid, x, y].join("/");
          const url = asset(doc, "tile", i + "/" + key);
          wanted.add(url);
          if ([...layer.children].some((t) => t.dataset.url === url)) continue;
          const cell = node("cell", layer);
          cell.dataset.url = url;
          position(cell, [x / grid, y / grid, 1 / grid, 1 / grid]);
          pageImage(i, true, key).then((img) => {
            if (!cell.isConnected) return;
            if (!img) {
              cell.remove();
              return;
            }
            img.draggable = false;
            img.alt = "";
            cell.append(img);
          });
        }
    }
    for (const cell of [...layer.children]) if (!wanted.has(cell.dataset.url)) cell.remove();
  }
}
function toolsState() {
  pdf.classList.toggle("drawing", !!doc.tool);
  pdf.classList.toggle("selecting", doc.ocr);
  pdf.classList.toggle("readingText", !!doc.reflow);
  pdf.style.setProperty("--pdf-font", JSON.stringify(prefs.pdfFont));
  for (const b of all("[data-tool]"))
    b.classList.toggle("active", !doc.ocr && b.dataset.tool === doc.tool);
  $("toolHint").textContent = {
    highlight: "拖出高亮区域，或在选词后高亮。",
    underline: "沿文字拖动，松开后添加下划线。",
    strike: "沿文字拖动，松开后添加删除线。",
    box: "在页面拖出矩形框。",
    ellipse: "在页面拖出椭圆。",
    pen: "按住书写或绘图，按 Esc 结束。",
    note: "点击页面放置批注。",
    text: "点击页面添加文字。",
    "": doc.reflow
      ? "按识别结果排版，切回原页可添加标注。"
      : doc.ocr
        ? "在原页拖选文字，可复制、高亮或批注。"
        : "拖动移位，拉圆点缩放，双击编辑。",
  }[doc.tool];
  inkState();
  $("selectMode").classList.toggle("active", doc.ocr);
  $("reflow").classList.toggle("active", !!doc.reflow);
  $("ocr")?.classList.toggle("active", doc.ocr);
  $("selectionBar").hidden = true;
}
function setMode(ocr, reflow = false, tool = "") {
  clearFocus();
  doc.ocr = ocr;
  doc.reflow = reflow;
  doc.tool = tool;
  getSelection().removeAllRanges();
  for (const box of all(".words")) {
    box.replaceChildren();
    delete box.dataset.key;
  }
  toolsState();
  scheduleLayers();
}
function toggleOcr() {
  setMode(!doc.ocr);
}
function fontChoices(id, current) {
  $(id).replaceChildren(
    ...[
      ...new Set([current, "Microsoft YaHei UI", "SimHei", "SimSun", "KaiTi", "Georgia", ...fonts]),
    ].map((f) => new Option(f, f)),
  );
}
async function toggleStudy() {
  $("selectionBar").hidden = true;
  $("study").hidden = !$("study").hidden;
  if ($("study").hidden && doc.tool) setMode(false);
  toolbar();
  if (!$("study").hidden) {
    if (!fonts.length) fonts = await ask("fonts");
    fontChoices("pdfFont", prefs.pdfFont);
  }
}
$("reflow").onclick = () => setMode(true, !doc.reflow);
$("selectMode").onclick = toggleOcr;
$("pdfFont").onchange = (e) => {
  prefs.pdfFont = e.target.value;
  persist();
  toolsState();
};
$("language").onchange = (e) => {
  prefs.ocrLang = e.target.value;
  persist();
  setMode(true, doc.reflow);
};
for (const b of all("[data-tool]"))
  b.onclick = () => setMode(false, false, doc.tool === b.dataset.tool ? "" : b.dataset.tool);
function joinWords(line) {
  return line
    .map((w) => w.text)
    .join(" ")
    .replace(/(?<=[\p{Script=Han}，。！？、；：“”]) +(?=[\p{Script=Han}，。！？、；：“”])/gu, "");
}
const measure = document.createElement("canvas").getContext("2d");
measure.font = "100px 'Microsoft YaHei UI'";
let ocrBusy = false;
async function loadWords(el) {
  const book = doc,
    index = +el.dataset.page,
    lang = prefs.ocrLang,
    box = el.querySelector(".words");
  const cacheKey = [book.token, index, lang].join("/"),
    key = cacheKey + "/" + !!book.reflow;
  if (box.dataset.key === key) return;
  box.dataset.key = key;
  box.replaceChildren();
  const badge = node("ocrBadge", box);
  badge.textContent = "正在识别第 " + (index + 1) + " 页…";
  if (!wordsCache.has(cacheKey)) {
    if (wordsCache.size >= 12) wordsCache.delete(wordsCache.keys().next().value);
    // One active OCR job at a time. Drop pages scrolled away before their turn.
    if (ocrBusy) {
      delete box.dataset.key;
      badge.textContent = "等待识别…";
      return;
    }
    ocrBusy = true;
    wordsCache.set(
      cacheKey,
      ask("words", { index, lang, token: book.token }).finally(() => {
        ocrBusy = false;
        scheduleLayers();
      }),
    );
  }
  try {
    const lines = await wordsCache.get(cacheKey);
    if (book !== doc || !el.isConnected || box.dataset.key !== key) return;
    if (!lines.length) {
      badge.textContent = "未识别到文字，可在笔记中切换语言";
      return;
    }
    badge.remove();
    if (book.reflow) {
      const text = node("reflowText", box);
      text.textContent = lines.map(joinWords).join("\n");
      return;
    }
    const content = document.createDocumentFragment();
    for (const line of lines) {
      const row = node("line", content);
      for (const [j, word] of line.entries()) {
        const [x, y, w, h] = word.bounds;
        const span = node("word", row, "span");
        const space =
          j + 1 < line.length &&
          joinWords([word, line[j + 1]]) === word.text + " " + line[j + 1].text;
        span.textContent = word.text + (space ? " " : "");
        position(span, word.bounds);
        // Match the original glyph box, even when the OCR font differs.
        const width = measure.measureText(word.text).width / 100;
        const scale = (w * Number(el.dataset.aspect)) / Math.max(0.001, h * width);
        span.style.width = pct(w / scale);
        span.style.fontSize = 100 * h + "cqh";
        span.style.transform = "scaleX(" + scale + ")";
      }
    }
    box.append(content);
  } catch (e) {
    wordsCache.delete(cacheKey);
    if (box.dataset.key === key) badge.textContent = e.message;
  }
}
function selectionInfo() {
  const sel = getSelection();
  if (!is("pdf") || !doc.ocr || doc.reflow || !sel.rangeCount || sel.isCollapsed) return null;
  const range = sel.getRangeAt(0);
  const el = range.startContainer.parentElement?.closest(".sheet");
  if (!el || !el.contains(range.endContainer)) return null;
  const area = el.getBoundingClientRect();
  const rects = [];
  for (const word of el.querySelectorAll(".word")) {
    if (!range.intersectsNode(word)) continue;
    const local = document.createRange();
    local.selectNodeContents(word);
    if (word.contains(range.startContainer))
      local.setStart(range.startContainer, range.startOffset);
    if (word.contains(range.endContainer)) local.setEnd(range.endContainer, range.endOffset);
    const r = local.getBoundingClientRect();
    if (r.width > 0)
      rects.push([
        (r.left - area.left) / area.width,
        (r.top - area.top) / area.height,
        r.width / area.width,
        r.height / area.height,
      ]);
  }
  if (!rects.length) return null;
  return { index: +el.dataset.page, rects, quote: sel.toString().trim().slice(0, 5000) };
}
function showSelection() {
  selected = selectionInfo();
  const bar = $("selectionBar");
  bar.hidden = !selected;
  if (!selected) return;
  const r = getSelection().getRangeAt(0).getBoundingClientRect();
  bar.style.left = clamp(r.left, 8, innerWidth - bar.offsetWidth - 8) + "px";
  bar.style.top = (r.top > 105 ? r.top - 48 : Math.min(innerHeight - 50, r.bottom + 5)) + "px";
}
pdf.addEventListener("pointerup", () => requestAnimationFrame(showSelection));
document.addEventListener("selectionchange", () => {
  if (getSelection().isCollapsed) $("selectionBar").hidden = true;
});
// Copy plain text, never the invisible positioning spans or their styles.
document.addEventListener("copy", (e) => {
  const selection = getSelection();
  if (
    !is("pdf") ||
    !doc.ocr ||
    selection.isCollapsed ||
    !e.clipboardData ||
    !selection.anchorNode?.parentElement?.closest(".words") ||
    document.activeElement?.matches("input,textarea")
  )
    return;
  e.clipboardData.setData("text/plain", selection.toString().trim());
  e.preventDefault();
});
$("selectionBar").onmousedown = (e) => e.preventDefault();
$("copyWords").onclick = () => {
  toast(document.execCommand("copy") ? "已复制" : "请按 Ctrl+C 复制");
  $("selectionBar").hidden = true;
};
$("markWords").onclick = () => addSelection("highlight");
$("underlineWords").onclick = () => addSelection("underline");
$("strikeWords").onclick = () => addSelection("strike");
$("noteWords").onclick = () => addSelection("note");
async function addSelection(type) {
  if (!selected) return;
  const mark = { ...newMark(type, selected.index, selected.rects), quote: selected.quote };
  getSelection().removeAllRanges();
  $("selectionBar").hidden = true;
  if (type !== "note") {
    if (await commitMark(mark)) {
      setMode(false);
      focusMark(mark);
    }
    return;
  }
  return editNote(mark);
}

function listMarks() {
  const list = $("markList");
  list.replaceChildren();
  $("marksTitle").textContent = "全部 · " + doc.marks.length;
  updateHistory();
  const q = $("searchMarks").value.trim().toLowerCase();
  for (const m of [...doc.marks].sort(
    (a, b) => a.index - b.index || (a.rects[0]?.[1] ?? 0) - (b.rects[0]?.[1] ?? 0),
  )) {
    if (
      q &&
      ![m.body, m.quote, markLabels[m.type], String(m.index + 1)]
        .join(" ")
        .toLowerCase()
        .includes(q)
    )
      continue;
    const entry = node("entry", list);
    entry.style.borderLeftColor = m.color;
    const link = node("jumpMark", entry, "button");
    link.textContent = "第 " + (m.index + 1) + " 页  ·  " + markLabels[m.type];
    link.onclick = async () => {
      const book = doc;
      setMode(false);
      await jump(m.index);
      if (book === doc && m.rects.length) {
        revealMark = true;
        focusMark(m);
      }
    };
    const edit = node("editMark", entry, "button");
    edit.textContent = m.body || m.quote || "添加笔记…";
    edit.style.fontFamily = JSON.stringify(m.font);
    edit.title = "编辑或删除";
    edit.onclick = () => editNote(m);
  }
  if (!list.childElementCount)
    node("emptyNotes", list).textContent = q ? "没有匹配的标注" : "还没有笔记";
}
$("searchMarks").oninput = listMarks;
async function commitMark(
  item,
  remove = false,
  record = true,
  expected = doc.marks.find((m) => m.uid === item.uid) ?? null,
) {
  if (markSaving || busy || transferring) return false;
  markSaving = true;
  try {
    doc.marks = await ask("mark", {
      item,
      index: item.index,
      token: doc.token,
      delete: remove,
      expected,
    });
    if (record) {
      const { undo, redo } = doc.changes;
      undo.push({ before: expected, after: remove ? null : item });
      if (undo.length > 80) undo.shift();
      redo.length = 0;
    }
    if (remove && focused === item.uid) clearFocus();
    repaint();
    listMarks();
    return true;
  } catch (e) {
    if (!record || e.message.includes("另一窗口")) {
      doc.marks = await ask("marks", { token: doc.token });
      doc.changes.undo.length = doc.changes.redo.length = 0;
      repaint();
      listMarks();
    }
    if ($("annotation").open) $("noteTitle").textContent = "保存失败 · " + e.message;
    else toast(e.message);
    return false;
  } finally {
    markSaving = false;
  }
}
async function editNote(m) {
  if (markSaving || busy || transferring || $("annotation").open) return;
  editing = m;
  $("noteTitle").textContent = "第 " + (m.index + 1) + " 页 · " + markLabels[m.type];
  $("noteBody").placeholder = ["note", "text", "memo"].includes(m.type)
    ? "写下你的想法…"
    : "为标注添加笔记（可选）";
  $("appearance").hidden = m.type === "memo";
  $("boldNote").hidden = $("italicNote").hidden = m.type !== "text";
  $("boldNote").classList.toggle("active", !!m.bold);
  $("italicNote").classList.toggle("active", !!m.italic);
  $("noteOpacity").value = opacity(m);
  $("strokeLabel").hidden = !lined(m.type);
  $("strokeSize").replaceChildren(...[1, 2, 3, 4, 6, 8, 12].map((n) => new Option(n, n)));
  $("strokeSize").value = m.stroke || 2;
  $("noteBody").value = m.body;
  $("noteColor").value = m.color;
  $("noteSize").replaceChildren(
    ...[12, 14, 16, 18, 20, 24, 28, 32, 40].map((n) => new Option(n, n)),
  );
  $("noteSize").value = m.size;
  $("deleteNote").hidden = !doc.marks.includes(m);
  fontChoices("noteFont", m.font);
  previewNote();
  $("annotation").showModal();
  $("noteBody").focus();
  if (!fonts.length) {
    fonts = await ask("fonts");
    if (editing === m) fontChoices("noteFont", $("noteFont").value);
  }
}
function previewNote() {
  $("opacityText").textContent = $("noteOpacity").value + "%";
  $("noteBody").style.fontWeight = $("boldNote").classList.contains("active") ? "bold" : "normal";
  $("noteBody").style.fontStyle = $("italicNote").classList.contains("active")
    ? "italic"
    : "normal";
  $("noteBody").style.fontFamily = JSON.stringify($("noteFont").value);
  $("noteBody").style.fontSize = $("noteSize").value + "px";
}
$("noteOpacity").oninput = previewNote;
for (const b of [$("boldNote"), $("italicNote")])
  b.onclick = () => {
    b.classList.toggle("active");
    previewNote();
  };
$("noteFont").onchange = $("noteSize").onchange = previewNote;
$("pageNote").onclick = () => editNote(newMark("memo", doc.index, []));
$("closeNote").onclick = () => $("annotation").close();
$("annotation").onclose = () => {
  if (!$("annotation").open) editing = null;
};
$("deleteNote").onclick = async () => {
  if (await commitMark(editing, true)) $("annotation").close();
};
$("saveNote").onclick = async () => {
  const saved = editing;
  const body = $("noteBody").value.trim();
  if (!body && ["text", "memo", "note"].includes(editing.type)) {
    $("noteBody").placeholder = "请先输入内容";
    $("noteBody").focus();
    return;
  }
  if (
    await commitMark({
      ...editing,
      body,
      color: $("noteColor").value,
      font: $("noteFont").value,
      size: +$("noteSize").value,
      opacity: +$("noteOpacity").value,
      stroke: +$("strokeSize").value,
      bold: $("boldNote").classList.contains("active"),
      italic: $("italicNote").classList.contains("active"),
    })
  ) {
    $("annotation").close();
    if (doc.tool || (doc.ocr && saved.rects.length)) setMode(false);
    if (saved.rects.length && !doc.ocr) focusMark(saved);
  }
};
