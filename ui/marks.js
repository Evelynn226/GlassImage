// All persisted geometry is relative to the page, including ink and grouped OCR spans.
const markLabels = {
  highlight: "高亮",
  underline: "下划线",
  strike: "删除线",
  note: "批注",
  text: "文字",
  memo: "笔记",
  pen: "画笔",
  box: "矩形",
  ellipse: "椭圆",
};
const lined = (t) => ["underline", "strike", "box", "ellipse", "pen"].includes(t);
const opacity = (m) => m.opacity ?? (m.type === "highlight" ? 45 : 100);
const inks = ["#ffd042", "#66da98", "#6ab6ff", "#fc829e", "#ff6046", "#1245b0", "#242426"];
const inkFor = (type) =>
  prefs["ink_" + type] || (lined(type) ? "#ff6046" : type === "text" ? "#1245b0" : "#ffd042");
function newMark(type, index, rects) {
  return {
    uid: Date.now() + "-" + Math.random().toString(36).slice(2),
    index,
    rects,
    type,
    color: inkFor(type),
    font: prefs.pdfFont,
    size: 18,
    body: "",
  };
}
let revealMark = false,
  focused = null,
  cancelMarkDrag = null,
  lastTap = null;
const markBar = node("markBar row", document.body);
markBar.hidden = true;
function currentMark() {
  return doc?.marks?.find((m) => m.uid === focused);
}
function inkState() {
  const ink = currentMark()?.color || inkFor(doc.tool || "highlight");
  $("inkColor").value = ink;
  for (const button of $("inks").children)
    button.classList.toggle("chosen", button.dataset.ink === ink);
}
function pickInk(color) {
  const m = currentMark();
  if (m) return commitMark({ ...m, color });
  prefs["ink_" + (doc.tool || "highlight")] = color;
  persist();
  inkState();
}
function swatch(parent, color) {
  const b = node("swatch", parent, "button");
  b.style.background = color;
  b.dataset.ink = color;
  b.title = "颜色 " + color;
  b.onclick = () => pickInk(color);
}
for (const color of inks) swatch($("inks"), color);
$("inkColor").onchange = (e) => pickInk(e.target.value);
for (const color of inks.slice(0, 5)) swatch(markBar, color);
for (const [name, hint, action] of [
  ["pencil", "编辑样式和笔记 · Enter", (m) => editNote(m)],
  [
    "copy",
    "复制一份",
    (m) => {
      const clone = { ...m, uid: newMark(m.type, m.index, []).uid };
      const [x, y, w, h] = extent(m.rects);
      const copy = transformMark(
        clone,
        [x, y, w, h],
        [clamp(x + 0.03, 0, 1 - w), clamp(y + 0.03, 0, 1 - h), w, h],
      );
      commitMark(copy).then((ok) => {
        if (ok) focusMark(copy);
      });
    },
  ],
  ["trash-2", "删除 · Del", (m) => commitMark(m, true)],
]) {
  const b = node("", markBar, "button");
  b.innerHTML = icon(name);
  b.title = hint;
  b.onclick = () => {
    const m = currentMark();
    if (m) action(m);
  };
}
function clearFocus() {
  focused = null;
  revealMark = false;
  markBar.hidden = true;
  for (const el of all(".markFrame")) el.remove();
  for (const el of all(".mark.focused")) el.classList.remove("focused");
  if (is("pdf")) inkState();
}
function focusMark(m) {
  focused = m.uid;
  repaint();
}
function placeBar() {
  const frame = document.querySelector(".markFrame");
  markBar.hidden = true;
  if (!frame || cancelMarkDrag || doc?.ocr || doc?.tool || !$("drawer").hidden) return;
  const label = frame.parentNode.querySelector(".freeText.focused,.pin.focused");
  if (label && !currentMark()?.quote) {
    frame.style.width = label.offsetWidth + "px";
    frame.style.height = label.offsetHeight + "px";
  }
  if (revealMark && frame.closest(".sheet")?.dataset.page === String(currentMark()?.index)) {
    revealMark = false;
    frame.scrollIntoView({ block: "nearest", inline: "nearest" });
  }
  const r = frame.getBoundingClientRect(),
    v = pdf.getBoundingClientRect();
  if (r.bottom < v.top || r.top > v.bottom || r.left > v.right || r.right < v.left) return;
  markBar.hidden = false;
  const w = markBar.offsetWidth,
    h = markBar.offsetHeight;
  markBar.style.left = clamp(r.left + (r.width - w) / 2, v.left + 5, v.right - w - 5) + "px";
  markBar.style.top =
    clamp(r.top - h - 12 > v.top ? r.top - h - 12 : r.bottom + 12, v.top + 4, v.bottom - h - 4) +
    "px";
}
function repaint() {
  for (const el of all(".sheet")) paintMarks(el);
  inkState();
  placeBar();
}
function updateHistory() {
  $("undoMark").disabled = !doc.changes.undo.length;
  $("redoMark").disabled = !doc.changes.redo.length;
}
async function changeHistory(redo = false) {
  const changes = doc.changes,
    from = redo ? changes.redo : changes.undo,
    to = redo ? changes.undo : changes.redo;
  const change = from.at(-1);
  if (!change || markSaving || busy) return;
  const item = redo ? change.after : change.before,
    prior = redo ? change.before : change.after;
  if (await commitMark(item || prior, !item, false, prior)) {
    from.pop();
    to.push(change);
    clearFocus();
    if (item?.rects.length && !doc.ocr && !doc.tool) focusMark(item);
    updateHistory();
  }
}
$("undoMark").onclick = () => changeHistory();
$("redoMark").onclick = () => changeHistory(true);
window.addEventListener(
  "keydown",
  (e) => {
    if (
      !is("pdf") ||
      document.querySelector("dialog[open]") ||
      e.target.closest("input,textarea,select")
    )
      return;
    const k = e.key.toLowerCase(),
      m = markBar.hidden ? null : currentMark();
    const selectionKey = { h: "highlight", u: "underline", s: "strike", n: "note" }[k];
    if (k === "escape" && cancelMarkDrag) cancelMarkDrag();
    else if (cancelMarkDrag) return;
    else if (k === "escape" && (focused || doc.tool)) setMode(false);
    else if (e.ctrlKey && ["z", "y"].includes(k)) changeHistory(k === "y" || e.shiftKey);
    else if (!e.ctrlKey && !e.altKey && selectionKey && !$("selectionBar").hidden)
      addSelection(selectionKey);
    else if (m && !e.ctrlKey && k.startsWith("arrow")) {
      const frame = document.querySelector(".markFrame");
      if (!frame) return;
      const page = frame.parentElement.getBoundingClientRect();
      const bounds = frame.getBoundingClientRect();
      const step = e.shiftKey ? 10 : 1;
      const [x, y, w, h] = extent(m.rects);
      const left = clamp(
        x + ({ arrowleft: -step, arrowright: step }[k] || 0) / page.width,
        0,
        1 - bounds.width / page.width,
      );
      const top = clamp(
        y + ({ arrowup: -step, arrowdown: step }[k] || 0) / page.height,
        0,
        1 - bounds.height / page.height,
      );
      if (left !== x || top !== y) commitMark(transformMark(m, [x, y, w, h], [left, top, w, h]));
    } else if (m && k === "delete") commitMark(m, true);
    else if (m && k === "enter") editNote(m);
    else return;
    e.preventDefault();
    e.stopImmediatePropagation();
  },
  true,
);

function extent(rects) {
  let x = Infinity,
    y = Infinity,
    right = -Infinity,
    bottom = -Infinity;
  for (const [u, v, w, h] of rects) {
    x = Math.min(x, u);
    y = Math.min(y, v);
    right = Math.max(right, u + w);
    bottom = Math.max(bottom, v + h);
  }
  return [x, y, right - x, bottom - y];
}
function transformMark(m, [x, y, w, h], [u, v, width, height]) {
  const sx = w ? width / w : 1,
    sy = h ? height / h : 1;
  return {
    ...m,
    rects: m.rects.map(([a, b, c, d]) => [u + (a - x) * sx, v + (b - y) * sy, c * sx, d * sy]),
  };
}
function gesture(el, e, move, finish, abort) {
  e.preventDefault();
  el.setPointerCapture(e.pointerId);
  function release() {
    cancelMarkDrag =
      el.onpointerup =
      el.onpointermove =
      el.onlostpointercapture =
      el.onpointercancel =
        null;
    if (el.hasPointerCapture(e.pointerId)) el.releasePointerCapture(e.pointerId);
  }
  el.onpointermove = (ev) => {
    if (ev.pointerId === e.pointerId) move(ev);
  };
  el.onpointerup = (ev) => {
    if (ev.pointerId !== e.pointerId) return;
    move(ev);
    release();
    finish();
  };
  cancelMarkDrag =
    el.onpointercancel =
    el.onlostpointercapture =
      () => {
        release();
        abort();
      };
}
function beginMark(el, e) {
  if (e.button || !e.isPrimary || markSaving || cancelMarkDrag || doc.ocr || busy) return;
  const hit = e.target.closest("[data-uid]");
  if (!doc.tool) {
    if (hit)
      manipulate(
        el,
        e,
        doc.marks.find((m) => m.uid === hit.dataset.uid),
        hit.dataset.handle,
      );
    else clearFocus();
    return;
  }
  const box = el.getBoundingClientRect(),
    index = +el.dataset.page,
    type = doc.tool;
  const point = (ev) => [
    clamp((ev.clientX - box.left) / box.width, 0, 1),
    clamp((ev.clientY - box.top) / box.height, 0, 1),
  ];
  const [x, y] = point(e);
  if (type === "text" || type === "note") {
    e.preventDefault();
    editNote(
      newMark(type, index, [
        [
          Math.min(1 - (type === "text" ? 42 : 24) / box.width, x),
          Math.min(1 - 24 / box.height, y),
          0,
          0,
        ],
      ]),
    );
    return;
  }
  const draft = newMark(type, index, []);
  const points = [[x, y]],
    layer = node("annotations sketch", el);
  // Preview ink incrementally. Only normalize the stroke once on pointer release.
  let ink;
  if (type === "pen") {
    const canvas = node("", layer, "canvas"),
      scale = Math.min(2, devicePixelRatio, 4096 / Math.max(box.width, box.height));
    canvas.width = box.width * scale;
    canvas.height = box.height * scale;
    canvas.style.width = canvas.style.height = "100%";
    ink = canvas.getContext("2d");
    ink.scale(canvas.width / box.width, canvas.height / box.height);
    ink.strokeStyle = draft.color;
    ink.lineWidth = Math.max(1, box.width / 300);
    ink.lineCap = "round";
  }
  gesture(
    el,
    e,
    (ev) => {
      const [u, v] = point(ev);
      const a = Math.min(x, u),
        b = Math.min(y, v),
        w = Math.abs(x - u),
        h = Math.abs(y - v);
      if (type === "pen") {
        const [px, py] = points.at(-1);
        if (Math.hypot((u - px) * box.width, (v - py) * box.height) < 1.4) return;
        points.push([u, v]);
        ink.beginPath();
        ink.moveTo(px * box.width, py * box.height);
        ink.lineTo(u * box.width, v * box.height);
        ink.stroke();
        return;
      } else if (type === "underline" || type === "strike") {
        const height = Math.max(h, 10 / box.height);
        draft.rects = [
          [
            a,
            clamp(
              h < 10 / box.height ? y - height * (type === "strike" ? 0.5 : 1) : b,
              0,
              1 - height,
            ),
            w,
            height,
          ],
        ];
      } else draft.rects = [[a, b, w, h]];
      layer.replaceChildren();
      drawMark(layer, draft);
    },
    async () => {
      layer.remove();
      if (type === "pen") {
        const [l, t, r, s] = extent(points.map(([i, j]) => [i, j, 0, 0]));
        const width = Math.max(0.001, r),
          height = Math.max(0.001, s);
        draft.rects = [[l, t, width, height]];
        draft.points = points.map(([i, j]) => [
          +((i - l) / width).toFixed(5),
          +((j - t) / height).toFixed(5),
        ]);
      }
      const r = draft.rects[0];
      if (!r || !el.isConnected) return;
      if (type === "pen" ? points.length < 2 : r[2] * box.width < 3 || r[3] * box.height < 2)
        return;
      if ((await commitMark(draft)) && type !== "pen") {
        setMode(false);
        focusMark(draft);
      }
    },
    () => layer.remove(),
  );
}
function manipulate(el, e, m, handle) {
  if (!m) return;
  const area = el.getBoundingClientRect();
  const origin = extent(m.rects);
  const [x, y] = origin;
  const visual = el.querySelector('[data-uid="' + CSS.escape(m.uid) + '"]').getBoundingClientRect();
  const point = m.type === "text" || (m.type === "note" && !m.quote);
  const w = point ? visual.width / area.width : origin[2],
    h = point ? visual.height / area.height : origin[3];
  let temp = null;
  const layer = el.querySelector(".annotations");
  gesture(
    el,
    e,
    (ev) => {
      if (!temp && Math.hypot(ev.clientX - e.clientX, ev.clientY - e.clientY) < 3) return;
      const page = el.getBoundingClientRect();
      const dx = (ev.clientX - e.clientX + area.left - page.left) / page.width;
      const dy = (ev.clientY - e.clientY + area.top - page.top) / page.height;
      const minW = (m.type === "text" ? 40 : 6) / page.width,
        minH = 6 / page.height;
      let l = x,
        t = y,
        r = x + w,
        b = y + h;
      if (handle) {
        if (handle.includes("w")) l = clamp(x + dx, 0, r - minW);
        if (handle.includes("e")) r = clamp(r + dx, x + minW, 1);
        if (handle.includes("n")) t = clamp(y + dy, 0, b - minH);
        if (handle.includes("s")) b = clamp(b + dy, y + minH, 1);
      } else {
        l = clamp(x + dx, 0, 1 - w);
        t = clamp(y + dy, 0, 1 - h);
        r = l + w;
        b = t + h;
      }
      temp = transformMark(m, [x, y, w, h], [l, t, r - l, b - t]);
      if (m.type === "text") temp.rects = [[l, t, r - l, 0]];
      markBar.hidden = true;
      layer.querySelectorAll(".markFrame,.mark.focused").forEach((a) => a.remove());
      if (focused !== m.uid) {
        clearFocus();
        focused = m.uid;
        paintMarks(el);
        layer.querySelectorAll(".markFrame,.mark.focused").forEach((a) => a.remove());
      }
      drawMark(layer, temp);
    },
    async () => {
      if (!el.isConnected) {
        repaint();
        return;
      }
      if (temp) {
        lastTap = null;
        if (!(await commitMark(temp))) repaint();
      } else {
        const double = lastTap?.uid === m.uid && performance.now() - lastTap.time < 420;
        lastTap = double ? null : { uid: m.uid, time: performance.now() };
        focusMark(m);
        if (double) editNote(m);
      }
    },
    repaint,
  );
}
function paintMarks(el) {
  const layer = el.querySelector(".annotations");
  layer.replaceChildren();
  for (const m of doc.marks) if (m.index === +el.dataset.page && m.rects.length) drawMark(layer, m);
}
function drawMark(layer, m) {
  const active = focused === m.uid;
  const add = (kind, r) => {
    const a = node("mark " + kind, layer, "button");
    a.classList.toggle("focused", active);
    a.dataset.uid = m.uid;
    position(a, r);
    a.title = m.body || m.quote || "";
    a.setAttribute("aria-label", markLabels[m.type]);
    a.style.setProperty("--ink", m.color);
    a.style.setProperty("--stroke", "max(1px," + (m.stroke || 2) / 6 + "cqw)");
    a.style.opacity = (kind === "highlight" && m.type === "note" ? 45 : opacity(m)) / 100;
    a.onclick = (e) => {
      if (!e.detail) editNote(m);
    };
    return a;
  };
  let bounds = extent(m.rects);
  if (m.type === "note" || m.type === "text") {
    if (m.quote) for (const r of m.rects) add("highlight", r);
    const [x, y, w] = m.rects[0],
      text = m.type === "text";
    const a = add(text ? "freeText" : "pin", [text ? x : Math.min(0.94, x + w), y, 0, 0]);
    a.style.removeProperty("width");
    a.style.removeProperty("height");
    if (text) {
      a.textContent = m.body;
      a.style.fontFamily = JSON.stringify(m.font);
      a.style.fontSize = m.size / 6 + "cqw";
      a.style.fontWeight = m.bold ? "bold" : "normal";
      a.style.fontStyle = m.italic ? "italic" : "normal";
      a.style.width = w ? pct(w) : "max-content";
      a.style.maxWidth = pct(1 - x);
    } else a.innerHTML = icon("notebook-pen");
    if (!m.quote && active && layer.clientWidth) {
      bounds = [x, y, a.offsetWidth / layer.clientWidth, a.offsetHeight / layer.clientHeight];
    }
  } else if (m.type === "pen") {
    const a = add("pen", bounds);
    const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
    svg.setAttribute("viewBox", "0 0 1 1");
    svg.setAttribute("preserveAspectRatio", "none");
    const line = document.createElementNS(svg.namespaceURI, "polyline");
    line.setAttribute("points", m.points.join(" "));
    line.setAttribute("vector-effect", "non-scaling-stroke");
    svg.append(line);
    a.append(svg);
  } else for (const r of m.rects) add(m.type, r);
  if (!active) return;
  const frame = node("markFrame", layer);
  position(frame, bounds);
  const handles =
    m.type === "text" ? ["w", "e"] : m.type === "note" && !m.quote ? [] : ["nw", "ne", "sw", "se"];
  for (const dir of handles) {
    const dot = node("knob " + dir, frame);
    dot.dataset.handle = dir;
    dot.dataset.uid = m.uid;
  }
}
