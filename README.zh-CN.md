# mongol-layout

[English](README.md) | [简体中文](README.zh-CN.md)

[![ci](https://github.com/saqirilatu/mongol-layout/actions/workflows/ci.yml/badge.svg)](https://github.com/saqirilatu/mongol-layout/actions/workflows/ci.yml)
[![release](https://github.com/saqirilatu/mongol-layout/actions/workflows/release.yml/badge.svg)](https://github.com/saqirilatu/mongol-layout/actions/workflows/release.yml)
[![license](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)

传统蒙古文排版与渲染内核。竖排（整列旋转 90°、列从右往左）、横排、断列、避头尾、两端对齐、光标定位与命中测试、位图渲染全部在本地完成，不依赖任何系统文字服务或外部程序。核心用 Rust 编写，通过 C ABI 供 C / C++ / C# / Python / Go / Java 等宿主调用。

它是 SaqirNotePro 编辑器的排版内核，被单独抽出来开源：编辑器正文、输入法候选窗、PDF/图片导出共用同一份排版结果。

## 它能做什么

- **竖排**：蒙古文整体旋转 90°，列从右往左；圈号、emoji 等符号保持正向。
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
| Windows x86_64 / i686 | `mongol_layout.dll` + `mongol_layout.dll.lib` | MSVC 工具链 |
| Linux x86_64 / aarch64 | `libmongol_layout.so` | glibc |
| macOS x86_64 / arm64 | `libmongol_layout.dylib` | Universal 也可自行 `lipo` |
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

仓库**不带字体**。蒙古文字体和中文（CJK）字体都由宿主在 `mongol_engine_new()` 时传入路径，请使用你有权使用的字体。蒙古文必须支持 OpenType `mong` 特性（FVS1–4、MVS、NNBSP），否则选形会退化成独立形。

## 版本与 ABI

- 包版本：语义化版本，`0.x` 阶段允许破坏性改动，`1.0` 起严格语义化。
- ABI 级别：`mongol_version()` 返回整数，当前 **2**。只加函数/只加 JSON 字段不加数字；删函数、改参数才加。
- 变更记录：[CHANGELOG.md](CHANGELOG.md)。

## 已知问题

- `render.rs` 的 `draw_page()` 把裁剪框设成“左右各留 `pad_x`”。宿主若把行号栏宽度算进 `pad_x`、`col_h` 却按整幅宽度传，右侧内容会被裁掉一截。宿主侧规避见 [docs/architecture.md](docs/architecture.md#渲染)；内核侧修法要和宿主的参数约定一起改，所以还没并进来。
- `justify` 只拉伸字身间隙，不处理“一列里只有一个字”的极端情况（该列不拉伸，留白）。

## 开发

```sh
cargo test          # 纯逻辑测试（字符分类、断列规则、二分查找），不需要字体
cargo run --example probe -- <蒙古文字体> <中文字体> <字号> "<文本>"
```

发布流程、产物命名、打包脚本见 [DISTRIBUTION.md](DISTRIBUTION.md)。

## 许可证

Apache-2.0，见 [LICENSE](LICENSE) 与 [NOTICE](NOTICE)。
