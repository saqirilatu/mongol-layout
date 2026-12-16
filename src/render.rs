//! 从 main.rs 搬过来的软件渲染器：给 ffi 的 mongol_render_* 用。
//! 不依赖 winit / softbuffer / App，只依赖 Engine + Metrics。

use crate::ctype::Ctype;
use crate::engine::Engine;
use crate::fonts::Glyph;
use crate::layout::Metrics;

// ---------------------------------------------------------------- 常量
pub const BODY_BG: [u8; 4] = [245, 247, 251, 255];
pub const TEXT_COLOR: [u8; 4] = [20, 20, 20, 255];
pub const SEL_COLOR: [u8; 4] = [50, 151, 253, 110];

pub const ACCENT: [u8; 4] = [50, 151, 253, 255];
pub const BORDER_W: f32 = 1.5;
pub const RADIUS: f32 = 10.0;

pub const LATIN_X_NUDGE: f32 = 1.0;
pub const CJK_X_NUDGE: f32 = -2.5;
/// 选区横向修正，唯一定义在 `layout::SEL_X_SHIFT`（选区矩形也用它）。
pub const SEL_X_OFFSET: f32 = crate::layout::SEL_X_SHIFT;

const CTRL_PAIRS: [(char, &str); 11] = [
    ('\u{180B}', "FVS1"),
    ('\u{180C}', "FVS2"),
    ('\u{180D}', "FVS3"),
    ('\u{180E}', "MVS"),
    ('\u{180F}', "FVS4"),
    ('\u{200B}', "ZWSP"),
    ('\u{200C}', "ZWNJ"),
    ('\u{200D}', "ZWJ"),
    ('\u{00A0}', "NBSP"),
    ('\u{202F}', "202F"),
    ('\u{FEFF}', "BOM"),
];

pub fn ctrl_label(ch: char) -> Option<&'static str> {
    CTRL_PAIRS.iter().find(|(c, _)| *c == ch).map(|(_, s)| *s)
}

// ---------------------------------------------------------------- Canvas
pub struct Canvas<'a> {
    pub buf: &'a mut [u32],
    pub w: i32,
    pub h: i32,
    pub clip: (f32, f32, f32, f32),
}

impl<'a> Canvas<'a> {
    pub fn new(buf: &'a mut [u32], w: i32, h: i32) -> Self {
        Canvas { buf, w, h, clip: (0.0, 0.0, w as f32, h as f32) }
    }

    pub fn set_clip(&mut self, x0: f32, y0: f32, x1: f32, y1: f32) {
        self.clip = (x0.max(0.0), y0.max(0.0), x1.min(self.w as f32), y1.min(self.h as f32));
    }

    pub fn px(&mut self, x: i32, y: i32, c: [u8; 4]) {
        if x < 0 || y < 0 || x >= self.w || y >= self.h { return; }
        let (cx0, cy0, cx1, cy1) = self.clip;
        if (x as f32) < cx0 || (y as f32) < cy0 || (x as f32) >= cx1 || (y as f32) >= cy1 { return; }
        let a = c[3] as u32;
        if a == 0 { return; }
        let i = (y * self.w + x) as usize;
        if a >= 255 {
            self.buf[i] = ((c[0] as u32) << 16) | ((c[1] as u32) << 8) | c[2] as u32;
            return;
        }
        let d = self.buf[i];
        let ia = 255 - a;
        let r = (((d >> 16) & 0xff) * ia + c[0] as u32 * a) / 255;
        let g = (((d >> 8) & 0xff) * ia + c[1] as u32 * a) / 255;
        let b = ((d & 0xff) * ia + c[2] as u32 * a) / 255;
        self.buf[i] = (r << 16) | (g << 8) | b;
    }

    pub fn fill(&mut self, c: [u8; 4]) {
        let (x0, y0, x1, y1) = self.clip;
        for y in y0 as i32..y1 as i32 {
            for x in x0 as i32..x1 as i32 {
                self.px(x, y, c);
            }
        }
    }

    pub fn rect(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, c: [u8; 4]) {
        let xa = x0.floor() as i32;
        let ya = y0.floor() as i32;
        let xb = x1.ceil() as i32;
        let yb = y1.ceil() as i32;
        for y in ya..yb {
            for x in xa..xb {
                self.px(x, y, c);
            }
        }
    }

    pub fn round_rect(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, r: f32, c: [u8; 4]) {
        self.round_rect_grad(x0, y0, x1, y1, r, c, c);
    }

    pub fn round_rect_grad(
        &mut self, x0: f32, y0: f32, x1: f32, y1: f32, r: f32,
        top: [u8; 4], bot: [u8; 4],
    ) {
        if x1 <= x0 || y1 <= y0 { return; }
        let r = r.min((x1 - x0) * 0.5).min((y1 - y0) * 0.5).max(0.0);
        let xa = x0.floor() as i32 - 1;
        let ya = y0.floor() as i32 - 1;
        let xb = x1.ceil() as i32 + 1;
        let yb = y1.ceil() as i32 + 1;
        let hh = (y1 - y0).max(1.0);
        for y in ya..yb {
            let cy = y as f32 + 0.5;
            let t = ((cy - y0) / hh).clamp(0.0, 1.0);
            let base = [
                lerp_u8(top[0], bot[0], t),
                lerp_u8(top[1], bot[1], t),
                lerp_u8(top[2], bot[2], t),
                lerp_u8(top[3], bot[3], t),
            ];
            for x in xa..xb {
                let cx = x as f32 + 0.5;
                let dx = (x0 + r - cx).max(0.0) + (cx - (x1 - r)).max(0.0);
                let dy = (y0 + r - cy).max(0.0) + (cy - (y1 - r)).max(0.0);
                let dist = (dx * dx + dy * dy).sqrt() - r;
                let cov = (0.5 - dist).clamp(0.0, 1.0);
                if cov <= 0.0 { continue; }
                let col = [base[0], base[1], base[2], (base[3] as f32 * cov) as u8];
                self.px(x, y, col);
            }
        }
    }

    pub fn stroke_round(
        &mut self, x0: f32, y0: f32, x1: f32, y1: f32, r: f32, th: f32, c: [u8; 4],
    ) {
        let r = r.min((x1 - x0) * 0.5).min((y1 - y0) * 0.5).max(0.0);
        let xa = x0.floor() as i32 - 1;
        let ya = y0.floor() as i32 - 1;
        let xb = x1.ceil() as i32 + 1;
        let yb = y1.ceil() as i32 + 1;
        for y in ya..yb {
            let cy = y as f32 + 0.5;
            for x in xa..xb {
                let cx = x as f32 + 0.5;
                let dx = (x0 + r - cx).max(0.0) + (cx - (x1 - r)).max(0.0);
                let dy = (y0 + r - cy).max(0.0) + (cy - (y1 - r)).max(0.0);
                let dist = (dx * dx + dy * dy).sqrt() - r;
                let cov = (th * 0.5 + 0.5 - dist.abs()).clamp(0.0, 1.0);
                if cov <= 0.0 { continue; }
                self.px(x, y, [c[0], c[1], c[2], (c[3] as f32 * cov) as u8]);
            }
        }
    }

    pub fn blend_alpha(&mut self, x: i32, y: i32, a: u8, color: [u8; 4]) {
        if a == 0 { return; }
        let aa = (a as u32 * color[3] as u32) / 255;
        self.px(x, y, [color[0], color[1], color[2], aa as u8]);
    }

    /// 顺时针 90°：(u,v) -> (tx + ymin + h-1-v, ty + xmin + u)
    pub fn glyph_rotated(&mut self, g: &Glyph, tx: f32, ty: f32, color: [u8; 4]) {
        if g.w == 0 || g.h == 0 { return; }
        let txi = tx.round() as i32;
        let tyi = ty.round() as i32;
        for v in 0..g.h {
            let sx = txi + g.ymin + (g.h - 1 - v) as i32;
            for u in 0..g.w {
                let a = g.cov[v * g.w + u];
                if a == 0 { continue; }
                self.blend_alpha(sx, tyi + g.xmin + u as i32, a, color);
            }
        }
    }

    pub fn glyph_upright(&mut self, g: &Glyph, base_x: f32, base_y: f32, color: [u8; 4]) {
        if g.w == 0 || g.h == 0 { return; }
        let x0 = base_x.round() as i32 + g.xmin;
        let y0 = base_y.round() as i32 - (g.ymin + g.h as i32);
        for v in 0..g.h {
            for u in 0..g.w {
                let a = g.cov[v * g.w + u];
                if a == 0 { continue; }
                self.blend_alpha(x0 + u as i32, y0 + v as i32, a, color);
            }
        }
    }

    pub fn glyph_center(&mut self, g: &Glyph, cx: f32, cy: f32, color: [u8; 4]) {
        if g.w == 0 || g.h == 0 { return; }
        let x0 = cx.round() as i32 - g.w as i32 / 2;
        let y0 = cy.round() as i32 - g.h as i32 / 2;
        for v in 0..g.h {
            for u in 0..g.w {
                let a = g.cov[v * g.w + u];
                if a == 0 { continue; }
                self.blend_alpha(x0 + u as i32, y0 + v as i32, a, color);
            }
        }
    }
}

fn lerp_u8(a: u8, b: u8, t: f32) -> u8 {
    (a as f32 + (b as f32 - a as f32) * t).clamp(0.0, 255.0) as u8
}

// ---------------------------------------------------------------- 绘制
pub fn char_offsets(seg: &str) -> Vec<usize> {
    let mut offs = Vec::with_capacity(seg.chars().count() + 1);
    let mut b = 0usize;
    for ch in seg.chars() {
        offs.push(b);
        b += ch.len_utf8();
    }
    offs.push(b);
    offs
}

pub fn draw_column_at(
    cv: &mut Canvas,
    eng: &mut Engine,
    m: &Metrics,
    idx: usize,
    color: [u8; 4],
    ox: f32,
    oy: f32,
) {
    let col = &m.columns[idx];
    let desc = eng.f.descent();
    let c_asc = eng.f.c_asc;

    if m.horizontal {
        let y_top = idx as f32 * m.pitch;
        let y_ink = y_top + (m.pitch - m.ink_width) * 0.5;
        let m_asc = eng.f.m_asc;
        for (ctype, seg, off) in col.runs.iter() {
            if *ctype == Ctype::Space { continue; }
            match ctype {
                Ctype::Cjk | Ctype::Rotated => {
                    for (j, ch) in seg.chars().enumerate() {
                        let xj = col.ypos[off + j];
                        let g = eng.f.cjk_glyph(ch);
                        cv.glyph_upright(&g, ox + xj, oy + y_ink + c_asc, color);
                    }
                }
                Ctype::Latin if eng.f.has_latin_shaper() => {
                    let glyphs = eng.f.shape_run_latin(seg);
                    let nch = seg.chars().count();
                    let mut offs = Vec::with_capacity(nch + 1);
                    let mut b = 0usize;
                    for ch in seg.chars() { offs.push(b); b += ch.len_utf8(); }
                    offs.push(b);
                    let mut prev_ci = usize::MAX;
                    let mut acc = 0.0f32;
                    for (gid, cluster, adv) in glyphs.iter() {
                        let ci = match offs.binary_search(&(*cluster as usize)) {
                            Ok(k) => k,
                            Err(k) => k.saturating_sub(1),
                        };
                        if ci >= nch { continue; }
                        if ci == prev_ci { acc += *adv; } else { acc = 0.0; prev_ci = ci; }
                        let g = eng.f.cjk_glyph_gid(*gid);
                        cv.glyph_upright(&g, ox + col.ypos[off + ci] + acc, oy + y_ink + c_asc, color);
                    }
                }
                _ => {
                    let glyphs = eng.f.shape_run(seg);
                    let offs = char_offsets(seg);
                    let nch = seg.chars().count();
                    // 一个字符可能出多个字形（FVS/连写分裂时，多个字形共享同一个 cluster）。
                    // 旧代码让它们都落在 `ypos[ci]`，于是叠在同一个位置。
                    // 这里按前一个字形的 advance 递进，总宽度仍等于 `ypos[ci+1]-ypos[ci]`。
                    let mut prev_ci = usize::MAX;
                    let mut acc = 0.0f32;
                    for (gid, cluster, adv) in glyphs.iter() {
                        let ci = match offs.binary_search(&(*cluster as usize)) {
                            Ok(k) => k,
                            Err(k) => k.saturating_sub(1),
                        };
                        if ci >= nch { continue; }
                        if ci == prev_ci {
                            acc += *adv;
                        } else {
                            acc = 0.0;
                            prev_ci = ci;
                        }
                        let g = eng.f.mongol_glyph(*gid);
                        cv.glyph_upright(&g, ox + col.ypos[off + ci] + acc, oy + y_ink + m_asc, color);
                    }
                }
            }
        }
        return;
    }

    let x = idx as f32 * m.pitch;
    for (ctype, seg, off) in col.runs.iter() {
        if *ctype == Ctype::Space { continue; }
        match ctype {
            Ctype::Cjk => {
                for (j, ch) in seg.chars().enumerate() {
                    let adv = eng.f.cjk_height();
                    let pen = x + m.ink_x0 + (m.ink_len - adv) * 0.5 + CJK_X_NUDGE;
                    let g = eng.f.cjk_glyph(ch);
                    cv.glyph_upright(&g, ox + pen, oy + col.ypos[off + j] + c_asc, color);
                }
            }
            Ctype::Rotated => {
                let adv = eng.f.cjk_height();
                let cx = x + m.ink_x0 + m.ink_len * 0.5;
                for (j, ch) in seg.chars().enumerate() {
                    let cy = col.ypos[off + j] + adv * 0.5;
                    let g = eng.f.cjk_glyph(ch);
                    cv.glyph_center(&g, ox + cx, oy + cy, color);
                }
            }
            Ctype::Latin if eng.f.has_latin_shaper() => {
                let tx = x + desc + LATIN_X_NUDGE;
                let glyphs = eng.f.shape_run_latin(seg);
                let nch = seg.chars().count();
                let mut offs = Vec::with_capacity(nch + 1);
                let mut b = 0usize;
                for ch in seg.chars() { offs.push(b); b += ch.len_utf8(); }
                offs.push(b);
                let mut prev_ci = usize::MAX;
                let mut acc = 0.0f32;
                for (gid, cluster, adv) in glyphs.iter() {
                    let ci = match offs.binary_search(&(*cluster as usize)) {
                        Ok(k) => k,
                        Err(k) => k.saturating_sub(1),
                    };
                    if ci >= nch { continue; }
                    if ci == prev_ci { acc += *adv; } else { acc = 0.0; prev_ci = ci; }
                    let g = eng.f.cjk_glyph_gid(*gid);
                    cv.glyph_rotated(&g, ox + tx, oy + col.ypos[off + ci] + acc, color);
                }
            }
            _ => {
                let nudge = if *ctype == Ctype::Mongol { 0.0 } else { LATIN_X_NUDGE };
                let tx = x + desc + nudge;
                let glyphs = eng.f.shape_run(seg);
                let offs = char_offsets(seg);
                let nch = seg.chars().count();
                // 同簇多字形：按前一字形的 advance 沿列方向递进（同横排分支）。
                let mut prev_ci = usize::MAX;
                let mut acc = 0.0f32;
                for (gid, cluster, adv) in glyphs.iter() {
                    let ci = match offs.binary_search(&(*cluster as usize)) {
                        Ok(k) => k,
                        Err(k) => k.saturating_sub(1),
                    };
                    if ci >= nch { continue; }
                    if ci == prev_ci {
                        acc += *adv;
                    } else {
                        acc = 0.0;
                        prev_ci = ci;
                    }
                    let g = eng.f.mongol_glyph(*gid);
                    cv.glyph_rotated(&g, ox + tx, oy + col.ypos[off + ci] + acc, color);
                }
            }
        }
    }
}

// ---------------------------------------------------------------- 矢量导出用
/// 一个字形在页面上的落位（矢量导出用，和位图渲染同一套公式）。
pub struct GlyphRun {
    /// 0 = 蒙古文字体，1 = 中文字体
    pub font: u8,
    pub gid: u32,
    /// 基线点或中心点（画布像素，y 向下）
    pub x: f32,
    pub y: f32,
    /// 该字形所属字体的字号（px，等于 1em）
    pub size: f32,
    /// 0 = 正立；1 = 顺时针转 90°（基线在 (x,y)）；2 = 按墨迹中心（x,y 是中心）
    pub mode: u8,
    /// 该字形对应的源字符码点（导出可复制文字层用）
    pub ch: u32,
}

/// 按 `draw_page` / `draw_column_at` 的完全相同的公式，收集当前可视范围内每个字形的落位。
/// 矢量导出（PDF/SVG）靠它拿位置，避免外壳自己重复推导。
pub fn collect_glyph_runs(
    eng: &mut Engine,
    m: &Metrics,
    pad_x: f32,
    pad_y: f32,
    scroll: f32,
) -> Vec<GlyphRun> {
    let mut out: Vec<GlyphRun> = Vec::new();
    let vx0 = pad_x;
    let vy0 = pad_y;
    let vx1 = f32::MAX; // 收集时不做右/下边界裁剪，交给调用方按页裁
    let vy1 = f32::MAX;

    let (first, last) = m.visible_range(scroll, if m.horizontal { 1.0e9 } else { 1.0e9 });
    let (first, last) = if first == 0 && last == 0 {
        (0, m.columns.len())
    } else {
        (first, last.min(m.columns.len()))
    };
    let _ = (vx1, vy1);

    let (ox, oy) = if m.horizontal {
        (vx0, vy0 - scroll)
    } else {
        (vx0 - scroll, vy0)
    };

    let desc = eng.f.descent();
    let c_asc = eng.f.c_asc;
    let m_asc = eng.f.m_asc;
    let m_px = eng.f.m_px;
    let cjk_h = eng.f.cjk_height();

    for idx in first..last {
        let col = &m.columns[idx];
        if m.horizontal {
            let y_top = idx as f32 * m.pitch;
            let y_ink = y_top + (m.pitch - m.ink_width) * 0.5;
            for (ctype, seg, off) in col.runs.iter() {
                if *ctype == Ctype::Space {
                    continue;
                }
                match ctype {
                    Ctype::Cjk | Ctype::Rotated => {
                        for (j, ch) in seg.chars().enumerate() {
                            out.push(GlyphRun {
                                font: 1,
                                gid: eng.f.cjk_gid(ch),
                                ch: ch as u32,
                                x: ox + col.ypos[off + j],
                                y: oy + y_ink + c_asc,
                                size: cjk_h,
                                mode: 0,
                            });
                        }
                    }
                    Ctype::Latin if eng.f.has_latin_shaper() => {
                        let glyphs = eng.f.shape_run_latin(seg);
                        let nch = seg.chars().count();
                        let cps: Vec<u32> = seg.chars().map(|c| c as u32).collect();
                        let offs = char_offsets(seg);
                        let mut prev_ci = usize::MAX;
                        let mut acc = 0.0f32;
                        for (gid, cluster, adv) in glyphs.iter() {
                            let ci = match offs.binary_search(&(*cluster as usize)) {
                                Ok(k) => k,
                                Err(k) => k.saturating_sub(1),
                            };
                            if ci >= nch {
                                continue;
                            }
                            if ci == prev_ci {
                                acc += *adv;
                            } else {
                                acc = 0.0;
                                prev_ci = ci;
                            }
                            out.push(GlyphRun {
                                font: 1,
                                gid: *gid as u32,
                                ch: cps.get(ci).copied().unwrap_or(0),
                                x: ox + col.ypos[off + ci] + acc,
                                y: oy + y_ink + c_asc,
                                size: cjk_h,
                                mode: 0,
                            });
                        }
                    }
                    _ => {
                        let glyphs = eng.f.shape_run(seg);
                        let offs = char_offsets(seg);
                        let nch = seg.chars().count();
                        let cps: Vec<u32> = seg.chars().map(|c| c as u32).collect();
                        let mut prev_ci = usize::MAX;
                        let mut acc = 0.0f32;
                        for (gid, cluster, adv) in glyphs.iter() {
                            let ci = match offs.binary_search(&(*cluster as usize)) {
                                Ok(k) => k,
                                Err(k) => k.saturating_sub(1),
                            };
                            if ci >= nch {
                                continue;
                            }
                            if ci == prev_ci {
                                acc += *adv;
                            } else {
                                acc = 0.0;
                                prev_ci = ci;
                            }
                            out.push(GlyphRun {
                                font: 0,
                                gid: *gid as u32,
                                ch: cps.get(ci).copied().unwrap_or(0),
                                x: ox + col.ypos[off + ci] + acc,
                                y: oy + y_ink + m_asc,
                                size: m_px,
                                mode: 0,
                            });
                        }
                    }
                }
            }
            continue;
        }

        let x = idx as f32 * m.pitch;
        for (ctype, seg, off) in col.runs.iter() {
            if *ctype == Ctype::Space {
                continue;
            }
            match ctype {
                Ctype::Cjk => {
                    let adv = cjk_h;
                    let pen = x + m.ink_x0 + (m.ink_len - adv) * 0.5 + CJK_X_NUDGE;
                    for (j, ch) in seg.chars().enumerate() {
                        out.push(GlyphRun {
                            font: 1,
                            gid: eng.f.cjk_gid(ch),
                            ch: ch as u32,
                            x: ox + pen,
                            y: oy + col.ypos[off + j] + c_asc,
                            size: cjk_h,
                            mode: 0,
                        });
                    }
                }
                Ctype::Rotated => {
                    let adv = cjk_h;
                    let cx = x + m.ink_x0 + m.ink_len * 0.5;
                    for (j, ch) in seg.chars().enumerate() {
                        let cy = col.ypos[off + j] + adv * 0.5;
                        out.push(GlyphRun {
                            font: 1,
                            gid: eng.f.cjk_gid(ch),
                            ch: ch as u32,
                            x: ox + cx,
                            y: oy + cy,
                            size: cjk_h,
                            mode: 2,
                        });
                    }
                }
                Ctype::Latin if eng.f.has_latin_shaper() => {
                    let tx = x + desc + LATIN_X_NUDGE;
                    let glyphs = eng.f.shape_run_latin(seg);
                    let nch = seg.chars().count();
                        let cps: Vec<u32> = seg.chars().map(|c| c as u32).collect();
                    let offs = char_offsets(seg);
                    let mut prev_ci = usize::MAX;
                    let mut acc = 0.0f32;
                    for (gid, cluster, adv) in glyphs.iter() {
                        let ci = match offs.binary_search(&(*cluster as usize)) {
                            Ok(k) => k,
                            Err(k) => k.saturating_sub(1),
                        };
                        if ci >= nch {
                            continue;
                        }
                        if ci == prev_ci {
                            acc += *adv;
                        } else {
                            acc = 0.0;
                            prev_ci = ci;
                        }
                        out.push(GlyphRun {
                            font: 1,
                            gid: *gid as u32,
                            ch: cps.get(ci).copied().unwrap_or(0),
                            x: ox + tx,
                            y: oy + col.ypos[off + ci] + acc,
                            size: cjk_h,
                            mode: 1,
                        });
                    }
                }
                _ => {
                    let nudge = if *ctype == Ctype::Mongol { 0.0 } else { LATIN_X_NUDGE };
                    let tx = x + desc + nudge;
                    let glyphs = eng.f.shape_run(seg);
                    let offs = char_offsets(seg);
                    let nch = seg.chars().count();
                        let cps: Vec<u32> = seg.chars().map(|c| c as u32).collect();
                    let mut prev_ci = usize::MAX;
                    let mut acc = 0.0f32;
                    for (gid, cluster, adv) in glyphs.iter() {
                        let ci = match offs.binary_search(&(*cluster as usize)) {
                            Ok(k) => k,
                            Err(k) => k.saturating_sub(1),
                        };
                        if ci >= nch {
                            continue;
                        }
                        if ci == prev_ci {
                            acc += *adv;
                        } else {
                            acc = 0.0;
                            prev_ci = ci;
                        }
                        out.push(GlyphRun {
                            font: 0,
                            gid: *gid as u32,
                            ch: cps.get(ci).copied().unwrap_or(0),
                            x: ox + tx,
                            y: oy + col.ypos[off + ci] + acc,
                            size: m_px,
                            mode: 1,
                        });
                    }
                }
            }
        }
    }
    out
}

/// 给 `mongol_render_u32` 用：把整页画到 canvas 上。
/// `pad` 是文字区距画布边缘的内边距（像素）。
pub fn draw_page(
    cv: &mut Canvas,
    eng: &mut Engine,
    m: &Metrics,
    pad_x: f32,
    pad_y: f32,
    scroll: f32,
    sel: Option<(usize, usize)>,
    show_ctrl: bool,
) {
    cv.fill(BODY_BG);

    let (vx0, vy0, vx1, vy1) = (pad_x, pad_y, cv.w as f32 - pad_x, cv.h as f32 - pad_y);
    cv.set_clip(vx0, vy0, vx1, vy1);

    let (first, last) = m.visible_range(scroll, if m.horizontal { vy1 - vy0 } else { vx1 - vx0 });
    let (first, last) = if first == 0 && last == 0 {
        (0, m.columns.len())
    } else {
        (first, last.min(m.columns.len()))
    };

    let (ox, oy) = if m.horizontal {
        (vx0, vy0 - scroll)
    } else {
        (vx0 - scroll, vy0)
    };

    if let Some((a, b)) = sel {
        let rects = m.selection_rects(a, b, first, last);
        for (x, y, ww, hh) in rects {
            cv.rect(ox + x, oy + y, ox + x + ww, oy + y + hh, SEL_COLOR);
        }
    }

    for idx in first..last {
        draw_column_at(cv, eng, m, idx, TEXT_COLOR, ox, oy);
    }

    if show_ctrl {
        draw_ctrl_marks(cv, eng, m, first, last, ox, oy);
    }

    cv.set_clip(0.0, 0.0, cv.w as f32, cv.h as f32);
}

pub fn draw_ctrl_marks(
    cv: &mut Canvas,
    eng: &mut Engine,
    m: &Metrics,
    first: usize,
    last: usize,
    ox: f32,
    oy: f32,
) {
    let (pitch, ink_len, ink_x0, horizontal) = (m.pitch, m.ink_len, m.ink_x0, m.horizontal);
    let s = 1.0f32; // scale 由调用方决定，这里固定 1.0
    let box_sz = (ink_len * 0.66).clamp(s * 12.0, s * 22.0);
    let edge = [229, 57, 53, 255];
    let fill = [255, 225, 225, 232];
    let last = last.min(m.columns.len());
    for idx in first..last {
        let mut hits: Vec<(f32, f32)> = Vec::new();
        {
            let col = &m.columns[idx];
            for (_ctype, seg, off) in col.runs.iter() {
                for (j, ch) in seg.chars().enumerate() {
                    if ctrl_label(ch).is_some() {
                        let i0 = off + j;
                        let i1 = (i0 + 1).min(col.ypos.len() - 1);
                        let mid = (col.ypos[i0] + col.ypos[i1]) * 0.5;
                        if horizontal {
                            hits.push((mid - box_sz * 0.5, idx as f32 * pitch + ink_x0));
                        } else {
                            hits.push((
                                idx as f32 * pitch + ink_x0 + (ink_len - box_sz) * 0.5,
                                mid - box_sz * 0.5,
                            ));
                        }
                    }
                }
            }
        }
        for (bx, by) in hits.iter() {
            cv.rect(ox + bx, oy + by, ox + bx + box_sz, oy + by + box_sz, fill);
            let step = (s * 4.0).max(2.0);
            let mut t = 0.0;
            while t < box_sz {
                let t2 = (t + step * 0.5).min(box_sz);
                cv.rect(ox + bx + t, oy + by, ox + bx + t2, oy + by + 1.0, edge);
                cv.rect(ox + bx + t, oy + by + box_sz - 1.0, ox + bx + t2, oy + by + box_sz, edge);
                cv.rect(ox + bx + t, oy + by, ox + bx + t + 1.0, oy + by + t2, edge);
                cv.rect(ox + bx + box_sz - 1.0, oy + by, ox + bx + box_sz, oy + by + t2, edge);
                t += step;
            }
            // 标签文字（FVS1 / ZWSP …）**故意不画**：蒙古文字体没有 ASCII 字形，
            // 借中文字体画 6 个字母会让红框比字形还大、盖住正文；红框本身
            // 已足够区分“这里有一个不可见控制符”。`eng` 留着是为了将来要画
            // 标签时不用再改调用点。
            let _ = eng;
        }
    }
}

/// 简单的 RGBA 转换：Canvas 内部是 0x00RRGGBB（u32），导出成 RGBA 字节
pub fn u32_to_rgba(buf: &[u32], out: &mut [u8]) {
    debug_assert_eq!(out.len(), buf.len() * 4);
    for (i, p) in buf.iter().enumerate() {
        let r = ((p >> 16) & 0xff) as u8;
        let g = ((p >> 8) & 0xff) as u8;
        let b = (p & 0xff) as u8;
        out[i * 4] = r;
        out[i * 4 + 1] = g;
        out[i * 4 + 2] = b;
        out[i * 4 + 3] = 255;
    }
}