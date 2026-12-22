(async () => {
  const results = { errors: [] };
  try {
    for (let n = 0; n < 120 && (!sessionReady || busy); n++) await wait(50);
    await wait(600);
    results.session = sessionData();
    results.restored = stateOfDoc();
    if (
      tabs.length !== 3 ||
      tabs[0].path !== samples[1] ||
      activeTab.path !== samples[1] ||
      doc.index !== 1 ||
      Math.abs(doc.ratio - 0.35) > 0.01 ||
      doc.zoom !== 130 ||
      !prefs.continuous
    )
      throw Error("重启后标签顺序或位置有误");
    await openDoc(samples[3]);
    if (!editor.value.includes("检验 Markdown")) throw Error("恢复文稿失败");
    editor.value += "test";
    editor.oninput();
    await showHome();
    const close = closeTab(tabFor(samples[3]));
    for (let n = 0; n < 50 && !$("confirm").open; n++) await wait(40);
    if (!$("confirm").open) throw Error("未提示保存后台标签");
    $("confirm").close("cancel");
    await close;
    if (!doc.dirty || tabs.length !== 3) throw Error("取消关闭错误");
    editor.value = doc.text;
    editor.oninput();
    await closeTab(activeTab);
    if (tabs.length !== 2) throw Error("关闭文稿失败");
    prefs.restoreTabs = false;
    await saveSession();
    results.disabled = sessionData();
    if (results.disabled.paths.length) throw Error("禁用恢复后仍保留标签");
    results.completed = true;
  } catch (e) {
    results.errors.push(e.stack || String(e));
  }
  post("report", { data: results });
  await wait(300);
  if (!doc?.dirty) leave(true);
})();
