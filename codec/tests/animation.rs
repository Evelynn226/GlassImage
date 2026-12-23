use glass_codec::animation::{candidate, play};

#[test]
fn finite_loops_and_frame_colors() {
    for ext in ["gif", "webp", "png"] {
        let bytes = std::fs::read(format!("tests/animation/cycle.{ext}")).unwrap();
        assert!(candidate(&bytes));
        let mut frames = vec![];
        play(&bytes, 80., 2., |p, delay| {
            assert_eq!((p.w, p.h), (12, 8));
            let [r, g, b, a] = p.pixels[0].map(|f| f.to_f32());
            assert_eq!(a, 1.);
            frames.push(([r, g, b], delay.as_millis()));
            frames.len() < 10
        })
        .unwrap();
        assert_eq!(
            frames,
            [[([2., 0., 0.], 70), ([0., 2., 0.], 120), ([0., 0., 2.], 110)]; 2].concat(),
            "{ext}"
        );
    }
}

#[test]
fn static_and_cancel() {
    for data in [
        include_bytes!("data/rgb.webp").as_slice(),
        include_bytes!("data/rgb.png").as_slice(),
        b"",
    ] {
        assert!(!candidate(data));
    }
    let mut n = 0;
    play(include_bytes!("data/rgb.gif"), 80., 1., |_, _| {
        n += 1;
        n < 10
    })
    .unwrap();
    assert_eq!(n, 1);
    n = 0;
    play(include_bytes!("animation/cycle.webp"), 80., 1., |_, _| {
        n += 1;
        false
    })
    .unwrap();
    assert_eq!(n, 1);
}

#[test]
fn avif_and_jxl_sequences() {
    for ext in ["avif", "jxl"] {
        let data = std::fs::read(format!("tests/animation/cycle.{ext}")).unwrap();
        assert!(candidate(&data), "{ext}");
        let still = glass_codec::load(&data, ext, 80.).unwrap();
        assert_eq!((still.w, still.h), (64, 32));
        let mut n = 0;
        play(&data, 80., 1., |p, delay| {
            let pixel = p.pixels[0].map(|v| v.to_f32());
            println!("{ext} {n} {delay:?} {pixel:?}");
            assert!(pixel[n % 3] > 0.9 && pixel[(n + 1) % 3] < 0.02);
            if ext == "avif" {
                assert_eq!(delay.as_millis(), [70, 120, 110][n % 3]);
            } else {
                assert_eq!(delay.as_millis(), 100);
            }
            n += 1;
            n < 6
        })
        .unwrap();
        assert_eq!(n, 6);
    }
}
