# mongol-layout

[English](README.md) | [简体中文](README.zh-CN.md)

[![ci](https://github.com/saqirilatu/mongol-layout/actions/workflows/ci.yml/badge.svg)](https://github.com/saqirilatu/mongol-layout/actions/workflows/ci.yml)
[![release](https://github.com/saqirilatu/mongol-layout/actions/workflows/release.yml/badge.svg)](https://github.com/saqirilatu/mongol-layout/actions/workflows/release.yml)
[![license](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)

Traditional Mongolian runs top to bottom with columns advancing left to right, every letter of a word joined — and on top of that come zero-width variation controls and a parallel legacy encoding in the private use area, which makes it the hardest case in vertical typesetting. This kernel folds mixed Mongolian / CJK / Latin / emoji / symbol text into one column-advance and line-breaking rule set, handles both the standard and the Mengkeli encoding, needs no UI framework, and turns Unicode text into a correct layout plus per-character coordinates. Rust core, C ABI for C / C++ / C# / Python / Go / Java hosts.

## Authors

- Saqirilatu (萨其日拉图) — author and maintainer, saqirilatu@gmail.com
- Hasichaolu / Ajinai (哈斯朝鲁) — author of the original typesetting algorithm, <https://github.com/ajinai>, 21221688@qq.com

See [AUTHORS](AUTHORS) for the exact split of work.

## Origin

The typesetting algorithm comes from Hasichaolu's traditional Mongolian typesetting implementation in his Mongolian editor. Saqirilatu extracted that layout logic and refactored it into a standalone C ABI kernel: no UI dependency, split into engine, character classification, fonts, layout, rendering and segmentation — six layers — buildable as Windows / Linux shared libraries, and used today by the SaqirNotePro editor. Released under Apache-2.0 with the original author's permission.

## Introduction

Traditional Mongolian is one of the few vertical scripts still in use, and its rules are unusual: characters run top to bottom, columns advance left to right, and the letters of a word must stay joined from start to end. Modern layout stacks offer per-character horizontal typesetting only, so the upper layer has almost no off-the-shelf implementation; add the four glyph postures of mixed text and the two encodings that coexist in the wild, and this becomes the hardest corner of vertical text.

A real Mongolian document carries several scripts and two encodings at once, each with its own posture and its own semantics.

**Glyph posture**

- Traditional Mongolian: shaped horizontally, then rotated 90° clockwise as a whole; words stay joined
- Chinese and full-width punctuation: upright, one glyph per slot, never rotated
- Latin and digits: rotated 90° alongside the column
- General symbols: upright placeholder, not rotated (colour emoji needs a colour-bitmap path and still renders as a placeholder box in this version)

**Encoding layer**

- Standard encoding (Unicode U+1800–U+18AF, i.e. GB/T 25914): each letter has initial, medial, final and isolated forms, selected by controls such as FVS1–4, MVS, NIRUGU and ZWJ. Those controls are zero-width, so one visible "letter" spans several code points; caret positioning and hit testing are inherently ambiguous, and breaking or selecting must not separate a control from its base letter — the most error-prone spot in mixed layout.
- Mengkeli encoding: lives in the private use area (PUA) and maps glyphs directly, without the form semantics of the standard encoding. The two encodings lay out their code points differently, so they cannot be swapped position by position — mapping has to go through the glyph. Mengkeli documents remain widespread among users in Inner Mongolia and are still produced daily, so the two encodings coexist as the normal case, not the exception. This kernel classifies the PUA range that holds Mengkeli letters (U+E234–U+E34F) as Mongolian as well.

Breaking happens between words only: it never cuts inside a joined word and never splits an emoji or a control from its base letter. Both encodings take part in the same column advance and breaking pass — the standard one relies on the font's `mong` feature for form selection, while Mengkeli maps glyphs directly and is never swapped position by position.

![vertical sample](docs/images/vertical.png)

![horizontal sample](docs/images/horizontal.png)

> Samples rendered with MQG8200 and a Chinese sans font; fonts are not distributed with this repository.

## Features

- **Vertical layout** — Mongolian rotated 90° clockwise, columns top-to-bottom advancing left-to-right (the key difference from CJK vertical text); circled numbers stay upright, and colour emoji, having no bitmap path yet, render as a placeholder box.
- **Horizontal layout** — the same layout result emitted as rows; line breaking is identical to the vertical case.
- **Column breaking with kinsoku** — `，。）》` never start a column, `（《` never end one; both sets can be replaced at runtime.
- **Justification** — stretches inter-glyph gaps without breaking Mongolian cursive joining.
- **Metrics** — pitch, content width, column count, single-glyph ink thickness and its offset, ascent/descent, CJK height (8 scalars).
- **Rendering** — writes a `u32` or RGBA buffer directly, or returns a base64 PNG; glyphs share one process-wide atlas.
- **Hit testing** — point → character index, character index → caret rectangle.
- **Host-side drawing** — `mongol_layout` returns a JSON document with column ranges and every glyph placement, so a host can rasterize with its own atlas.

## Platforms

| Platform | Artifact | Notes |
|---|---|---|
| Windows x86_64 / i686 | `mongol_layout.dll` + `mongol_layout.dll.lib` | MSVC toolchain. The release pack renames it to `mongol_layout_x64.dll` / `mongol_layout_x86.dll` so both bitnesses can sit in one program directory — that is the name the quick start below uses. |
| Linux x86_64 / aarch64 | `libmongol_layout.so` | glibc |
| macOS x86_64 / arm64 | `libmongol_layout.dylib` | build locally with `bash tools/package-kernel.sh <version>`; not covered by CI |
| Android / iOS | `libmongol_layout.so` / `.a` | pass an in-app font path |
| Rust | `rlib` | `mongol-layout = { path = "..." }` |

There is no platform-specific code: only `std::fs`, `RwLock` and atomics. wasm is not supported yet — fonts are loaded from a filesystem path.

## Quick start

### Build

```sh
cargo build --release
```

On Windows you need the MSVC build tools (cargo does not ship a linker):

```powershell
winget install Microsoft.VisualStudio.2022.BuildTools
# select "Desktop development with C++"
```

Artifacts land in `target/release/`: `mongol_layout.dll` (Windows), `libmongol_layout.so` (Linux), `libmongol_layout.dylib` (macOS).

### Call it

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
mongol_metrics(eng, text, 600f, 48f, 1, 0, m);          // m[2]=columns, m[3]=glyph ink thickness
IntPtr p = mongol_layout(eng, text, 600f, 48f, 1, 0);
string json = Marshal.PtrToStringUTF8(p);               // must be freed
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
print("columns", m[2], "glyph ink", m[3])
```

Full signatures, the meaning of each `out[8]` slot, the JSON schema and the pixel buffer formats are in **[docs/ABI.md](docs/ABI.md)**; runnable examples per language are in **[USAGE.md](USAGE.md)**.

## Fonts

No fonts are bundled. The Mongolian and CJK fonts are supplied by the host as file paths to `mongol_engine_new()`; use fonts you are licensed to use — font licensing is the host's responsibility, this repository ships no font files. The Mongolian font must implement the OpenType `mong` feature (FVS1–4, MVS, NNBSP), otherwise shaping degrades to isolated forms.

## Versioning

- Package version follows semver; during `0.x` breaking changes are allowed, from `1.0` on it is strict.
- ABI level: `mongol_version()` returns an integer, currently **2**. Adding functions or JSON fields does not bump it; removing a function or changing a signature does.
- Changes: [CHANGELOG.md](CHANGELOG.md).

## Known issues

- `draw_page()` in `render.rs` clips with `pad_x` on both sides. If a host folds a gutter width into `pad_x` while passing the full canvas width as `col_h`, the far edge of the last column is clipped by the kernel — "right edge" here means the right side of the rotated frame, i.e. where the columns stop advancing, not the right edge of the host's on-screen canvas. See [docs/architecture.md](docs/architecture.md) for the host-side workaround; the kernel-side fix has to change the parameter contract together with hosts, so it is not merged yet.
- `justify` stretches inter-glyph gaps only; a column holding a single glyph is left unstretched.
- Colour emoji is not supported: the render path has outline glyphs only, so emoji appears as a placeholder box.
- Controls (FVS/MVS/ZWJ) carry no advance width, so two code points can share one coordinate and the caret snaps to the nearest visible glyph edge. That is the inherent ambiguity of the script, not a defect.

## Development

```sh
cargo test          # pure-logic tests (classification, break rules, bisection); no font needed
cargo run --example probe -- <mongolian-font> <cjk-font> <px> "<text>"
```

Release process, artifact naming and packaging scripts: [DISTRIBUTION.md](DISTRIBUTION.md).

## License

Apache-2.0 — see [LICENSE](LICENSE) and [NOTICE](NOTICE).
