use super::*;
use draw::Rect as R;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum PageTab {
    View,
    Look,
    About,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Track {
    Zoom,
    Scroll,
    Glass(usize),
    Info,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Act {
    Open,
    Dark,
    Settings,
    Full,
    Min,
    Max,
    Close,
    Prev,
    Next,
    Less,
    More,
    Fit,
    Actual,
    Rotate,
    Edit,
    TurnLeft,
    ResetCrop,
    Ratio(usize),
    WheelMode,
    CancelEdit,
    SaveAs,
    ChooseFormat(usize),
    ChooseFolder(usize),
    Field(usize),
    Dismiss,
    Confirm,
    Replace,
    Info,
    Glass,
    MaximizedRefraction,
    Slider(Track),
    Reset,
    Assoc,
    Hdr,
    Panel,
    Reveal,
    Expand,
    Page(usize),
    Tab(PageTab),
    AutoUpdate,
    CheckUpdate,
    ShowUpdate,
    Homepage,
    Download,
    RawStore,
    Start(Startup),
    Remember,
    CenterLock,
    ChooseFont,
    Font(usize),
    FontScroll(isize),
    FontBack,
    DefaultFont,
}
pub struct Hit(pub R, pub Act, pub &'static str);
pub struct Theme {
    bg: u32,
    panel: u32,
    txt: u32,
    dim: u32,
    edge: u32,
    hover: u32,
    accent: u32,
    selected: u32,
}
impl Theme {
    fn new(dark: bool) -> Self {
        if dark {
            Self {
                bg: 0x181818,
                panel: 0x252526,
                txt: 0xf3f4f4,
                dim: 0xbec4c2,
                edge: 0x414342,
                hover: 0x343635,
                accent: 0x75e6bc,
                selected: 0x203c33,
            }
        } else {
            Self {
                bg: 0xf3f5f6,
                panel: 0xffffff,
                txt: 0x202525,
                dim: 0x515e5e,
                edge: 0xd5dcdb,
                hover: 0xe5eae9,
                accent: 0x007452,
                selected: 0xcff1e6,
            }
        }
    }
}
struct Ui<'a> {
    c: &'a Canvas,
    a: &'a App,
    t: Theme,
    hits: Vec<Hit>,
}
impl Ui<'_> {
    fn hit(&mut self, r: R, act: Act, tip: &'static str) -> bool {
        self.hits.push(Hit(r, act, tip));
        r.contains(self.a.mouse)
    }
    fn icon(&mut self, r: R, act: Act, code: u32, tip: &'static str) {
        let on = (act == Act::Settings && code == 0xe713 && self.a.settings)
            || (act == Act::Info && code == 0xe946 && self.a.opt.info)
            || (act == Act::Fit && self.a.fit);
        let hover = self.hit(r, act, tip);
        let t = &self.t;
        let close = hover && act == Act::Close;
        if hover || on {
            self.c.fill(
                r.inset(1.),
                7.,
                if close {
                    0xc42b36
                } else if on {
                    t.selected
                } else {
                    t.hover
                },
                1.,
            )
        }
        self.c.glyph(
            r,
            code,
            if matches!(act, Act::Min | Act::Max | Act::Close) {
                12
            } else {
                16
            },
            if on {
                t.accent
            } else if close {
                0xffffff
            } else {
                t.txt
            },
        )
    }
    fn button(&mut self, r: R, act: Act, text: &str, primary: bool) {
        let hot = self.hit(r, act, "");
        let t = &self.t;
        let fill = if primary {
            if hot { 0x99f4d6 } else { 0x75e6bc }
        } else if hot {
            t.hover
        } else {
            t.panel
        };
        self.c.fill(r, 8., fill, 1.);
        if !primary {
            self.c.border(r, 8., t.edge, 1.)
        }
        self.c
            .text(r, text, 14, 3, if primary { 0x102e24 } else { t.txt });
    }
    fn bar(&mut self, w: f32) {
        let c = self.c;
        let a = self.a;
        c.fill(R(0., 0., w, 54.), 0., self.t.bg, 0.56);
        c.fill(R(0., 53., w, 1.), 0., self.t.edge, 0.8);
        c.photo(&a.logo, (28., 27.), 28. / a.logo.w, 0);
        c.text(R(50., 0., 123., 53.), "GlassImage", 17, 1, self.t.txt);
        c.fill(R(164., 17., 1., 20.), 0., self.t.edge, 1.);
        if self.a.editor.is_some() {
            c.text(
                R(185., 0., w - 338., 54.),
                "编辑图片    /    拖动选框或边角裁切",
                14,
                0,
                self.t.accent,
            );
        } else {
            let open = R(178., 10., 85., 34.);
            let hot = self.hit(open, Act::Open, "打开图片  Ctrl+O");
            c.fill(
                open,
                7.,
                if hot { self.t.hover } else { self.t.panel },
                0.97,
            );
            c.border(open, 7., self.t.edge, 0.85);
            c.folder(R(186., 10., 25., 34.), self.t.accent);
            c.text(R(216., 10., 42., 34.), "打开", 14, 0, self.t.txt);
            let mut avail = w - 552.;
            if a.update.available() {
                self.button(R(w - 352., 11., 78., 32.), Act::ShowUpdate, "有新版", true);
                avail -= 86.;
            }
            if avail > 45.
                && let Some(p) = &a.path
            {
                let name = p.file_name().unwrap_or_default().to_string_lossy();
                c.text(
                    R(280., 0., avail, 53.),
                    &short(&name, (avail / 12.) as usize),
                    13,
                    2,
                    self.t.dim,
                );
            }
            self.icon(R(w - 265., 9., 36., 36.), Act::Full, 0xe740, "全屏  F11");
            self.icon(
                R(w - 225., 9., 36., 36.),
                Act::Dark,
                if a.opt.dark { 0xe706 } else { 0xe708 },
                "切换深浅色  D",
            );
            self.icon(
                R(w - 185., 9., 36., 36.),
                Act::Settings,
                0xe713,
                "外观与设置  S",
            );
        }
        c.fill(R(w - 141., 17., 1., 20.), 0., self.t.edge, 1.);
        self.icon(R(w - 135., 6., 43., 41.), Act::Min, 0xe921, "最小化");
        self.icon(
            R(w - 91., 6., 43., 41.),
            Act::Max,
            if a.win.is_maximized() { 0xe923 } else { 0xe922 },
            "最大化 / 还原",
        );
        self.icon(R(w - 47., 6., 43., 41.), Act::Close, 0xe8bb, "关闭");
    }
    fn empty(&mut self, area: R) {
        let (x, y) = area.mid();
        let a = self.a;
        let c = self.c;
        if a.loading {
            if a.loaded_once {
                return;
            }
            c.text(
                R(x - 180., y - 24., 360., 48.),
                "正在解码图片…",
                17,
                2,
                self.t.dim,
            );
            return;
        }
        if let Some(e) = &a.err {
            c.glyph(R(x - 40., y - 103., 80., 60.), 0xe7ba, 34, 0xf1b873);
            c.text(
                R(x - 210., y - 40., 420., 36.),
                "无法显示这张图片",
                20,
                3,
                self.t.txt,
            );
            c.text(
                R(20., y + 2., area.2 - 40., 32.),
                &short(e, 48),
                13,
                2,
                self.t.dim,
            );
            self.button(
                R(x - 76., y + 54., 152., 42.),
                Act::Open,
                "打开其他图片",
                true,
            );
            return;
        }
        let k = (area.3 / 440.).min(1.);
        if let Some(art) = &a.art {
            c.photo(art, (x, y - 82. * k), 314. * k / art.w, 0);
        }
        let by = y + 16. * k;
        c.text(
            R(x - 215., by, 430., 40.),
            "拖放图片到这里",
            24,
            3,
            self.t.txt,
        );
        c.text(
            R(x - 265., by + 43., 530., 26.),
            "支持 JPEG、PNG、AVIF、HEIC、JXL、PSD、PSB、TIFF 和 HDR 等格式",
            13,
            2,
            self.t.dim,
        );
        let r = R(x - 89., by + 90., 178., 44.);
        let hot = self.hit(r, Act::Open, "");
        c.fill(r, 10., if hot { 0x9af2d5 } else { 0x75e6bc }, 1.);
        c.folder(R(x - 76., by + 90., 30., 44.), 0x102e24);
        c.text(R(x - 39., by + 90., 74., 44.), "打开图片", 15, 1, 0x102e24);
        c.text(R(x + 31., by + 90., 48., 44.), "Ctrl+O", 11, 2, 0x255545);
    }
    fn edit_controls(&mut self, w: f32, h: f32, editor: &edit::Editor) {
        let a = self.a;
        let c = self.c;
        let f = a.frame();
        let r = editor.selection.rect(f, a.view.z);
        let (x, y, rw, rh) = (r.0, r.1, r.2, r.3);
        for mask in [
            R(f.0, f.1, f.2, y - f.1),
            R(f.0, y + rh, f.2, (f.1 + f.3 - y - rh).max(0.)),
            R(f.0, y, x - f.0, rh),
            R(x + rw, y, (f.0 + f.2 - x - rw).max(0.), rh),
        ] {
            if mask.2 > 0. && mask.3 > 0. {
                c.fill(mask, 0., 0, 0.72);
            }
        }
        for n in [1., 2.] {
            c.fill(R(x + rw * n / 3., y, 0.8, rh), 0., 0xffffff, 0.52);
            c.fill(R(x, y + rh * n / 3., rw, 0.8), 0., 0xffffff, 0.52);
        }
        c.border(r, 0., 0xffffff, 1.);
        for xx in [x, x + rw * 0.5, x + rw] {
            for yy in [y, y + rh * 0.5, y + rh] {
                if xx == x + rw * 0.5 && yy == y + rh * 0.5 {
                    continue;
                }
                let dot = R(xx - 4., yy - 4., 8., 8.);
                c.fill(dot, 2., 0xffffff, 1.);
                c.border(dot, 2., 0x1c3830, 0.9);
            }
        }
        let (cw, ch) = editor.selection.size();
        let bx = (w - 574.) / 2.;
        let by = h - 74.;
        let dock = R(bx, by - 42., 574., 100.);
        c.fill(dock, 14., self.t.panel, 0.99);
        c.border(dock, 14., self.t.edge, 1.);
        self.hit(dock, Act::Panel, "");
        if a.saving.is_some() {
            c.text(dock, "正在保存全尺寸图片…", 15, 3, self.t.accent);
            return;
        }
        let ratios = std::array::from_fn::<_, { edit::RATIOS.len() }, _>(|i| {
            (Act::Ratio(i), edit::RATIOS[i].0)
        });
        self.segment(
            R(bx + 10., by - 33., 554., 34.),
            &ratios,
            Act::Ratio(editor.ratio),
        );
        c.text(
            R(bx + 12., by + 5., 126., 24.),
            "裁切尺寸",
            12,
            2,
            self.t.dim,
        );
        c.text(
            R(bx + 9., by + 25., 132., 25.),
            &format!("{cw} × {ch}"),
            14,
            3,
            self.t.accent,
        );
        c.fill(R(bx + 144., by + 12., 1., 34.), 0., self.t.edge, 1.);
        self.icon(
            R(bx + 152., by + 10., 38., 38.),
            Act::TurnLeft,
            0xe7a7,
            "向左旋转 90°",
        );
        self.icon(
            R(bx + 192., by + 10., 38., 38.),
            Act::Rotate,
            0xe7ad,
            "向右旋转 90°  R",
        );
        self.icon(
            R(bx + 232., by + 10., 38., 38.),
            Act::ResetCrop,
            0xe72c,
            "重置裁切框",
        );
        self.button(
            R(bx + 278., by + 10., 71., 38.),
            Act::CancelEdit,
            "取消",
            false,
        );
        if a.path
            .as_ref()
            .is_some_and(|p| save::replaceable(p, a.hdr_image))
            && a.playback.is_none()
        {
            self.button(
                R(bx + 357., by + 10., 101., 38.),
                Act::Replace,
                "替换原图",
                false,
            );
            self.button(
                R(bx + 466., by + 10., 98., 38.),
                Act::SaveAs,
                "另存为",
                true,
            );
        } else {
            self.button(
                R(bx + 357., by + 10., 207., 38.),
                Act::SaveAs,
                if a.hdr_image {
                    "另存为 SDR 副本"
                } else {
                    "另存为副本"
                },
                true,
            );
        }
    }

    fn destination(&mut self, w: f32, h: f32, d: &destination::Destination) {
        let c = self.c;
        let screen = R(0., 0., w, h);
        c.fill(screen, 0., 0, 0.55);
        self.hit(screen, Act::Panel, "");
        let x = (w - 454.) / 2.;
        let y = (h - 352.) / 2.;
        let panel = R(x - 22., y, 498., 352.);
        c.fill(panel, 16., self.t.panel, 1.);
        c.border(panel, 16., self.t.edge, 1.);
        c.text(R(x, y + 12., 320., 36.), "另存为图片", 18, 1, self.t.txt);
        self.icon(
            R(x + 424., y + 12., 32., 32.),
            Act::Dismiss,
            0xe8bb,
            "返回编辑  Esc",
        );
        for (i, label) in ["文件名", "文件夹"].iter().enumerate() {
            let top = y + 60. + i as f32 * 52.;
            c.text(R(x, top, 66., 36.), label, 14, 0, self.t.dim);
            let field = R(x + 66., top, 388., 36.);
            self.hit(field, Act::Field(i), "点击后输入，或按 Ctrl+V 粘贴");
            let active = d.focus == i;
            let selected = active && d.selected;
            c.fill(
                field,
                7.,
                if selected { self.t.selected } else { self.t.bg },
                1.,
            );
            c.border(
                field,
                7.,
                if active { self.t.accent } else { self.t.edge },
                1.,
            );
            let width = if i == 0 { 305. } else { 365. };
            let mut label = short(&d.fields[i], if i == 0 { 24 } else { 34 });
            if active && !selected {
                label.push('│');
            }
            c.text(R(x + 77., top, width, 36.), &label, 14, 0, self.t.txt);
            if i == 0 {
                c.text(
                    R(x + 381., top, 61., 36.),
                    &format!(".{}", destination::EXTENSIONS[d.format]),
                    14,
                    8,
                    self.t.accent,
                );
            }
        }
        for (i, label) in ["原图目录", "图片", "桌面"].iter().enumerate() {
            self.button(
                R(x + 66. + i as f32 * 132., y + 157., 124., 32.),
                Act::ChooseFolder(i),
                label,
                false,
            );
        }
        c.text(R(x, y + 205., 64., 38.), "格式", 14, 0, self.t.dim);
        self.segment(
            R(x + 66., y + 205., 388., 38.),
            &[
                (Act::ChooseFormat(0), "PNG"),
                (Act::ChooseFormat(1), "JPEG"),
                (Act::ChooseFormat(2), "WebP"),
                (Act::ChooseFormat(3), "BMP"),
                (Act::ChooseFormat(4), "TIFF"),
            ],
            Act::ChooseFormat(d.format),
        );
        let note = if self.a.hdr_image {
            "将色调映射为 SDR，导出单张图片，不保留 EXIF"
        } else if d.format == 1 {
            "JPEG 质量 95，透明区域填白，不保留 EXIF"
        } else {
            "点击上方字段可更名或粘贴路径，保存时不保留 EXIF"
        };
        c.text(R(x, y + 248., 454., 30.), note, 13, 0, self.t.dim);
        self.button(R(x + 238., y + 292., 98., 38.), Act::Dismiss, "返回", false);
        self.button(R(x + 346., y + 292., 108., 38.), Act::Confirm, "保存", true);
    }

    fn controls(&mut self, w: f32, h: f32) {
        let a = self.a;
        let c = self.c;
        let x = (w - 550.) / 2.;
        let y = h - 64.;
        let dock = R(x, y, 550., 50.);
        c.fill(R(x, y + 4., 550., 50.), 15., 0x000000, 0.12);
        c.fill(dock, 14., self.t.panel, 0.97);
        c.border(dock, 14., self.t.edge, 1.);
        self.hit(dock, Act::Panel, "");
        for dx in [89., 258., 386., 493.] {
            c.fill(R(x + dx, y + 14., 1., 22.), 0., self.t.edge, 1.)
        }
        for (dx, act, code, tip) in [
            (7., Act::Prev, 0xe76b, "上一张  ←"),
            (45., Act::Next, 0xe76c, "下一张  →"),
            (97., Act::Less, 0xe738, "缩小  −"),
            (213., Act::More, 0xe710, "放大  +"),
            (266., Act::Fit, 0xe9a6, "适应窗口  0"),
            (306., Act::Actual, 0xe71e, "实际大小  1"),
            (346., Act::Rotate, 0xe7ad, "顺时针旋转  R"),
            (503., Act::Info, 0xe946, "图片信息  I"),
        ] {
            self.icon(R(x + dx, y + 7., 36., 36.), act, code, tip);
        }
        let edit = R(x + 396., y + 7., 88., 36.);
        let hot = self.hit(edit, Act::Edit, "裁切与旋转  E");
        c.fill(
            edit,
            8.,
            if hot { self.t.hover } else { self.t.selected },
            1.,
        );
        c.glyph(R(edit.0 + 9., edit.1, 25., 36.), 0xe7a8, 16, self.t.accent);
        c.text(
            R(edit.0 + 41., edit.1, 40., 36.),
            "编辑",
            14,
            1,
            self.t.accent,
        );
        let pct = R(x + 135., y + 8., 76., 34.);
        if self.hit(pct, Act::Actual, "实际大小  1") {
            c.fill(pct, 7., self.t.hover, 1.)
        }
        c.text(
            pct,
            &format!("{:.0}%", a.view.z * a.canvas.dpi * 100.),
            14,
            3,
            self.t.txt,
        );
    }
    fn toggle(&mut self, r: R, act: Act, label: &str, on: bool) {
        self.hit(r, act, "");
        let t = &self.t;
        self.c.text(r, label, 14, 0, t.txt);
        let x = r.0 + r.2 - 40.;
        let y = r.mid().1 - 10.;
        self.c.fill(
            R(x, y, 40., 20.),
            10.,
            if on { t.accent } else { t.edge },
            1.,
        );
        self.c.fill(
            R(x + if on { 23. } else { 3. }, y + 3., 14., 14.),
            7.,
            if on { t.bg } else { t.txt },
            1.,
        );
    }
    fn segment(&mut self, r: R, items: &[(Act, &str)], selected: Act) {
        self.c.fill(r, 8., self.t.bg, 1.);
        let width = (r.2 - 6.) / items.len() as f32;
        for (i, &(action, label)) in items.iter().enumerate() {
            let b = R(r.0 + 3. + width * i as f32, r.1 + 3., width, r.3 - 6.);
            let hot = self.hit(b, action, "");
            let on = selected == action;
            if on || hot {
                self.c
                    .fill(b, 6., if on { self.t.selected } else { self.t.hover }, 1.);
            }
            self.c.text(
                b,
                label,
                13,
                if on { 3 } else { 2 },
                if on { self.t.accent } else { self.t.dim },
            );
        }
    }
    fn slider(&mut self, r: R, track: Track, label: &str, fraction: f32, value: &str) {
        let R(x, y, w, h) = r;
        let bar = R(x + 84., y, w - 142., h);
        self.hit(bar, Act::Slider(track), "");
        self.c.text(R(x, y, 80., h), label, 13, 0, self.t.dim);
        self.c
            .text(R(x + w - 52., y, 52., h), value, 13, 8, self.t.txt);
        let m = bar.mid().1;
        let d = fraction.clamp(0., 1.) * bar.2;
        self.c
            .fill(R(bar.0, m - 2., bar.2, 4.), 2., self.t.edge, 1.);
        self.c.fill(R(bar.0, m - 2., d, 4.), 2., self.t.accent, 1.);
        self.c
            .fill(R(bar.0 + d - 6., m - 6., 12., 12.), 6., self.t.accent, 1.);
    }
    fn panel(&mut self, w: f32, h: f32) {
        let a = self.a;
        let c = self.c;
        let ph = 502f32.min(h - 76.);
        let r = R(w - 374., if a.full { 12. } else { 60. }, 360., ph);
        c.fill(R(r.0 - 3., r.1 + 5., r.2 + 6., r.3 + 3.), 17., 0, 0.18);
        c.fill(r, 14., self.t.panel, 1.);
        c.border(r, 14., self.t.edge, 1.);
        self.hit(r, Act::Panel, "");
        let x = r.0 + 20.;
        let y = r.1;
        let iw = r.2 - 40.;
        if let Some(p) = &a.picker {
            self.icon(
                R(x - 8., y + 9., 32., 32.),
                Act::FontBack,
                0xe72b,
                "返回设置",
            );
            c.text(
                R(x + 31., y + 6., 180., 38.),
                "选择界面字体",
                16,
                1,
                self.t.txt,
            );
            self.icon(
                R(w - 58., y + 8., 34., 34.),
                Act::Settings,
                0xe8bb,
                "关闭设置",
            );
            let input = R(x, y + 52., iw, 34.);
            c.fill(input, 7., self.t.bg, 1.);
            c.border(input, 7., self.t.accent, 0.7);
            c.glyph(R(x + 5., y + 52., 28., 34.), 0xe721, 14, self.t.accent);
            let empty = p.query.is_empty();
            c.text(
                R(x + 37., y + 52., iw - 45., 34.),
                if empty {
                    "键入字体名搜索，滚轮翻阅"
                } else {
                    &p.query
                },
                13,
                0,
                if empty { self.t.dim } else { self.t.txt },
            );
            let gap = (ph - 150.) / fonts::VISIBLE as f32;
            for i in 0..fonts::VISIBLE {
                let n = i + p.top;
                let Some(name) = p.name(n) else { break };
                let b = R(x, y + 96. + i as f32 * gap, iw, gap - 1.);
                let hot = self.hit(b, Act::Font(n), "");
                if hot || p.selected == n {
                    c.fill(b, 6., if hot { self.t.hover } else { self.t.selected }, 1.);
                }
                c.text(R(x + 11., b.1, iw - 50., b.3), name, 14, 0, self.t.txt);
                if name == a.opt.font {
                    c.glyph(R(x + iw - 35., b.1, 30., b.3), 0xe73e, 14, self.t.accent);
                }
            }
            if p.matches.is_empty() {
                c.text(R(x, y + 105., iw, 48.), "没有匹配的字体", 14, 2, self.t.dim);
            }
            let fy = y + ph - 46.;
            self.button(R(x, fy, 104., 32.), Act::DefaultFont, "恢复默认", false);
            let total = p.matches.len();
            let end = (p.top + fonts::VISIBLE).min(total);
            c.text(
                R(x + 108., fy, 133., 32.),
                &format!("{} – {}  /  {}", (p.top + 1).min(total), end, total),
                12,
                2,
                self.t.dim,
            );
            self.icon(
                R(x + iw - 72., fy, 32., 32.),
                Act::FontScroll(-8),
                0xe70e,
                "上一页",
            );
            self.icon(
                R(x + iw - 32., fy, 32., 32.),
                Act::FontScroll(8),
                0xe70d,
                "下一页",
            );
            return;
        }
        c.text(R(x, y + 8., 210., 39.), "外观与设置", 17, 1, self.t.txt);
        self.icon(
            R(w - 58., y + 8., 34., 34.),
            Act::Settings,
            0xe8bb,
            "关闭面板",
        );
        self.segment(
            R(x, y + 52., iw, 36.),
            &[
                (Act::Tab(PageTab::View), "图片浏览"),
                (Act::Tab(PageTab::Look), "外观与玻璃"),
                (Act::Tab(PageTab::About), "关于"),
            ],
            Act::Tab(a.tab),
        );
        let base = y + 98.;
        let footer = y + ph - 63.;
        let gap = (footer - base) / 8.;
        if a.tab == PageTab::About {
            let pad = ((ph - 414.) / 8.).max(0.);
            let by = base + 4. + pad;
            c.photo(&a.logo, (x + 27., by + 25.), 50. / a.logo.w, 0);
            c.text(
                R(x + 65., by, iw - 65., 27.),
                "GlassImage",
                20,
                1,
                self.t.txt,
            );
            c.text(
                R(x + 65., by + 28., iw - 65., 22.),
                concat!("版本 ", env!("CARGO_PKG_VERSION"), "    ·    Windows x64"),
                13,
                0,
                self.t.dim,
            );
            self.button(
                R(x, by + 57. + pad, iw, 32.),
                Act::Homepage,
                "GitHub 主页  ·  Evelynn226 / GlassImage",
                false,
            );
            self.toggle(
                R(x, by + 94. + 2.0 * pad, iw, 32.),
                Act::AutoUpdate,
                "自动检查更新",
                a.opt.auto_update,
            );
            c.text(
                R(x, by + 125. + 2.5 * pad, iw, 23.),
                &a.update.status(),
                13,
                0,
                if a.update.available() {
                    self.t.accent
                } else {
                    self.t.dim
                },
            );
            self.button(
                R(x, by + 154. + 3.0 * pad, 147., 36.),
                Act::CheckUpdate,
                if a.update.pending() {
                    "正在检查…"
                } else {
                    "检查更新"
                },
                !a.update.available(),
            );
            self.button(
                R(x + 157., by + 154. + 3.0 * pad, iw - 157., 36.),
                Act::Download,
                if a.update.available() {
                    "浏览器下载新版"
                } else {
                    "打开发布页"
                },
                a.update.available(),
            );
            c.fill(R(x, by + 199. + 4.0 * pad, iw, 1.), 0., self.t.edge, 1.);
            c.text(
                R(x, by + 203. + 5.0 * pad, iw, 24.),
                "相机 RAW",
                15,
                1,
                self.t.txt,
            );
            c.text(
                R(x, by + 226. + 5.5 * pad, iw, 23.),
                "可选微软扩展，支持更多机型和完整解码",
                13,
                0,
                self.t.dim,
            );
            self.button(
                R(x, footer + 8., iw, 38.),
                Act::RawStore,
                "获取 RAW 扩展  ·  Microsoft Store",
                false,
            );
            return;
        }
        if a.tab == PageTab::View {
            let gap = (footer - base) / 10.;
            c.text(R(x, base, iw, gap), "打开时的窗口大小", 13, 0, self.t.dim);
            self.segment(
                R(x, base + gap, iw, gap.min(34.)),
                &[
                    (Act::Start(Startup::Normal), "常规窗口"),
                    (Act::Start(Startup::Maximized), "最大化"),
                    (Act::Start(Startup::Image), "跟随图片"),
                ],
                Act::Start(a.opt.startup),
            );
            self.toggle(
                R(x, base + gap * 2.1, iw, gap),
                Act::Remember,
                "记住上次窗口位置和显示器",
                a.opt.remember,
            );
            self.toggle(
                R(x, base + gap * 3.1, iw, gap),
                Act::Info,
                "左上角显示图片信息   (I)",
                a.opt.info,
            );
            self.toggle(
                R(x, base + gap * 4.1, iw, gap),
                Act::CenterLock,
                "锁定水平居中",
                a.opt.centered,
            );
            self.toggle(
                R(x, base + gap * 5.1, iw, gap),
                Act::WheelMode,
                "Ctrl + 滚轮缩放，滚轮上下移动",
                a.opt.ctrl_zoom,
            );
            let zoom = a.opt.zoom_factor();
            let scroll = a.opt.scroll_factor();
            self.slider(
                R(x, base + gap * 6.1, iw, gap),
                Track::Zoom,
                "每格缩放",
                (zoom - 1.01) / 0.49,
                &format!("{zoom:.2}×"),
            );
            self.slider(
                R(x, base + gap * 7.1, iw, gap),
                Track::Scroll,
                "上下移动",
                (scroll - 0.1) / 2.9,
                &format!("{scroll:.1}×"),
            );
            self.toggle(
                R(x, base + gap * 8.15, iw, gap),
                Act::Hdr,
                "自动 HDR 输出",
                a.opt.hdr,
            );
            let msg = if !a.opt.hdr {
                "已启用 SDR 色调映射".into()
            } else if a.peak > 80. {
                format!("scRGB  ·  显示器峰值 {:.0} nit", a.peak)
            } else {
                "当前为 SDR 显示，自动压缩 HDR 高光".into()
            };
            c.text(R(x, base + gap * 9.1, iw, 22.), &msg, 12, 0, self.t.dim);
        } else {
            c.text(R(x, base, 90., gap), "界面字体", 14, 0, self.t.txt);
            let font = R(x + 85., base, iw - 85., gap);
            let hot = self.hit(font, Act::ChooseFont, "选择系统字体");
            c.fill(font, 7., if hot { self.t.hover } else { self.t.bg }, 1.);
            c.text(
                R(font.0 + 11., base, font.2 - 46., gap),
                &a.opt.font,
                13,
                0,
                self.t.txt,
            );
            c.glyph(R(x + iw - 33., base, 30., gap), 0xe76c, 13, self.t.dim);
            self.toggle(
                R(x, base + gap * 1.14, iw, gap),
                Act::Dark,
                "炭黑深色模式",
                a.opt.dark,
            );
            self.toggle(
                R(x, base + gap * 2.14, iw, gap),
                Act::Glass,
                "rf-glass 玻璃效果",
                a.opt.glass,
            );
            self.toggle(
                R(x, base + gap * 3.15, iw, gap),
                Act::MaximizedRefraction,
                "最大化时保留折射",
                a.opt.maximized_refraction,
            );
            let step = gap * 0.64;
            for (i, label) in ["磨砂", "着色", "折射", "饱和度", "底色浓度", "信息卡浓度"]
                .iter()
                .enumerate()
            {
                let top = base + gap * 4.2 + step * i as f32;
                let (track, val) = match a.opt.params.get(i) {
                    Some(&v) => (Track::Glass(i), v),
                    None => (Track::Info, a.opt.info_opacity),
                };
                self.slider(
                    R(x, top, iw, step),
                    track,
                    label,
                    val / 100.,
                    &format!("{val:.0}"),
                );
            }
        }
        self.button(R(x, footer + 8., 108., 38.), Act::Reset, "全部重置", false);
        self.button(
            R(x + 120., footer + 8., iw - 120., 38.),
            Act::Assoc,
            "一键关联全部格式",
            true,
        );
    }

    fn info(&mut self, area: R) {
        let a = self.a;
        let Some(b) = &a.pic else { return };
        let c = self.c;
        let d = &a.details;
        let mut rows = vec![
            ("修改时间", d.modified.as_str()),
            (
                "显示输出",
                if a.output() > 80. {
                    "scRGB  /  HDR"
                } else {
                    "SDR"
                },
            ),
        ];
        rows.extend(d.rows.iter().map(|(label, v)| (*label, v.as_str())));
        let w = if a.expanded { 278. } else { 232. };
        let mut head = 91.;
        if !d.camera.is_empty() {
            head += 24.;
        }
        if !d.exposure.is_empty() {
            head += 23.;
        }
        let per_page = (((area.3 - head - 76.) / 24.).floor() as usize).max(1);
        let pages = rows.len().div_ceil(per_page);
        let page = a.page.min(pages - 1);
        let extra = if a.expanded {
            48. + 24. * per_page.min(rows.len()) as f32
        } else {
            0.
        };
        let r = R(12., area.1 + 12., w, head + extra);
        let x = r.0 + 12.;
        let y = r.1;
        let iw = w - 24.;
        let alpha = (a.opt.info_opacity / 100.).clamp(0., 1.);
        c.fill(r, 11., if a.opt.dark { 0x0c0e10 } else { 0xffffff }, alpha);
        c.border(r, 11., self.t.edge, alpha * 0.55);
        let name = a
            .path
            .as_ref()
            .and_then(|p| p.file_name())
            .unwrap_or_default()
            .to_string_lossy();
        c.text(R(x, y + 7., iw - 52., 28.), &name, 14, 1, self.t.txt);
        c.text(
            R(x + iw - 78., y + 58., 78., 22.),
            &format!("{} / {}", a.idx + 1, a.files.len().max(1)),
            12,
            8,
            self.t.accent,
        );
        self.icon(
            R(x + iw - 53., y + 7., 27., 28.),
            Act::Expand,
            if a.expanded { 0xe70e } else { 0xe70d },
            if a.expanded {
                "收起详情"
            } else {
                "展开拍摄信息"
            },
        );
        self.icon(
            R(x + iw - 23., y + 7., 28., 28.),
            Act::Info,
            0xe8bb,
            "隐藏图片信息  I",
        );
        c.text(
            R(x, y + 36., iw, 22.),
            &format!("{} × {}  ·  {}  ·  {}", b.w, b.h, a.ext(), a.size()),
            12,
            0,
            self.t.txt,
        );
        c.text(R(x, y + 58., iw - 65., 22.), &a.space, 12, 0, self.t.accent);
        let mut top = y + 82.;
        if !d.camera.is_empty() {
            c.glyph(R(x, top, 18., 24.), 0xe722, 14, self.t.dim);
            c.text(R(x + 25., top, iw - 25., 24.), &d.camera, 13, 1, self.t.txt);
            top += 24.;
        }
        if !d.exposure.is_empty() {
            c.text(R(x, top, iw, 23.), &d.exposure, 12, 0, self.t.txt);
        }
        if !a.expanded {
            return;
        }
        top = y + head;
        c.fill(R(x, top, iw, 1.), 0., self.t.edge, 1.);
        top += 5.;
        for &(key, v) in rows.iter().skip(page * per_page).take(per_page) {
            c.text(R(x, top, 53., 24.), key, 12, 0, self.t.dim);
            c.text(R(x + 55., top, iw - 55., 24.), v, 12, 8, self.t.txt);
            top += 24.;
        }
        let fy = y + r.3 - 38.;
        let reveal = R(x, fy, 130., 30.);
        let hot = self.hit(reveal, Act::Reveal, "在文件夹中显示");
        c.folder(R(x, fy, 21., 30.), self.t.accent);
        c.text(
            R(x + 26., fy, 110., 30.),
            "在文件夹中显示",
            13,
            0,
            if hot { self.t.accent } else { self.t.txt },
        );
        if pages > 1 {
            self.icon(
                R(x + iw - 106., fy, 30., 30.),
                Act::Page((page + pages - 1) % pages),
                0xe76b,
                "上一页",
            );
            c.text(
                R(x + iw - 76., fy, 46., 30.),
                &format!("{} / {pages}", page + 1),
                12,
                2,
                self.t.dim,
            );
            self.icon(
                R(x + iw - 30., fy, 30., 30.),
                Act::Page((page + 1) % pages),
                0xe76c,
                "下一页",
            );
        }
    }
}
fn short(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        return s.into();
    }
    let end = (n / 3).min(8);
    format!(
        "{}…{}",
        s.chars().take(n - end).collect::<String>(),
        s.chars().skip(s.chars().count() - end).collect::<String>()
    )
}
pub fn paint(a: &App) -> Vec<Hit> {
    let c = &a.canvas;
    let (w, h) = a.dims;
    let mut ui = Ui {
        c,
        a,
        t: Theme::new(a.opt.dark),
        hits: vec![],
    };
    let area = a.area();
    let (x, y) = area.mid();
    let opacity = if a.running && !a.full {
        a.opt.params[4] / 100.
    } else {
        1.
    };
    c.fill(
        R(0., 0., w, h),
        0.,
        if a.full { 0 } else { ui.t.bg },
        opacity,
    );
    if let Some(b) = a.pic.as_ref().or(a.previous.as_ref()) {
        c.clip(if a.full { area } else { R(0., 54., w, h - 54.) });
        let b = if a.editor.is_some() {
            b
        } else {
            a.playback
                .as_ref()
                .and_then(|p| p.current.as_ref())
                .unwrap_or(b)
        };
        c.photo(b, (x + a.view.x, y + a.view.y), a.view.z, a.turn);
        c.pop();
    } else {
        ui.empty(area)
    }
    if !a.full {
        ui.bar(w);
        if let Some(editor) = &a.editor {
            ui.edit_controls(w, h, editor)
        } else if a.pic.is_some() || a.previous.is_some() {
            ui.controls(w, h)
        }

        c.border(R(0.5, 0.5, w - 1., h - 1.), 8., ui.t.edge, 0.9);
    } else if a.mouse.1 < 65. {
        ui.icon(
            R(w - 58., 10., 42., 42.),
            Act::Full,
            0xe73f,
            "退出全屏  Esc",
        );
    }
    if a.editor.is_none() && a.opt.info && (!a.settings || w >= 760.) {
        ui.info(area);
    }
    if a.settings {
        ui.panel(w, h)
    }
    if let Some(d) = &a.destination {
        ui.destination(w, h, d);
    }
    if a.hovered.elapsed().as_millis() > 440
        && let Some(Hit(r, _, tip)) = ui.hits.iter().rev().find(|hit| hit.0.contains(a.mouse))
        && !tip.is_empty()
    {
        let tw = tip.chars().count() as f32 * 12. + 20.;
        let bx = (r.mid().0 - tw / 2.).clamp(8., w - tw - 8.);
        let br = R(
            bx,
            if r.1 > 120. {
                r.1 - 43.
            } else {
                r.1 + r.3 + 8.
            },
            tw,
            32.,
        );
        c.fill(br, 6., ui.t.panel, 1.);
        c.border(br, 6., ui.t.edge, 1.);
        c.text(br, tip, 12, 2, ui.t.txt);
    }
    ui.hits
}
