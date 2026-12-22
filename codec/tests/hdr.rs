use glass_codec::{load, thumbnail};
#[test]
fn native_ten_bit_heif() {
    for (bytes, ext, transfer) in [
        (include_bytes!("hdr/pq.heic").as_slice(), "heic", "PQ"),
        (include_bytes!("hdr/hlg.heif").as_slice(), "heif", "HLG"),
    ] {
        assert_eq!(heic_decoder::probe(bytes).unwrap().bit_depth_luma, 10);
        let photo = load(bytes, ext, 1107.).unwrap();
        assert!(photo.hdr && photo.label.contains(transfer) && photo.label.contains("2020"));
        assert!(photo.pixels[94][0].to_f32() > 8.);
        assert!(photo.pixels[0][0].to_f32() < 0.01);
        let sdr = load(bytes, ext, 80.).unwrap();
        assert!(sdr.pixels.iter().all(|p| p[0].to_f32() <= 1.));
        assert_eq!(thumbnail(bytes, 48).unwrap().0, 48);
    }
}
#[test]
fn iso_gain_in_heic() {
    let data = include_bytes!("hdr/iso.heic");
    let hdr = load(data, "heic", 1107.).unwrap();
    let sdr = load(data, "heic", 80.).unwrap();
    assert!(hdr.hdr && hdr.label.contains("ISO"), "{}", hdr.label);
    let ratio = hdr.pixels[32][0].to_f32() / sdr.pixels[32][0].to_f32();
    assert!((ratio - 4.).abs() < 0.06, "{ratio}");
    let mut broken = *data;
    let end = broken.len();
    broken[end - 4..].fill(0);
    let base = load(&broken, "heic", 1107.).unwrap();
    assert!(!base.hdr);
    assert_eq!(base.pixels, sdr.pixels);
}
