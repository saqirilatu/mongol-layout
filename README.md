# mongol-layout

[English](README.md) | [简体中文](README.zh-CN.md)

[![ci](https://github.com/saqirilatu/mongol-layout/actions/workflows/ci.yml/badge.svg)](https://github.com/saqirilatu/mongol-layout/actions/workflows/ci.yml)
[![release](https://github.com/saqirilatu/mongol-layout/actions/workflows/release.yml/badge.svg)](https://github.com/saqirilatu/mongol-layout/actions/workflows/release.yml)
[![license](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)

A typesetting and rendering kernel for traditional Mongolian script. Vertical layout (the whole column rotated 90°, columns running right-to-left), horizontal layout, column breaking, kinsoku (no-break-at-line-start/end) rules, justification, caret placement, hit testing and rasterization all run locally — no system text services, no external programs. Written in Rust, exposed through a C ABI for C / C++ / C# / Python / Go / Java hosts.

It is the layout kernel of the SaqirNotePro editor, extracted into a standalone open-source library: the editor body, the IME candidate window and PDF/PNG export all share one layout result.

## Features

- **Vertical layout** — Mongolian rotated 90°, columns right-to-left; circled numbers and emoji stay upright.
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
| Windows x86_64 / i686 | `mongol_layout.dll` + `mongol_layout.dll.lib` | MSVC toolchain |
| Linux x86_64 / aarch64 | `libmongol_layout.so` | glibc |
| macOS x86_64 / arm64 | `libmongol_layout.dylib` | `lipo` for a universal binary |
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

No fonts are bundled. The Mongolian and CJK fonts are supplied by the host as file paths to `mongol_engine_new()`; use fonts you are licensed to use. The Mongolian font must implement the OpenType `mong` feature (FVS1–4, MVS, NNBSP), otherwise shaping degrades to isolated forms.

## Versioning

- Package version follows semver; during `0.x` breaking changes are allowed, from `1.0` on it is strict.
- ABI level: `mongol_version()` returns an integer, currently **2**. Adding functions or JSON fields does not bump it; removing a function or changing a signature does.
- Changes: [CHANGELOG.md](CHANGELOG.md).

## Known issues

- `draw_page()` in `render.rs` clips with `pad_x` on both sides. If a host folds a gutter width into `pad_x` while passing the full canvas width as `col_h`, the right edge is clipped by the kernel. See [docs/architecture.md](docs/architecture.md) for the host-side workaround; the kernel-side fix has to change the parameter contract together with hosts, so it is not merged yet.
- `justify` stretches inter-glyph gaps only; a column holding a single glyph is left unstretched.

## Development

```sh
cargo test          # pure-logic tests (classification, break rules, bisection); no font needed
cargo run --example probe -- <mongolian-font> <cjk-font> <px> "<text>"
```

Release process, artifact naming and packaging scripts: [DISTRIBUTION.md](DISTRIBUTION.md).

## License

Apache-2.0 — see [LICENSE](LICENSE) and [NOTICE](NOTICE).
