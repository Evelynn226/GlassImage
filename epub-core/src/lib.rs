//! Bounded, read-only EPUB access. Book markup is rebuilt from an allowlist, never loaded as a page.
mod render;

use anyhow::{bail, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use encoding_rs::{Encoding, UTF_8};
use percent_encoding::percent_decode_str;
use roxmltree::{Document, Node};
use scraper::{Html, Selector};
use serde::Serialize;
use std::{
    collections::{HashMap, HashSet},
    io::{Read, Seek},
};
use zip::ZipArchive;

const META_LIMIT: u64 = 4 * 1024 * 1024;
const XHTML_LIMIT: u64 = 4 * 1024 * 1024;
const COVER_LIMIT: u64 = 12 * 1024 * 1024;
const BOOK_LIMIT: u64 = 2 * 1024 * 1024 * 1024;
const ENTRY_LIMIT: usize = 24_000;
const TOC_LIMIT: usize = 12_000;

#[derive(Serialize)]
pub struct ChapterInfo {
    pub title: String,
}

#[derive(Clone, Serialize)]
pub struct TocEntry {
    pub title: String,
    pub chapter: usize,
    pub fragment: Option<String>,
    pub depth: usize,
}

pub struct Cover {
    pub mime: String,
    pub bytes: Vec<u8>,
}

impl Cover {
    pub fn data_url(&self) -> String {
        format!("data:{};base64,{}", self.mime, STANDARD.encode(&self.bytes))
    }
}

#[derive(Clone)]
struct Item {
    path: String,
    mime: String,
    properties: String,
    fallback: Option<String>,
}

struct Package {
    title: String,
    author: String,
    items: HashMap<String, Item>,
    ordered_items: Vec<String>,
    spine: Vec<(String, bool)>,
    nav: Option<String>,
    ncx: Option<String>,
    covers: Vec<String>,
}

pub struct Book<R: Read + Seek> {
    archive: ZipArchive<R>,
    paths: Vec<String>,
    chapter_indices: HashMap<String, usize>,
    images: HashMap<String, String>,
    cover: Option<Cover>,
    pub title: String,
    pub author: String,
    pub chapters: Vec<ChapterInfo>,
    pub toc: Vec<TocEntry>,
}

impl<R: Read + Seek> Book<R> {
    pub fn open(reader: R) -> Result<Self> {
        let mut archive = archive(reader)?;
        let package = read_package(&mut archive)?;
        let cover = find_cover(&mut archive, &package);
        let mut paths = Vec::new();
        let mut chapter_indices = HashMap::new();
        // Put reading-order documents first; keep non-linear items reachable by links and TOC.
        for linear in [true, false] {
            for (id, _) in package.spine.iter().filter(|(_, flag)| *flag == linear) {
                let Some(item) = content_item(&package.items, id) else {
                    continue;
                };
                if !chapter_indices.contains_key(&item.path) {
                    let index = paths.len();
                    chapter_indices.insert(item.path.clone(), index);
                    paths.push(item.path.clone());
                }
            }
        }
        if paths.is_empty() {
            bail!("没有找到可阅读的正文；不支持加密或仅含固定版式资源的 EPUB。")
        }
        let toc = package
            .nav
            .as_ref()
            .and_then(|path| read_nav(&mut archive, path, &chapter_indices).ok())
            .filter(|toc| !toc.is_empty())
            .or_else(|| {
                package
                    .ncx
                    .as_ref()
                    .and_then(|path| read_ncx(&mut archive, path, &chapter_indices).ok())
            })
            .unwrap_or_default();
        let mut labels = HashMap::new();
        for entry in &toc {
            labels
                .entry(entry.chapter)
                .or_insert_with(|| entry.title.clone());
        }
        let chapters = paths
            .iter()
            .enumerate()
            .map(|(i, path)| ChapterInfo {
                title: labels
                    .remove(&i)
                    .or_else(|| {
                        // Avoid inflating all chapters on open. A filename is useful for human-readable names.
                        let stem = path.rsplit('/').next()?.rsplit_once('.')?.0;
                        (!stem.is_ascii()).then(|| short_text(stem))
                    })
                    .unwrap_or_else(|| format!("第 {} 节", i + 1)),
            })
            .collect::<Vec<_>>();
        let toc = if toc.is_empty() {
            chapters
                .iter()
                .enumerate()
                .map(|(chapter, item)| TocEntry {
                    chapter,
                    title: item.title.clone(),
                    fragment: None,
                    depth: 0,
                })
                .collect()
        } else {
            toc
        };
        let images = package
            .items
            .values()
            .filter(|item| image_type(&item.mime))
            .map(|item| (item.path.clone(), item.mime.clone()))
            .collect();
        Ok(Self {
            archive,
            paths,
            chapter_indices,
            images,
            cover,
            chapters,
            toc,
            title: package.title,
            author: package.author,
        })
    }

    pub fn cover(&self) -> Option<&Cover> {
        self.cover.as_ref()
    }

    pub fn chapter(&mut self, index: usize) -> Result<String> {
        let path = self.paths.get(index).context("章节不存在。")?;
        let source = read_text(&mut self.archive, path, XHTML_LIMIT)
            .context("该章节无法读取，可能已加密或损坏。")?;
        render::chapter(
            &mut self.archive,
            &source,
            path,
            &self.chapter_indices,
            &self.images,
        )
    }
}

/// Reads only the EPUB package and the selected raster cover; used by Windows Explorer.
pub fn extract_cover<R: Read + Seek>(reader: R) -> Result<Option<Cover>> {
    let mut archive = archive(reader)?;
    let package = read_package(&mut archive)?;
    Ok(find_cover(&mut archive, &package))
}

fn archive<R: Read + Seek>(mut reader: R) -> Result<ZipArchive<R>> {
    let size = reader
        .seek(std::io::SeekFrom::End(0))
        .context("无法读取 EPUB 文件长度。")?;
    if size > BOOK_LIMIT {
        bail!("当前版本只支持 2 GiB 以内的 EPUB 文件。")
    }
    reader.rewind()?;
    let archive =
        ZipArchive::new(reader).context("无法读取 EPUB 压缩包：文件可能损坏或不是 EPUB。")?;
    if archive.len() > ENTRY_LIMIT {
        bail!("书籍包含过多资源。")
    }
    Ok(archive)
}

fn read_bytes<R: Read + Seek>(
    archive: &mut ZipArchive<R>,
    path: &str,
    limit: u64,
) -> Result<Vec<u8>> {
    let entry = archive
        .by_name(path)
        .with_context(|| format!("找不到书内资源：{path}"))?;
    if entry.is_dir() || entry.size() > limit {
        bail!("书内资源无法读取或超过大小限制。")
    }
    let mut bytes = Vec::with_capacity(entry.size().min(128 * 1024) as usize);
    entry.take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        bail!("书内资源超过大小限制。")
    }
    Ok(bytes)
}

fn read_text<R: Read + Seek>(
    archive: &mut ZipArchive<R>,
    path: &str,
    limit: u64,
) -> Result<String> {
    let bytes = read_bytes(archive, path, limit)?;
    if let Some((encoding, offset)) = Encoding::for_bom(&bytes) {
        return Ok(encoding
            .decode_without_bom_handling(&bytes[offset..])
            .0
            .into_owned());
    }
    // XML commonly uses UTF-8. Recognize UTF-16 without BOM and explicit encoding declarations too.
    let encoding = match bytes.get(..4) {
        Some([b'<', 0, b'?', 0]) => encoding_rs::UTF_16LE,
        Some([0, b'<', 0, b'?']) => encoding_rs::UTF_16BE,
        _ => declared_encoding(&bytes).unwrap_or(UTF_8),
    };
    Ok(encoding.decode_without_bom_handling(&bytes).0.into_owned())
}

fn declared_encoding(bytes: &[u8]) -> Option<&'static Encoding> {
    let start = bytes.strip_prefix(b"<?xml")?;
    let end = start
        .get(..start.len().min(256))?
        .windows(2)
        .position(|value| value == b"?>")?;
    let (_, rest) = std::str::from_utf8(&start[..end])
        .ok()?
        .split_once("encoding")?;
    let rest = rest.trim_start().strip_prefix('=')?.trim_start();
    let quote = rest.chars().next().filter(|c| matches!(c, '\'' | '"'))?;
    Encoding::for_label(rest[1..].split_once(quote)?.0.as_bytes())
}

fn xml(text: &str) -> Result<Document<'_>> {
    Ok(Document::parse_with_options(
        text,
        roxmltree::ParsingOptions {
            allow_dtd: false,
            nodes_limit: 70_000,
            ..Default::default()
        },
    )?)
}

// Old NCX documents commonly refer to a public DTD. Ignore a plain declaration, but
// never parse a DTD or any internal subset/entities, and never fetch the external URL.
fn without_doctype(text: &str) -> Option<String> {
    let start = text.find("<!DOCTYPE")?;
    if start > 4096 {
        return None;
    }
    let mut quoted = None;
    for (offset, ch) in text[start..].char_indices().take(4096) {
        match (quoted, ch) {
            (Some(mark), x) if mark == x => quoted = None,
            (None, '\'' | '"') => quoted = Some(ch),
            (None, '[' | '<') if offset > 0 => return None,
            (None, '>') => {
                return Some(format!("{}{}", &text[..start], &text[start + offset + 1..]))
            }
            _ => (),
        }
    }
    None
}

fn tag(node: Node<'_, '_>, name: &str) -> bool {
    node.has_tag_name(name)
}
fn children<'a, 'i>(node: Node<'a, 'i>, name: &'static str) -> impl Iterator<Item = Node<'a, 'i>> {
    node.children().filter(move |n| tag(*n, name))
}

fn node_text(node: Node<'_, '_>) -> String {
    short_text(
        &node
            .descendants()
            .filter(Node::is_text)
            .filter_map(|n| n.text())
            .collect::<String>(),
    )
}

fn short_text(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(200)
        .collect()
}

fn read_package<R: Read + Seek>(archive: &mut ZipArchive<R>) -> Result<Package> {
    let container = read_text(archive, "META-INF/container.xml", META_LIMIT)
        .context("找不到 EPUB 容器说明。")?;
    let container = xml(&container).context("EPUB 容器说明无效。")?;
    let opf_path = container
        .descendants()
        .find(|n| {
            tag(*n, "rootfile")
                && n.attribute("media-type") == Some("application/oebps-package+xml")
        })
        .or_else(|| container.descendants().find(|n| tag(*n, "rootfile")))
        .and_then(|n| n.attribute("full-path"))
        .and_then(|p| resolve("", p))
        .map(|(p, _)| p)
        .context("找不到 EPUB 书籍索引。")?;
    let source = read_text(archive, &opf_path, META_LIMIT)?;
    let opf = xml(&source).context("EPUB 书籍索引无效。")?;
    let metadata = children(opf.root_element(), "metadata").next();
    let title = metadata
        .and_then(|n| children(n, "title").map(node_text).find(|s| !s.is_empty()))
        .unwrap_or_default();
    let authors = metadata
        .map(|n| {
            children(n, "creator")
                .map(node_text)
                .filter(|s| !s.is_empty())
                .take(4)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let author = authors.join("、");
    let mut items = HashMap::new();
    let mut ordered_items = Vec::new();
    if let Some(manifest) = children(opf.root_element(), "manifest").next() {
        for node in children(manifest, "item").take(ENTRY_LIMIT) {
            let Some(id) = node.attribute("id") else {
                continue;
            };
            let Some((path, _)) = node
                .attribute("href")
                .and_then(|href| resolve(&opf_path, href))
            else {
                continue;
            };
            if !items.contains_key(id) {
                ordered_items.push(id.to_owned());
                items.insert(
                    id.to_owned(),
                    Item {
                        path,
                        mime: node
                            .attribute("media-type")
                            .unwrap_or_default()
                            .to_ascii_lowercase(),
                        properties: node.attribute("properties").unwrap_or_default().to_owned(),
                        fallback: node.attribute("fallback").map(str::to_owned),
                    },
                );
            }
        }
    }
    let spine_node = children(opf.root_element(), "spine").next();
    let spine = spine_node
        .map(|spine| {
            children(spine, "itemref")
                .filter_map(|n| {
                    Some((
                        n.attribute("idref")?.to_owned(),
                        n.attribute("linear") != Some("no"),
                    ))
                })
                .take(ENTRY_LIMIT)
                .collect()
        })
        .unwrap_or_default();
    let nav = ordered_items
        .iter()
        .filter_map(|id| items.get(id))
        .find(|i| i.properties.split_whitespace().any(|p| p == "nav"))
        .map(|i| i.path.clone());
    let ncx = spine_node
        .and_then(|n| n.attribute("toc"))
        .and_then(|id| items.get(id))
        .or_else(|| {
            ordered_items
                .iter()
                .filter_map(|id| items.get(id))
                .find(|i| i.mime == "application/x-dtbncx+xml")
        })
        .map(|i| i.path.clone());
    let mut covers = ordered_items
        .iter()
        .filter_map(|id| items.get(id))
        .filter(|i| i.properties.split_whitespace().any(|p| p == "cover-image"))
        .map(|i| i.path.clone())
        .take(4)
        .collect::<Vec<_>>();
    if let Some(legacy) = metadata
        .and_then(|n| {
            children(n, "meta").find(|meta| {
                meta.attribute("name")
                    .is_some_and(|n| n.eq_ignore_ascii_case("cover"))
            })
        })
        .and_then(|meta| meta.attribute("content"))
        .and_then(|id| items.get(id))
    {
        covers.push(legacy.path.clone());
    }
    if let Some(guide) = children(opf.root_element(), "guide").next() {
        covers.extend(
            children(guide, "reference")
                .filter(|n| n.attribute("type") == Some("cover"))
                .filter_map(|n| n.attribute("href").and_then(|h| resolve(&opf_path, h)))
                .map(|x| x.0)
                .take(2),
        );
    }
    Ok(Package {
        title,
        author,
        items,
        ordered_items,
        spine,
        nav,
        ncx,
        covers,
    })
}

fn content_item<'a>(items: &'a HashMap<String, Item>, mut id: &'a str) -> Option<&'a Item> {
    for _ in 0..12 {
        let item = items.get(id)?;
        if matches!(item.mime.as_str(), "application/xhtml+xml" | "text/html") {
            return Some(item);
        }
        id = item.fallback.as_deref()?;
    }
    None
}

fn find_cover<R: Read + Seek>(archive: &mut ZipArchive<R>, package: &Package) -> Option<Cover> {
    let mut tried = HashSet::new();
    let fallback = package
        .ordered_items
        .iter()
        .filter_map(|id| package.items.get(id))
        .filter(|i| {
            image_type(&i.mime)
                && i.path.rsplit('/').next().is_some_and(|n| {
                    let s = n.to_ascii_lowercase();
                    s.starts_with("cover.") || s.starts_with("cover_") || s.starts_with("cover-")
                })
        })
        .map(|i| &i.path)
        .take(2);
    for path in package.covers.iter().chain(fallback) {
        if !tried.insert(path) {
            continue;
        }
        if let Some(cover) = read_raster(archive, path, COVER_LIMIT) {
            return Some(cover);
        }
        let Ok(source) = read_text(archive, path, 512 * 1024) else {
            continue;
        };
        let document = Html::parse_document(&source);
        let sel = Selector::parse("img, image").expect("constant selector");
        for element in document.select(&sel).take(8) {
            let el = element.value();
            let href = image_url(el);
            let Some((image_path, _)) = href.and_then(|h| resolve(path, h)) else {
                continue;
            };
            if let Some(cover) = read_raster(archive, &image_path, COVER_LIMIT) {
                return Some(cover);
            }
        }
    }
    None
}

fn image_url(el: &scraper::node::Element) -> Option<&str> {
    el.attr("src").or_else(|| el.attr("href")).or_else(|| {
        // HTML5 parsing moves SVG's xlink:href into the XLink namespace.
        el.attrs.iter().find_map(|(name, value)| {
            (name.local.as_ref() == "href" && name.ns.as_ref() == "http://www.w3.org/1999/xlink")
                .then_some(&**value)
        })
    })
}

fn image_type(mime: &str) -> bool {
    matches!(
        mime,
        "image/png" | "image/jpeg" | "image/gif" | "image/webp" | "image/bmp" | "image/x-ms-bmp"
    )
}

fn read_raster<R: Read + Seek>(
    archive: &mut ZipArchive<R>,
    path: &str,
    limit: u64,
) -> Option<Cover> {
    let bytes = read_bytes(archive, path, limit).ok()?;
    let mime = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        "image/png"
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        "image/jpeg"
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        "image/gif"
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        "image/webp"
    } else if bytes.starts_with(b"BM") {
        "image/bmp"
    } else {
        return None;
    };
    Some(Cover {
        mime: mime.to_owned(),
        bytes,
    })
}

fn read_nav<R: Read + Seek>(
    archive: &mut ZipArchive<R>,
    path: &str,
    indices: &HashMap<String, usize>,
) -> Result<Vec<TocEntry>> {
    let source = read_text(archive, path, META_LIMIT)?;
    let html = Html::parse_document(&source);
    let nav_selector = Selector::parse("nav").expect("constant selector");
    let link_selector = Selector::parse("a[href]").expect("constant selector");
    let nav = html
        .select(&nav_selector)
        .find(|n| {
            n.value()
                .attr("epub:type")
                .is_some_and(|v| v.split_whitespace().any(|t| t == "toc"))
                || n.value()
                    .attr("role")
                    .is_some_and(|v| v.split_whitespace().any(|t| t == "doc-toc"))
        })
        .or_else(|| html.select(&nav_selector).next())
        .context("目录为空。")?;
    Ok(nav
        .select(&link_selector)
        .take(TOC_LIMIT)
        .filter_map(|a| {
            let title = short_text(&a.text().collect::<String>());
            let depth = a
                .ancestors()
                .take_while(|n| n.id() != nav.id())
                .take(128)
                .filter_map(scraper::ElementRef::wrap)
                .filter(|n| n.value().name() == "li")
                .count()
                .saturating_sub(1);
            toc_entry(path, a.value().attr("href")?, title, depth, indices)
        })
        .collect())
}

fn read_ncx<R: Read + Seek>(
    archive: &mut ZipArchive<R>,
    path: &str,
    indices: &HashMap<String, usize>,
) -> Result<Vec<TocEntry>> {
    let source = read_text(archive, path, META_LIMIT)?;
    let cleaned = without_doctype(&source);
    let doc = xml(cleaned.as_deref().unwrap_or(&source))?;
    let nav = doc
        .descendants()
        .find(|n| tag(*n, "navMap"))
        .context("目录为空。")?;
    Ok(nav
        .descendants()
        .filter(|n| tag(*n, "navPoint"))
        .take(TOC_LIMIT)
        .filter_map(|point| {
            let label = children(point, "navLabel").next()?;
            let title = node_text(label);
            let href = children(point, "content").next()?.attribute("src")?;
            let depth = point
                .ancestors()
                .take_while(|n| tag(*n, "navPoint"))
                .take(13)
                .count()
                .saturating_sub(1);
            toc_entry(path, href, title, depth, indices)
        })
        .collect())
}

fn toc_entry(
    base: &str,
    href: &str,
    title: String,
    depth: usize,
    indices: &HashMap<String, usize>,
) -> Option<TocEntry> {
    if title.is_empty() {
        return None;
    }
    let (path, fragment) = resolve(base, href)?;
    Some(TocEntry {
        title,
        chapter: *indices.get(&path)?,
        fragment: fragment.as_deref().and_then(anchor_id),
        depth: depth.min(12),
    })
}

/// Resolves publication-relative IRIs only. The result is a ZIP key, never an OS path.
fn resolve(base: &str, href: &str) -> Option<(String, Option<String>)> {
    let href = href.trim();
    let (raw_path, fragment) = href
        .split_once('#')
        .map_or((href, None), |(p, f)| (p, Some(f)));
    let raw_path = raw_path.split('?').next()?;
    let decoded = percent_decode_str(raw_path).decode_utf8().ok()?;
    if decoded.starts_with('/')
        || decoded.contains(['\\', ':', '\0'])
        || decoded.chars().any(char::is_control)
    {
        return None;
    }
    let path = if decoded.is_empty() {
        if base.is_empty() {
            return None;
        }
        base.to_owned()
    } else {
        let mut parts = base
            .rsplit_once('/')
            .map(|(dir, _)| dir.split('/').collect::<Vec<_>>())
            .unwrap_or_default();
        for part in decoded.split('/') {
            match part {
                "" | "." => (),
                ".." => {
                    parts.pop()?;
                }
                _ => parts.push(part),
            }
        }
        if parts.is_empty() {
            return None;
        }
        parts.join("/")
    };
    let fragment = fragment
        .and_then(|f| percent_decode_str(f).decode_utf8().ok())
        .map(|f| f.into_owned());
    Some((path, fragment))
}

fn anchor_id(value: &str) -> Option<String> {
    if value.is_empty() || value.len() > 512 {
        return None;
    }
    use std::fmt::Write;
    let mut id = String::from("folio-epub-id-");
    for b in value.bytes() {
        let _ = write!(id, "{b:02x}");
    }
    Some(id)
}
