use super::{anchor_id, image_url, read_raster, resolve};
use anyhow::{bail, Result};
use scraper::{ElementRef, Html, Selector};
use std::{
    collections::HashMap,
    fmt::Write as _,
    io::{Read, Seek},
};
use zip::ZipArchive;

const PER_IMAGE: u64 = 6 * 1024 * 1024;
const IMAGE_BUDGET: usize = 12 * 1024 * 1024; // includes base64 overhead and repeat references
const OUTPUT_LIMIT: usize = 20 * 1024 * 1024;
const NODE_LIMIT: usize = 150_000;

pub(super) fn chapter<R: Read + Seek>(
    archive: &mut ZipArchive<R>,
    source: &str,
    base: &str,
    chapters: &HashMap<String, usize>,
    image_manifest: &HashMap<String, String>,
) -> Result<String> {
    let document = Html::parse_document(source);
    let body = Selector::parse("body").expect("constant selector");
    let root = document
        .select(&body)
        .next()
        .unwrap_or_else(|| document.root_element());
    let mut output = String::with_capacity(source.len().min(256 * 1024));
    let mut budget = IMAGE_BUDGET;
    let mut images = HashMap::<String, Option<String>>::new();
    let mut visited = 0;
    enum Task<N> {
        Enter(N, usize),
        Close(&'static str),
    }
    let mut pending = vec![Task::Enter(*root, 0)];
    while let Some(task) = pending.pop() {
        if output.len() > OUTPUT_LIMIT || visited > NODE_LIMIT {
            bail!("章节内容太复杂，无法安全显示。")
        }
        let (node, depth) = match task {
            Task::Close(tag) => {
                let _ = write!(output, "</{tag}>");
                continue;
            }
            Task::Enter(node, depth) => (node, depth),
        };
        visited += 1;
        if depth > 128 {
            continue;
        }
        if let Some(value) = node.value().as_text() {
            escape(&mut output, value);
            continue;
        }
        let Some(element) = ElementRef::wrap(node) else {
            continue;
        };
        let value = element.value();
        let raw_tag = value.name();
        if matches!(
            raw_tag,
            "head"
                | "script"
                | "style"
                | "iframe"
                | "frame"
                | "frameset"
                | "object"
                | "embed"
                | "template"
                | "noscript"
                | "audio"
                | "video"
                | "canvas"
                | "math"
                | "foreignObject"
                | "annotation-xml"
                | "form"
                | "select"
                | "button"
                | "textarea"
                | "input"
        ) {
            continue;
        }
        if matches!(raw_tag, "img" | "image") {
            if budget == 0 {
                continue;
            }
            let source = image_url(value);
            let Some((path, _)) = source.and_then(|url| resolve(base, url)) else {
                continue;
            };
            if !image_manifest.contains_key(&path) {
                continue;
            }
            let url = images.entry(path.clone()).or_insert_with(|| {
                let image = read_raster(archive, &path, PER_IMAGE.min((budget * 3 / 4) as u64))?;
                Some(image.data_url())
            });
            let Some(url) = url.as_deref().filter(|url| url.len() <= budget) else {
                continue;
            };
            budget -= url.len();
            output.push_str("<img");
            common_attrs(&mut output, element);
            attr(&mut output, "src", url);
            attr(&mut output, "alt", value.attr("alt").unwrap_or_default());
            output.push_str(" loading=\"lazy\" decoding=\"async\">");
            continue;
        }
        let tag = match raw_tag {
            "p" => Some("p"),
            "div" | "body" | "section" | "article" | "aside" | "header" | "footer" | "main"
            | "nav" | "svg" | "g" => Some("div"),
            "h1" => Some("h1"),
            "h2" => Some("h2"),
            "h3" => Some("h3"),
            "h4" => Some("h4"),
            "h5" => Some("h5"),
            "h6" => Some("h6"),
            "strong" | "b" => Some("strong"),
            "em" | "i" => Some("em"),
            "s" | "del" => Some("s"),
            "u" | "ins" => Some("u"),
            "sup" => Some("sup"),
            "sub" => Some("sub"),
            "small" => Some("small"),
            "br" => Some("br"),
            "hr" => Some("hr"),
            "ul" => Some("ul"),
            "ol" => Some("ol"),
            "li" => Some("li"),
            "dl" => Some("dl"),
            "dt" => Some("dt"),
            "dd" => Some("dd"),
            "table" => Some("table"),
            "thead" => Some("thead"),
            "tbody" => Some("tbody"),
            "tfoot" => Some("tfoot"),
            "tr" => Some("tr"),
            "td" => Some("td"),
            "th" => Some("th"),
            "caption" => Some("caption"),
            "span" => Some("span"),
            "a" => Some("a"),
            "pre" => Some("pre"),
            "code" => Some("code"),
            "ruby" => Some("ruby"),
            "rt" => Some("rt"),
            "rp" => Some("rp"),
            "blockquote" => Some("blockquote"),
            "q" => Some("q"),
            "figure" => Some("figure"),
            "figcaption" => Some("figcaption"),
            "center" => Some("div"),
            _ => None,
        };
        if let Some(tag) = tag {
            let _ = write!(output, "<{tag}");
            common_attrs(&mut output, element);
            if tag == "a" {
                if let Some((path, fragment)) =
                    value.attr("href").and_then(|url| resolve(base, url))
                {
                    if let Some(index) = chapters.get(&path) {
                        let _ = write!(output, " href=\"#\" data-chapter=\"{index}\"");
                        if let Some(id) = fragment.as_deref().and_then(anchor_id) {
                            attr(&mut output, "data-fragment", &id);
                        }
                    }
                }
            }
            let number_attrs: &[&str] = match tag {
                "td" | "th" => &["colspan", "rowspan"],
                "ol" => &["start"],
                _ => &[],
            };
            for name in number_attrs {
                if let Some(n) = value
                    .attr(name)
                    .and_then(|v| v.parse::<u16>().ok())
                    .filter(|n| (1..=1000).contains(n))
                {
                    let _ = write!(output, " {name}=\"{n}\"");
                }
            }
            output.push('>');
            if matches!(tag, "br" | "hr") {
                continue;
            }
            pending.push(Task::Close(tag));
        }
        pending.extend(
            node.children()
                .rev()
                .map(|child| Task::Enter(child, depth + 1)),
        );
    }
    Ok(output)
}

fn common_attrs(out: &mut String, el: ElementRef<'_>) {
    let value = el.value();
    if let Some(id) = value
        .attr("id")
        .or_else(|| (value.name() == "a").then(|| value.attr("name")).flatten())
        .and_then(anchor_id)
    {
        attr(out, "id", &id);
    }
    if let Some(dir) = value
        .attr("dir")
        .filter(|v| matches!(*v, "ltr" | "rtl" | "auto"))
    {
        attr(out, "dir", dir);
    }
    if let Some(lang) = value
        .attr("lang")
        .or_else(|| value.attr("xml:lang"))
        .filter(|s| s.len() <= 40)
    {
        attr(out, "lang", lang);
    }
}

fn attr(out: &mut String, name: &str, value: &str) {
    let _ = write!(out, " {name}=\"");
    escape(out, value);
    out.push('"');
}

fn escape(out: &mut String, input: &str) {
    for c in input.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
}
