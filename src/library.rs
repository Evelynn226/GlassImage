use crate::{
    resources::{Resources, Source},
    s,
};
use anyhow::{Context, Result, bail, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use folio_epub::Book;
use paper::Pdf;
use serde_json::{Value, json};
use std::sync::Arc;
use std::{
    fs::{self, File},
    io::{BufReader, Cursor, Write},
    path::{Path, PathBuf},
};

pub fn atomic(path: &Path, data: &[u8]) -> Result<()> {
    let mut tmp = tempfile::NamedTempFile::new_in(path.parent().context("路径无效")?)?;
    tmp.write_all(data)?;
    tmp.as_file().sync_all()?;
    tmp.persist(path)
        .context("无法替换文件，可能只读或正被占用")?;
    Ok(())
}
pub fn read(p: &Path) -> Value {
    fs::read(p)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or(Value::Null)
}
// Filter only unchanged stock copies from older builds. Preserve user edits and annotations.
pub fn load_shelf(dir: &Path) -> Value {
    let mut shelf = read(&dir.join("shelf.json"));
    if let Some(items) = shelf.as_object_mut() {
        use sha2::{Digest, Sha256};
        let notes = read(&dir.join("annotations.json"));
        for (name, hash) in [
            (
                "渡口与灯.epub",
                "d8d5b06bbb0fd1e1a67fb4b493e323b61c01d199351a2ffb2fbed183a549b9ee",
            ),
            (
                "旷野来信.pdf",
                "128a24ebceb8fa993621287916fc74b260839cd1f98080cab75efeb9c1fb030e",
            ),
            (
                "夜空漫游.epub",
                "c0953e10a9d29da42e3e89def9c8ce35944ff59fa0277417e40fb87b4afd6b80",
            ),
            (
                "阅读札记.md",
                "e868090ab15c3efb29fae904186e3e72db34d1b89834aab29c69ba727a3d1bba",
            ),
        ] {
            let path = dir.join("示例").join(name);
            let key = path.to_string_lossy();
            if !items.contains_key(key.as_ref())
                || notes[key.to_lowercase()]
                    .as_array()
                    .is_some_and(|a| !a.is_empty())
            {
                continue;
            }
            if !path.exists()
                || (fs::metadata(&path).is_ok_and(|m| m.len() < 1_000_000)
                    && fs::read(&path).is_ok_and(|bytes| {
                        Sha256::digest(bytes)
                            .iter()
                            .enumerate()
                            .all(|(i, b)| u8::from_str_radix(&hash[2 * i..2 * i + 2], 16) == Ok(*b))
                    }))
            {
                items.remove(key.as_ref());
            }
        }
    }
    shelf
}

#[cfg(feature = "qa")]
pub fn samples(dir: &Path) -> Result<Vec<PathBuf>> {
    let books = dir.join("测试资料");
    fs::create_dir_all(&books)?;
    let mut files = vec![];
    for (name, bytes) in [
        (
            "渡口与灯.epub",
            include_bytes!("../tests/fixtures/渡口与灯.epub").as_slice(),
        ),
        (
            "旷野来信.pdf",
            include_bytes!("../tests/fixtures/旷野来信.pdf"),
        ),
        (
            "夜空漫游.epub",
            include_bytes!("../tests/fixtures/夜空漫游.epub"),
        ),
        (
            "阅读札记.md",
            include_bytes!("../tests/fixtures/阅读札记.md"),
        ),
    ] {
        let p = books.join(name);
        if !p.exists() {
            atomic(&p, bytes)?;
        }
        files.push(p);
    }
    Ok(files)
}
type Epub = Book<BufReader<File>>;
enum Doc {
    Pdf(Arc<Pdf>, PathBuf),
    Epub(Box<Epub>),
    Md { path: PathBuf, original: String },
}
#[derive(Default)]
pub struct Library {
    doc: Option<Doc>,
    suspended: std::collections::HashMap<u64, Doc>,
    token: u64,
    resources: Resources,
}
fn kind(p: &Path) -> String {
    p.extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase()
}
fn png(bytes: &[u8]) -> Value {
    json!(format!("data:image/png;base64,{}", STANDARD.encode(bytes)))
}
fn book(path: &Path) -> Result<Epub> {
    Book::open(BufReader::new(File::open(path)?))
}
pub fn cover(p: &Path) -> Result<Value> {
    match kind(p).as_str() {
        "epub" => {
            let b = book(p)?;
            let Some(c) = b.cover() else {
                return Ok(Value::Null);
            };
            let mut img = image::ImageReader::new(Cursor::new(&c.bytes)).with_guessed_format()?;
            let mut limits = image::Limits::default();
            limits.max_alloc = Some(96 << 20);
            limits.max_image_height = Some(7500);
            limits.max_image_width = Some(7500);
            img.limits(limits);
            let mut out = Cursor::new(Vec::new());
            img.decode()?
                .thumbnail(330, 460)
                .write_to(&mut out, image::ImageFormat::Png)?;
            Ok(png(out.get_ref()))
        }
        "pdf" => Ok(png(&Pdf::open(p)?.png(0, 460)?)),
        _ => Ok(Value::Null),
    }
}
impl Library {
    pub fn new(resources: Resources) -> Self {
        Self {
            resources,
            ..Self::default()
        }
    }
    // Only dirty Markdown buffers need a retained disk baseline. Other tabs are lazy.
    fn suspend(&mut self, request: &Value) {
        if let Some(old @ Doc::Md { .. }) = self.doc.take()
            && request["keep"] == true
        {
            self.suspended.insert(self.token, old);
        }
    }
    pub fn work(&mut self, dir: &Path, v: &Value) -> Result<Value> {
        let p = Path::new(s(v, "path"));
        let index = v["index"].as_u64().unwrap_or_default() as u32;
        match s(v, "op") {
            "preferences" | "shelf" | "session" => {
                let file = dir.join(format!("{}.json", s(v, "op")));
                if v["op"] == "shelf" {
                    let _lock = lock(dir)?;
                    let mut all = read(&file);
                    if !all.is_object() {
                        all = json!({})
                    }
                    all[s(v, "path")] = v["data"].clone();
                    atomic(&file, &serde_json::to_vec(&all)?)?;
                } else if v["op"] == "preferences" {
                    let mut data = read(&file);
                    if let (Some(all), Some(patch)) = (data.as_object_mut(), v["patch"].as_object())
                    {
                        for (k, value) in patch {
                            if value.is_null() {
                                all.remove(k);
                            } else {
                                all.insert(k.clone(), value.clone());
                            }
                        }
                    } else {
                        data = v["data"].clone();
                    }
                    atomic(&file, &serde_json::to_vec(&data)?)?;
                } else {
                    atomic(&file, &serde_json::to_vec(&v["data"])?)?;
                }
                return Ok(Value::Null);
            }
            "baseline" => {
                let id = v["token"].as_u64().context("缺少草稿编号")?;
                let source = if self.token == id && self.doc.is_some() {
                    self.doc.as_ref()
                } else {
                    self.suspended.get(&id)
                };
                let Some(Doc::Md { path, original }) = source else {
                    bail!("未找到草稿")
                };
                ensure!(path == p, "草稿路径不匹配");
                return Ok(json!(original));
            }
            "forget" => {
                if let Some(id) = v["token"].as_u64() {
                    self.suspended.remove(&id);
                }
                return Ok(Value::Null);
            }
            "open" => {
                let (doc, mut meta) = if let Some(id) = v["resume"].as_u64() {
                    let Some(Doc::Md { path, original }) = self.suspended.get(&id) else {
                        bail!("草稿已关闭")
                    };
                    ensure!(path == p, "草稿路径不一致");
                    let meta = json!({"type":"md","text":original.trim_start_matches('\u{feff}')});
                    (self.suspended.remove(&id).unwrap(), meta)
                } else {
                    match kind(p).as_str() {
                        "pdf" => {
                            let b = Pdf::open(p)?;
                            let n = b.count()?;
                            ensure!(n > 0, "PDF 没有页面");
                            let aspect = b.aspect(0)?.clamp(0.12, 8.0);
                            (
                                Doc::Pdf(Arc::new(b), p.to_owned()),
                                json!({"type":"pdf","count":n,"aspect":aspect}),
                            )
                        }
                        "epub" => {
                            let b = book(p)?;
                            let meta = json!({"type":"epub","title":b.title,"author":b.author,"toc":b.toc,"chapters":b.chapters,"count":b.chapters.len()});
                            (Doc::Epub(Box::new(b)), meta)
                        }
                        "md" | "markdown" => {
                            ensure!(fs::metadata(p)?.len() <= 16 << 20, "Markdown 大于 16 MiB");
                            let original =
                                fs::read_to_string(p).context("请使用 UTF-8 编码的 Markdown")?;
                            if let Some(expected) = v["baseline"].as_str() {
                                ensure!(original == expected, "文档在磁盘上已修改，请先另存草稿");
                            }
                            let meta =
                                json!({"type":"md","text":original.trim_start_matches('\u{feff}')});
                            (
                                Doc::Md {
                                    path: p.to_owned(),
                                    original,
                                },
                                meta,
                            )
                        }
                        _ => bail!("支持 PDF、EPUB、MD 和 Markdown 文件"),
                    }
                };
                self.suspend(v);
                self.token += 1;
                meta["token"] = json!(self.token);
                self.resources.set(
                    self.token,
                    match &doc {
                        Doc::Pdf(pdf, _) => Some(Source::Pdf(pdf.clone())),
                        Doc::Md { path, .. } => Some(Source::Markdown(path.clone())),
                        _ => None,
                    },
                );
                self.doc = Some(doc);
                return Ok(meta);
            }
            "release" => {
                self.resources.set(self.token, None);
                self.suspend(v);
                return Ok(Value::Null);
            }
            _ => {}
        }
        ensure!(v["token"] == self.token, "文档已切换");
        match (s(v, "op"), self.doc.as_mut()) {
            ("chapter", Some(Doc::Epub(b))) => Ok(json!(b.chapter(index as usize)?)),
            ("marks", Some(Doc::Pdf(_, path))) => marks(dir, path, v),
            ("mark", Some(Doc::Pdf(b, path))) => {
                ensure!(index < b.count()?, "标注页码无效");
                marks(dir, path, v)
            }
            ("save", Some(Doc::Md { path, original })) => {
                let _lock = lock(dir)?;
                let dest = if p.as_os_str().is_empty() {
                    path.as_path()
                } else {
                    p
                };
                ensure!(
                    matches!(kind(dest).as_str(), "md" | "markdown"),
                    "请选择 .md 或 .markdown 文件"
                );
                if dest == path {
                    ensure!(
                        fs::read_to_string(dest).ok().as_ref() == Some(original),
                        "磁盘文件已经改变，请另存为以保留更改"
                    );
                }
                let mut text = s(v, "text").to_owned();
                if original.contains("\r\n") {
                    text = text.replace("\r\n", "\n").replace('\n', "\r\n");
                }
                if original.starts_with('\u{feff}') {
                    text.insert(0, '\u{feff}');
                }
                atomic(dest, text.as_bytes())?;
                *path = dest.to_owned();
                self.resources
                    .set(self.token, Some(Source::Markdown(path.clone())));
                *original = text;
                Ok(json!(path))
            }
            _ => bail!("此操作不适用于当前文档"),
        }
    }
}
fn lock(dir: &Path) -> Result<File> {
    let f = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join("shelf.lock"))?;
    f.lock()?;
    Ok(f)
}

// Merge each edit under a lock so two reader windows do not replace one another's notes.
fn marks(dir: &Path, path: &Path, v: &Value) -> Result<Value> {
    let _lock = lock(dir)?;
    let file = dir.join("annotations.json");
    let key = path.to_string_lossy().to_lowercase();
    let mut store: Value = if file.try_exists()? {
        serde_json::from_slice(&fs::read(&file)?).context("批注库读取失败，已保留原文件")?
    } else {
        json!({})
    };
    ensure!(store.is_object(), "批注库格式错误");
    if store[&key].is_null() {
        store[&key] = json!([])
    }
    let entries = store[&key].as_array_mut().context("批注格式错误")?;
    if v["op"] == "mark" {
        let item = &v["item"];
        ensure!(
            !s(item, "uid").is_empty() && v["index"] == item["index"] && item["index"].is_u64(),
            "批注无效"
        );
        let position = entries.iter().position(|n| n["uid"] == item["uid"]);
        if let Some(expected) = v.get("expected") {
            ensure!(
                position.map(|i| &entries[i]).unwrap_or(&Value::Null) == expected,
                "另一窗口已修改该标注，请重新载入后再试"
            );
        }
        if let Some(i) = position {
            if v["delete"] == true {
                entries.remove(i);
            } else {
                entries[i] = item.clone();
            }
        } else if v["delete"] != true {
            entries.push(item.clone())
        }
        atomic(&file, &serde_json::to_vec(&store)?)?;
    }
    Ok(store[&key].take())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn annotations_survive_reopen_and_merge() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let p = Path::new(r"D:\books\sample.pdf");
        let write = |uid: &str, delete: bool| {
            marks(
                dir.path(),
                p,
                &json!({"op":"mark","item":{"uid":uid,"index":0},"index":0,"delete":delete}),
            )
        };
        write("a", false)?;
        write("b", false)?;
        assert_eq!(write("a", false)?.as_array().unwrap().len(), 2);
        write("b", true)?;
        assert_eq!(marks(dir.path(), p, &json!({}))?[0]["uid"], "a");
        assert_eq!(
            marks(dir.path(), Path::new("other.pdf"), &json!({}))?,
            json!([])
        );
        Ok(())
    }
    #[test]
    fn stale_geometry_cannot_replace_a_second_windows_edit() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = Path::new("test.pdf");
        let first = json!({"uid":"A","index":1,"rects":[[0.131,0.723,0.1134,0.04]]});
        let mut moved = first.clone();
        moved["rects"][0][0] = json!(0.777);
        let edit = |expected: &Value, item: &Value| {
            marks(
                dir.path(),
                path,
                &json!({"op":"mark","index":1,"expected":expected,"item":item}),
            )
        };
        edit(&Value::Null, &first)?;
        edit(&first, &moved)?;
        assert!(edit(&first, &first).is_err());
        assert_eq!(marks(dir.path(), path, &json!({}))?[0], moved);
        Ok(())
    }
    #[test]
    fn transfer_checks_disk_even_for_a_suspended_draft() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("draft.md");
        fs::write(&path, "before")?;
        let mut from = Library::default();
        let mut to = Library::default();
        let meta = from.work(dir.path(), &json!({"op":"open","path":path}))?;
        from.work(dir.path(), &json!({"op":"release","keep":true}))?;
        let baseline = from.work(
            dir.path(),
            &json!({"op":"baseline","path":path,"token":meta["token"]}),
        )?;
        let request = json!({"op":"open","path":path,"baseline":baseline});
        assert_eq!(to.work(dir.path(), &request)?["text"], "before");
        fs::write(&path, "external")?;
        assert!(to.work(dir.path(), &request).is_err());
        assert_eq!(
            from.work(
                dir.path(),
                &json!({"op":"open","path":path,"resume":meta["token"]})
            )?["text"],
            "before"
        );
        assert_eq!(fs::read_to_string(&path)?, "external");
        Ok(())
    }
    #[test]
    fn sample_filter_protects_modified_and_annotated_files() -> Result<()> {
        let d = tempfile::tempdir()?;
        let directory = d.path().join("示例");
        fs::create_dir_all(&directory)?;
        let md = directory.join("阅读札记.md");
        let pdf = directory.join("旷野来信.pdf");
        fs::write(&md, include_bytes!("../tests/fixtures/阅读札记.md"))?;
        fs::write(&pdf, include_bytes!("../tests/fixtures/旷野来信.pdf"))?;
        let path = |p: &Path| p.to_string_lossy().to_string();
        let shelf = json!({path(&md):{"index":3},path(&pdf):{"index":2}});
        fs::write(d.path().join("shelf.json"), shelf.to_string())?;
        assert_eq!(load_shelf(d.path()), json!({}));
        fs::write(&md, "用户编辑的内容")?;
        fs::write(
            d.path().join("annotations.json"),
            json!({path(&pdf).to_lowercase():[{"index":1}]}).to_string(),
        )?;
        assert_eq!(load_shelf(d.path()), shelf);
        Ok(())
    }
    #[test]
    fn suspended_draft_keeps_original_disk_baseline() -> Result<()> {
        let d = tempfile::tempdir()?;
        let p = d.path().join("test.md");
        fs::write(&p, "one")?;
        let mut lib = Library::default();
        let open = json!({"op":"open","path":p});
        let a = lib.work(d.path(), &open)?;
        lib.work(d.path(), &json!({"op":"release","keep":true}))?;
        fs::write(&p, "two")?;
        let b = lib.work(d.path(), &json!({"op":"open","resume":a["token"],"path":p}))?;
        assert_eq!(b["text"], "one");
        assert!(
            lib.work(
                d.path(),
                &json!({"op":"save","token":b["token"],"text":"edited"})
            )
            .is_err()
        );
        assert_eq!(fs::read_to_string(p)?, "two");
        Ok(())
    }
    #[test]
    fn markdown_preserves_bom_and_crlf_and_checks_disk() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let dir = temp.path();
        let path = dir.join("笔记 01.md");
        fs::write(&path, "\u{feff}# 原文\r\n")?;
        let mut lib = Library::default();
        let meta = lib.work(dir, &json!({"op":"open","path":path}))?;
        let req = json!({"op":"save","text":"# 修改\n","token":meta["token"]});
        lib.work(dir, &req)?;
        assert_eq!(fs::read_to_string(&path)?, "\u{feff}# 修改\r\n");
        fs::write(&path, "外部修改")?;
        assert!(lib.work(dir, &req).is_err());
        assert_eq!(fs::read_to_string(path)?, "外部修改");
        Ok(())
    }
    #[test]
    fn stale_save_cannot_overwrite_a_new_document() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let dir = temp.path();
        let a = dir.join("a.md");
        let b = dir.join("b.markdown");
        fs::write(&a, "a")?;
        fs::write(&b, "b")?;
        let mut lib = Library::default();
        let old = lib.work(dir, &json!({"op":"open","path":a}))?;
        lib.work(dir, &json!({"op":"open","path":b}))?;
        assert!(
            lib.work(
                dir,
                &json!({"op":"save","token":old["token"],"text":"wrong"})
            )
            .is_err()
        );
        assert_eq!(fs::read_to_string(b)?, "b");
        Ok(())
    }
}
