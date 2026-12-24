<p align="center">
  <img src="assets/icon.png" alt="" width="84">
</p>
<h1 align="center">GlassImage</h1>
<p align="center">
  A Windows image viewer written in Rust, with a real-time glass backdrop, support for HDR photos and camera RAW files, and lightweight editing tools.
</p>
<p align="center">
  <a href="#glass-effect">Glass Effect</a> ·
  <a href="#supported-formats">Supported Formats</a> ·
  <a href="#keyboard-shortcuts">Keyboard Shortcuts</a> ·
  <a href="#build-from-source">Build from Source</a>
</p>

<p align="center">
  <img src="docs/images/glass.webp" width="100%" alt="GlassImage project banner">
</p>

GlassImage renders the image and the glass backdrop on separate layers. As you move the window, colors from the desktop refract around its edges, while the frosted effect applies only to the backdrop. Press **F11** to hide the toolbar and glass backdrop and view the image on a pure black canvas.

> For the best in-app font rendering, we recommend using PingFang.

## Why I Built GlassImage

I still haven't found an image viewer I'm completely happy with.

Open-source viewers often have incomplete support for newer formats such as AVIF and JPEG XL, especially when it comes to HDR display. Some also fall short in interface design, interaction details, or animation smoothness, while packing in features I rarely need.

On the other hand, some proprietary apps handle HDR well, but their closed ecosystems and pricing models don't work for me.

So I decided to use Rust to rebuild a series of apps I use every day, starting from scratch. My approach is simple: keep the features that are genuinely useful in everyday use, and spend more time on performance, interactions, visual design, and the small details.

I want these apps to be simple, smooth, and beautiful. Fewer unnecessary features, more attention to how the app feels to use.

🎉 [GlassReader](https://github.com/Evelynn226/GlassReader) is ready to try. It's a single reader for PDF, Markdown, and EPUB.

## Glass Effect

Press **S** to open **Appearance & Glass**, or **D** to switch between the Charcoal and Light themes. The glass effect is rendered in real time by [RustyFiles' rf-glass](https://github.com/gelenmedya/rustyfiles/tree/ef1bb6a6e28c8a36db47745cf823df3bd2cbafc5/crates/rf-glass).

| What you want | How to get it |
| --- | --- |
| Let more of the desktop colors show through | Lower **Base Color Opacity** and raise **Saturation** slightly. |
| Make desktop text less distracting | Increase **Frosting** and **Base Color Opacity**. |
| Make the refraction around the window edges more visible | Increase **Refraction**, then use **Tint** to adjust how light or dark the glass looks. |
| Recreate the banner above | Use the dark theme with **Frosting** 54, **Tint** 45, **Refraction** 88, **Saturation** 38, and **Base Color Opacity** 32. |

![Appearance & Glass panel in the Light theme, with controls for font, frosting, tint, refraction, saturation, and base color opacity](docs/images/appearance.webp)

> The glass effect captures and processes what's behind the window locally. On some systems, the window may be excluded from screenshots and screen recordings. If that happens, temporarily turn off the glass effect. If capture is unavailable, GlassImage falls back to a solid background.

## Viewing and Color

- **Play animated images automatically.** GlassImage plays GIF, animated WebP, APNG, animated AVIF, and animated JPEG XL images using their frame timings and loop counts. You can zoom during playback. Editing switches to a still preview, which you can save as a single image.
- **Open images at their original size when they fit.** Small images open at 100%. Larger ones are scaled down to fit the viewing area without changing their aspect ratio. The mouse wheel zooms smoothly around the center. Hold **Ctrl** while scrolling to pan vertically through tall images. Enable **Lock Horizontal Centering** to prevent sideways drift.
- **View photo information.** Press **I** to show or hide the summary in the upper-left corner. Expand it to see the capture time, camera, lens, exposure settings, and GPS data. Collapse the location details before sharing screenshots.
- **Display HDR images.** GlassImage supports PQ, HLG, BT.2020, Display P3, and common RGB ICC profiles. When Windows HDR is enabled, GlassImage outputs in FP16 scRGB and handles highlights based on the display's reported peak brightness. On SDR displays, it applies tone and gamut mapping automatically.

## Supported Formats

| Category | Formats |
| --- | --- |
| Common image formats | JPEG / JPG / JPE / JFIF, PNG / APNG, WebP, GIF, BMP, ICO |
| Newer image formats | AVIF, HEIC / HEIF / HIF, JPEG XL (JXL) |
| Camera RAW | CR2 / CR3, NEF, ARW, RAF, RW2, ORF, DNG, and more. See [Camera RAW](#camera-raw). |
| Design and high dynamic range | PSD / PSB, TIFF / TIF, Radiance HDR / RGBE, OpenEXR |
| Vector graphics and icons | AI, EPS, SVG / SVGZ, ICO / ICON, ICNS |
| Other | TGA, QOI, DDS, PPM, PBM, PGM, PAM |

### HDR Display for HEIF / HEIC

Turn on HDR in **Windows Settings → System → Display**, then enable **Automatic HDR Output** under **Image Viewing** in GlassImage. When you open an image, the status bar shows its color space and any detected HDR type.

- Native 10-bit HEVC photos support PQ, HLG, and BT.2020. Highlights are compressed automatically on SDR displays.
- For HEIF photos with a valid Apple HDR gain map or a compatible ISO 21496-1 gain map, GlassImage restores highlights based on the display's available brightness. When HDR is off, it uses the primary SDR image. Standard SDR photos retain their original brightness.
- The gain map must be correctly associated with the primary image and contain usable metadata. Unsupported layouts fall back to the primary image. Auxiliary gain maps in JPEG files are not supported by this feature.

### Camera RAW

**Install a decoder if needed.** Go to **Settings → About** and click **Get RAW Extension**, or visit Microsoft's [Raw Image Extension](https://apps.microsoft.com/detail/9NCTDW2W1BH8). Reopen the image after installation. If a compatible Windows decoder is already installed, GlassImage can use it immediately. The installer does not bundle camera decoding libraries.

| Brand or type | Selectable file extensions |
| --- | --- |
| Canon, Nikon | CR2, CR3, CRW, NEF, NRW |
| Sony, Fujifilm | ARW, SRF, SR2, RAF |
| Panasonic, Leica, Olympus / OM SYSTEM | RW2, RWL, RAW, ORF, ORI |
| Pentax, Samsung, Sigma | PEF, SRW, X3F |
| Hasselblad, Phase One, Leaf | 3FR, FFF, IIQ, MOS |
| Kodak, Minolta, Epson, Mamiya, and others | DCR, KDC, MRW, ERF, MEF, MDC, DNG, GPR |

When the status bar reads **RAW · Windows**, GlassImage is using the system decoder. If the decoder is missing or the camera model isn't supported, GlassImage tries to read the camera's embedded JPEG preview or, for some X3F files, an embedded preview. In that case, the status bar shows **RAW · Embedded Preview**. The preview may be smaller than the sensor resolution, and exports use the actual pixel dimensions of the displayed image. Availability depends on the camera model, compression method, and preview data in the file. RAW files can be viewed or saved as copies, but cannot be overwritten.

## Crop and Rotate

Press **E** to enter edit mode. Crop freely or choose an aspect ratio: **1:1, 4:3, 3:4, 3:2, 2:3, 16:9, 9:16, 4:5, or 5:4**. Choosing a ratio centers the largest crop that fits. Drag a corner to resize the crop while preserving its ratio, or drag inside the selection to move it. Press **R** to rotate clockwise; the selection rotates with the image. The reset button restores the full image and switches back to freeform cropping. The current zoom level does not affect export dimensions.

![GlassImage crop tool showing a rule-of-thirds grid, selection dimensions, rotation, and save options](docs/images/crop.webp)

- **Save As** supports PNG, JPEG, lossless WebP, BMP, and TIFF. By default, it saves a PNG copy in the original image's folder with `-编辑` (“edited”) appended to the filename.
- **Replace Original** supports still SDR images in JPEG, PNG, WebP, and BMP. GlassImage asks for confirmation before writing. Overwriting cannot be undone.

Each export is a single still image. EXIF data, GPS data, animation, and layers are not preserved. HDR images are exported as SDR copies, so keep the originals.

## Keyboard Shortcuts

| Action | Shortcut |
| --- | --- |
| Open an image | **Ctrl + O**, or drag and drop a file |
| Previous / Next image | **← / →** or **Page Up / Page Down** |
| Zoom around the center / Pan vertically | Mouse wheel / **Ctrl** + mouse wheel |
| Pan freely | Hold the left mouse button and drag |
| Fit to window / Actual pixels | **0 / 1**, or double-click to toggle |
| Image information / Full screen | **I / F11** |
| Switch theme / Settings | **D / S** |
| Edit / Rotate clockwise | **E / R** |
| Save As / Back | **Ctrl + S / Esc** |

## 🎉 More Lightweight Apps Rebuilt in Rust

These projects are still being refined:

- [GlassClip](https://github.com/Evelynn226/GlassClip) — Clipboard utility
- [GlassZip](https://github.com/Evelynn226/GlassZip) — Archive extraction utility
- [GlassPulse](https://github.com/Evelynn226/GlassPulse) — Floating performance monitor
- [GlassNote](https://github.com/Evelynn226/GlassNote) — Text and code editor
- 🌟 [GlassReader](https://github.com/Evelynn226/GlassReader) — All-in-one PDF, Markdown, and EPUB reader

## Build from Source

You'll need x64 Windows, Rust 1.98 or later on the stable MSVC toolchain, Visual Studio C++ Build Tools, and the Windows SDK. The first build requires an internet connection to download dependencies and fetch the pinned rf-glass commit.

```powershell
cargo build --workspace --release --locked
cargo test --workspace --release --locked
.\target\release\GlassImage.exe
```

To generate an installer and a source archive, run the following command after building. It requires Python 3.11 or later. The output goes to `dist\`.

```powershell
python -X utf8 scripts/release.py
```

[Full User Guide and Troubleshooting (Chinese)](docs/guide.zh-CN.md) · [Third-Party Licenses](THIRD-PARTY.txt) · [rf-glass License](assets/rf-glass-LICENSE)

<sub>The showcase images were composited using GlassImage's UI rendering layer and the rf-glass offscreen rendering API. The backgrounds and sample illustrations are original assets. The actual glass effect varies with your desktop content and settings.</sub>
