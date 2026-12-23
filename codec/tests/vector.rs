use glass_codec::{EXT, load, thumbnail, thumbnail_named};
#[test]
fn artwork() {
    for ext in ["ai", "eps", "svg", "svgz", "icon", "icns", "psb"] {
        let name = match ext {
            "icon" | "icns" => "red",
            "psb" => "preview",
            _ => "shape",
        };
        let bytes = std::fs::read(format!("tests/vector/{name}.{ext}")).unwrap();
        println!("{ext}");
        assert!(EXT.contains(&ext));
        let p = load(&bytes, ext, 80.).unwrap();
        let (w, h, b) = thumbnail(&bytes, 96).unwrap();
        assert_eq!(w, 96);
        if !matches!(ext, "icon" | "icns" | "psb") {
            assert_eq!(p.w, 2 * p.h);
            assert_eq!(h, 48);

            let mid = (24 * 96 + 48) * 4;
            assert!(
                b[2] > 200 && b[mid + 1] > 120 && b[mid + 2] < 80,
                "{ext} {:?} {:?}",
                &b[..4],
                &b[mid..mid + 4]
            );
        }
        if matches!(ext, "icon" | "icns") {
            assert!(b[2] > 200 && b[1] < 90 && b[0] < 100, "{ext} {:?}", &b[..4]);
        }
        if ext == "ai" {
            assert!(load(&bytes, "pdf", 80.).is_err());
            assert!(thumbnail_named(&bytes, 96, "pdf").is_err());
        }
    }
    assert!(!EXT.contains(&"pdf"));
    assert!(thumbnail(b"%PDF-1.7", 96).is_err());
}
