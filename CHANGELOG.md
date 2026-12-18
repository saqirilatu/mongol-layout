# 变更记录

版本号规则见 [DISTRIBUTION.md](DISTRIBUTION.md)。`ABI` 是 `mongol_version()` 的返回值。

## 未发布

**文档**

- 中英 README 对齐：`Features` 里的竖排说明补齐「顺时针」/ `clockwise`（"rotated 90° clockwise"），与简介中「先横向整形、再整体顺时针旋转 90°」一致。
- 平台表：Windows 行注明发布包会把产物改名成 `mongol_layout_x64.dll` / `mongol_layout_x86.dll`（防两个架构同目录互相覆盖，快速开始里的名字就来自这里）；macOS 行注明「未纳入 CI」/ "not covered by CI"。
- 已知问题：`draw_page()` 裁剪那条里，把「右侧」明确成旋转后坐标系中列停止推进的那一侧，不再与宿主画布的右边缘混淆。
- `docs/ABI.md`：把「坐标系」一段讲清楚——列推进方向是自左向右、第 `i` 列在 `i × pitch`；`caret` 是绝对坐标，而 `glyphs[].x` 是**列内**偏移（当前恒为 `0.0`），宿主自绘要自己加 `col_idx × pitch`。原表述容易被读成字形 `x` 已经是绝对列坐标。

**测试**

- 新增 `tests/columns.rs`：列序断言。竖排断言「列号越大 x 越大」——第 0 列贴左缘（`ink_x0`）、最后一列在 `(列数-1)×pitch`；横排断言「行号越大 y 越大」。这两条是蒙古文竖排与中日竖排的关键差别（GB/T 26233、`vertical-lr`），写进测试钉死，避免以后改列推进逻辑时反向。
  需要真实字体，仓库不带字体，所以两个测试都默认 `#[ignore]`，不影响 CI 的 `cargo test`；本地跑：
  `set MONGOL_FONT=…\MQG8200.ttf` + `set MONGOL_CJK=…\simhei.ttf`，然后 `cargo test --test columns -- --ignored`。
  实测结果（24px、col_h=120、12 个词）：6 列，各列 x = 0 / 34.46 / 68.91 / 103.37 / 137.83 / 172.28，严格递增。

## 0.1.0 — 2026-12-16

首次开源。源码与 SaqirNotePro 1.0 正在使用的 `mongol_layout_x64.dll`（555,008 字节，ABI 2）为同一份，本仓库只多了一处文档修正，二进制未变。

**排版**

- 竖排：整列旋转 90°，列自上而下、列序自左向右；圈号、emoji 等 `rotated` 码位保持正向。
- 横排：与竖排共用同一份 `Metrics`，断列结果一致。
- 段落：`\n` 分段、`\r` 归一化、段首缩进 `indent_px`。
- 断列与避头尾：内置中英文标点表，`mongol_set_break_chars` 可在运行时整表替换，`mongol_reset_break_chars` 恢复默认。
- 两端对齐：只拉伸字身间隙，不改字形。
- 溢出标记：单段长于一列时置 `overflow`，不静默丢字。

**字体**

- fontdue 0.9 光栅化，sigilbuzz 0.24 选形（OpenType `mong`）。
- FVS1–4、MVS（U+180E）、NNBSP（U+202F）；MVS 不按空格切 run，避免连写形态退化。
- Latin 码位（含 ASCII 数字与标点）走 CJK 字体的正体字形。

**度量**

- `mongol_metrics` 输出 8 项：列距、内容总宽、列数、单字形墨迹厚（`ink_len`，不随文字长度变化）、该墨迹起点、上升、下降、中文字高。

**渲染**

- `mongol_render_u32` / `mongol_render_rgba` / `mongol_render_png_base64`。
- 进程内字形图集（shelf 装箱，64MB 上限），选区高亮，控制符可视化（`show_ctrl`）。
- `mongol_glyph_runs` 导出 TSV 字形运行表，供宿主自绘或对拍。

**交互**

- `mongol_caret_rect`（字符下标 → 光标矩形）、`mongol_point_to_pos`（点 → 字符下标）。

**健壮性**

- 每个引擎同一时刻只允许一个线程进入，冲突立即报错而不阻塞。
- `mongol_engine_free` 在引擎被占用时拒绝释放，避免 use-after-free。
- `mongol_engine_new` 包 `catch_unwind`，坏字体不会把 panic 穿过 FFI 边界。
- 渲染缓冲 64M 像素上限、图集 64MB 上限，全部 `checked_mul` + `try_reserve`。

**文档修正（不影响二进制）**

- `ffi.rs` 里 `mongol_set_break_chars` 的注释原写“返回 0 成功”，实际返回 `(避尾条数 << 16) | 避头条数`；已按实际行为改写注释，函数体未动。
- 竖排方向描述由“列从右往左”更正为“列序自左向右”（蒙古文与中日竖排的关键差别，代码行为一直是对的）。
- 补充作者、渊源、项目简介与中英示例图（`docs/images/`）；新增 `AUTHORS`；`NOTICE` 补上游来源与授权声明；`Cargo.toml` 补 `authors`。
- 「已知问题」补一条：彩色 emoji 未支持，渲染路径只有轮廓字形，会显示为占位框。
- 方向口径统一：`docs/ABI.md`、`docs/architecture.md`、`include/mongol_layout.h` 里残留的“列从右往左”一并更正为“列序自左向右”。
- 项目简介改写为「两段正文 + 字形姿态 / 编码层两张清单 + 一句话版」，补入变形控制符零宽二义与蒙科立私用区编码双轨并存的说明；「已知问题」补控制符零宽导致光标吸附的说明。
- 示例图按既有三行样文重渲（44 px，MQG8200 + 中文黑体），不再含任何机构名。

**已知问题**

- `render.rs::draw_page()` 的裁剪框按 `pad_x` 左右各留，宿主把行号栏宽度算进 `pad_x`、`col_h` 却按整幅宽度传时，右侧内容会被裁掉一截。宿主侧规避见 [docs/architecture.md](docs/architecture.md)；内核侧修法需要与宿主参数约定一起改。
- `justify` 对只含一个字的列不拉伸。
