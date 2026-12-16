# 内核结构

```
宿主（编辑器 / 排版软件 / 服务端）
        │  C ABI（include/mongol_layout.h）
        ▼
src/ffi.rs     ← 参数校验、错误串、线程占用标志、JSON/图集输出
src/engine.rs  ← Engine：字体 + 排版缓存 + 组装 Metrics
src/layout.rs  ← 段落 → 列：断列、缩进、两端对齐、溢出处理
src/fonts.rs   ← fontdue 光栅化 + sigilbuzz 选形 + 字身累加
src/segment.rs ← 按字符类型切 run、长 run 切块、二分查找
src/ctype.rs   ← 字符分类、避头尾表（进程级可替换）
src/render.rs  ← Canvas、图集、旋转绘制、选区、PNG/TSV 导出
```

## 排版管线

1. **归一化**：去掉 `\r`，按 `\n` 切段。全文只分配一份 `Arc<str>`，段落以字节区间引用它，避免每帧给每段分配字符串。
2. **段落切 run**：按 `ctype`（`mongol` / `cjk` / `latin` / `rotated` / `space` / `other`）切成 run。run 是选形和段落缓存的最小单位，跨 run 不合并字形。
3. **分段缓存**：每个段落算成一个 `BlockLayout`（字形 id 序列 + 逐字累计宽度）。缓存键是 `(col_h, indent, justify, pitch)` 量化到 0.01px，键变即整段失效；段落数超过上限时按顺序淘汰。
4. **填列**：沿字序累加宽度，超过 `col_h` 就换列。换列前执行避头尾：不能出现在列首的字符（`，。）》` 等）跟着上一字一起走，不能留在列尾的字符（`（《` 等）也一起搬。段落首列加 `indent_px` 缩进。
5. **两端对齐**：`justify = 1` 时把该列剩余空间摊到字身间隙；蒙古文只拉间隙不改字形，避免破坏连写形态。
6. **指标**：`pitch = (ascent + descent) * 1.35`，`ink_width = ascent + descent`，`ink_len` 是**单个字形的墨迹厚**（`ink_bot - ink_top`，竖排时就是列厚），`ink_x0` 把这个墨迹在列带内的偏移归一化。它不随文字变长而变，光标和选区的粗细用它，量文本长度要用 `pitch × columns` 或 `caret_rect(末尾)`。

竖排的“列”在渲染时整体旋转 90°，列序自左向右（第 0 列在最左，这是蒙古文与中日竖排的关键差别）；横排不旋转，列变行、从上往下。**同一份 `Metrics` 同时服务两种方向**，方向只影响坐标映射，不影响断列结果——这正是“改横排不影响竖排排版”的前提。

## 字形与字体

- `fontdue` 负责 TrueType 解析与灰度光栅化，字模按需生成并缓存。
- `sigilbuzz` 负责 OpenType 选形：蒙古文按 FVS1–4、MVS（U+180E）、NNBSP（U+202F）等控制符选择词首/词中/词尾/独立形态。`U+180E` **不**当空格处理，否则 run 会在词中断开、字母退回独立形。
- 拉丁字符（含 ASCII 数字与标点）走 CJK 字体的正体字形，避免落到蒙古文字体里的斜体拉丁。
- 圈号、emoji 等“本来就该正着看”的码位分类为 `rotated`：竖排时字形不旋转，只占位。

## 渲染

`render.rs` 维护一张进程内的字形图集（shelf 装箱，上限 64MB）。每次渲染：

1. 按 `Metrics` 逐列、逐字形把图集块 blit 到 `Canvas`；
2. 竖排字形按 90° 旋转写入，`rotated` 类不转；
3. 按 `pad_x/pad_y/scroll` 平移，按选区范围混高亮色；
4. `show_ctrl = 1` 时把 FVS / NNBSP / MVS 画成可见标记。

`Canvas` 直接写宿主的缓冲区（`u32` 或 RGBA），没有中间位图拷贝；PNG 导出只是把同一张画布编码成 base64。

> **已知裁剪行为**：`draw_page()` 目前把裁剪框设为“左右各留 `pad_x`”。排版宽度是宿主传进来的 `col_h`，如果宿主把行号栏之类的边距算进了 `pad_x`，右侧内容会被内核裁掉一截。宿主侧的规避办法是把 `col_h` 按同样的边距收窄、把 `pad_x` 传对称值（SaqirNotePro 编辑器就是这么做的）。内核侧的修法（`clip` 右界改为 `pad_x + col_h`）需要和宿主参数一起调整，见 `CHANGELOG.md`。

## 线程与内存

- 每个 `Engine` 有一个 `busy` 标志，`Acquire/Release` 语义的原子量；并发进入直接返回错误，不阻塞宿主 UI 线程。
- `mongol_engine_free` 在引擎被占用时**拒绝释放**并报错：宁可泄漏一个引擎，也不做 use-after-free。
- 所有 `extern "C"` 入口都做了指针/UTF-8/尺寸校验，`mongol_engine_new` 还包了 `catch_unwind`，坏字体不会把 panic 穿过 FFI 边界终止宿主进程。
- 渲染尺寸上限 64M 像素、图集上限 64MB，都用 `checked_mul` + `try_reserve` 防 32 位回绕与 OOM abort。

## 平台

代码只依赖 `std`（`std::fs` 读字体文件、`RwLock`、原子量），没有任何 `#[cfg(windows)]` 分支，因此 Windows / Linux / macOS / Android / iOS 的 `cdylib` 都能直接编。wasm 需要把字体改为内存加载（当前 API 是路径），暂不支持。
