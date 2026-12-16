# 各语言调用示例

所有示例都假设 `mongol_layout.dll` / `libmongol_layout.so` 与可执行文件同目录，字体路径换成你自己的。完整签名见 [docs/ABI.md](docs/ABI.md)。

- [C](#c)
- [C#（P/Invoke）](#c-pinvoke)
- [Python（ctypes）](#pythonctypes)
- [Go（cgo）](#gocgo)
- [Rust](#rust)

---

## C

```c
#include "mongol_layout.h"
#include <stdio.h>
#include <stdlib.h>

int main(void) {
    MongolEngine *e = mongol_engine_new("MQG8200.ttf", "C:/Windows/Fonts/simhei.ttf", 24.0f);
    if (!e) {
        char *err = mongol_last_error();
        printf("init failed: %s\n", err ? err : "?");
        mongol_free_string(err);
        return 1;
    }

    const char *text = "ᠮᠣᠩᠭᠣᠯ ᠪᠢᠴᠢᠭ᠌ ᠪᠠᠨ ᠮᠠᠨᠳᠤᠪᠠ";

    float m[8];
    if (mongol_metrics(e, text, 600.0f, 48.0f, 1, 0, m) == 0)
        printf("columns=%g content_width=%g glyph_ink=%g\n", m[2], m[1], m[3]);

    /* 渲染成 PNG，自己落盘 */
    char *b64 = mongol_render_png_base64(e, text, 600.0f, 48.0f, 1, 0,
                                         700, 620, 24.0f, 24.0f, 0.0f,
                                         (size_t)-1, (size_t)-1, 0);
    if (b64) { puts("png base64 ready"); mongol_free_string(b64); }

    mongol_engine_free(e);
    return 0;
}
```

```sh
# Windows / MSVC
cl demo.c mongol_layout.dll.lib
# Windows / MinGW
gcc demo.c -L. -lmongol_layout -o demo.exe
# Linux
cc demo.c -L. -lmongol_layout -o demo && LD_LIBRARY_PATH=. ./demo
# macOS
cc demo.c -L. -lmongol_layout -o demo && DYLD_LIBRARY_PATH=. ./demo
```

## C#（P/Invoke）

```csharp
using System;
using System.Runtime.InteropServices;

static class MongolLayout
{
    const string Dll = "mongol_layout_x64.dll";   // Linux/macOS 用常量 "mongol_layout"

    [DllImport(Dll, CharSet = CharSet.Ansi)]
    public static extern IntPtr mongol_engine_new(string font, string cjk, float px);
    [DllImport(Dll)] public static extern void mongol_engine_free(IntPtr eng);
    [DllImport(Dll)] public static extern uint mongol_version();
    [DllImport(Dll, CharSet = CharSet.Ansi)]
    public static extern IntPtr mongol_last_error();
    [DllImport(Dll)] public static extern void mongol_free_string(IntPtr s);

    [DllImport(Dll)] public static extern int mongol_metrics(
        IntPtr eng, string text, float colH, float indent,
        int justify, int horizontal, [Out] float[] m);

    [DllImport(Dll, CharSet = CharSet.Ansi)] public static extern IntPtr mongol_layout(
        IntPtr eng, string text, float colH, float indent, int justify, int horizontal);

    [DllImport(Dll)] public static extern int mongol_render_u32(
        IntPtr eng, string text, float colH, float indent, int justify, int horizontal,
        uint w, uint h, float padX, float padY, float scroll,
        UIntPtr selStart, UIntPtr selEnd, int showCtrl, [Out] uint[] buf);
}

class Demo
{
    static void Main()
    {
        IntPtr eng = MongolLayout.mongol_engine_new("MQG8200.ttf", @"C:\Windows\Fonts\simhei.ttf", 24f);
        if (eng == IntPtr.Zero)
        {
            IntPtr err = MongolLayout.mongol_last_error();
            Console.WriteLine("init: " + (err == IntPtr.Zero ? "?" : Marshal.PtrToStringUTF8(err)));
            return;
        }
        Console.WriteLine("ABI " + MongolLayout.mongol_version());

        string text = "ᠮᠣᠩᠭᠣᠯ ᠪᠢᠴᠢᠭ᠌";
        var m = new float[8];
        MongolLayout.mongol_metrics(eng, text, 600f, 48f, 1, 0, m);
        Console.WriteLine($"列数={m[2]} 总宽={m[1]} 列厚={m[3]}");

        // 渲染到自己的位图：(w*h) 的 0x00RRGGBB
        uint w = 700, h = 620;
        var px = new uint[w * h];
        int ok = MongolLayout.mongol_render_u32(eng, text, 600f, 48f, 1, 0,
                                               w, h, 24f, 24f, 0f,
                                               UIntPtr.Zero, UIntPtr.Zero, 0, px);
        if (ok != 0) Console.WriteLine("render failed");

        IntPtr p = MongolLayout.mongol_layout(eng, text, 600f, 48f, 1, 0);
        if (p != IntPtr.Zero)
        {
            string json = Marshal.PtrToStringUTF8(p);   // 字段见 docs/ABI.md
            MongolLayout.mongol_free_string(p);
            Console.WriteLine(json.Substring(0, Math.Min(120, json.Length)));
        }

        MongolLayout.mongol_engine_free(eng);
    }
}
```

注意：

- 传 `UIntPtr.Zero` 表示“无选区”；`mongol_caret_rect` 的 `pos` 用 `UIntPtr` 传，避免 32/64 位不匹配。
- 返回的 `IntPtr` 一律用 `mongol_free_string` 释放，不要交给 `Marshal.FreeHGlobal`。
- .NET Framework 4.x 没有 `PtrToStringUTF8`，改用 `Marshal.PtrToStringAnsi`（.NET 里是 UTF-8 语义）或自己按 UTF-8 解码。

## Python（ctypes）

```python
import base64
import ctypes

lib = ctypes.CDLL("./mongol_layout_x64.dll")
lib.mongol_engine_new.restype = ctypes.c_void_p
lib.mongol_engine_new.argtypes = [ctypes.c_char_p, ctypes.c_char_p, ctypes.c_float]
lib.mongol_engine_free.argtypes = [ctypes.c_void_p]
lib.mongol_layout.restype = ctypes.c_void_p
lib.mongol_layout.argtypes = [ctypes.c_void_p, ctypes.c_char_p,
                              ctypes.c_float, ctypes.c_float, ctypes.c_int, ctypes.c_int]
lib.mongol_free_string.argtypes = [ctypes.c_void_p]

eng = lib.mongol_engine_new(b"MQG8200.ttf", b"C:/Windows/Fonts/simhei.ttf", 24.0)
if not eng:
    raise SystemExit("init failed")

text = "ᠮᠣᠩᠭᠣᠯ ᠪᠢᠴᠢᠭ᠌".encode("utf-8")

m = (ctypes.c_float * 8)()
lib.mongol_metrics(ctypes.c_void_p(eng), text, 600.0, 48.0, 1, 0, m)
print("columns", m[2], "glyph_ink", m[3])

p = lib.mongol_layout(ctypes.c_void_p(eng), text, 600.0, 48.0, 1, 0)
if p:
    js = ctypes.string_at(p).decode("utf-8")
    lib.mongol_free_string(ctypes.c_void_p(p))
    print(js[:200])

lib.mongol_engine_free(ctypes.c_void_p(eng))
```

渲染时缓冲区用 `(ctypes.c_uint32 * (w*h))()`，选区哨兵是 `ctypes.c_size_t(-1).value`。

## Go（cgo）

```go
package main

/*
#cgo CFLAGS: -I.
#cgo LDFLAGS: -L. -lmongol_layout
#include <stdlib.h>
#include "mongol_layout.h"
*/
import "C"

import (
	"fmt"
	"unsafe"
)

func main() {
	font := C.CString("MQG8200.ttf")
	cjk := C.CString("C:/Windows/Fonts/simhei.ttf")
	defer C.free(unsafe.Pointer(font))
	defer C.free(unsafe.Pointer(cjk))

	eng := C.mongol_engine_new(font, cjk, 24)
	if eng == nil {
		msg := C.mongol_last_error()
		fmt.Println("init failed:", C.GoString(msg))
		C.mongol_free_string(msg)
		return
	}
	defer C.mongol_engine_free(eng)

	text := C.CString("ᠮᠣᠩᠭᠣᠯ ᠪᠢᠴᠢᠭ᠌")
	defer C.free(unsafe.Pointer(text))

	var m [8]C.float
	C.mongol_metrics(eng, text, 600, 48, 1, 0, (*C.float)(&m[0]))
	fmt.Println("columns", m[2], "ink", m[3])
}
```

Windows 上还要把 `mongol_layout.dll` 放到 exe 同目录（`PATH` 里也可以）。

## Rust

```toml
[dependencies]
mongol-layout = { path = "../mongol-layout" }
```

```rust
use mongol_layout::Engine;

fn main() -> Result<(), String> {
    let mut eng = Engine::new("MQG8200.ttf", Some("C:/Windows/Fonts/simhei.ttf"), 24.0)?;
    let m = eng.layout("ᠮᠣᠩᠭᠣᠯ ᠪᠢᠴᠢᠭ᠌", 600.0, 48.0, true, false);
    println!("columns={} pitch={} glyph_ink={}", m.columns.len(), m.pitch, m.ink_len);

    let (x, y, w, h) = m.caret_rect(5);
    println!("caret {x},{y} {w}x{h}");
    Ok(())
}
```

Rust 侧直接用 `Engine` / `Metrics`，不经过 FFI，少一次 JSON 序列化；需要跨进程或跨语言时才走 C ABI。
