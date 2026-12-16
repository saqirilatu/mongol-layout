use std::cell::RefCell;
use std::ffi::{c_char, CStr, CString};
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::ctype::Ctype;
use crate::engine::Engine;
use crate::fonts::Glyph;
use crate::layout::Metrics;
use crate::render::{Canvas, draw_page, u32_to_rgba};

// ================================================================
// 错误信息（线程本地，供 mongol_last_error 取用）
// ================================================================

thread_local! {
    static LAST_ERROR: RefCell<Option<String>> = const { RefCell::new(None) };
}

fn set_last_error(msg: impl Into<String>) {
    let msg = msg.into();
    eprintln!("[mongol] {msg}");
    LAST_ERROR.with(|e| *e.borrow_mut() = Some(msg));
}

fn clear_last_error() {
    LAST_ERROR.with(|e| *e.borrow_mut() = None);
}

/// 取最近一次失败的描述，返回新分配的 C 字符串（用完调 `mongol_free_string`）。
/// 没有错误时返回空指针。每个线程各有一份，不与其它线程互相覆盖。
#[no_mangle]
pub extern "C" fn mongol_last_error() -> *mut c_char {
    let msg = LAST_ERROR.with(|e| e.borrow().clone());
    match msg {
        // `\0` 换成空格是刻意的降级：错误文案里出现 NUL 的唯一可能是
        // “宿主传进来的路径/文本片段里带 NUL”，此时**带着原因返回**比返回
        // NULL（宿主只会看到“未知错误”）有用得多。
        Some(m) => match CString::new(m.replace('\0', " ")) {
            Ok(c) => c.into_raw(),
            Err(_) => ptr::null_mut(),
        },
        None => ptr::null_mut(),
    }
}

// ================================================================
// 数据结构
// ================================================================

#[derive(Serialize, Deserialize)]
pub struct LayoutParams {
    pub font_path: String,
    pub cjk_path: String,
    pub font_px: f32,
    pub col_h: f32,
    pub indent_px: f32,
    pub justify: bool,
    pub horizontal: bool,
}

#[derive(Serialize)]
pub struct ColumnDesc {
    pub start: usize,
    pub text: String,
    pub ypos: Vec<f32>,
    pub runs: Vec<RunDesc>,
    pub is_para_first: bool,
}

#[derive(Serialize)]
pub struct RunDesc {
    pub ctype: Ctype,
    pub text: String,
    pub off: usize,
}

#[derive(Serialize)]
pub struct GlyphPlacement {
    pub col_idx: u32,
    pub char_idx: u32,
    pub glyph_id: u32,
    pub x: f32,
    pub y: f32,
    pub advance: f32,
    pub rotate: bool,
    pub ctype: Ctype,
    pub atlas_x: u32,
    pub atlas_y: u32,
    pub atlas_w: u32,
    pub atlas_h: u32,
    pub off_x: i32,
    pub off_y: i32,
}

#[derive(Serialize)]
pub struct Atlas {
    pub width: u32,
    pub height: u32,
    pub rgba_base64: String,
}

#[derive(Serialize)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

#[derive(Serialize)]
pub struct LayoutResult {
    pub columns: Vec<ColumnDesc>,
    pub glyphs: Vec<GlyphPlacement>,
    pub caret: Rect,
    pub selections: Vec<Rect>,
    pub pitch: f32,
    pub ink_len: f32,
    pub ink_x0: f32,
    pub ink_width: f32,
    pub content_width: f32,
    pub ascent: f32,
    pub descent: f32,
    pub cjk_height: f32,
    pub horizontal: bool,
    pub total_chars: usize,
    /// 是否为“单列装不下的段被强行塞进一列”。
    /// 宿主看到 `true` 可以提示“内容超出列高”，或自行切页重排。
    pub overflow: bool,
    pub atlas: Atlas,
}

// ================================================================
// 图集打包
// ================================================================

struct AtlasPacker {
    w: u32,
    h: u32,
    px: Vec<u8>,
    shelf_x: u32,
    shelf_y: u32,
    shelf_h: u32,
    pad: u32,
}

impl AtlasPacker {
    fn new(w: u32, h: u32) -> Result<Self, String> {
        // 图集缓冲上限 64 MB：4096x4096x4 正好是上限。
        // 超限时返回错误，而不是 `vec!` 直接 abort 掉整个进程。
        let bytes = (w as usize)
            .checked_mul(h as usize)
            .and_then(|n| n.checked_mul(4))
            .ok_or_else(|| format!("图集尺寸溢出: {w}x{h}"))?;
        if bytes > 64 * 1024 * 1024 {
            return Err(format!("图集过大: {w}x{h} 需要 {bytes} 字节，超过 64MB 上限"));
        }
        let mut px: Vec<u8> = Vec::new();
        px.try_reserve_exact(bytes)
            .map_err(|e| format!("图集缓冲申请失败（{bytes} 字节）: {e}"))?;
        px.resize(bytes, 0);
        Ok(AtlasPacker {
            w, h,
            px,
            shelf_x: 0,
            shelf_y: 0,
            shelf_h: 0,
            pad: 1,
        })
    }

    fn alloc(&mut self, w: u32, h: u32) -> Option<(u32, u32)> {
        if w == 0 || h == 0 {
            return Some((0, 0));
        }
        let w = w + self.pad;
        let h = h + self.pad;
        if self.shelf_x + w > self.w {
            self.shelf_y += self.shelf_h;
            self.shelf_x = 0;
            self.shelf_h = 0;
        }
        if self.shelf_y + h > self.h {
            return None;
        }
        let x = self.shelf_x;
        let y = self.shelf_y;
        self.shelf_x += w;
        self.shelf_h = self.shelf_h.max(h);
        Some((x, y))
    }

    fn write(&mut self, x: u32, y: u32, w: u32, h: u32, cov: &[u8]) {
        for row in 0..h {
            for col in 0..w {
                let src = (row as usize) * (w as usize) + (col as usize);
                // fontdue 给的 cov 长度就是 w*h，这里用 get 兜底：
                // 万一将来字形源变了，宁可少画一个像素，也不要在 extern "C"
                // 边界内 panic（panic=abort 会让宿主进程直接消失）。
                let a = match cov.get(src) {
                    Some(a) => *a,
                    None => continue,
                };
                let dst = ((y + row) as usize * self.w as usize + (x + col) as usize) * 4;
                if a == 0 || dst + 3 >= self.px.len() {
                    continue;
                }
                self.px[dst] = 0;
                self.px[dst + 1] = 0;
                self.px[dst + 2] = 0;
                self.px[dst + 3] = a;
            }
        }
    }
}

fn base64_encode(data: &[u8]) -> String {
    const TABLE: &[u8; 64] =
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((data.len() + 2) / 3 * 4);
    let mut i = 0;
    while i + 2 < data.len() {
        let b0 = data[i] as u32;
        let b1 = data[i + 1] as u32;
        let b2 = data[i + 2] as u32;
        out.push(TABLE[(b0 >> 2) as usize] as char);
        out.push(TABLE[(((b0 & 3) << 4) | (b1 >> 4)) as usize] as char);
        out.push(TABLE[(((b1 & 0xf) << 2) | (b2 >> 6)) as usize] as char);
        out.push(TABLE[(b2 & 0x3f) as usize] as char);
        i += 3;
    }
    let rem = data.len() - i;
    if rem == 1 {
        let b0 = data[i] as u32;
        out.push(TABLE[(b0 >> 2) as usize] as char);
        out.push(TABLE[((b0 & 3) << 4) as usize] as char);
        out.push('=');
        out.push('=');
    } else if rem == 2 {
        let b0 = data[i] as u32;
        let b1 = data[i + 1] as u32;
        out.push(TABLE[(b0 >> 2) as usize] as char);
        out.push(TABLE[(((b0 & 3) << 4) | (b1 >> 4)) as usize] as char);
        out.push(TABLE[((b1 & 0xf) << 2) as usize] as char);
        out.push('=');
    }
    out
}

// ================================================================
// 构建结果（JSON 输出用）
// ================================================================

fn build_result(eng: &mut Engine, m: &Metrics) -> Result<LayoutResult, String> {
    let mut columns = Vec::with_capacity(m.columns.len());

    struct RawGlyph {
        col_idx: u32,
        char_idx: u32,
        glyph_id: u32,
        x: f32,
        y: f32,
        advance: f32,
        rotate: bool,
        ctype: Ctype,
        /// 直接持 `Arc<Glyph>`：字形缓存里本来就是 Arc，克隆指针即可，
        /// 不再把每个字形的 `cov`（可达 1~4 KB）整块复制一遍。
        g: Arc<Glyph>,
    }

    let mut raw: Vec<RawGlyph> = Vec::new();

    for (ci, col) in m.columns.iter().enumerate() {
        columns.push(ColumnDesc {
            start: col.start,
            text: col.text.clone(),
            ypos: col.ypos.clone(),
            runs: col
                .runs
                .iter()
                .map(|(c, t, o)| RunDesc { ctype: *c, text: t.clone(), off: *o })
                .collect(),
            is_para_first: col.is_para_first,
        });

        for (ctype, seg, off) in col.runs.iter() {
            if *ctype == Ctype::Space {
                continue;
            }
            match ctype {
                Ctype::Cjk | Ctype::Rotated => {
                    for (j, ch) in seg.chars().enumerate() {
                        let g = eng.f.cjk_glyph(ch);
                        raw.push(RawGlyph {
                            col_idx: ci as u32,
                            char_idx: (col.start + off + j) as u32,
                            glyph_id: ch as u32,
                            x: 0.0,
                            y: col.ypos[off + j],
                            advance: eng.f.cjk_height(),
                            rotate: *ctype == Ctype::Rotated,
                            ctype: *ctype,
                            g,
                        });
                    }
                }
                Ctype::Latin if eng.f.has_latin_shaper() => {
                    // 拉丁走中文字体：正体、比例宽度，和中文混排才对
                    let shaped = eng.f.shape_run_latin(seg);
                    let nch = seg.chars().count();
                    let mut byte_offsets = Vec::with_capacity(nch + 1);
                    let mut b = 0usize;
                    for ch in seg.chars() {
                        byte_offsets.push(b);
                        b += ch.len_utf8();
                    }
                    byte_offsets.push(b);
                    let mut prev_ci = usize::MAX;
                    let mut acc = 0.0f32;
                    for (gid, cluster, a) in shaped.iter() {
                        let ci2 = match byte_offsets.binary_search(&(*cluster as usize)) {
                            Ok(k) => k,
                            Err(k) => k.saturating_sub(1),
                        };
                        if ci2 >= nch {
                            continue;
                        }
                        if ci2 == prev_ci {
                            acc += *a;
                        } else {
                            acc = 0.0;
                            prev_ci = ci2;
                        }
                        let g = eng.f.cjk_glyph_gid(*gid);
                        raw.push(RawGlyph {
                            col_idx: ci as u32,
                            char_idx: (col.start + off + ci2) as u32,
                            glyph_id: *gid as u32,
                            x: 0.0,
                            y: col.ypos[off + ci2] + acc,
                            advance: *a,
                            rotate: true,
                            ctype: *ctype,
                            g,
                        });
                    }
                }
                _ => {
                    let shaped = eng.f.shape_run(seg);
                    let nch = seg.chars().count();
                    let mut byte_offsets = Vec::with_capacity(nch + 1);
                    let mut b = 0usize;
                    for ch in seg.chars() {
                        byte_offsets.push(b);
                        b += ch.len_utf8();
                    }
                    byte_offsets.push(b);
                    // 同簇多字形：第二个及以后的字形按前一字形的 advance 沿列方向递进，
                    // 否则它们会共享同一个 `ypos`，在图集里“叠印”成一个字。
                    let mut prev_ci = usize::MAX;
                    let mut acc = 0.0f32;
                    for (gid, cluster, a) in shaped.iter() {
                        let ci2 = match byte_offsets.binary_search(&(*cluster as usize)) {
                            Ok(k) => k,
                            Err(k) => k.saturating_sub(1),
                        };
                        if ci2 >= nch {
                            continue;
                        }
                        if ci2 == prev_ci {
                            acc += *a;
                        } else {
                            acc = 0.0;
                            prev_ci = ci2;
                        }
                        let g = eng.f.mongol_glyph(*gid);
                        raw.push(RawGlyph {
                            col_idx: ci as u32,
                            char_idx: (col.start + off + ci2) as u32,
                            glyph_id: *gid as u32,
                            x: 0.0,
                            y: col.ypos[off + ci2] + acc,
                            advance: *a,
                            rotate: true,
                            ctype: *ctype,
                            g,
                        });
                    }
                }
            }
        }
    }

    let total_px: u64 = raw
        .iter()
        .map(|g| (g.g.w as u64 + 2) * (g.g.h as u64 + 2))
        .sum();
    let mut atlas_w = 512u32;
    while atlas_w < 2048 {
        let atlas_h = ((total_px as f64 * 1.5 / atlas_w as f64).sqrt() as u64).max(512);
        if atlas_w as u64 * atlas_h >= total_px * 2 {
            break;
        }
        atlas_w *= 2;
    }
    let atlas_h = ((total_px as f64 * 1.5 / atlas_w as f64) as u64)
        .max(512)
        .min(4096) as u32;
    let mut packer = match AtlasPacker::new(atlas_w, atlas_h) {
        Ok(p) => p,
        Err(err) => return Err(err),
    };

    let mut placements: Vec<GlyphPlacement> = Vec::with_capacity(raw.len());
    for g in raw {
        let gw = g.g.w as u32;
        let gh = g.g.h as u32;
        // 打包失败必须报错。旧代码静默给 (0,0)：宿主会拿“图集左上角的空白”
        // 去画这个字形，表现为随机丢字/串字，且没有任何错误可查。
        let (ax, ay) = match packer.alloc(gw, gh) {
            Some(p) => p,
            None => {
                return Err(format!(
                    "图集打包失败（图集 {}x{}，需要 {}x{}）",
                    atlas_w, atlas_h, gw, gh
                ))
            }
        };
        if gw > 0 && gh > 0 {
            packer.write(ax, ay, gw, gh, &g.g.cov);
        }
        placements.push(GlyphPlacement {
            col_idx: g.col_idx,
            char_idx: g.char_idx,
            glyph_id: g.glyph_id,
            x: g.x,
            y: g.y,
            advance: g.advance,
            rotate: g.rotate,
            ctype: g.ctype,
            atlas_x: ax,
            atlas_y: ay,
            atlas_w: gw,
            atlas_h: gh,
            off_x: g.g.xmin,
            off_y: g.g.ymin,
        });
    }

    let carets = m.caret_rect(0);
    let caret = Rect { x: carets.0, y: carets.1, w: carets.2, h: carets.3 };

    Ok(LayoutResult {
        columns,
        glyphs: placements,
        caret,
        selections: Vec::new(),
        pitch: m.pitch,
        ink_len: m.ink_len,
        ink_x0: m.ink_x0,
        ink_width: m.ink_width,
        content_width: m.content_width(),
        ascent: eng.f.ascent(),
        descent: eng.f.descent(),
        cjk_height: eng.f.cjk_height(),
        horizontal: m.horizontal,
        total_chars: m.columns.iter().map(|c| c.text.chars().count()).sum(),
        overflow: m.overflow,
        atlas: Atlas {
            width: atlas_w,
            height: atlas_h,
            rgba_base64: base64_encode(&packer.px),
        },
    })
}

// ================================================================
// C ABI 导出（原有）
// ================================================================

// ---------------------------------------------------------------
// 并发保护：同一个 Engine 不能被两个线程同时进入
// ---------------------------------------------------------------
// 旧代码每个导出函数都直接 `&mut *eng`。只要宿主在两个线程上同时用同一个
// 引擎（界面线程画、工作线程导 PDF），就会有两个 `&mut Engine` 指向同一块内存
// ——这在 Rust 里是 UB，在 C 侧表现为随机崩溃/字串错乱，且极难复现。
// 这里用原子标记做“一次只允许一个调用”。后来的调用返回错误，不阻塞、不死锁。
struct Busy(Arc<AtomicBool>);

impl Busy {
    fn acquire(e: &Engine) -> Option<Self> {
        if e.busy.swap(true, Ordering::Acquire) {
            None
        } else {
            Some(Busy(e.busy.clone()))
        }
    }
}

impl Drop for Busy {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

fn busy_error(name: &str) {
    set_last_error(format!(
        "{name}: 同一个 Engine 正在被另一个线程使用（不支持并发调用，请串行化）"
    ));
}

/// 带 `try_reserve` 的零初始化缓冲：内存不足时返回错误，而不是让 `vec!` 直接 abort。
fn try_vec_u32(n: usize, name: &str) -> Result<Vec<u32>, String> {
    let mut v: Vec<u32> = Vec::new();
    v.try_reserve_exact(n)
        .map_err(|e| format!("{name}: 申请 {n} 个 u32 失败（内存不足: {e}）"))?;
    v.resize(n, 0);
    Ok(v)
}

#[no_mangle]
pub extern "C" fn mongol_engine_new(
    font_path: *const c_char,
    cjk_path: *const c_char,
    font_px: f32,
) -> *mut Engine {
    clear_last_error();
    if font_path.is_null() {
        set_last_error("mongol_engine_new: font_path 是空指针");
        return ptr::null_mut();
    }
    let fp = match unsafe { CStr::from_ptr(font_path) }.to_str() {
        Ok(s) => s,
        Err(e) => {
            set_last_error(format!("mongol_engine_new: font_path 不是合法 UTF-8: {e}"));
            return ptr::null_mut();
        }
    };
    if fp.is_empty() {
        set_last_error("mongol_engine_new: font_path 是空字符串");
        return ptr::null_mut();
    }
    // cjk_path 可为 NULL 或 ""：此时不加载中文字体，汉字按空白占位排版。
    let cp: Option<String> = if cjk_path.is_null() {
        None
    } else {
        match unsafe { CStr::from_ptr(cjk_path) }.to_str() {
            Ok(s) if !s.trim().is_empty() => Some(s.to_string()),
            Ok(_) => None,
            Err(e) => {
                set_last_error(format!("mongol_engine_new: cjk_path 不是合法 UTF-8: {e}"));
                return ptr::null_mut();
            }
        }
    };
    let built = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        Engine::new(fp, cp.as_deref(), font_px)
    }));
    match built {
        Ok(Ok(e)) => Box::into_raw(Box::new(e)),
        Ok(Err(err)) => {
            set_last_error(format!("mongol_engine_new: {err}"));
            ptr::null_mut()
        }
        Err(_) => {
            // 坏字体让库里 panic 的话，绝不能把 panic 穿过 extern "C" 边界（会直接终止宿主进程）
            set_last_error(
                "mongol_engine_new: 解析字体时内核异常（字体文件可能损坏或格式不支持）",
            );
            ptr::null_mut()
        }
    }
}

#[no_mangle]
pub extern "C" fn mongol_metrics(
    eng: *mut Engine,
    text: *const c_char,
    col_h: f32,
    indent_px: f32,
    justify: i32,
    horizontal: i32,
    out: *mut f32,
) -> i32 {
    if eng.is_null() || text.is_null() || out.is_null() {
        set_last_error("mongol_metrics: eng/text/out 是空指针");
        return -1;
    }
    let e = unsafe { &mut *eng };
    let _busy = match Busy::acquire(e) {
        Some(g) => g,
        None => {
            busy_error("mongol_metrics");
            return -1;
        }
    };
    let t = match unsafe { CStr::from_ptr(text) }.to_str() {
        Ok(s) => s,
        Err(err) => {
            set_last_error(format!("mongol_metrics: text 不是合法 UTF-8: {err}"));
            return -1;
        }
    };
    let m = e.layout(t, col_h, indent_px, justify != 0, horizontal != 0);
    let f = &e.f;
    // 0 列距 / 1 内容宽 / 2 列(行)数 / 3 墨迹长 / 4 墨迹起点 / 5 上升 / 6 下降 / 7 中文字高
    unsafe {
        *out.add(0) = m.pitch;
        *out.add(1) = m.content_width();
        *out.add(2) = m.columns.len() as f32;
        *out.add(3) = m.ink_len;
        *out.add(4) = m.ink_x0;
        *out.add(5) = f.m_asc();
        *out.add(6) = f.m_desc();
        *out.add(7) = f.cjk_height();
    }
    clear_last_error();
    0
}

#[no_mangle]
pub extern "C" fn mongol_layout(
    eng: *mut Engine,
    text: *const c_char,
    col_h: f32,
    indent_px: f32,
    justify: i32,
    horizontal: i32,
) -> *mut c_char {
    if eng.is_null() || text.is_null() {
        set_last_error("mongol_layout: eng 或 text 是空指针");
        return ptr::null_mut();
    }
    let e = unsafe { &mut *eng };
    let _busy = match Busy::acquire(e) {
        Some(g) => g,
        None => {
            busy_error("mongol_layout");
            return ptr::null_mut();
        }
    };
    let t = match unsafe { CStr::from_ptr(text) }.to_str() {
        Ok(s) => s,
        Err(e) => {
            set_last_error(format!("mongol_layout: text 不是合法 UTF-8: {e}"));
            return ptr::null_mut();
        }
    };
    let m = e.layout(t, col_h, indent_px, justify != 0, horizontal != 0);
    let r = match build_result(e, &m) {
        Ok(r) => r,
        Err(err) => {
            set_last_error(format!("mongol_layout: {err}"));
            return ptr::null_mut();
        }
    };
    let json = match serde_json::to_string(&r) {
        Ok(s) => s,
        Err(err) => {
            set_last_error(format!("mongol_layout: 序列化失败: {err}"));
            return ptr::null_mut();
        }
    };
    match CString::new(json) {
        Ok(c) => {
            clear_last_error();
            c.into_raw()
        }
        Err(err) => {
            // 文本里带 '\0' 时 CString::new 会失败；在这里显式说明，
            // 否则宿主只看到 null，会误判成“排版失败”。
            set_last_error(format!(
                "mongol_layout: 结果 JSON 含 NUL 字节，无法返回 C 字符串: {err}"
            ));
            ptr::null_mut()
        }
    }
}

#[no_mangle]
pub extern "C" fn mongol_caret_rect(
    eng: *mut Engine,
    text: *const c_char,
    col_h: f32,
    indent_px: f32,
    justify: i32,
    horizontal: i32,
    pos: usize,
    out: *mut f32,
) -> i32 {
    if eng.is_null() || text.is_null() || out.is_null() {
        set_last_error("mongol_caret_rect: eng/text/out 是空指针");
        return -1;
    }
    let e = unsafe { &mut *eng };
    let _busy = match Busy::acquire(e) {
        Some(g) => g,
        None => {
            busy_error("mongol_caret_rect");
            return -1;
        }
    };
    let t = match unsafe { CStr::from_ptr(text) }.to_str() {
        Ok(s) => s,
        Err(e) => {
            set_last_error(format!("mongol_caret_rect: text 不是合法 UTF-8: {e}"));
            return -1;
        }
    };
    let m = e.layout(t, col_h, indent_px, justify != 0, horizontal != 0);
    let (x, y, w, h) = m.caret_rect(pos);
    unsafe {
        ptr::copy_nonoverlapping([x, y, w, h].as_ptr(), out, 4);
    }
    clear_last_error();
    0
}

#[no_mangle]
pub extern "C" fn mongol_point_to_pos(
    eng: *mut Engine,
    text: *const c_char,
    col_h: f32,
    indent_px: f32,
    justify: i32,
    horizontal: i32,
    x: f32,
    y: f32,
) -> usize {
    if eng.is_null() || text.is_null() {
        return 0;
    }
    let e = unsafe { &mut *eng };
    let _busy = match Busy::acquire(e) {
        Some(g) => g,
        None => {
            busy_error("mongol_point_to_pos");
            return 0;
        }
    };
    let t = match unsafe { CStr::from_ptr(text) }.to_str() {
        Ok(s) => s,
        Err(_) => return 0,
    };
    let m = e.layout(t, col_h, indent_px, justify != 0, horizontal != 0);
    m.point_to_pos(x, y)
}

/// 换字号：不重新读字体文件（不重建 `Fonts`），只重算度量并清空布局缓存。
/// 返回 0 成功，-1 失败（错误信息用 `mongol_last_error` 取）。
#[no_mangle]
pub extern "C" fn mongol_engine_set_px(eng: *mut Engine, font_px: f32) -> i32 {
    if eng.is_null() {
        set_last_error("mongol_engine_set_px: eng 是空指针");
        return -1;
    }
    if !(font_px.is_finite() && font_px >= 1.0 && font_px <= 1024.0) {
        set_last_error(format!("mongol_engine_set_px: 字号 {font_px} 不合理（应在 1~1024）"));
        return -1;
    }
    let e = unsafe { &mut *eng };
    let _busy = match Busy::acquire(e) {
        Some(g) => g,
        None => {
            busy_error("mongol_engine_set_px");
            return -1;
        }
    };
    match e.set_px(font_px) {
        Ok(()) => {
            clear_last_error();
            0
        }
        Err(err) => {
            set_last_error(format!("mongol_engine_set_px: {err}"));
            -1
        }
    }
}

#[no_mangle]
pub extern "C" fn mongol_free_string(s: *mut c_char) {
    if !s.is_null() {
        unsafe { drop(CString::from_raw(s)); }
    }
}

#[no_mangle]
pub extern "C" fn mongol_engine_free(eng: *mut Engine) {
    if eng.is_null() {
        return;
    }
    let e = unsafe { &*eng };
    // 有别的线程正在用：拒绝释放。宁可让宿主泄漏一个引擎（并看到错误），
    // 也不能在别人手里把它拆掉——那是 use-after-free。
    if e.busy.swap(true, Ordering::Acquire) {
        set_last_error("mongol_engine_free: 该 Engine 正在被另一个线程使用，拒绝释放");
        return;
    }
    clear_last_error();
    unsafe { drop(Box::from_raw(eng)); }
}

#[no_mangle]
pub extern "C" fn mongol_version() -> u32 {
    // 仍是 2：本轮只新增导出（mongol_engine_set_px）与 JSON 字段（overflow），
    // 既有函数签名一处未动，宿主不需要改。
    2
}

// ================================================================
// 避头尾规则（运行时替换，v2.2 新增）
// ================================================================

/// 整表替换避头尾规则。两个参数都是 UTF-8 字符集合（不需要分隔符），
/// 传 `""` 表示该类规则关闭，传 `NULL` 表示“这一类保持不变”。
/// 返回 `(避尾条数 << 16) | 避头条数`；-1 参数错（不是合法 UTF-8）。
#[no_mangle]
pub extern "C" fn mongol_set_break_chars(
    no_start: *const c_char,
    no_end: *const c_char,
) -> i32 {
    let read = |p: *const c_char, name: &str| -> Result<Option<String>, String> {
        if p.is_null() {
            return Ok(None);
        }
        match unsafe { CStr::from_ptr(p) }.to_str() {
            Ok(s) => Ok(Some(s.to_string())),
            Err(e) => Err(format!("mongol_set_break_chars: {name} 不是合法 UTF-8: {e}")),
        }
    };
    let a = match read(no_start, "no_start") {
        Ok(v) => v,
        Err(err) => {
            set_last_error(err);
            return -1;
        }
    };
    let b = match read(no_end, "no_end") {
        Ok(v) => v,
        Err(err) => {
            set_last_error(err);
            return -1;
        }
    };
    let (da, db) = crate::ctype::default_rules();
    // NULL 保持原规则：给面板“只改一半”留余地
    let (cur_a, cur_b) = crate::ctype::current_rules();
    let na = a.unwrap_or(cur_a);
    let nb = b.unwrap_or(cur_b);
    let _ = (da, db);
    let (ca, cb) = crate::ctype::set_break_rules(&na, &nb);
    clear_last_error();
    // 返回生效条数（高位 = 避尾条数），方便宿主校验
    ((ca as i32) << 16) | (cb as i32 & 0xFFFF)
}

/// 取当前生效的规则，JSON：`{"no_start":"，。…","no_end":"（【…"}`。
/// 用完 `mongol_free_string`。
#[no_mangle]
pub extern "C" fn mongol_get_break_chars() -> *mut c_char {
    let (a, b) = crate::ctype::current_rules();
    let json = format!(
        "{{\"no_start\":{},\"no_end\":{}}}",
        serde_json::to_string(&a).unwrap_or_else(|_| "\"\"".to_string()),
        serde_json::to_string(&b).unwrap_or_else(|_| "\"\"".to_string())
    );
    match CString::new(json) {
        Ok(c) => {
            clear_last_error();
            c.into_raw()
        }
        Err(_) => {
            set_last_error("mongol_get_break_chars: 结果含 NUL");
            ptr::null_mut()
        }
    }
}

/// 恢复内置默认规则。
#[no_mangle]
pub extern "C" fn mongol_reset_break_chars() {
    crate::ctype::reset_break_rules();
    clear_last_error();
}

// ================================================================
// 新增：直接渲染导出
// ================================================================

/// 直接渲染成 u32 缓冲区（0x00RRGGBB，小端），调用方自己贴屏。
/// `out_u32` 必须由调用方分配 `width*height` 个 u32。
/// `sel_start/sel_end` 传 `usize::MAX` 表示无选区。
/// 返回 0 成功，-1 参数错误。
#[no_mangle]
pub extern "C" fn mongol_render_u32(
    eng: *mut Engine,
    text: *const c_char,
    col_h: f32,
    indent_px: f32,
    justify: i32,
    horizontal: i32,
    width: u32,
    height: u32,
    pad_x: f32,
    pad_y: f32,
    scroll: f32,
    sel_start: usize,
    sel_end: usize,
    show_ctrl: i32,
    out_u32: *mut u32,
) -> i32 {
    if eng.is_null() || text.is_null() || out_u32.is_null() || width == 0 || height == 0 {
        set_last_error("mongol_render_u32: eng/text/out 为空指针，或 width/height 为 0");
        return -1;
    }
    // 尺寸上限：防止 32 位下 width*height 回绕后拿到超小缓冲区
    let n = match (width as usize).checked_mul(height as usize) {
        Some(n) if n <= 64 * 1024 * 1024 => n,
        _ => {
            set_last_error(format!(
                "mongol_render_u32: 画布过大 {width}x{height}（超过 64M 像素上限）"
            ));
            return -1;
        }
    };
    let e = unsafe { &*eng };
    let _busy = match Busy::acquire(e) {
        Some(g) => g,
        None => {
            busy_error("mongol_render_u32");
            return -1;
        }
    };
    render_body(
        eng, text, col_h, indent_px, justify, horizontal,
        width, height, pad_x, pad_y, scroll, sel_start, sel_end, show_ctrl,
        out_u32, n, "mongol_render_u32",
    )
}

/// 实际渲染。调用方必须已经通过 `Busy::acquire` 拿到占用权，`n = width*height` 且已校验上限。
#[allow(clippy::too_many_arguments)]
fn render_body(
    eng: *mut Engine,
    text: *const c_char,
    col_h: f32,
    indent_px: f32,
    justify: i32,
    horizontal: i32,
    width: u32,
    height: u32,
    pad_x: f32,
    pad_y: f32,
    scroll: f32,
    sel_start: usize,
    sel_end: usize,
    show_ctrl: i32,
    out_u32: *mut u32,
    n: usize,
    tag: &str,
) -> i32 {
    let e = unsafe { &mut *eng };
    let t = match unsafe { CStr::from_ptr(text) }.to_str() {
        Ok(s) => s,
        Err(err) => {
            set_last_error(format!("{tag}: text 不是合法 UTF-8: {err}"));
            return -1;
        }
    };

    let m = e.layout(t, col_h, indent_px, justify != 0, horizontal != 0);

    let buf = unsafe { std::slice::from_raw_parts_mut(out_u32, n) };
    for p in buf.iter_mut() { *p = 0; }

    let mut cv = Canvas::new(buf, width as i32, height as i32);
    let sel = if sel_start != usize::MAX && sel_end != usize::MAX && sel_start != sel_end {
        Some((sel_start, sel_end))
    } else {
        None
    };
    draw_page(&mut cv, e, &m, pad_x, pad_y, scroll, sel, show_ctrl != 0);
    clear_last_error();
    0
}

// ================================================================
// 新增：矢量导出用的字形落位
// ================================================================

/// 输出当前可视范围内每个字形的落位，一行一个：
/// `font \t gid \t x \t y \t size \t mode`
/// font: 0=蒙古文字体 1=中文字体；mode: 0=正立 1=顺时针 90° 2=按墨迹中心(x,y 为中心)
/// 返回字形个数，失败返回 -1（原因见 mongol_last_error）。
/// `out` 收到新分配的字符串，用完调 `mongol_free_string`。
#[no_mangle]
pub extern "C" fn mongol_glyph_runs(
    eng: *mut Engine,
    text: *const c_char,
    col_h: f32,
    indent_px: f32,
    justify: i32,
    horizontal: i32,
    pad_x: f32,
    pad_y: f32,
    scroll: f32,
    out: *mut *mut c_char,
) -> i32 {
    if eng.is_null() || text.is_null() || out.is_null() {
        set_last_error("mongol_glyph_runs: eng/text/out 是空指针");
        return -1;
    }
    let e = unsafe { &*eng };
    let _busy = match Busy::acquire(e) {
        Some(g) => g,
        None => {
            busy_error("mongol_glyph_runs");
            return -1;
        }
    };
    let e = unsafe { &mut *eng };
    let t = match unsafe { CStr::from_ptr(text) }.to_str() {
        Ok(s) => s,
        Err(err) => {
            set_last_error(format!("mongol_glyph_runs: text 不是合法 UTF-8: {err}"));
            return -1;
        }
    };
    let m = e.layout(t, col_h, indent_px, justify != 0, horizontal != 0);
    let runs = crate::render::collect_glyph_runs(e, &m, pad_x, pad_y, scroll);
    let mut s = String::with_capacity(runs.len() * 24);
    for r in runs.iter() {
        s.push_str(&format!(
            "{}\t{}\t{:.3}\t{:.3}\t{:.3}\t{}\t{}\n",
            r.font, r.gid, r.x, r.y, r.size, r.mode, r.ch
        ));
    }
    let count = runs.len() as i32;
    match CString::new(s) {
        Ok(c) => {
            unsafe { *out = c.into_raw(); }
            clear_last_error();
            count
        }
        Err(_) => {
            set_last_error("mongol_glyph_runs: 结果里含 NUL 字符");
            -1
        }
    }
}

/// 和 `mongol_render_u32` 一样，但输出 RGBA8888 字节。
#[no_mangle]
pub extern "C" fn mongol_render_rgba(
    eng: *mut Engine,
    text: *const c_char,
    col_h: f32,
    indent_px: f32,
    justify: i32,
    horizontal: i32,
    width: u32,
    height: u32,
    pad_x: f32,
    pad_y: f32,
    scroll: f32,
    sel_start: usize,
    sel_end: usize,
    show_ctrl: i32,
    out_rgba: *mut u8,
) -> i32 {
    if eng.is_null() || text.is_null() || out_rgba.is_null() || width == 0 || height == 0 {
        set_last_error("mongol_render_rgba: eng/text/out 是空指针，或 width/height 为 0");
        return -1;
    }
    let n = match (width as usize).checked_mul(height as usize) {
        Some(n) if n <= 64 * 1024 * 1024 => n,
        _ => {
            set_last_error(format!(
                "mongol_render_rgba: 画布过大 {width}x{height}（超过 64M 像素上限）"
            ));
            return -1;
        }
    };
    let e = unsafe { &*eng };
    let _busy = match Busy::acquire(e) {
        Some(g) => g,
        None => {
            busy_error("mongol_render_rgba");
            return -1;
        }
    };
    let mut tmp = match try_vec_u32(n, "mongol_render_rgba") {
        Ok(v) => v,
        Err(err) => {
            set_last_error(err);
            return -1;
        }
    };
    let rc = render_body(
        eng, text, col_h, indent_px, justify, horizontal,
        width, height, pad_x, pad_y, scroll, sel_start, sel_end, show_ctrl,
        tmp.as_mut_ptr(), n, "mongol_render_rgba",
    );
    if rc != 0 { return rc; }
    let out = unsafe { std::slice::from_raw_parts_mut(out_rgba, n * 4) };
    u32_to_rgba(&tmp, out);
    0
}

/// PNG 导出，返回 base64 字符串。用完调用 `mongol_free_string`。
#[no_mangle]
pub extern "C" fn mongol_render_png_base64(
    eng: *mut Engine,
    text: *const c_char,
    col_h: f32,
    indent_px: f32,
    justify: i32,
    horizontal: i32,
    width: u32,
    height: u32,
    pad_x: f32,
    pad_y: f32,
    scroll: f32,
    sel_start: usize,
    sel_end: usize,
    show_ctrl: i32,
) -> *mut c_char {
    if eng.is_null() || text.is_null() || width == 0 || height == 0 {
        set_last_error("mongol_render_png_base64: eng/text 是空指针，或 width/height 为 0");
        return ptr::null_mut();
    }
    let n = match (width as usize).checked_mul(height as usize) {
        Some(n) if n <= 64 * 1024 * 1024 => n,
        _ => {
            set_last_error(format!(
                "mongol_render_png_base64: 画布过大 {width}x{height}（超过 64M 像素上限）"
            ));
            return ptr::null_mut();
        }
    };
    let e = unsafe { &*eng };
    let _busy = match Busy::acquire(e) {
        Some(g) => g,
        None => {
            busy_error("mongol_render_png_base64");
            return ptr::null_mut();
        }
    };
    let mut tmp = match try_vec_u32(n, "mongol_render_png_base64") {
        Ok(v) => v,
        Err(err) => {
            set_last_error(err);
            return ptr::null_mut();
        }
    };
    let rc = render_body(
        eng, text, col_h, indent_px, justify, horizontal,
        width, height, pad_x, pad_y, scroll, sel_start, sel_end, show_ctrl,
        tmp.as_mut_ptr(), n, "mongol_render_png_base64",
    );
    if rc != 0 { return ptr::null_mut(); }

    // rgba 缓冲同样走 try_reserve，n*4 在 64M 像素上限下不会溢出 usize
    let mut rgba: Vec<u8> = Vec::new();
    if let Err(err) = rgba.try_reserve_exact(n * 4) {
        set_last_error(format!("mongol_render_png_base64: 申请 RGBA 缓冲失败（{err}）"));
        return ptr::null_mut();
    }
    rgba.resize(n * 4, 0);
    u32_to_rgba(&tmp, &mut rgba);

    let mut png_bytes: Vec<u8> = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut png_bytes, width, height);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = match enc.write_header() {
            Ok(w) => w,
            Err(err) => {
                set_last_error(format!("mongol_render_png_base64: PNG 头写入失败: {err}"));
                return ptr::null_mut();
            }
        };
        if let Err(err) = writer.write_image_data(&rgba) {
            set_last_error(format!("mongol_render_png_base64: PNG 数据写入失败: {err}"));
            return ptr::null_mut();
        }
    }

    let b64 = base64_encode(&png_bytes);
    match CString::new(b64) {
        Ok(c) => {
            clear_last_error();
            c.into_raw()
        }
        Err(_) => {
            set_last_error("mongol_render_png_base64: base64 结果含 NUL，无法返回 C 字符串");
            ptr::null_mut()
        }
    }
}