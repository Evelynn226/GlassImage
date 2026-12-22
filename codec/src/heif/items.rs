//! Read the links between the primary item and its gain map. Item IDs and
//! property indices are scoped to meta. Never identify a map by its size.
const APPLE: &[u8] = b"urn:com:apple:photo:2020:aux:hdrgainmap";

#[derive(Clone, Copy)]
struct Reader<'a>(&'a [u8]);
impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (head, rest) = self.0.split_at_checked(n)?;
        self.0 = rest;
        Some(head)
    }
    fn num(&mut self, n: usize) -> Option<usize> {
        if n > 8 {
            return None;
        }
        Some(self.take(n)?.iter().fold(0, |x, &b| (x << 8) | b as usize))
    }
    fn full(&mut self) -> Option<(usize, usize)> {
        Some((self.num(1)?, self.num(3)?))
    }
    fn boxes(mut self) -> impl Iterator<Item = (&'a [u8], Self)> {
        std::iter::from_fn(move || {
            let size = self.num(4)?;
            let name = self.take(4)?;
            let len = match size {
                0 => self.0.len(),
                1 => self.num(8)?.checked_sub(16)?,
                _ => size.checked_sub(8)?,
            };
            Some((name, Reader(self.take(len)?)))
        })
    }
    fn child(self, kind: &[u8; 4]) -> Option<Self> {
        self.boxes()
            .find(|(name, _)| *name == kind)
            .map(|(_, body)| body)
    }
}

pub(super) struct GainItem<'a> {
    pub image: Vec<u8>,
    pub iso: Option<&'a [u8]>,
}

fn apple_property(props: Reader<'_>, id: usize) -> Option<()> {
    let index = props.child(b"ipco")?.boxes().position(|(k, b)| {
        k == b"auxC" && b.0.get(4..).and_then(|s| s.split(|&v| v == 0).next()) == Some(APPLE)
    })? + 1;
    for (_, mut map) in props.boxes().filter(|(k, _)| *k == b"ipma") {
        let (v, flags) = map.full()?;
        let wide = flags & 1 != 0;
        for _ in 0..map.num(4)? {
            let item = map.num(if v == 0 { 2 } else { 4 })?;
            for _ in 0..map.num(1)? {
                let n = map.num(if wide { 2 } else { 1 })? & if wide { 0x7fff } else { 0x7f };
                if id == item && n == index {
                    return Some(());
                }
            }
        }
    }
    None
}
fn tmap_id(meta: Reader<'_>) -> Option<usize> {
    let mut info = meta.child(b"iinf")?;
    let (v, _) = info.full()?;
    info.take(if v == 0 { 2 } else { 4 })?;
    for (_, mut e) in info.boxes().filter(|(name, _)| *name == b"infe") {
        let (version, _) = e.full()?;
        if !matches!(version, 2 | 3) {
            continue;
        }
        let id = e.num(if version == 2 { 2 } else { 4 })?;
        if e.num(2)? == 0 && e.take(4)? == b"tmap" {
            return Some(id);
        }
    }
    None
}
// tmap metadata is small and normally stored in one mdat or idat extent.
fn payload<'a>(file: &'a [u8], meta: Reader<'a>, id: usize) -> Option<&'a [u8]> {
    let mut loc = meta.child(b"iloc")?;
    let (v, _) = loc.full()?;
    if v > 2 {
        return None;
    }
    let sizes = loc.num(1)?;
    let base = loc.num(1)?;
    let ids = if v == 2 { 4 } else { 2 };
    for _ in 0..loc.num(ids)? {
        let item = loc.num(ids)?;
        let method = if v == 0 { 0 } else { loc.num(2)? & 15 };
        let ref_index = loc.num(2)?;
        let pos = loc.num(base >> 4)?;
        let count = loc.num(2)?;
        if item != id {
            let width = (if v == 0 { 0 } else { base & 15 }) + (sizes >> 4) + (sizes & 15);
            loc.take(count * width)?;
            continue;
        }
        if count != 1 || ref_index != 0 {
            return None;
        }
        let src = match method {
            0 => file,
            1 => meta.child(b"idat")?.0,
            _ => return None,
        };
        if v > 0 {
            loc.take(base & 15)?;
        }
        let start = pos.checked_add(loc.num(sizes >> 4)?)?;
        let len = loc.num(sizes & 15)?;
        return src.get(start..start.checked_add(len)?);
    }
    None
}
pub(super) fn find(data: &[u8]) -> Option<GainItem<'_>> {
    let mut meta = Reader(data).child(b"meta")?;
    meta.full()?;
    let mut pitm = meta.child(b"pitm")?;
    let (v, _) = pitm.full()?;
    let width = if v == 0 { 2 } else { 4 };
    let offset = pitm.0.as_ptr() as usize - data.as_ptr() as usize;
    let primary = pitm.num(width)?;
    let mut refs = meta.child(b"iref")?;
    let (v, _) = refs.full()?;
    let ids = if v == 0 { 2 } else { 4 };
    let tone = tmap_id(meta);
    let mut selected = None;
    for (kind, mut reference) in refs.boxes() {
        if !matches!(kind, b"auxl" | b"dimg") {
            continue;
        }
        let from = reference.num(ids)?;
        let n = reference.num(2)?;
        if kind == b"dimg"
            && Some(from) == tone
            && n == 2
            && reference.num(ids)? == primary
            && let Some(iso) = payload(data, meta, from)
        {
            selected = Some((reference.num(ids)?, Some(iso)));
            break;
        }
        if kind == b"auxl"
            && n == 1
            && reference.num(ids)? == primary
            && apple_property(meta.child(b"iprp")?, from).is_some()
        {
            selected = Some((from, None));
        }
    }
    let (id, iso) = selected?;
    if id == 0 || id == primary || (width == 2 && id > 65535) {
        return None;
    }
    // Reuse the normal decoder's grid, cropping and orientation support by
    // changing only pitm in a private copy. All file offsets stay valid.
    let mut image = data.to_vec();
    image[offset..offset + width].copy_from_slice(&id.to_be_bytes()[8 - width..]);
    Some(GainItem { image, iso })
}
