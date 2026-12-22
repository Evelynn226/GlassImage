use paper::{Apartment, Pdf};
#[test]
fn pdf_and_cover() -> anyhow::Result<()> {
    let _apt = Apartment::enter()?;
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("tests/fixtures/旷野来信.pdf");
    let pdf = Pdf::open(&file)?;
    assert_eq!(pdf.count()?, 4);
    let cover = paper::cover(std::fs::read(&file)?, 256)?;
    assert!(cover.starts_with(b"\x89PNG"));
    assert!(pdf.png(4, 200).is_err());
    let a = pdf.tile(0, 2048, [2, 0, 0])?;
    let b = pdf.tile(0, 2048, [2, 1, 1])?;
    assert_ne!(a, b);
    let dims = |bytes: &[u8]| {
        u32::from_be_bytes(bytes[16..20].try_into().unwrap())
            .max(u32::from_be_bytes(bytes[20..24].try_into().unwrap()))
    };
    // Windows applies the current display scale to the requested dimensions.
    assert!((2 * dims(&a)).abs_diff(dims(&pdf.png(0, 2048)?)) <= 3);
    assert!(pdf.tile(0, 2048, [2, 2, 0]).is_err());
    Ok(())
}
#[test]
#[ignore = "requires both zh-Hans-CN and en-US OCR capabilities"]
fn bilingual() -> anyhow::Result<()> {
    let _apt = Apartment::enter()?;
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("tests/fixtures/旷野来信.pdf");
    let pdf = Pdf::open(&file)?;
    let extract = |page, en| -> anyhow::Result<String> {
        let mut text = Vec::new();
        for word in pdf.words(page, en)?.into_iter().flatten() {
            let [x, y, w, h] = word.bounds;
            assert!(x >= 0. && y >= 0. && w > 0. && h > 0. && x + w <= 1.001 && y + h <= 1.001);
            text.push(word.text);
        }
        Ok(text.join(" "))
    };
    let zh = extract(1, false)?;
    let en = extract(2, true)?;
    println!("{zh}\n{en}");
    assert!(zh.replace(' ', "").contains("太阳"));
    assert!(en.contains("morning light"));
    Ok(())
}
