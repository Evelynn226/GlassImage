(async () => {
  const results = { errors: [] };
  const receiveNormal = window.receive;
  window.receive = (m) => {
    if (m.event === "firstPaint") results.reveal = m;
    else receiveNormal(m);
  };
  const saveReport = () => post("report", { data: results });
  const shot = async (name) => {
    await wait(300);
    post("shot", { name });
    await wait(280);
  };
  window.addEventListener("error", (e) => {
    results.errors.push(e.message);
    saveReport();
  });
  window.addEventListener("unhandledrejection", (e) => {
    results.errors.push(String(e.reason));
    saveReport();
  });
  try {
    const until = async (test, msg, timeout = 7000) => {
      const start = performance.now();
      while (!test()) {
        if (performance.now() - start > timeout) throw Error(msg);
        await wait(40);
      }
    };
    results.first = await ask("status");
    await until(() => getComputedStyle(root).getPropertyValue("--wash").trim() !== "1", "玻璃首帧");
    results.wash = performance.now();
    await wait(1500);
    results.glass = await ask("status");
    results.covers = all(".cover img").length;
    results.size = [innerWidth, innerHeight];
    saveReport();
    await shot("shelf");
    results.heading = getComputedStyle(document.querySelector("#hero h1")).fontFamily;
    await until(
      () =>
        $("updateStatus").textContent.includes("GitHub") &&
        !$("checkUpdates").disabled &&
        !$("releases").hidden,
      "自动检查更新",
      15000,
    );
    results.automatic = $("updateStatus").textContent;
    await drawer();
    $("uiFont").value = "SimSun";
    $("uiFont").dispatchEvent(new Event("input"));
    results.fonts = [root, document.querySelector("#hero h1"), $("brand")].map(
      (el) => getComputedStyle(el).fontFamily,
    );
    if (results.fonts.some((f) => !f.includes("SimSun"))) throw Error("全局字体未应用");
    $("uiFont").value = "";
    $("uiFont").dispatchEvent(new Event("input"));
    await drawer();
    $("aboutBtn").click();
    await $("checkUpdates").onclick();
    results.update = $("updateStatus").textContent;
    await shot("about");
    $("closeAbout").click();
    await openDoc(samples[0]);
    await shot("book");
    results.chapter = epub.innerText.slice(0, 60);
    prefs.cols = 3;
    prefs.size = 26;
    typography();
    layoutText();
    results.columns = getComputedStyle(epub).columnCount;
    await drawer();
    await shot("prefs");
    await drawer();
    results.spreads = [];
    epub.innerHTML = epub.innerHTML.repeat(15) + '<p id="lastLine">结尾</p>';
    for (let cols of [1, 2, 3]) {
      prefs.cols = cols;
      doc.ratio = 0;
      layoutText();
      const last = doc.last;
      showSpread(0, false);
      $("next").click();
      await wait(540);
      const advanced = {
        spread: doc.spread,
        left: epub.scrollLeft,
        firstLine: epub.firstElementChild.getBoundingClientRect().left,
      };
      for (let k = 0; k < 4; k++) turn(1);
      await wait(550);
      results.spreads.push({ cols, advanced, rapid: epub.scrollLeft, spread: doc.spread });
      turn(-1);
      if (doc.spread !== 4 || Math.abs(epub.scrollLeft - 4 * advanced.left) > 4)
        throw new Error("EPUB 回翻位置错误");
      showSpread(last, false);
      let box = $("lastLine").getBoundingClientRect(),
        area = epub.getBoundingClientRect();
      results.spreads.push({
        cols,
        last,
        endVisible: box.left >= area.left - 1 && box.right <= area.right + 1,
        offset: epub.scrollLeft,
        expected: (epub.clientWidth + 64) * last,
      });
    }
    prefs.cols = 2;
    prefs.size = 19;
    typography();
    await chapter(1);
    results.second = epub.innerText.slice(0, 30);
    await openDoc(samples[1]);
    $("dual").click();
    await wait(900);
    results.pdf = all("#spread .base").map((im) => im.naturalWidth);
    $("ocr").click();
    const page2 = '.sheet[data-page="1"] ';
    await until(() => all(page2 + ".word").length > 12, "OCR on page 2");
    const words = all(page2 + ".word");
    results.ocr = words.map((w) => w.textContent).join("");
    const sun = words.find((w) => w.textContent.trim() === "太");
    const range = document.createRange();
    range.setStart(sun.firstChild, 0);
    range.setEndAfter(sun.nextElementSibling);
    getSelection().removeAllRanges();
    getSelection().addRange(range);
    showSelection();
    results.selection = selected;
    const clipboardData = new DataTransfer();
    document.dispatchEvent(new ClipboardEvent("copy", { clipboardData, cancelable: true }));
    results.copy = clipboardData.getData("text/plain");
    if (results.copy !== "太阳") throw Error("选词复制内容错误");
    await shot("selection");
    if (!selected?.quote.includes("太阳")) throw Error("OCR selection failed");
    await addSelection("highlight");
    await toggleStudy();
    await wait(300);
    await editNote(newMark("text", 1, [[0.17, 0.6, 0, 0]]));
    $("noteFont").add(new Option("超长字体名称".repeat(32), "testlong"));
    $("noteFont").value = "testlong";
    $("noteSize").value = "40";
    previewNote();
    $("noteBody").value = "测试内容 ".repeat(25);
    $("noteBody").focus();
    await frame();
    const dlg = $("annotation"),
      rect = dlg.getBoundingClientRect();
    results.dialog = {
      width: dlg.clientWidth,
      scroll: dlg.scrollWidth,
      left: dlg.scrollLeft,
      clipped: all("#annotation > *,#annotation .row > *").some((el) => {
        if (el.hidden) return false;
        const r = el.getBoundingClientRect();
        return r.left < rect.left - 1 || r.right > rect.right + 1;
      }),
    };
    await shot("dialog");
    if (results.dialog.clipped || dlg.scrollWidth > dlg.clientWidth + 1 || dlg.scrollLeft)
      throw Error("标注窗口溢出");
    $("noteSize").value = "18";
    $("noteBody").value = "学习 · Morning light";
    $("noteFont").value = "SimHei";
    await $("saveNote").onclick();
    await editNote(newMark("note", 0, [[0.25, 0.7, 0, 0]]));
    $("noteBody").value = "标记封面";
    await $("saveNote").onclick();
    setMode(false);
    const testPage = document.querySelector(page2.trim());
    // Drive the same down / move / up handlers with page-local coordinates.
    async function drag(sheet, target, dx, dy) {
      const r = target.getBoundingClientRect(),
        b = sheet.getBoundingClientRect();
      const start = {
        target,
        clientX: r.left + r.width / 2,
        clientY: r.top + r.height / 2,
        isPrimary: true,
        pointerId: 71,
        preventDefault() {},
      };
      const end = {
        ...start,
        clientX: start.clientX + b.width * dx,
        clientY: start.clientY + b.height * dy,
      };
      sheet.setPointerCapture = () => {};
      sheet.onpointerdown(start);
      sheet.onpointermove(end);
      sheet.onpointerup(end);
      delete sheet.setPointerCapture;
      await until(() => !markSaving, "等待标注持久化");
    }
    const rounded = (n) => Math.round(n * 100);
    results.changes = [];
    for (const [i, selector] of [
      [0, ".highlight"],
      [1, ".freeText"],
      [2, ".pin"],
    ]) {
      const target = document.querySelector(selector);
      const old = doc.marks[i];
      await drag(target.closest(".sheet"), target, 0.08, 0.07);
      if (rounded(doc.marks[i].rects[0][0] - old.rects[0][0]) !== 8)
        throw Error("移动失败 " + selector + " " + $("toast").textContent);
      await changeHistory();
      if (rounded(doc.marks[i].rects[0][0] - old.rects[0][0]) !== 0)
        throw Error("撤销失败 " + selector);
      await changeHistory(true);
      if (rounded(doc.marks[i].rects[0][1] - old.rects[0][1]) !== 7)
        throw Error("重做失败 " + selector);
      results.changes.push(selector);
    }
    for (const type of ["pen", "box", "ellipse", "strike", "underline", "highlight"]) {
      setMode(false, false, type);
      await drag(testPage, testPage, 0.23, 0.085);
      const mark = doc.marks.at(-1);
      if (mark.type !== type) throw Error("创建失败 " + type);
      setMode(false);
      focusMark(mark);
      await drag(testPage, testPage.querySelector(".se"), 0.1, 0.05);
      if (rounded(doc.marks.at(-1).rects[0][2]) !== 33)
        throw Error("缩放失败 " + type + " " + $("toast").textContent);
      await pickInk("#fc829e");
      if (doc.marks.at(-1).color !== "#fc829e") throw Error("修改颜色失败");
      if (type === "pen") await shot("inktest");
      await commitMark(doc.marks.at(-1), true);
      results.changes.push(type);
    }
    focusMark(doc.marks[1]);
    const left = doc.marks[1].rects[0][0];
    document.body.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowRight", bubbles: true }));
    await until(() => !markSaving, "微调标注");
    if (!(doc.marks[1].rects[0][0] > left)) throw Error("方向键无法移动文字");
    await changeHistory();
    await shot("pdf");
    $("reflow").click();
    await until(() => all(".reflowText").length === 2, "PDF 纯文本");
    $("pdfFont").value = "SimSun";
    $("pdfFont").dispatchEvent(new Event("change"));
    results.reflow = getComputedStyle(document.querySelector(".reflowText")).fontFamily;
    await shot("reflow");
    await openDoc(samples[1]);
    results.reopen = doc.marks;
    if (doc.marks.length !== 3 || !document.querySelector(".freeText"))
      throw Error("PDF marks missing");
    await commitMark(doc.marks[2], true);
    $("pageNote").click();
    $("noteBody").value = "复习";
    await $("saveNote").onclick();
    if (doc.marks.length !== 3 || doc.marks[2].type !== "memo") throw Error("本页笔记保存失败");
    zoom(240);
    await until(() => all(".cell img").length > 0, "tiles");
    await wait(650);
    results.tiles = all(".cell img").map((i) => [i.naturalWidth, i.naturalHeight]);
    results.pageBox = all(".sheet").map((i) => [i.clientWidth, i.clientHeight]);
    await shot("tiles");
    zoom(-240);
    await wait(300);
    saveReport();
    zoom(30);
    await wait(500);
    let frameTimes = [];
    for (let n = 0; n < 46; n++) {
      if (n % 12 === 0) zoom(n % 24 === 0 ? 10 : -10);
      frameTimes.push(await frame());
    }
    results.animationFps = Math.round(45000 / (frameTimes[45] - frameTimes[0]));
    const start = performance.now();
    const old = $("spread");
    turn(1);
    while ($("spread") === old && performance.now() - start < 3000) await frame();
    results.flipMs = Math.round(performance.now() - start);
    await wait(800);
    results.page = doc.index;
    results.zoom = doc.zoom;
    $("continuous").click();
    await wait(450);
    pdf.scrollTop = rollStep * 0.68;
    await wait(360);
    results.continuous = {
      row: doc.index,
      rows: all(".sheetRow").length,
      images: all(".pageSlot .base").map((i) => i.naturalWidth),
    };
    await shot("continuous");
    results.continuous.sheets = all(".pageSlot .sheet").map((el) => [
      el.offsetWidth,
      el.offsetHeight,
    ]);
    if (!wheelPassive || results.continuous.sheets.some(([w, h]) => w < 100 || h < 100))
      throw Error("PDF page layout");
    $("ocr").click();
    $("language").value = "en";
    $("language").dispatchEvent(new Event("change"));
    await until(() => all('.sheet[data-page="2"] .word').length > 6, "English OCR");
    results.english = all('.sheet[data-page="2"] .word')
      .map((w) => w.textContent)
      .join("");
    if (!results.english.includes("morning light")) throw Error("English selection");
    $("ocr").click();
    $("dual").click();
    await wait(500);
    pdf.scrollTop = rollStep * 1.7;
    await wait(400);
    results.singleScroll = {
      index: doc.index,
      top: pdf.scrollTop,
      step: rollStep,
      images: all(".pageSlot .base").length,
    };
    $("continuous").click();
    await wait(500);
    results.singleBack = all("#spread .base").map((i) => i.naturalWidth);
    saveReport();
    await openDoc(samples[3]);
    await shot("editor");
    const oldMd = editor.value;
    let dir = doc.path.slice(0, doc.path.lastIndexOf("\\") + 1);
    const path = dir + "测试 图.png";
    editor.value = [
      "![一](测试%20图.png)",
      "![二](<" + path + ">)",
      "![三](<file:///" + path.replaceAll("\\", "/") + ">)",
      '<img src="./测试 图.png">',
      "![五](../other.png)",
      "![六](" + path + ")",
      "![七](测试 图.png)",
    ].join("\n\n");
    preview();
    for (const im of all("#preview img")) im.loading = "eager";
    await wait(700);
    results.images = all("#preview img").map((i) => [
      i.naturalWidth,
      i.getAttribute("src")?.split("/").pop(),
    ]);
    await shot("images");
    editor.value = [
      '<p align="center"><img src="测试 图.png" alt="" width="84"></p>',
      '<img src="测试 图.png" height="46">',
      '<img src="测试 图.png" width="48" height="32">',
      '<img src="测试 图.png" width="50%">',
      '<img src="测试 图.png" style="width:64px;position:fixed" onerror="alert(1)">',
      '<img src="测试 图.png" width="9000">',
    ].join("\n\n");
    preview();
    const sized = all("#preview img");
    for (const im of sized) im.loading = "eager";
    await Promise.all(sized.map((im) => im.decode()));
    await frame();
    results.dimensions = sized.map((im) => [im.width, im.height]);
    const [logo, tall, both, half, styled, wide] = sized;
    const center = (el) => el.getBoundingClientRect().left + el.getBoundingClientRect().width / 2;
    const parent = half.parentElement;
    const style = getComputedStyle(parent);
    const inner =
      parent.clientWidth - parseFloat(style.paddingLeft) - parseFloat(style.paddingRight);
    results.centerOffset = Math.abs(center(logo) - center(logo.parentElement));
    await shot("dimensions");
    if (
      logo.width !== 84 ||
      logo.height !== 84 ||
      results.centerOffset > 1 ||
      tall.height !== 46 ||
      tall.width !== 46 ||
      both.width !== 48 ||
      both.height !== 32 ||
      Math.abs(half.width * 2 - inner) > 2 ||
      styled.width !== 64 ||
      styled.style.position ||
      styled.hasAttribute("onerror") ||
      wide.width > previewBox.clientWidth
    )
      throw new Error("Markdown 图片尺寸、居中或样式过滤错误");
    editor.value = oldMd;
    editor.setSelectionRange(oldMd.length, oldMd.length);
    receive({ event: "drop", paths: [path, dir + "..\\other.png"] });
    await until(() => editor.value.includes("![测试 图]("), "图片拖入失败");
    await wait(400);
    results.dropped = editor.value.slice(oldMd.length);
    if (!doc.dirty || !results.dropped.includes("%20") || !results.dropped.includes("other.png"))
      throw Error("插图路径错误");
    const inserted = all("#preview img").slice(-2);
    for (const image of inserted) image.loading = "eager";
    await Promise.all(inserted.map((img) => img.decode()));
    results.insertedImages = inserted.map((img) => img.naturalWidth);
    if (inserted.length !== 2 || inserted.some((img) => img.naturalWidth !== 512))
      throw Error("自动插图未显示");
    const draft = editor.value;
    await openDoc(samples[1]);
    results.tabPdf = { index: doc.index, zoom: doc.zoom, ratio: doc.ratio };
    await openDoc(samples[3]);
    if (editor.value !== draft || !doc.dirty || tabs.length !== 3)
      throw Error("切换标签丢失编辑或出现重复");
    await shot("tabs");
    editor.value = oldMd;
    saveReport();
    editor.value += '\n\n## 检验 Markdown **排版**\n<img src="bad" onerror="alert(1)">';
    editor.oninput();
    await shot("md");
    results.markdown = [
      previewBox.querySelector("h2:last-of-type")?.textContent,
      previewBox.querySelectorAll("[onerror]").length,
    ];
    await save();
    await leave(false);
    await openDoc(samples[3]);
    results.saved = editor.value.includes("检验 Markdown");
    prefs.dark = false;
    await look();
    await shot("light");
    editor.value += "\n窗口分离草稿";
    editor.oninput();
    editor.setSelectionRange(6, 6);
    const draftTab = activeTab;
    await openDoc(samples[1]);
    results.originalCaret = draftTab.state.caret;
    await detachTab(draftTab);
    if (tabs.includes(draftTab) || !is("pdf"))
      throw Error("分离后台文稿失败 " + $("toast").textContent);
    await wait(900);
    await openDoc(samples[3]);
    results.transferred = editor.value.endsWith("窗口分离草稿");
    if (!results.transferred) throw Error("新窗口未保存草稿");
    await leave(false);
    results.glassEnd = await ask("status");
    receive({ event: "drop", paths: ["no.txt", samples[2]] });
    await wait(750);
    results.drop = doc?.title;
    if (results.images.length !== 7 || results.images.some((r) => r[0] !== 512))
      throw new Error("MD 图片未全部加载");
    if (
      results.spreads.some((e) =>
        e.advanced
          ? e.advanced.left <= 0 || e.rapid < 4 * e.advanced.left || e.spread !== 5
          : !e.endVisible,
      )
    )
      throw new Error("EPUB 页面未移动");
    if (
      results.continuous.images.length !== 4 ||
      results.singleScroll.index !== 2 ||
      results.singleBack.length !== 1
    )
      throw new Error("PDF 连续视图异常");
    if (
      !results.saved ||
      results.drop !== "夜空漫游" ||
      document.querySelector("footer").innerText.includes("rf-glass")
    )
      throw new Error("保存、拖放或页脚检查失败");
    const lastTab = tabs.at(-1);
    await moveTab(lastTab, 0);
    if (tabs[0] !== lastTab || sessionData().paths[0] !== lastTab.path) throw Error("向左移动失败");
    await moveTab(lastTab, tabs.length - 1);
    if (tabs.at(-1) !== lastTab) throw Error("向右移动失败");
    results.tabs = sessionData();
    if (tabs.length !== 4 || sessionData().active !== samples[2]) throw Error("标签状态错误");
    await closeTab(tabs[0]);
    if (tabs.length !== 3) throw Error("标签关闭失败");
    await openDoc(samples[1]);
    if (!prefs.continuous) $("continuous").click();
    await wait(450);
    pdf.scrollTop = rollStep * 1.35;
    await wait(300);
    results.restoreTarget = { path: doc.path, index: doc.index, zoom: doc.zoom, ratio: doc.ratio };
    if (doc.index !== 1 || Math.abs(doc.ratio - 0.35) > 0.01) throw Error("待恢复页码错误");
    await saveSession();
    results.completed = true;
  } catch (e) {
    results.errors.push(e.stack || String(e));
  }
  saveReport();
  await wait(400);
  leave(true);
})();
