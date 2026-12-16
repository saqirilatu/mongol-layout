use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use fontdue::Font as Raster;
use sigilbuzz::{shape, Buffer, Direction, Font, OwnedFace};

use crate::ctype::Ctype;

pub struct Glyph {
    pub xmin: i32,
    pub ymin: i32,
    pub w: usize,
    pub h: usize,
    pub cov: Vec<u8>,
}

pub struct Fonts {
    // ---- 字段顺序 = 析构顺序，别随意调换 ----
    // `sb` 里的 Face 借用了 `face_owned` 持有的那批字节（堆上，地址稳定），
    // 所以 `sb` 必须先析构，`face_owned` 后析构。
    pub(crate) sb: Font<'static>,
    // 只被 `sb` 借用、自身不被读取，但必须活着：这就是“自己持有字体字节”。
    #[allow(dead_code)]
    face_owned: OwnedFace,
    /// 拉丁字母用的选形器（借中文字体）：蒙古文字体里的拉丁常是斜体，
    /// 多数字体设计是为了配竖排；正体拉丁统一交给中文字体，跟中文混排才正常。
    sbc: Option<Font<'static>>,
    #[allow(dead_code)]
    face_owned_c: Option<OwnedFace>,
    c_upem: f32,
    pub(crate) upem: f32,
    pub(crate) rm: Raster,
    /// 中文字体。允许为空：此时中文按“空白占位”排版，不画方框。
    pub(crate) rc: Option<Arc<Raster>>,
    pub(crate) m_px: f32,
    pub(crate) m_asc: f32,
    pub(crate) m_desc: f32,
    pub(crate) c_asc: f32,
    pub(crate) c_desc: f32,
    pub(crate) ink_top: f32,
    pub(crate) ink_bot: f32,
    glyphs: HashMap<(u8, u32), Arc<Glyph>>,
    /// 选形结果缓存：文本 → (gid, cluster, advance)。
    /// advance 与字号有关，`set_px` 时必须整表清空。
    shape_cache: HashMap<Arc<str>, Arc<Vec<(u16, u32, f32)>>>,
    shape_cache_c: HashMap<Arc<str>, Arc<Vec<(u16, u32, f32)>>>,
    shape_chars: usize,
    shape_order: VecDeque<Arc<str>>,
}

impl Fonts {
    /// `cjk_path` 为 `None`（或空串）时不加载中文字体。
    /// 此时 `cjk_height` 用蒙古文字体行高 ×0.85 折算，版面尺寸与有中文时一致，
    /// 只是汉字/带圈数字等不绘制字形（留空）。
    pub fn new(font_path: &str, cjk_path: Option<&str>, pt: f32) -> Result<Self, String> {
        // 字体文件只读一次；OwnedFace 复制一份字节（几十/几百 KB），
        // 原件移动给 fontdue，避免旧代码“读两遍”的内存浪费。
        let font_bytes =
            std::fs::read(font_path).map_err(|e| format!("读蒙古文字体失败({font_path}): {e}"))?;
        let face_owned = OwnedFace::parse(font_bytes.clone(), 0)
            .map_err(|e| format!("解析蒙古文字体失败({font_path}): {e}"))?;
        let sb = {
            let face = face_owned.as_face();
            let f = Font::new(face, 100.0);
            // SAFETY: `Face` 只借用 `OwnedFace` 内部 Arc 缓冲区的字节切片，
            // 该地址不随 `OwnedFace` 结构体移动而改变；`face_owned` 与本 `Font`
            // 同存于 `Fonts`，且 `sb` 声明在前、先于 `face_owned` 析构，
            // 因此只要不替换 `face_owned`，'static 视图始终有效。
            unsafe { std::mem::transmute::<Font<'_>, Font<'static>>(f) }
        };
        let upem = sb.units_per_em().map_err(|e| format!("upem: {e}"))? as f32;

        let rm = Raster::from_bytes(font_bytes, fontdue::FontSettings::default())
            .map_err(|e| format!("fontdue 蒙古文: {e}"))?;

        let rc = match cjk_path {
            Some(p) if !p.trim().is_empty() => {
                let bytes =
                    std::fs::read(p).map_err(|e| format!("读中文字体失败({p}): {e}"))?;
                Some(Arc::new(
                    Raster::from_bytes(
                        bytes,
                        fontdue::FontSettings { load_substitutions: false, ..Default::default() },
                    )
                    .map_err(|e| format!("解析中文字体失败({p}): {e}"))?,
                ))
            }
            _ => None,
        };

        // 中文字体再单独解析一份给自己的选形器（给拉丁用）。
        // 解析失败不影响主字体：此时拉丁仍按蒙古文字体的字形排（可能是斜体）。
        let mut sbc: Option<Font<'static>> = None;
        let mut face_owned_c: Option<OwnedFace> = None;
        let mut c_upem = 1000.0f32;
        if let Some(p) = cjk_path {
            if !p.trim().is_empty() {
                if let Ok(bytes) = std::fs::read(p) {
                    if let Ok(fo) = OwnedFace::parse(bytes, 0) {
                        let f0 = Font::new(fo.as_face(), 100.0);
                        let u = f0.units_per_em().unwrap_or(1000u16);
                        // SAFETY: 同主字体，`fo` 与 `f` 一起存进本结构体，
                        // 且 sbc 声明在 face_owned_c 之前，保证先析构。
                        let f = unsafe { std::mem::transmute::<Font<'_>, Font<'static>>(f0) };
                        c_upem = u as f32;
                        sbc = Some(f);
                        face_owned_c = Some(fo);
                    }
                }
            }
        }

        let mut f = Fonts {
            sb,
            face_owned,
            sbc,
            face_owned_c,
            c_upem,
            upem,
            rm,
            rc,
            m_px: pt,
            m_asc: 0.0,
            m_desc: 0.0,
            c_asc: 0.0,
            c_desc: 0.0,
            ink_top: 0.0,
            ink_bot: 0.0,
            glyphs: HashMap::new(),
            shape_cache: HashMap::new(),
            shape_cache_c: HashMap::new(),
            shape_chars: 0,
            shape_order: VecDeque::new(),
        };
        f.recompute(pt)?;
        Ok(f)
    }

    /// 换字号：只重算度量与墨迹范围，字体文件不重读、字形缓存清空。
    /// 旧接口下换字号必须重建整个引擎（重新读一遍字体 + 重建 cmap 全表），
    /// 大字体上单次几百毫秒，拖动滑块会明显卡。
    pub fn set_px(&mut self, pt: f32) -> Result<(), String> {
        self.recompute(pt)?;
        self.glyphs.clear();
        // advance 是按 px 折算好的，字号变了必须整表作废
        self.shape_cache.clear();
        self.shape_cache_c.clear();
        self.shape_chars = 0;
        self.shape_order.clear();
        Ok(())
    }

    /// 由字号推导行高、升降部与字形墨迹范围（`ink_top/ink_bot` 决定列宽与选区高度）。
    fn recompute(&mut self, pt: f32) -> Result<(), String> {
        let cjk_pt = (pt * 0.85).max(6.0);
        // 有些字体没有 hhea（或表损坏），以前直接报错让整个引擎创建失败；
        // 现在按 upem 估一个行高顶上，至少能排、能选。
        let lmm = match self.rm.horizontal_line_metrics(pt) {
            Some(m) => m,
            None => fontdue::LineMetrics {
                new_line_size: pt,
                ascent: pt * 0.88,
                descent: -pt * 0.12,
                line_gap: 0.0,
            },
        };
        let lmc = match &self.rc {
            Some(rc) => rc.horizontal_line_metrics(cjk_pt).unwrap_or(fontdue::LineMetrics {
                new_line_size: cjk_pt,
                ascent: cjk_pt * 0.88,
                descent: -cjk_pt * 0.12,
                line_gap: 0.0,
            }),
            // 没有中文字体：按蒙古文字体行高折算，保证 pitch/字宽不变
            None => fontdue::LineMetrics {
                new_line_size: cjk_pt,
                ascent: lmm.ascent * 0.85,
                descent: lmm.descent * 0.85,
                line_gap: lmm.line_gap * 0.85,
            },
        };
        self.m_px = pt;
        self.m_asc = lmm.ascent;
        self.m_desc = -lmm.descent;
        self.c_asc = lmc.ascent;
        self.c_desc = -lmc.descent;

        // 用一组蒙古文字母实测墨迹上下界，随字体/字号自适应（不硬编码）。
        let sample = "ᠠᠡᠢᠣᠤᠥᠦᠧᠨᠩᠪᠫᠬᠭᠮᠯᠰᠱᠲᠳᠴᠵᠶᠷᠸᠹᠺᠻᠼᠽᠾᠿᡀᡁᡂᡃᡄᡅᡆᡇ";
        let mut top = 0.0f32;
        let mut bot = 0.0f32;
        for ch in sample.chars() {
            let gid = self.rm.lookup_glyph_index(ch);
            if gid != 0 {
                let (m, _) = self.rm.rasterize_indexed(gid, pt);
                if m.width == 0 || m.height == 0 {
                    continue;
                }
                let up = (m.ymin + m.height as i32) as f32;
                let down = -(m.ymin as f32);
                if up > top { top = up; }
                if down > bot { bot = down; }
            }
        }
        if top <= 0.0 { top = self.m_asc; }
        if bot <= 0.0 { bot = self.m_desc; }
        self.ink_top = -top;
        self.ink_bot = bot;
        Ok(())
    }

    /// 是否加载了中文字体
    pub fn has_cjk(&self) -> bool { self.rc.is_some() }

    pub fn cjk_height(&self) -> f32 { self.c_asc + self.c_desc }
    pub fn ascent(&self) -> f32 { self.m_asc.max(self.c_asc) }
    pub fn descent(&self) -> f32 { self.m_desc.max(self.c_desc) }
    pub fn m_asc(&self) -> f32 { self.m_asc }
    pub fn m_desc(&self) -> f32 { self.m_desc }

    /// 字体里空格的实测宽度（px）。字体没有空格字形时返回 0。
    pub fn space_advance(&mut self) -> f32 {
        let mut w = 0f32;
        for (_, _, a) in self.shape_run(" ").iter() { w += *a; }
        w
    }

    pub fn cum_widths(&mut self, text: &str, ctype: Ctype) -> Vec<f32> {
        let n = text.chars().count();
        if ctype == Ctype::Cjk || ctype == Ctype::Rotated {
            // 等差数列，直接按已知长度分配，不做多次扩容。
            let adv = self.cjk_height();
            let mut v = Vec::with_capacity(n + 1);
            for i in 0..=n { v.push(i as f32 * adv); }
            return v;
        }
        let mut adv = vec![0f32; n];
        // 字体里普通空格的实测宽度：MVS 的间隙以它为基准，
        // 这样窄空格字体不会把 MVS 排得比空格还宽。
        let space_adv = self.space_advance();
        // 空白 run：普通空格按字体实测宽度；MVS 走蒙古文 run（见 ctype.rs），
        // 这里只处理纯空白。
        if ctype == Ctype::Space && text.contains('\u{180E}') {
            let mut sp_adv = space_adv;
            if sp_adv <= 0.0 { sp_adv = self.m_px * 0.25; }
            let mvs_adv = if space_adv > 0.0 { space_adv.min(self.m_px * 0.42) } else { self.m_px * 0.42 };
            let mut cum = Vec::with_capacity(n + 1);
            cum.push(0.0);
            let mut acc = 0.0;
            for ch in text.chars() {
                acc += if ch == '\u{180E}' { mvs_adv } else { sp_adv };
                cum.push(acc);
            }
            return cum;
        }
        let mut offsets = Vec::with_capacity(n + 1);
        let mut b = 0usize;
        for ch in text.chars() {
            offsets.push(b);
            b += ch.len_utf8();
        }
        offsets.push(b);
        // 拉丁字母若能用中文字体选形，就走中文字体（正体、比例宽度）；
        // 否则退回蒙古文字体（很多蒙古文字体的拉丁是斜体设计）。
        let shaped = if ctype == Ctype::Latin && self.sbc.is_some() {
            self.shape_run_latin(text)
        } else {
            self.shape_run(text)
        };
        for (_, cluster, a) in shaped.iter() {
            let c = *cluster as usize;
            let idx = match offsets.binary_search(&c) {
                Ok(k) => k,
                Err(k) => k.saturating_sub(1),
            };
            if idx < n { adv[idx] += *a; }
        }
        let mut cum = Vec::with_capacity(n + 1);
        cum.push(0.0);
        let mut acc = 0.0;
        // MVS（U+180E）在字体里通常是零宽度、不画任何东西的忽略字符。
        // 选形要它参与（连写形态才正确），但排版上要留一点可见间隙。
        // 原来固定 0.28em，字体自身的空格窄时就会显得比空格还宽 2 倍，
        // 现在取 min(0.28em, 字体空格宽)：窄空格字体跟着字体走，宽空格字体用 0.28em。
        let mvs_gap = if ctype == Ctype::Mongol {
            if space_adv > 0.0 { space_adv.min(self.m_px * 0.28) } else { self.m_px * 0.28 }
        } else {
            0.0
        };
        let mut is_mvs: Vec<bool> = Vec::with_capacity(n);
        if mvs_gap > 0.0 {
            for ch in text.chars() { is_mvs.push(ch == '\u{180E}'); }
        }
        for i in 0..n {
            acc += adv[i];
            if mvs_gap > 0.0 && is_mvs[i] { acc += mvs_gap; }
            cum.push(acc);
        }
        cum
    }

    /// 选形结果带缓存。同一个 run 在一帧里会被 `cum_widths`、JSON 导出、
    /// `draw_column_at` 各取一次（最多 3 次），原来每次都要新建 `Buffer` 重跑 shaping。
    /// 返回 `Arc` 之后调用方直接共享，不再复制。
    pub fn shape_run(&mut self, text: &str) -> Arc<Vec<(u16, u32, f32)>> {
        if let Some(v) = self.shape_cache.get(text) {
            return v.clone();
        }
        let mut buf = Buffer::new();
        buf.push_str(text);
        buf.set_direction(Direction::Ltr);
        let out: Vec<(u16, u32, f32)> = match shape(&self.sb, &buf, &[]) {
            Ok(run) => run.glyphs.iter().map(|g| {
                (g.glyph_id as u16, g.cluster,
                 g.x_advance as f32 * self.m_px / self.upem)
            }).collect(),
            Err(_) => Vec::new(),
        };
        let v = Arc::new(out);
        let key: Arc<str> = Arc::from(text);
        self.shape_chars += text.chars().count();
        self.shape_cache.insert(key.clone(), v.clone());
        self.shape_order.push_back(key);
        // FIFO 淘汰：直接整表清空太粗暴，逐条淘汰更稳。
        while self.shape_chars > crate::engine::SHAPE_CACHE_CHARS && self.shape_cache.len() > 1 {
            let k = match self.shape_order.pop_front() {
                Some(k) => k,
                None => break,
            };
            if self.shape_cache.remove(&k).is_some() {
                self.shape_chars = self.shape_chars.saturating_sub(k.chars().count());
            }
        }
        v
    }

    pub fn mongol_glyph(&mut self, gid: u16) -> Arc<Glyph> {
        let key = (0u8, gid as u32);
        if let Some(g) = self.glyphs.get(&key) { return g.clone(); }
        let (m, cov) = self.rm.rasterize_indexed(gid, self.m_px);
        let g = Arc::new(Glyph { xmin: m.xmin, ymin: m.ymin, w: m.width, h: m.height, cov });
        self.glyphs.insert(key, g.clone());
        g
    }

    pub fn cjk_gid(&mut self, ch: char) -> u32 {
        match self.rc.as_mut() {
            Some(rc) => rc.lookup_glyph_index(ch) as u32,
            None => 0,
        }
    }

    pub fn cjk_glyph(&mut self, ch: char) -> Arc<Glyph> {
        let key = (1u8, ch as u32);
        if let Some(g) = self.glyphs.get(&key) { return g.clone(); }
        let g = match self.rc.as_ref() {
            Some(rc) => {
                let (m, cov) = rc.rasterize(ch, self.cjk_height());
                Arc::new(Glyph { xmin: m.xmin, ymin: m.ymin, w: m.width, h: m.height, cov })
            }
            // 没加载中文字体：留空宽度（版面不塌），不画缺字方框
            None => Arc::new(Glyph { xmin: 0, ymin: 0, w: 0, h: 0, cov: Vec::new() }),
        };
        self.glyphs.insert(key, g.clone());
        g
    }

    // ---------------- 拉丁：走中文字体 ----------------

    /// 是否能用中文字体给拉丁选形
    pub fn has_latin_shaper(&self) -> bool { self.sbc.is_some() }

    /// 用中文字体给拉丁串选形，advance 按 cjk 字号折算。
    pub fn shape_run_latin(&mut self, text: &str) -> Arc<Vec<(u16, u32, f32)>> {
        if let Some(v) = self.shape_cache_c.get(text) {
            return v.clone();
        }
        let mut out: Vec<(u16, u32, f32)> = Vec::new();
        if let Some(sb) = self.sbc.as_ref() {
            let mut buf = Buffer::new();
            buf.push_str(text);
            buf.set_direction(Direction::Ltr);
            if let Ok(run) = shape(sb, &buf, &[]) {
                let px = self.cjk_height();
                let scale = px / self.c_upem.max(1.0);
                // advance 直接取位图光栅化同一参数下的度量，保证“排版步进”和
                // “实际画出来的字形宽度”完全一致（否则切中文字体后拉丁会叠字）。
                let rc = self.rc.as_ref();
                out = run.glyphs.iter().map(|g| {
                    let gid = g.glyph_id as u16;
                    let adv = match rc {
                        Some(r) => r.metrics_indexed(gid, px).advance_width,
                        None => g.x_advance as f32 * scale,
                    };
                    (gid, g.cluster, adv)
                }).collect();
            }
        }
        let v = Arc::new(out);
        let key: Arc<str> = Arc::from(text);
        self.shape_cache_c.insert(key, v.clone());
        if self.shape_cache_c.len() > 512 { self.shape_cache_c.clear(); }
        v
    }

    /// 按字形 id 从中文字体取位图（拉丁用）。
    pub fn cjk_glyph_gid(&mut self, gid: u16) -> Arc<Glyph> {
        let key = (2u8, gid as u32);
        if let Some(g) = self.glyphs.get(&key) { return g.clone(); }
        let g = match self.rc.as_ref() {
            Some(rc) => {
                let (m, cov) = rc.rasterize_indexed(gid, self.cjk_height());
                Arc::new(Glyph { xmin: m.xmin, ymin: m.ymin, w: m.width, h: m.height, cov })
            }
            None => Arc::new(Glyph { xmin: 0, ymin: 0, w: 0, h: 0, cov: Vec::new() }),
        };
        self.glyphs.insert(key, g.clone());
        g
    }
}