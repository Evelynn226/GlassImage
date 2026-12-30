<p align="center">
  <img src="assets/icon.png" alt="" width="84">
</p>
<h1 align="center">GlassImage</h1>
<p align="center">
  用 Rust 编写的 Windows 图片查看器，支持实时玻璃背景、HDR 照片、相机 RAW 和轻量编辑。
</p>
<p align="center">
  <a href="./README.en.md">English</a> ·
  <a href="#玻璃效果">玻璃效果</a> ·
  <a href="#支持格式">支持格式</a> ·
  <a href="#快捷键">快捷键</a> ·
  <a href="#从源码构建">从源码构建</a>
</p>

<p align="center">
  <img src="docs/images/glass.webp" width="100%" alt="Project Banner">
</p>

GlassImage 基于 Rust 与 Windows 原生图形技术栈构建，采用 Direct3D 11、Direct2D 和 DirectComposition 实现 GPU 加速渲染，结合 rf-glass 实时玻璃引擎与 16 位浮点 scRGB 渲染管线，兼顾流畅交互、原生 HDR 显示与轻量化体验。
>为实现最好的软件内字体渲染效果，推荐使用苹方字体。

## 项目初衷

>以图片查看器为例，市面上始终没有一款真正让我满意的软件。
开源软件往往对 AVIF、JXL 等新一代图像格式的支持不够完善，尤其缺乏对 HDR 显示特性的完整支持。同时，部分软件在界面设计、交互细节和动画流畅度上也不尽如人意，还堆砌了许多日常高频使用中并不需要的功能。
另一方面，一些闭源商业软件虽然具备不错的 HDR 显示能力，却让我难以接受其封闭的生态和收费模式。
因此，我决定尝试使用 Rust，从零开始重新打造一系列自己高频使用的软件。
我的理念很简单：不追求大而全，不盲目堆砌功能，只保留真正高频、实用的核心需求。 把更多精力放在性能、交互、视觉设计和细节打磨上。
我希望做出来的软件足够简洁、足够流畅、足够美观。
少一些不必要的功能，多一些恰到好处的体验。

> 喜欢Glass项目的朋友，恳请帮忙右上角点个Star，感谢🙏

### 🎉新项目已完成，欢迎使用Windows现代视频播放器 [GlassPlayer](https://github.com/Evelynn226/GlassPlayer) 

## 玻璃效果

按 **S** 打开「外观与玻璃」，按 **D** 切换炭黑与浅色主题。玻璃由 [RustyFiles 的 rf-glass](https://github.com/gelenmedya/rustyfiles/tree/ef1bb6a6e28c8a36db47745cf823df3bd2cbafc5/crates/rf-glass) 实时渲染。

| 想要的效果 | 调整方法 |
| --- | --- |
| 让背景颜色透进来 | 降低「底色浓度」，适当提高「饱和度」 |
| 减少桌面文字的干扰 | 提高「磨砂」和「底色浓度」 |
| 让窗口边缘的光线弯折更明显 | 提高「折射」，再用「着色」调整明暗 |
| 复现上方主图 | 深色主题，磨砂 54、着色 45、折射 88、饱和度 38、底色浓度 32 |

![浅色主题下的外观与玻璃面板，可调节字体、磨砂、着色、折射、饱和度及底色浓度](docs/images/appearance.webp)

> 玻璃效果在本机采集和处理窗口后方的画面。部分系统会将窗口排除在截图和录屏之外，遇到这种情况可暂时关闭玻璃。捕获不可用时，程序会回退到纯色背景。

## 浏览与色彩

- **自动播放动图。** 按帧间隔和循环次数播放 GIF、动态 WebP、APNG、动态 AVIF 和动态 JXL，支持边播放边缩放。进入编辑后显示静态预览，另存为单张图片。
- **按原始尺寸打开。** 小图以 100% 显示，大图等比缩小到查看区。滚轮围绕中心平滑缩放，按住 Ctrl 滚动可上下查看长图。开启「锁定水平居中」可以避免左右偏移。
- **查看照片信息。** 按 I 显示或隐藏左上角摘要，展开后可查看拍摄时间、相机、镜头、曝光参数和 GPS。分享截图前可收起位置详情。
- **显示 HDR。** 支持 PQ、HLG、BT.2020、Display P3 和常见 RGB ICC 配置。启用 Windows HDR 后，程序通过 FP16 scRGB 输出，按显示器报告的峰值处理高光。在 SDR 屏幕上自动进行色调和色域映射。

## 支持格式

| 类别 | 可打开的格式 |
| --- | --- |
| 常用图片 | JPEG / JPG / JPE / JFIF、PNG / APNG、WebP、GIF、BMP、ICO |
| 新型编码 | AVIF、HEIC / HEIF / HIF、JPEG XL（JXL） |
| 相机 RAW | CR2 / CR3、NEF、ARW、RAF、RW2、ORF、DNG 等，详见[相机 RAW](#相机-raw) |
| 设计与高动态范围 | PSD / PSB、TIFF / TIF、Radiance HDR / RGBE、OpenEXR |
| 矢量图与图标 | AI、EPS、SVG / SVGZ、ICO / ICON、ICNS |
| 其他 | TGA、QOI、DDS、PPM、PBM、PGM、PAM |

### HEIF / HEIC 的 HDR 显示

在 **Windows 设置 → 系统 → 屏幕** 打开 HDR，并在 GlassImage 的「图片浏览」中启用「自动 HDR 输出」。打开图片后，状态栏会标注色彩空间和识别到的 HDR 类型。

- 原生 10 位 HEVC 照片支持 PQ、HLG 和 BT.2020。在 SDR 屏幕上自动压缩高光。
- 对带有效 Apple HDR 增益图或兼容 ISO 21496-1 增益图的 HEIF 照片，按显示器的可用亮度恢复高光。关闭 HDR 时使用 SDR 主图。普通 SDR 照片保留原来的亮度。
- 增益图需要与主图正确关联，且包含可用的元数据。暂不支持的布局会回退到主图。JPEG 辅助增益图不在此范围内。

### 相机 RAW

**按需安装解码器。** 在「设置 → 关于」点击「获取 RAW 扩展」，或访问微软的 [Raw Image Extension](https://apps.microsoft.com/detail/9NCTDW2W1BH8)。安装后重新打开图片。已有兼容 Windows 解码器时可直接使用，安装包不捆绑相机解码库。

| 品牌或类型 | 可选择的文件扩展名 |
| --- | --- |
| 佳能、尼康 | CR2、CR3、CRW、NEF、NRW |
| 索尼、富士 | ARW、SRF、SR2、RAF |
| 松下、徕卡、奥林巴斯 / OM SYSTEM | RW2、RWL、RAW、ORF、ORI |
| 宾得、三星、适马 | PEF、SRW、X3F |
| 哈苏、飞思、利图 | 3FR、FFF、IIQ、MOS |
| 柯达、美能达、爱普生、玛米亚及其他 | DCR、KDC、MRW、ERF、MEF、MDC、DNG、GPR |

状态栏显示 **RAW · Windows** 时使用系统解码器。若解码器缺失或机型不支持，GlassImage 会尝试读取相机内嵌的 JPEG 或部分 X3F 预览，并标注 **RAW · 内嵌预览**。预览可能小于传感器分辨率，导出也以实际显示的像素尺寸为准。可用性取决于机型、压缩方式和文件中的预览数据。RAW 仅支持查看和另存副本。

## 裁切与旋转

按 **E** 进入编辑。可自由裁切，也可选择 **1:1、4:3、3:4、3:2、2:3、16:9、9:16、4:5、5:4**。选择比例后居中框选最大可用范围，拖动边角保持比例。拖动选区内部可移动选框。按 **R** 顺时针旋转，选区会跟随图片旋转。重置按钮恢复整图及自由比例。导出尺寸与当前缩放比例无关。
![GlassImage 裁切工具，显示三分网格、选区尺寸、旋转及保存选项](docs/images/crop.webp)

- **另存为** 支持 PNG、JPEG、无损 WebP、BMP 和 TIFF。默认在原图目录生成带「-编辑」后缀的 PNG 副本。
- **替换原图** 支持静态 SDR JPEG、PNG、WebP 和 BMP，写入前会要求确认。覆盖无法撤销。

导出结果为单张静态图片，不保留 EXIF、GPS、动画或图层。HDR 图片会另存为 SDR 副本，建议保留原片。

## 快捷键

| 操作 | 快捷方式 |
| --- | --- |
| 打开图片 | Ctrl + O，或拖放文件 |
| 上一张 / 下一张 | ← / →，或 Page Up / Page Down |
| 居中缩放 / 垂直平移 | 滚轮 / Ctrl + 滚轮 |
| 自由平移 | 按住鼠标左键拖动 |
| 适应窗口 / 实际像素 | 0 / 1，或双击切换 |
| 图片信息 / 全屏 | I / F11 |
| 切换主题 / 设置 | D / S |
| 编辑 / 顺时针旋转 | E / R |
| 另存为 / 返回 | Ctrl + S / Esc |

## 🎉同类轻量级Rust重写软件（完善中）

- 🌟 [GlassImage](https://github.com/Evelynn226/GlassImage) 全能图片查看器
- 🌟 [GlassReader](https://github.com/Evelynn226/GlassReader) PDF、MD、EPUB三合一阅读器
- 🌟 [GlassPlayer](https://github.com/Evelynn226/GlassPlayer) 现代视频播放器
- [GlassClip](https://github.com/Evelynn226/GlassClip) 剪贴板 
- [GlassZip](https://github.com/Evelynn226/GlassZip) 解压缩软件 
- [GlassPulse](https://github.com/Evelynn226/GlassPulse) 性能监控浮窗
- [GlassNote](https://github.com/Evelynn226/GlassNote) 文本代码编辑器

## 😊Glass系列产品小Q&A
<details>
<summary>📌为什么要做Glass？</summary>

> 作为一个注重视觉设计的人，我过去常年使用 Mac 系统。随着 AI 技术的发展，我逐渐转向了 Windows 平台。但习惯了苹果简洁、优雅的设计美学后，总觉得 Windows 上很难找到一款真正符合自己审美的软件。
于是，我决定亲自动手，打造一款自己喜欢的软件。
特别感谢 [Rustyfiles](https://github.com/gelenmedya/rustyfiles)，为本项目提供了宝贵的开发灵感。

</details>

<details>
<summary>📌会不会做全平台？</summary>

> 项目最初只是为了满足自己的使用需求，因此暂时不会投入额外精力进行跨平台适配或兼容性测试。
目前，所有项目均基于我自己的使用环境进行开发和测试：Windows 11 最新版本、NVIDIA 40系显卡，以及 4K 160Hz HDR 显示器。

</details>

<details>
<summary>📌用什么工具写的？</summary>

> 设计方面，所有产品均由我绘制原型图；开发方面，则采用 O&A 两家顶尖商业大模型协同完成编写，结合各自的优势进行开发与优化。

</details>

<details>
<summary>📌后续计划？</summary>

> 目前，我的个人电脑已经全面换装 Glass 系列产品。现有产品在后续修复一些小 Bug 后，便会进入相对稳定的维护阶段。除非有特别值得加入的新功能，否则不会再进行大规模更新。如果有好的功能建议，欢迎通过 Issues 提出。当然，这并不意味着 Glass 系列就此停下脚步，未来也有可能推出全新的 Glass 系列产品。

</details>

## 从源码构建

准备 x64 Windows、Rust stable MSVC 1.98 或更新版本、Visual Studio C++ 构建工具和 Windows SDK。首次构建需要联网获取依赖及固定提交的 rf-glass。

```powershell
cargo build --workspace --release --locked
cargo test --workspace --release --locked
.\target\release\GlassImage.exe
```

如需生成安装包和源码压缩包，在完成构建后使用 Python 3.11 或更新版本运行以下命令。输出位于 `dist\`。

```powershell
python -X utf8 scripts/release.py
```

[完整使用说明与诊断](docs/guide.zh-CN.md) · [第三方许可](THIRD-PARTY.txt) · [rf-glass 许可](assets/rf-glass-LICENSE)

<sub>展示图使用 GlassImage 的界面渲染层和 rf-glass 离屏渲染接口合成，背景与示例插画为原创素材。实际玻璃效果随桌面内容和参数变化。</sub>

