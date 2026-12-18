# mongol-layout

[English](README.md) | [简体中文](README.zh-CN.md)

[![ci](https://github.com/saqirilatu/mongol-layout/actions/workflows/ci.yml/badge.svg)](https://github.com/saqirilatu/mongol-layout/actions/workflows/ci.yml)
[![release](https://github.com/saqirilatu/mongol-layout/actions/workflows/release.yml/badge.svg)](https://github.com/saqirilatu/mongol-layout/actions/workflows/release.yml)
[![license](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)

传统蒙古文是字序自上而下、行序自左向右、词内必须连写不断的竖排文字，叠加零宽的变形控制符与蒙科立私用区编码的双轨现状，属竖排中实现难度最高的一类；本内核把蒙古文、汉字、西文、emoji 与通用符号的混合竖排统一到一套断列与列推进规则，并同时处理标准编码与蒙科立编码，做成不依赖 UI 的通用内核，输入 Unicode 文本即得正确版面与逐字符坐标，通过 C ABI 供 C / C++ / C# / Python / Go / Java 等宿主调用。

## 作者

- 萨其日拉图（Saqirilatu）— 作者与维护者，saqirilatu@gmail.com
- 哈斯朝鲁（Hasichaolu / Ajinai）— 原始排版算法作者，<https://github.com/ajinai>，21221688@qq.com

分工明细见 [AUTHORS](AUTHORS)。

## 渊源

本内核的排版算法源自哈斯朝鲁在其蒙古文编辑器中的传统蒙古文排版实现。萨其日拉图将其中排版逻辑抽取、重构为独立的 C ABI 内核，它不依赖任何 UI 框架，分为引擎、字符分类、字体、排版、渲染、分段六层，可编译为 Windows / Linux 动态库，现用于自研编辑器 SaqirNotePro。经原作者同意，以 Apache-2.0 协议开源。

## 项目简介

传统蒙古文是现存少数几种竖排文字之一，规则却格外特殊：字序自上而下，行序自左向右，同一个词的各字母必须连写贯通、中途不能断开。现代排版框架基本只提供逐字横向排版，上层布局几乎没有现成实现；再加上混排的四种字形姿态与两套并存的编码，它在竖排里属于最难处理的一类。

一份真实的蒙古文文档里往往同时出现多种字符和两套编码，而它们的姿态与语义各不相同。

**字形姿态**

- 传统蒙古文：先横向整形，再整体顺时针旋转 90° 竖放，词内连写不拆开
- 汉字与全角标点：正体逐字竖排，不旋转
- 西文与数字：附在竖列上侧转 90°
- 通用符号：正体占位、不随文字旋转（彩色 emoji 需要彩色位图渲染路径，当前版本仍显示为占位框）

**编码层**

- 标准编码（Unicode U+1800–U+18AF，对应 GB/T 25914）：字母有词首、词中、词尾、独用四种变形，由 FVS1–4、MVS、NIRUGU、ZWJ 等控制符指定。控制符本身零宽，一个「字」实际由多个码位组成，光标定位与点选命中天然存在二义，断列与选区也不能把控制符和主字母拆开——混合排版中最容易出错的就是这里。
- 蒙科立编码：走私用区（PUA），按字形直映，没有标准编码的变形语义；两套编码的码位排布不同，无法逐位对换，只能按字形重新映射。而蒙科立编码在内蒙古用户中的文档占有率很高，至今仍有大量用户在日常工作中继续使用，双轨并存是常态而非特例。本内核把私用区里蒙科立字母所在的区间（U+E234–U+E34F）同样按蒙古文分类。

断列只发生在词间：既不切进连写词内部，也不会把 emoji 或控制符拆成两半。两套编码都按蒙古文参与同一套列推进与断行——标准编码依赖字体的 `mong` 特性选形，蒙科立编码按字形直映、不做逐位对换。

![竖排示例](docs/images/vertical.png)

![横排示例](docs/images/horizontal.png)

> 示例图由 MQG8200 与中文黑体渲染，仅作展示；字体不随仓库分发。

## 它能做什么

- **竖排**：蒙古文整体顺时针旋转 90°，列自上而下、列序自左向右（这是蒙古文与中日竖排的关键差别）。
- **横排**：同一份排版结果按行输出，断行结果与竖排一致。
- **断列与避头尾**：`，。）》` 不会出现在列首，`（《` 不会留在列尾；规则可在运行时整表替换。
- **两端对齐**：拉伸字身间隙，不破坏蒙古文连写形态。
- **度量**：列距、总宽、列数、单字形墨迹厚与起点、上升/下降、中文字高，共 8 个标量。
- **渲染**：直接写 `u32` / RGBA 缓冲区，或导出 base64 PNG；字形共用一张进程内图集。
- **命中测试**：点 → 字符下标、字符下标 → 光标矩形。
- **自绘友好**：`mongol_layout` 输出完整 JSON（每列字符范围、每个字形的 id/坐标/图集块），宿主可以用自己的渲染器画。

## 平台

| 平台 | 产物 | 说明 |
|---|---|---|
| Windows x86_64 / i686 | `mongol_layout.dll` + `mongol_layout.dll.lib` | MSVC 工具链。发布包里会改名成 `mongol_layout_x64.dll` / `mongol_layout_x86.dll`，两个架构才能放在同一个程序目录，下面的快速开始用的就是改名后的名字。 |
| Linux x86_64 / aarch64 | `libmongol_layout.so` | glibc |
| macOS x86_64 / arm64 | `libmongol_layout.dylib` | 本机 `bash tools/package-kernel.sh <版本>` 自行打包，未纳入 CI |
| Android / iOS | `libmongol_layout.so` / `.a` | 需把字体路径换成应用内路径 |
| Rust | `rlib` | `mongol-layout = { path = "..." }` |

代码里没有任何平台分支，只用到 `std::fs`、`RwLock` 和原子量。wasm 暂不支持：当前 API 用路径加载字体，浏览器里没有文件系统。

## 快速开始

### 编译

```sh
cargo build --release
```

Windows 需要 MSVC 生成工具（`cargo` 自己不会带链接器）：

```powershell
winget install Microsoft.VisualStudio.2022.BuildTools
# 安装时勾选「使用 C++ 的桌面开发」
```

产物：`target/release/mongol_layout.dll`（Windows）、`libmongol_layout.so`（Linux）、`libmongol_layout.dylib`（macOS）。

### 在自己的程序里调用

```csharp
const string Dll = "mongol_layout_x64.dll";

[DllImport(Dll, CharSet = CharSet.Ansi)]
static extern IntPtr mongol_engine_new(string font, string cjk, float px);

[DllImport(Dll)]
static extern int mongol_metrics(IntPtr eng, string text, float colH, float indent,
                                 int justify, int horizontal, [Out] float[] m);

[DllImport(Dll, CharSet = CharSet.Ansi)]
static extern IntPtr mongol_layout(IntPtr eng, string text, float colH, float indent,
                                   int justify, int horizontal);

[DllImport(Dll)]
static extern void mongol_free_string(IntPtr s);
```

```csharp
var m = new float[8];
mongol_metrics(eng, text, 600f, 48f, 1, 0, m);          // m[2]=列数, m[3]=单字形墨迹厚
IntPtr p = mongol_layout(eng, text, 600f, 48f, 1, 0);
string json = Marshal.PtrToStringUTF8(p);               // 用完必须释放
mongol_free_string(p);
```

```python
import ctypes

lib = ctypes.CDLL("./mongol_layout_x64.dll")
lib.mongol_engine_new.restype = ctypes.c_void_p
eng = lib.mongol_engine_new(b"MQG8200.ttf", b"C:/Windows/Fonts/simhei.ttf", 24.0)

m = (ctypes.c_float * 8)()
lib.mongol_metrics(ctypes.c_void_p(eng), "ᠮᠣᠩᠭᠣᠯ ᠪᠢᠴᠢᠭ".encode(),
                   600.0, 48.0, 1, 0, m)
print("列数", m[2], "列厚", m[3])
```

完整签名、`out[8]` 每一位的含义、JSON 结构、渲染缓冲格式见 **[docs/ABI.md](docs/ABI.md)**；各语言可运行的最小例子见 **[USAGE.md](USAGE.md)**。

## 字体

仓库**不带字体**。蒙古文字体和中文（CJK）字体都由宿主在 `mongol_engine_new()` 时传入路径，请使用你有权使用的字体；字体授权是宿主侧的责任，本仓库不分发任何字体文件。蒙古文必须支持 OpenType `mong` 特性（FVS1–4、MVS、NNBSP），否则选形会退化成独立形。

## 版本与 ABI

- 包版本：语义化版本，`0.x` 阶段允许破坏性改动，`1.0` 起严格语义化。
- ABI 级别：`mongol_version()` 返回整数，当前 **2**。只加函数/只加 JSON 字段不加数字；删函数、改参数才加。
- 变更记录：[CHANGELOG.md](CHANGELOG.md)。

## 已知问题

- `render.rs` 的 `draw_page()` 把裁剪框设成“左右各留 `pad_x`”。宿主若把行号栏宽度算进 `pad_x`、`col_h` 却按整幅宽度传，最后一列的外侧那一截会被裁掉（这里的“右侧”指旋转后坐标系里列停止推进的那一侧，不是宿主屏幕上画布的右边缘）。宿主侧规避见 [docs/architecture.md](docs/architecture.md#渲染)；内核侧修法要和宿主的参数约定一起改，所以还没并进来。
- `justify` 只拉伸字身间隙，不处理“一列里只有一个字”的极端情况（该列不拉伸，留白）。
- 彩色 emoji 未支持：渲染路径只有轮廓字形，emoji 会以占位框出现。
- 控制符（FVS/MVS/ZWJ）不占字面宽度，两个码位可能共享同一坐标，光标会吸附到最近的可见字形边界。这是排版学上的固有二义，不是缺陷。

## 开发

```sh
cargo test          # 纯逻辑测试（字符分类、断列规则、二分查找），不需要字体
cargo run --example probe -- <蒙古文字体> <中文字体> <字号> "<文本>"
```

发布流程、产物命名、打包脚本见 [DISTRIBUTION.md](DISTRIBUTION.md)。

## 许可证

Apache-2.0，见 [LICENSE](LICENSE) 与 [NOTICE](NOTICE)。
