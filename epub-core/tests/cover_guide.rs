#[test]
fn legacy_guide_supports_a_raster_inside_an_svg_wrapper() {
    use std::io::{Cursor, Write};
    use zip::{write::SimpleFileOptions, ZipWriter};
    let mut archive = ZipWriter::new(Cursor::new(Vec::new()));
    let files: &[(&str, &[u8])] = &[
        ("META-INF/container.xml", br#"<container><rootfiles><rootfile full-path="OPS/book.opf"/></rootfiles></container>"#),
        ("OPS/book.opf", br#"<package><manifest><item id="chap" href="title.xhtml" media-type="application/xhtml+xml"/><item id="pic" href="art.png" media-type="image/png"/></manifest><spine><itemref idref="chap"/></spine><guide><reference type="cover" href="title.xhtml"/></guide></package>"#),
        ("OPS/title.xhtml", br#"<html><body><svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink"><image xlink:href="art.png"/></svg></body></html>"#),
        ("OPS/art.png", b"\x89PNG\r\n\x1a\nfixture"),
    ];
    for (path, content) in files {
        archive
            .start_file(*path, SimpleFileOptions::default())
            .unwrap();
        archive.write_all(content).unwrap();
    }
    let mut book = folio_epub::Book::open(archive.finish().unwrap()).unwrap();
    assert_eq!(book.cover().unwrap().mime, "image/png");
    assert!(book
        .chapter(0)
        .unwrap()
        .contains("<img src=\"data:image/png;base64,"));
}
