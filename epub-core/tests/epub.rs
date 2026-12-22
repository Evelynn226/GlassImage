use folio_epub::{extract_cover, Book};
use std::io::{Cursor, Write};
use zip::{write::SimpleFileOptions, ZipWriter};

const CONTAINER: &str = r#"<?xml version="1.0"?><container xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="OPS/book.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;
const PNG: &[u8] = b"\x89PNG\r\n\x1a\nexample"; // recognition only; the shell extension separately tests decoding

fn zip(opf: &str, files: &[(&str, &[u8])]) -> Cursor<Vec<u8>> {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    for (path, bytes) in [
        ("META-INF/container.xml", CONTAINER.as_bytes()),
        ("OPS/book.opf", opf.as_bytes()),
    ]
    .into_iter()
    .chain(files.iter().copied())
    {
        writer
            .start_file(path, SimpleFileOptions::default())
            .unwrap();
        writer.write_all(bytes).unwrap();
    }
    writer.finish().unwrap()
}

#[test]
fn epub3_reads_spine_unicode_nav_fragments_and_cover() {
    let opf = r#"<package xmlns="http://www.idpf.org/2007/opf" xmlns:dc="http://purl.org/dc/elements/1.1/" version="3.0">
    <metadata><dc:title> 山间书简 </dc:title><dc:creator>作者</dc:creator></metadata><manifest>
    <item id="b" href="Text/%E7%AC%AC%E4%BA%8C.xhtml" media-type="application/xhtml+xml"/>
    <item id="a" href="Text/first.xhtml" media-type="application/xhtml+xml"/>
    <item id="nav" href="nav.xhtml" properties="nav" media-type="application/xhtml+xml"/>
    <item id="art" href="Pics/other.png" properties="cover-image" media-type="image/png"/>
    </manifest><spine><itemref idref="a"/><itemref idref="b"/></spine></package>"#;
    let nav = r#"<html><body><nav epub:type="landmarks"><ol><li><a href="Text/first.xhtml">Landmarks</a></li></ol></nav>
    <nav epub:type="toc"><ol><li><a href="Text/first.xhtml">序章</a><ol><li><a href="Text/第二.xhtml#%E5%B0%BE">结尾</a></li></ol></li></ol></nav></body></html>"#;
    let first = r#"<html><body><p>你好 <a href="第二.xhtml#尾">下一节</a></p><img src="../Pics/other.png" alt="图示"></body></html>"#;
    let second = r#"<html><body><h1 id="尾">完</h1></body></html>"#;
    let input = zip(
        opf,
        &[
            ("OPS/nav.xhtml", nav.as_bytes()),
            ("OPS/Text/first.xhtml", first.as_bytes()),
            ("OPS/Text/第二.xhtml", second.as_bytes()),
            ("OPS/Pics/other.png", PNG),
        ],
    );
    let cover = extract_cover(input.clone()).unwrap().unwrap();
    assert_eq!(cover.bytes, PNG);
    let mut book = Book::open(input).unwrap();
    assert_eq!(book.title, "山间书简");
    assert_eq!(book.author, "作者");
    assert_eq!(book.chapters[0].title, "序章");
    assert_eq!(book.toc[1].depth, 1);
    assert_eq!(book.toc[1].chapter, 1);
    let fragment = book.toc[1].fragment.clone().unwrap();
    let one = book.chapter(0).unwrap();
    assert!(one.contains(&format!("data-chapter=\"1\" data-fragment=\"{fragment}\"")));
    assert!(one.contains("data:image/png;base64,"));
    assert!(book
        .chapter(1)
        .unwrap()
        .contains(&format!("id=\"{fragment}\"")));
    assert!(book.chapter(99).is_err());
}

#[test]
fn epub2_reads_ncx_and_legacy_cover() {
    let opf = r#"<package version="2.0"><metadata><title>Legacy</title><meta name="cover" content="art"/></metadata><manifest>
    <item id="a" href="text.html" media-type="text/html"/><item id="ncx" href="toc.ncx" media-type="application/x-dtbncx+xml"/>
    <item id="art" href="art.png" media-type="image/png"/></manifest><spine toc="ncx"><itemref idref="a"/></spine></package>"#;
    let ncx = r#"<?xml version="1.0"?>
    <!DOCTYPE ncx PUBLIC "-//NISO//DTD ncx 2005-1//EN" "http://www.daisy.org/z3986/2005/ncx-2005-1.dtd">
    <ncx xmlns="http://www.daisy.org/z3986/2005/ncx/"><navMap><navPoint id="a"><navLabel><text>Legacy TOC</text></navLabel><content src="text.html"/></navPoint></navMap></ncx>"#;
    let book = Book::open(zip(
        opf,
        &[
            ("OPS/toc.ncx", ncx.as_bytes()),
            ("OPS/text.html", b"<p>One</p>"),
            ("OPS/art.png", PNG),
        ],
    ))
    .unwrap();
    assert_eq!(book.toc[0].title, "Legacy TOC");
    assert_eq!(book.cover().unwrap().mime, "image/png");
}

#[test]
fn untrusted_markup_is_rebuilt_without_active_content() {
    let opf = r#"<package><manifest><item id="a" href="text.html" media-type="text/html"/>
    <item id="b" href="art.png" media-type="image/png"/></manifest><spine><itemref idref="a"/></spine></package>"#;
    let page = br##"<html><head><style>secret</style></head><body onload="bad()">
    <p id="main" class="layout" style="display:none" onclick="bad()">&lt;script&gt; <em>keep me</em></p>
    <script>secret</script><iframe src="https://a.example">secret</iframe>
    <a href="javascript:bad()">label</a><a href="../../art.png">escape</a><a href="//a.example">network</a>
    <img src="https://a.example/book.png"/><img srcset="https://a.example/p.png" src="art.png" onerror="bad()" alt="&quot;xyz"/>
    <form action="https://a.example"><input name="key"></form>
    <svg onload="bad()"><foreignObject><p>secret</p></foreignObject></svg>
    </body></html>"##;
    let mut book = Book::open(zip(opf, &[("OPS/text.html", page), ("OPS/art.png", PNG)])).unwrap();
    let html = book.chapter(0).unwrap();
    assert!(html.contains("&lt;script&gt; <em>keep me</em>"));
    assert!(html.contains("alt=\"&quot;xyz\""));
    assert_eq!(html.matches("<img").count(), 1);
    for forbidden in [
        "bad()",
        "secret",
        "https:",
        "<script",
        "srcset",
        "onclick",
        "<form",
        "style=",
        "class=",
        "id=\"main\"",
    ] {
        assert!(!html.contains(forbidden), "found {forbidden}: {html}");
    }
}

#[test]
fn rejects_invalid_zip_and_non_content_spine() {
    assert!(extract_cover(Cursor::new(b"invalid file")).is_err());
    assert!(Book::open(zip("<package><spine/></package>", &[])).is_err());
}

#[test]
fn chapter_resource_limits_are_enforced_before_inflate() {
    let opf = r#"<package><manifest><item id="a" href="text.html" media-type="text/html"/>
    </manifest><spine><itemref idref="a"/></spine></package>"#;
    let body = vec![b'x'; 4 * 1024 * 1024 + 1];
    let mut book = Book::open(zip(opf, &[("OPS/text.html", &body)])).unwrap();
    assert!(book.chapter(0).is_err());
}
