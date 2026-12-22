(async () => {
  const results = { errors: [] };
  try {
    for (let i = 0; i < 200 && (!sessionReady || busy); i++) await wait(40);
    results.tabs = tabs.length;
    results.dirty = doc.dirty;
    results.caret = editor.selectionStart;
    results.initialCaret = activeTab.state.caret;
    results.draft = editor.value.endsWith("窗口分离草稿");
    if (!results.dirty || !results.draft || results.tabs !== 1 || results.caret !== 6)
      throw Error("新窗口的草稿或插入点不正确");
    if (!(await save())) throw Error("分离后保存失败");
    results.saved = true;
  } catch (error) {
    results.errors.push(String(error));
  }
  post("report", { data: results });
  await wait(150);
  if (!doc?.dirty) leave(true);
  else post("quit");
})();
