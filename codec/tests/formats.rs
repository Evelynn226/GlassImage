use glass_codec::{load, thumbnail};
#[test]
fn reference_files() {
    for entry in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data")).unwrap() {
        let p = entry.unwrap().path();
        let name = p.file_name().unwrap().to_str().unwrap();
        let original = std::fs::read(&p).unwrap();
        let data =
            glass_codec::read_input(original.len() as u64, glass_codec::MAX_BYTES, |off, buf| {
                let start = off as usize;
                buf.copy_from_slice(&original[start..start + buf.len()]);
                Ok(())
            })
            .unwrap();
        let img = load(&data, "", 1107.).unwrap_or_else(|e| panic!("{name} {e:?}"));
        let (w, h) = if name == "exif.jpg" {
            (96, 128)
        } else {
            (128, 96)
        };
        let col = img.pixels[8].map(|v| v.to_f32());
        println!("{name} {} {} × {} {col:?}", img.label, img.w, img.h);
        assert_eq!((img.w, img.h), (w, h));
        if matches!(name, "pq.avif" | "pq-eof.avif") {
            assert!(img.hdr && img.label.contains("PQ") && img.label.contains("2020"))
        } else if name == "hlg.png" {
            assert!(img.hdr && img.label.contains("HLG") && img.label.contains("2020"));
            assert!(img.pixels[(w * 80 + 65) as usize][0].to_f32() > 6.);
        } else if name == "p3.png" {
            assert_eq!(img.label, "P3");
            assert!((col[0] - 0.253).abs() < 0.003);
        } else if name == "test.hdr" {
            assert!(img.hdr);
            assert!(col[0] > 2.4);
            assert!(img.pixels[95][0].to_f32() > 10.);
            let sdr = load(&data, "", 80.).unwrap();
            assert!(sdr.pixels[95][0].to_f32() < 1.);
        } else if !matches!(name, "exif.jpg" | "rgb.exr") {
            assert!(
                (col[0] - 0.216).abs() < 0.025
                    && (col[1] - 0.051).abs() < 0.015
                    && (col[2] - 0.014).abs() < 0.01,
                "{name} {col:?}"
            );
        }
        let (tw, th, pixels) =
            thumbnail(&data, 64).unwrap_or_else(|e| panic!("{name} thumbnail {e:?}"));
        assert_eq!((tw, th), (w / 2, h / 2));
        assert_eq!(pixels.len(), (tw * th * 4) as usize);
        if matches!(name, "icc.jpg" | "rgb.heic") {
            assert_eq!(img.label, "ICC")
        }
    }
}
