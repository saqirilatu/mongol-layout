# C ABI 参考

头文件：[`include/mongol_layout.h`](../include/mongol_layout.h)。所有函数都是 `extern "C"`，调用约定为平台默认（Windows 上是 `cdecl`，64 位下统一）。

ABI 级别由 `mongol_version()` 返回，当前为 **2**。只新增函数、只在 JSON 里新增字段时不会改这个数字；删除函数、改参数顺序/类型、改 JSON 字段语义时才会加。

## 通用约定

| 项 | 约定 |
|---|---|
| 文本 | UTF-8，NUL 结尾；含 NUL 的文本会被拒绝（返回 NULL/-1，`mongol_last_error()` 说明原因） |
| 路径 | UTF-8；Windows 上不是系统 ANSI 代码页，中文/蒙古文路径直接传 UTF-8 即可 |
| 返回值 | `0` 成功 / `-1` 失败（渲染、测量类）；指针类返回 `NULL` 失败 |
| 错误 | 失败时把原因写进**调用线程**的 last-error，用 `mongol_last_error()` 取，取到的是新分配的字符串，必须 `mongol_free_string()` |
| 字符串所有权 | 库返回的 `char *` 都由调用方释放；库不保存调用方传入的指针 |
| 线程 | 一个 `MongolEngine` 同一时刻只允许一个线程调用。并发调用立刻返回 -1 并报 “正在被另一个线程使用”，不阻塞、不排队 |
| 引擎隔离 | 多个引擎互不影响；避头尾规则是**进程级**的（见 `mongol_set_break_chars`） |

## 函数速查

| 函数 | 作用 |
|---|---|
| `mongol_version()` | ABI 级别 |
| `mongol_last_error()` | 本线程最后一条错误 |
| `mongol_engine_new(font, cjk, px)` | 建引擎（加载字体） |
| `mongol_engine_set_px(eng, px)` | 改字号，不重载字体 |
| `mongol_engine_free(eng)` | 销毁引擎 |
| `mongol_free_string(s)` | 释放库返回的字符串 |
| `mongol_metrics(...)` | 8 个标量尺寸 |
| `mongol_layout(...)` | 完整排版结果（JSON，含每个字形） |
| `mongol_caret_rect(...)` | 光标矩形 |
| `mongol_point_to_pos(...)` | 命中测试：点 → 字符下标 |
| `mongol_set_break_chars(a, b)` | 整表替换避头尾规则 |
| `mongol_get_break_chars()` | 读当前规则 |
| `mongol_reset_break_chars()` | 恢复内置规则 |
| `mongol_render_u32(...)` | 渲染到 32 位像素缓冲 |
| `mongol_render_rgba(...)` | 渲染到 RGBA8888 缓冲 |
| `mongol_render_png_base64(...)` | 渲染成 base64 PNG |
| `mongol_glyph_runs(...)` | 字形运行表（TSV，调试/自绘用） |

## 布局参数的含义

三个布局函数（`mongol_metrics` / `mongol_layout` / `mongol_caret_rect` / `mongol_point_to_pos` / 三个 `mongol_render_*`）共用同一组参数：

| 参数 | 含义 |
|---|---|
| `text` | 整篇文本，UTF-8 |
| `col_h` | **竖排：列宽**（= 一个蒙古文字身高的可用宽度）；**横排：行宽** |
| `indent_px` | 每段首行（竖排为首列）缩进，`0` = 不缩进 |
| `justify` | `1` = 两端对齐（蒙古文按字身拉伸，中文按字距），`0` = 左/上对齐 |
| `horizontal` | `0` = 竖排（文字旋转 90°，列序自左向右），`1` = 横排 |

排版坐标系原点在内容左上角（未含 `pad_x/pad_y`，也不含宿主的滚动偏移）。

**列推进方向是自左向右**（这是蒙古文竖排与中日竖排的关键差别）：第 `i` 列贴在 `i × pitch` 处，第 0 列在最左。

两种坐标要分清：

- **绝对坐标**：`caret`（`mongol_caret_rect` 的返回值同此）已经带列偏移——竖排下 `x = 列号 × pitch + ink_x0`，`y` 沿字序。
- **列内坐标**：`glyphs[]` 里每个字形的 `x` 是**相对列左缘**的偏移（当前实现恒为 `0.0`），`y` 是沿字序的位置；`columns[i].ypos` 也是列内沿字序的位置。宿主自绘时必须自己加上 `col_idx × pitch`，否则所有列会叠在 `x = 0` 上——`mongol_render_*` 内部就是这么加的。

### `mongol_metrics` 的 `out[8]`

| 下标 | 名字 | 含义 | 典型用途 |
|---|---|---|---|
| 0 | `pitch` | 列距 / 行距 | 画列线、算总宽、算列数 |
| 1 | `content_width` | 所有列/行占用的总宽（= `pitch × columns`） | 竖向滚动条 |
| 2 | `columns` | 列数 / 行数 | 分页 |
| 3 | `ink_len` | **单个字形**垂直于字序方向的墨迹厚（竖排是列厚，横排是行厚） | 光标/选区的粗细 |
| 4 | `ink_x0` | 该墨迹在列（行）带内的起点偏移 | 光标/选区定位 |
| 5 | `ascent` | 蒙古文字体上升 | 基线定位 |
| 6 | `descent` | 蒙古文字体下降 | 行高 |
| 7 | `cjk_height` | 中文字形墨迹高 | 中文对齐 |

⚠️ **`ink_len` 不是“文字有多长”**。它是单个字形的墨迹厚，22px 字号下恒为约 23px，词再长也不变。要量一段文本占多长，用 `pitch × columns`（整篇）或 `mongol_caret_rect(text, …, pos=字数)` 返回的矩形（单列/单行）。要给输入法候选窗按“最长候选 + 2mm”定尺寸，只能把候选渲染出来量墨迹，不能拿 `ink_len` 顶替——SaqirNotePro 的 `ImeCandForm` 就是这么做的（`MeasureH` 位图 + 扫描墨迹）。

## `mongol_layout` 的 JSON

```jsonc
{
  "columns": [                       // 一列（竖排）或一行（横排）
    {
      "start": 0,                    // 该列首字符的字符下标（按 Unicode 标量计，不是字节）
      "text": "ᠮᠣᠩᠭᠣᠯ ...",           // 该列文本
      "ypos": [0.0, 23.0],           // 每个字符沿字序的位置
      "is_para_first": true,         // 是否段落首列（用于缩进）
      "runs": [                      // 按字符类型切分的运行段
        { "ctype": "mongol", "text": "ᠮᠣᠩᠭᠣᠯ", "off": 0 }
      ]
    }
  ],
  "glyphs": [                        // 每个实际绘制的字形
    {
      "col_idx": 0, "char_idx": 0,
      "glyph_id": 42,
      "x": 12.5, "y": 3.0,
      "advance": 23.4,
      "rotate": true,                // 该字形是否需要旋转 90°
      "ctype": "mongol",
      "atlas_x": 0, "atlas_y": 0, "atlas_w": 24, "atlas_h": 26,
      "off_x": 0, "off_y": -3
    }
  ],
  "caret": { "x": 0, "y": 0, "w": 2, "h": 24 },   // 文末光标
  "selections": [ { "x": 0, "y": 0, "w": 2, "h": 24 } ],
  "pitch": 31.6,
  "ink_len": 23.0,
  "ink_x0": 4.0,
  "ink_width": 601.0,
  "content_width": 94.8,
  "ascent": 18.6,
  "descent": 4.8,
  "cjk_height": 20.4,
  "horizontal": false,
  "total_chars": 110,
  "overflow": false,                 // true = 有一段一列装不下，被强行塞进一列
  "atlas": {                         // 所有字形共用的灰度图集（RGBA，白字透明底）
    "width": 512, "height": 512,
    "rgba_base64": "..."             // 可能很大；只要坐标时别读这个字段
  }
}
```

`ctype` 取值：`space` / `mongol` / `cjk` / `latin` / `other` / `rotated`。`rotated` 是本来就该正着画的符号（圈号、emoji 等），竖排时**不**跟着旋转。

`overflow: true` 表示这篇文本里有单段长度超过一列（`col_h`）的内容，内核把它硬塞进了一列，宿主可以提示“内容超出列高”或自行切页。

## 渲染缓冲

`mongol_render_u32` 写 `width*height` 个 `uint32`，值为 `0x00RRGGBB`（本机字节序，小端机器上内存里是 B,G,R,0）。背景透明（`0`），字为不透明白（选区内为高亮色），宿主拿去做 alpha 合成。

`width*height` 上限 64M 像素（约 8192×8192），超过直接返回 -1，不会 panic。

`sel_start` / `sel_end` 用 `SIZE_MAX`（C 里 `(size_t)-1`）表示“无选区”，两者相等也视为无选区。

`show_ctrl = 1` 时把 FVS1–4、NNBSP、MVS 等控制符画成可见标记，方便用户发现“看不出但存在”的字符。

## 最小 C 例子

```c
#include "mongol_layout.h"
#include <stdio.h>

int main(void) {
    MongolEngine *e = mongol_engine_new("MQG8200.ttf", "C:/Windows/Fonts/simhei.ttf", 24.0f);
    if (!e) { printf("init: %s\n", mongol_last_error()); return 1; }

    float m[8];
    if (mongol_metrics(e, "ᠮᠣᠩᠭᠣᠯ ᠪᠢᠴᠢᠭ", 600.0f, 48.0f, 1, 0, m) == 0)
        printf("columns=%g content_width=%g glyph_ink=%g\n", m[2], m[1], m[3]);

    char *json = mongol_layout(e, "ᠮᠣᠩᠭᠣᠯ ᠪᠢᠴᠢᠭ", 600.0f, 48.0f, 1, 0);
    if (json) { puts(json); mongol_free_string(json); }

    mongol_engine_free(e);
    return 0;
}
```

Windows 上链接：`mongol_layout.dll` + `mongol_layout.dll.lib`（`cl demo.c mongol_layout.dll.lib`）；MinGW 可直接链 `mongol_layout.dll`。Linux/macOS：`-L. -lmongol_layout`，运行时 `LD_LIBRARY_PATH` / `DYLD_LIBRARY_PATH` 指向库目录，或用 `rpath`。
