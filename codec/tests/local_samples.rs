//! Optional local tests. No source images are copied to the project.
#[test]
fn local_samples() {
    for (key, is_avif) in [("GLASS_TEST_HDR_AVIF", true), ("GLASS_TEST_HEIC", false)] {
        let Some(path) = std::env::var_os(key) else {
            continue;
        };
        let data = std::fs::read(path).unwrap();
        let begin = std::time::Instant::now();
        let photo = glass_codec::load_with_white(&data, "", 1107., 4.75).unwrap();
        let peak = photo
            .pixels
            .iter()
            .map(|p| p[0].to_f32())
            .fold(0f32, f32::max);
        println!(
            "{key} {}x{} {} hdr={} max_red={peak} {:?}",
            photo.w,
            photo.h,
            photo.label,
            photo.hdr,
            begin.elapsed()
        );
        if is_avif {
            assert!(photo.hdr && photo.label.contains("PQ") && photo.label.contains("2020"));
            assert!(peak > 4.75);
        }
        assert!(peak > 0.);
        let (tw, th, thumb) = glass_codec::thumbnail(&data, 256).unwrap();
        assert_eq!(tw.max(th), 256);
        assert_eq!(thumb.len(), (tw * th * 4) as usize);
    }
}
