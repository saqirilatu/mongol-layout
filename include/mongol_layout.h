#ifndef MONGOL_LAYOUT_H
#define MONGOL_LAYOUT_H

/* mongol_layout — traditional Mongolian typesetting kernel (C ABI).
 *
 * Layout, line breaking, justification, caret hit-testing and rasterization for
 * vertical (rotated 90°, columns advancing left-to-right) and horizontal Mongolian text.
 * UTF-8 in, draw calls out. Loadable from C / C++ / C# (P/Invoke) / Python
 * (ctypes) / Go (cgo) / Java (JNI, Panama) / Rust (rlib).
 *
 * Threading: one MongolEngine must be used by one thread at a time. A second
 * concurrent call on the same engine fails with -1 (or NULL) and sets
 * mongol_last_error(); it never blocks. Different engines are independent.
 *
 * Strings returned as `char *` are heap allocated by the library and MUST be
 * released with mongol_free_string(). `const char *` arguments are borrowed.
 */

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* ABI level of this header. Compare with mongol_version() at runtime. */
#define MONGOL_LAYOUT_ABI 2

typedef struct MongolEngine MongolEngine; /* opaque */

/* ABI level implemented by the loaded library (currently 2). */
uint32_t mongol_version(void);

/* Last error message of the calling thread, or NULL if the last call succeeded.
 * Release with mongol_free_string(). */
char *mongol_last_error(void);

/* Create an engine.
 * font_path : Mongolian OpenType font (required, UTF-8 path).
 * cjk_path  : CJK font used for Han characters and upright Latin (NULL = the
 *             Mongolian font is also used for CJK).
 * font_px   : glyph size in pixels (1..1024).
 * Returns NULL on error (bad path, unreadable/corrupt font). */
MongolEngine *mongol_engine_new(const char *font_path, const char *cjk_path, float font_px);

/* Change the glyph size without reloading the fonts. Returns 0, or -1 if
 * font_px is outside 1..1024 / the engine is busy. */
int32_t mongol_engine_set_px(MongolEngine *eng, float font_px);

/* Destroy an engine. Refused (and reported through mongol_last_error) while
 * another thread is inside the engine — that leaks the engine on purpose
 * instead of freeing memory still in use. */
void mongol_engine_free(MongolEngine *eng);

/* Release any char* returned by this library. NULL is ignored. */
void mongol_free_string(char *s);

/* ---- measurement ------------------------------------------------------ */

/* Fill out[8] for UTF-8 `text` laid out at `col_h` (column width in vertical
 * mode = line width in horizontal mode) with the given first-line indent:
 *
 *   out[0] pitch         distance between column/line baselines (px)
 *   out[1] content_width total width occupied by all columns/lines (px)
 *   out[2] columns       number of columns (vertical) / lines (horizontal)
 *   out[3] ink_len       ink extent of ONE glyph across the column/line (px)
 *                        (vertical: glyph ink height, i.e. column thickness;
 *                         horizontal: glyph ink height, i.e. line thickness.
 *                         It is NOT the length of the text and does not grow
 *                         with the number of glyphs — it is ~font size.)
 *   out[4] ink_x0        where that ink extent starts inside the pitch band (px)
 *   out[5] ascent        Mongolian font ascent (px)
 *   out[6] descent       Mongolian font descent (px)
 *   out[7] cjk_height    ink height of a CJK glyph (px)
 *
 * The length of a laid-out piece of text is `out[0] * out[2]` (all columns) or
 * `mongol_caret_rect` at the end position (one column). Measure a candidate
 * word by rendering it, not by out[3].
 *
 * `justify` / `horizontal` are 0/1 flags. Returns 0, or -1 on error. */
int32_t mongol_metrics(MongolEngine *eng,
                       const char *text,
                       float col_h,
                       float indent_px,
                       int32_t justify,
                       int32_t horizontal,
                       float out[8]);

/* Same layout as mongol_metrics, but the full result as a UTF-8 JSON object
 * (schema: docs/ABI.md). Returns NULL on error; free with mongol_free_string.
 * This is the call to use when the host wants to draw the text itself:
 * the JSON carries per-column character ranges, per-run character types and
 * every glyph placement, so a host can rasterize with its own atlas. */
char *mongol_layout(MongolEngine *eng,
                    const char *text,
                    float col_h,
                    float indent_px,
                    int32_t justify,
                    int32_t horizontal);

/* Caret rectangle for character index `pos` (0..=char count): out[4] = x,y,w,h
 * in layout coordinates (no pad/scroll applied). Returns 0, or -1 on error. */
int32_t mongol_caret_rect(MongolEngine *eng,
                          const char *text,
                          float col_h,
                          float indent_px,
                          int32_t justify,
                          int32_t horizontal,
                          size_t pos,
                          float out[4]);

/* Character index under layout point (x, y). Returns 0 on error. */
size_t mongol_point_to_pos(MongolEngine *eng,
                           const char *text,
                           float col_h,
                           float indent_px,
                           int32_t justify,
                           int32_t horizontal,
                           float x,
                           float y);

/* ---- break (kinsoku) rules -------------------------------------------- */

/* Replace the process-wide "no line start" / "no line end" character sets.
 * Each argument is a UTF-8 character set without separators:
 *   NULL = keep the current set, "" = disable that rule class.
 * Returns (no_end_count << 16) | no_start_count, or -1 on invalid UTF-8.
 * Affects every engine in the process; call mongol_reset_break_chars() to
 * restore the built-in tables. */
int32_t mongol_set_break_chars(const char *no_start, const char *no_end);

/* Current rules as JSON: {"no_start":"…","no_end":"…"}.
 * Free with mongol_free_string. */
char *mongol_get_break_chars(void);

/* Restore the built-in break tables. */
void mongol_reset_break_chars(void);

/* ---- rasterization ---------------------------------------------------- */

/* Render into a caller-allocated buffer of width*height uint32 values,
 * 0x00RRGGBB (native endianness). width*height must be <= 64M pixels.
 *   pad_x, pad_y  margins inside the canvas (px)
 *   scroll        extra offset along the reading axis (px, normally 0)
 *   sel_start, sel_end  selection range, or SIZE_MAX for "no selection"
 *   show_ctrl     1 = draw control characters (FVS, NNBSP, …) as visible marks
 * Returns 0, or -1 on error. */
int32_t mongol_render_u32(MongolEngine *eng,
                          const char *text,
                          float col_h,
                          float indent_px,
                          int32_t justify,
                          int32_t horizontal,
                          uint32_t width,
                          uint32_t height,
                          float pad_x,
                          float pad_y,
                          float scroll,
                          size_t sel_start,
                          size_t sel_end,
                          int32_t show_ctrl,
                          uint32_t *out_u32);

/* Same as mongol_render_u32, but writes width*height*4 RGBA8888 bytes. */
int32_t mongol_render_rgba(MongolEngine *eng,
                           const char *text,
                           float col_h,
                           float indent_px,
                           int32_t justify,
                           int32_t horizontal,
                           uint32_t width,
                           uint32_t height,
                           float pad_x,
                           float pad_y,
                           float scroll,
                           size_t sel_start,
                           size_t sel_end,
                           int32_t show_ctrl,
                           uint8_t *out_rgba);

/* Same as mongol_render_u32, but returns the image as a base64 PNG string
 * (no data: prefix). Free with mongol_free_string. NULL on error. */
char *mongol_render_png_base64(MongolEngine *eng,
                               const char *text,
                               float col_h,
                               float indent_px,
                               int32_t justify,
                               int32_t horizontal,
                               uint32_t width,
                               uint32_t height,
                               float pad_x,
                               float pad_y,
                               float scroll,
                               size_t sel_start,
                               size_t sel_end,
                               int32_t show_ctrl);

/* Glyph run dump for debugging and for hosts with their own rasterizer.
 * Each run is one TSV line: font, glyph_id, x, y, size, mode, char_index.
 * Returns the run count and stores a newly allocated string in *out
 * (free with mongol_free_string), or -1 on error. */
int32_t mongol_glyph_runs(MongolEngine *eng,
                          const char *text,
                          float col_h,
                          float indent_px,
                          int32_t justify,
                          int32_t horizontal,
                          float pad_x,
                          float pad_y,
                          float scroll,
                          char **out);

#ifdef __cplusplus
} /* extern "C" */
#endif

#endif /* MONGOL_LAYOUT_H */
