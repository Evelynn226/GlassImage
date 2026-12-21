<p align="center">
  <img src="assets/icon.png" alt="" width="84">
</p>
<h1 align="center">GlassImage</h1>
<p align="center">
  用 Rust 编写的 Windows 图片查看器，支持实时玻璃背景、HDR 显示和轻量编辑。
</p>
<p align="center">
  <a href="#安装">安装</a> ·
  <a href="#玻璃效果">玻璃效果</a> ·
  <a href="#支持格式">支持格式</a> ·
  <a href="#快捷键">快捷键</a> ·
  <a href="#从源码构建">从源码构建</a>
</p>

![GlassImage 深色主题下的雪峰插画，窗口两侧呈现蓝绿色桌面背景的磨砂与折射效果](docs/images/glass.webp)

GlassImage 把图片和玻璃背景分层绘制。移动窗口时，桌面的颜色沿着窗口边缘折射，磨砂只作用于背景。按 **F11** 可以隐藏工具栏和玻璃背景，在纯黑画布上看图。
>为实现最好的软件内字体渲染效果，推荐使用苹方字体。

## 安装

适用于 **Windows x64**，建议使用 Windows 11。

1. 准备 Windows x64 安装包 `GlassImage-0.1.3-Setup-x64.exe`。如果仓库的 **Releases** 暂未提供安装包，可以[从源码构建](#从源码构建)。
2. 运行安装包。程序安装到 `%LOCALAPPDATA%\GlassImage`，无需管理员权限。当前安装包未签名。
3. 将图片拖入窗口，或在资源管理器中右击图片，选择「用GlassImage打开」。Windows 11 可按 **Shift + F10** 打开经典菜单。

安装包包含资源管理器缩略图扩展。要把 GlassImage 设为默认查看器，打开「设置 → 一键关联全部格式」，再到 Windows 默认应用页面确认。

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

- **按原始尺寸打开。** 小图以 100% 显示，大图等比缩小到查看区。滚轮围绕中心平滑缩放，按住 Ctrl 滚动可上下查看长图。开启「锁定水平居中」可以避免左右偏移。
- **查看照片信息。** 按 I 显示或隐藏左上角摘要，展开后可查看拍摄时间、相机、镜头、曝光参数和 GPS。分享截图前可收起位置详情。
- **显示 HDR。** 支持 PQ、HLG、BT.2020、Display P3 和常见 RGB ICC 配置。启用 Windows HDR 后，程序通过 FP16 scRGB 输出，按显示器报告的峰值处理高光。在 SDR 屏幕上自动进行色调和色域映射。

## 支持格式

| 类别 | 可打开的格式 |
| --- | --- |
| 常用图片 | JPEG / JPG / JPE / JFIF、PNG / APNG、WebP、GIF、BMP、ICO |
| 新型编码 | AVIF、HEIC / HEIF、JPEG XL（JXL） |
| 设计与高动态范围 | PSD / PSB、TIFF / TIF、Radiance HDR / RGBE、OpenEXR |
| 其他 | TGA、QOI、DDS、PPM、PBM、PGM、PAM |

动画和多页文件显示首帧或首页。PSD / PSB 读取合成图，保存源文件时请启用「最大兼容性」。JPEG 和 Apple HEIC 的辅助 HDR 增益图暂不应用。详见[格式、色彩与解码限制](docs/guide.zh-CN.md#格式和颜色)。

## 裁切与旋转

按 **E** 进入编辑，拖出选区后可移动选框或拉动边角。按 **R** 顺时针旋转，选区会跟随图片旋转。导出按原图像素计算，与当前缩放比例无关。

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

## 🌟同类轻量Rust重写软件（完善中）
- 剪贴板 https://github.com/Evelynn226/GlassClip
- 文本代码编辑器 https://github.com/Evelynn226/GlassNote
- 解压缩软件 https://github.com/Evelynn226/GlassZip
- 桌面性能浮窗监控 https://github.com/Evelynn226/GlassPulse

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

