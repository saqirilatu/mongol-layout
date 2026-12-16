use std::sync::Arc;

use crate::ctype::Ctype;
use crate::engine::Engine;
use crate::segment::bisect_left;
use crate::segment::bisect_right_from;

pub const BLOCK_LIMIT: usize = 512;

/// 竖排选区矩形相对列左缘的横向修正（px）。
/// 这个偏移同时被 `selection_rects` 和渲染层使用，只在这里定义一次，
/// 避免两处各写一个 -5.0 而不一致。
pub const SEL_X_SHIFT: f32 = -5.0;

pub struct BlockLayout {
    pub runs: Vec<(Ctype, String, usize)>,
    pub cum_all: Vec<f32>,
}

pub struct RawCol {
    pub start: usize,
    pub text: String,
    pub cum: Vec<f32>,
    pub ypos: Vec<f32>,
    pub runs: Vec<(Ctype, String, usize)>,
    pub height: f32,
    pub extra: f32,
}

pub struct Col {
    pub start: usize,
    pub is_para_first: bool,
    pub text: String,
    pub ypos: Vec<f32>,
    pub runs: Vec<(Ctype, String, usize)>,
}

pub struct Metrics {
    /// 归一化后的全文（`\r` 已去掉）。只在这里持有一份，段落用字节区间引用它，
    /// 不再每帧给每个段落分配一个 String。
    pub text_norm: Arc<str>,
    /// 每个段落是 `text_norm` 的字节区间 `[start, end)`。
    pub paras: Vec<(usize, usize)>,
    pub columns: Vec<Col>,
    pub col_starts: Vec<usize>,
    pub pitch: f32,
    pub ink_width: f32,
    pub ink_x0: f32,
    pub ink_len: f32,
    pub col_h: f32,
    pub indent: f32,
    pub justify: bool,
    pub horizontal: bool,
    pub para_i: usize,
    pub gpos: usize,
    pub building: bool,
    /// 是否出现过“单个字形比整列还高”的列（此时该列会溢出 `col_h`）。
    pub overflow: bool,
}

impl Metrics {
    pub fn new(
        eng: &mut Engine,
        text: &str,
        col_h: f32,
        indent: f32,
        justify: bool,
        horizontal: bool,
    ) -> Self {
        let f = &eng.f;
        let pitch = (f.m_asc() + f.m_desc()) * 1.35;
        let ink_width = f.m_asc() + f.m_desc();
        let ink_len = (f.ink_bot - f.ink_top).max(8.0);
        let ink_x0 = (f.m_desc() - f.ink_bot).max(0.0).min((ink_width - ink_len).max(0.0));

        let sig = (
            (col_h * 100.0) as i32,
            (indent * 100.0) as i32,
            justify,
            (pitch * 100.0) as i32,
        );
        if eng.para_sig != sig {
            eng.para.clear();
            eng.para_order.clear();
            eng.para_chars = 0;
            eng.para_sig = sig;
        }

        // 段落切成字节区间，全文只在这里分配一次（`\r` 通常是 0 个，就不复制）。
        let text_norm: Arc<str> = if text.as_bytes().contains(&b'\r') {
            Arc::from(text.replace('\r', "").as_str())
        } else {
            Arc::from(text)
        };
        let mut paras: Vec<(usize, usize)> = Vec::new();
        let mut seg_start = 0usize;
        for (i, b) in text_norm.bytes().enumerate() {
            if b == b'\n' {
                paras.push((seg_start, i));
                seg_start = i + 1;
            }
        }
        paras.push((seg_start, text_norm.len()));
        let building = !paras.is_empty();
        Metrics {
            text_norm,
            paras,
            columns: Vec::new(),
            col_starts: Vec::new(),
            pitch,
            ink_width,
            ink_x0,
            ink_len,
            col_h: col_h.max(50.0),
            indent: indent.max(0.0),
            justify,
            horizontal,
            para_i: 0,
            gpos: 0,
            building,
            overflow: false,
        }
    }

    pub fn build_chunk(&mut self, eng: &mut Engine, budget_ms: f32) -> bool {
        use std::time::Instant;
        if !self.building {
            return false;
        }
        let t0 = Instant::now();
        let np = self.paras.len();
        let tn = self.text_norm.clone();
        while self.para_i < np {
            let (a, b) = self.paras[self.para_i];
            let para = &tn[a..b];
            let cols = self.para_cols(eng, para);
            let base = self.gpos;
            for (ci, rc) in cols.iter().enumerate() {
                self.columns.push(Col {
                    start: base + rc.start,
                    is_para_first: ci == 0,
                    text: rc.text.clone(),
                    ypos: rc.ypos.clone(),
                    runs: rc.runs.clone(),
                });
                self.col_starts.push(base + rc.start);
            }
            self.gpos = base + para.chars().count() + 1;
            self.para_i += 1;
            if t0.elapsed().as_secs_f32() * 1000.0 >= budget_ms {
                break;
            }
        }
        if self.para_i >= np {
            self.building = false;
        }
        self.building
    }

    pub fn para_cols(&mut self, eng: &mut Engine, para: &str) -> Arc<Vec<RawCol>> {
        if let Some(v) = eng.para.get(para) {
            return v.clone();
        }
        let mut b = ParaBuilder::new(self.col_h, self.indent, self.justify);
        let cols = b.run(eng, para);
        if b.overflow {
            self.overflow = true;
        }
        let v = Arc::new(cols);
        eng.para_chars += para.chars().count() + 96;
        let key: Arc<str> = Arc::from(para);
        eng.para.insert(key.clone(), v.clone());
        eng.para_order.push_back(key);
        eng.evict_para();
        v
    }

    pub fn column_index_of_pos(&self, pos: usize) -> usize {
        if self.columns.is_empty() {
            return 0;
        }
        let idx = self.col_starts.partition_point(|s| *s <= pos);
        idx.saturating_sub(1).min(self.columns.len() - 1)
    }

    pub fn pos_to_point(&self, pos: usize) -> (f32, f32) {
        if self.columns.is_empty() {
            return (0.0, 0.0);
        }
        let idx = self.column_index_of_pos(pos);
        let col = &self.columns[idx];
        let local = pos.saturating_sub(col.start).min(col.text.chars().count());
        if self.horizontal {
            (col.ypos[local], idx as f32 * self.pitch)
        } else {
            (idx as f32 * self.pitch, col.ypos[local])
        }
    }

    pub fn point_to_pos(&self, x: f32, y: f32) -> usize {
        if self.columns.is_empty() || self.pitch <= 0.0 {
            return 0;
        }
        // 命中测试的语义（原来只有代码没有说明，宿主容易误解）：
        //  - 列方向（竖排是 x、横排是 y）**钳在首列/末列**：点到最后列右侧的空白，
        //    返回的是“末列某处”，不是“文档末尾”。想做“点空白把光标放到文末”，
        //    由宿主先判断 x 是否超出 content_width 再决定。
        //  - 列内方向钳在 `[0, ypos[n]]`，再二分找最近的字符边界（落在两字之间时
        //    取更近的一侧，等距取前一个字）。
        let (idx, along) = if self.horizontal {
            let i = (y / self.pitch + 1e-6).floor();
            (i.clamp(0.0, (self.columns.len() - 1) as f32) as usize, x)
        } else {
            let i = (x / self.pitch + 1e-6).floor();
            (i.clamp(0.0, (self.columns.len() - 1) as f32) as usize, y)
        };
        let col = &self.columns[idx];
        let n = col.text.chars().count();
        if n == 0 {
            return col.start;
        }
        let local = along.max(0.0).min(*col.ypos.last().unwrap());
        let mut j = bisect_left(&col.ypos, local).min(n);
        if j > 0 && j < col.ypos.len() && (local - col.ypos[j - 1]).abs() < (local - col.ypos[j]).abs()
        {
            j -= 1;
        }
        col.start + j
    }

    pub fn caret_rect(&self, pos: usize) -> (f32, f32, f32, f32) {
        if self.columns.is_empty() {
            return (0.0, 0.0, 1.0, 1.0);
        }
        let idx = self.column_index_of_pos(pos);
        let col = &self.columns[idx];
        let local = pos.saturating_sub(col.start).min(col.text.chars().count());
        let mut along = col.ypos[local];
        if local == 0 && self.indent > 0.0 && col.is_para_first {
            let has_text = col.text.chars().count() > 0;
            let first_char_at = col.ypos[0];
            if !has_text || first_char_at < self.indent - 0.01 {
                along = self.indent;
            }
        }
        let th = (self.ink_len * 0.055).max(1.2);
        if self.horizontal {
            (along - th * 0.5, idx as f32 * self.pitch + self.ink_x0, th, self.ink_len)
        } else {
            (idx as f32 * self.pitch + self.ink_x0, along - th * 0.5, self.ink_len, th)
        }
    }

    pub fn content_width(&self) -> f32 {
        self.columns.len() as f32 * self.pitch
    }

    pub fn selection_rects(
        &self,
        a: usize,
        b: usize,
        first: usize,
        last: usize,
    ) -> Vec<(f32, f32, f32, f32)> {
        let mut out = Vec::new();
        if a == b || self.columns.is_empty() {
            return out;
        }
        let (a, b) = (a.min(b), a.max(b));
        let last = last.min(self.columns.len());
        let first = first.min(last);
        if self.horizontal {
            let sel_h = (self.ink_len * 1.3).max(self.pitch - 2.0);
            let sel_dy = (self.pitch - sel_h) * 0.5;
            for idx in first..last {
                let col = &self.columns[idx];
                let s = col.start;
                let e = s + col.text.chars().count();
                let lo = a.max(s);
                let hi = b.min(e);
                if lo >= hi {
                    continue;
                }
                let y = idx as f32 * self.pitch + sel_dy;
                let x0 = col.ypos[lo - s];
                let x1 = col.ypos[hi - s];
                out.push((x0, y, (x1 - x0).max(1.0), sel_h));
            }
        } else {
            let sel_w = (self.ink_len * 1.3).max(self.pitch - 2.0);
            let sel_dx = (self.pitch - sel_w) * 0.5 + SEL_X_SHIFT;
            for idx in first..last {
                let col = &self.columns[idx];
                let s = col.start;
                let e = s + col.text.chars().count();
                let lo = a.max(s);
                let hi = b.min(e);
                if lo >= hi {
                    continue;
                }
                let x = idx as f32 * self.pitch + sel_dx;
                let y0 = col.ypos[lo - s];
                let y1 = col.ypos[hi - s];
                out.push((x, y0, sel_w, (y1 - y0).max(1.0)));
            }
        }
        out
    }

    pub fn visible_range(&self, scroll: f32, viewport: f32) -> (usize, usize) {
        if self.columns.is_empty() || self.pitch <= 0.0 {
            return (0, 0);
        }
        let first = ((scroll / self.pitch).floor() as i64 - 1).max(0) as usize;
        let last = ((scroll + viewport) / self.pitch).floor() as i64 + 2;
        let last = (last.max(0) as usize).min(self.columns.len());
        (first, last.max(first))
    }
}

pub struct ParaBuilder {
    cols: Vec<RawCol>,
    text: String,
    cum: Vec<f32>,
    runs: Vec<(Ctype, String, usize)>,
    start: usize,
    opened: bool,
    col_h: f32,
    indent: f32,
    justify: bool,
    /// 出现过“一个字比整列还高”的情况（只能硬塞一个，该列会超出 `col_h`）。
    pub overflow: bool,
}

impl ParaBuilder {
    pub fn new(col_h: f32, indent: f32, justify: bool) -> Self {
        ParaBuilder {
            cols: Vec::new(),
            text: String::new(),
            cum: vec![0.0],
            runs: Vec::new(),
            start: 0,
            opened: false,
            col_h,
            indent,
            justify,
            overflow: false,
        }
    }

    fn open(&mut self, off: usize, ind: f32) {
        self.start = off;
        self.text.clear();
        self.cum = vec![ind];
        self.runs.clear();
        self.opened = true;
    }

    fn append(&mut self, bl: &BlockLayout, chars: &[char], start: usize, count: usize) {
        let c0 = bl.cum_all[start];
        let base = *self.cum.last().unwrap();
        let local0 = self.text.chars().count();
        for j in start..start + count {
            self.text.push(chars[j]);
            self.cum.push(base + bl.cum_all[j + 1] - c0);
        }
        let end = start + count;
        for (ctype, rseg, roff) in bl.runs.iter() {
            let rn = rseg.chars().count();
            let a = (*roff).max(start);
            let b = (*roff + rn).min(end);
            if a >= b {
                continue;
            }
            let part: String = rseg.chars().skip(a - roff).take(b - a).collect();
            self.runs.push((*ctype, part, local0 + (a - start)));
        }
    }

    fn flush(&mut self, justify_col: bool) {
        let text = std::mem::take(&mut self.text);
        let cum = std::mem::take(&mut self.cum);
        let runs = std::mem::take(&mut self.runs);
        let height = *cum.last().unwrap_or(&0.0);
        let nchars = text.chars().count();

        let mut spaces: Vec<usize> = Vec::new();
        for (i, ch) in text.chars().enumerate() {
            if crate::ctype::is_break(ch) && i + 1 != nchars {
                spaces.push(i);
            }
        }

        let mut extra = 0.0f32;
        let mut cjk_step = 0.0f32;
        if justify_col && self.justify && self.col_h - height > 0.5 {
            if !spaces.is_empty() {
                extra = (self.col_h - height) / spaces.len() as f32;
            } else if nchars > 0
                && runs.iter().all(|r| r.0 == Ctype::Cjk || r.0 == Ctype::Rotated)
            {
                cjk_step = (self.col_h - height) / nchars as f32;
            }
        }

        let ypos: Vec<f32> = if extra > 0.0 {
            let mut y = cum.clone();
            let mut j = 0usize;
            for i in 1..cum.len() {
                while j < spaces.len() && spaces[j] < i {
                    j += 1;
                }
                if j > 0 {
                    y[i] = cum[i] + extra * j as f32;
                }
            }
            y
        } else if cjk_step > 0.0 {
            (0..cum.len()).map(|i| cum[i] + cjk_step * i as f32).collect()
        } else {
            cum.clone()
        };

        self.cols.push(RawCol {
            start: self.start,
            text,
            cum,
            ypos,
            runs,
            height,
            extra: extra + cjk_step,
        });
        self.opened = false;
        self.cum = vec![0.0];
    }

    pub fn run(&mut self, eng: &mut Engine, para: &str) -> Vec<RawCol> {
        if para.is_empty() {
            self.open(0, 0.0);
            self.flush(false);
            return std::mem::take(&mut self.cols);
        }
        let chars: Vec<char> = para.chars().collect();
        let n = chars.len();
        let mut start = 0usize;
        while start < n {
            let mut end = (start + BLOCK_LIMIT).min(n);
            if end < n {
                if let Some(pos) = chars[start + 1..end].iter().rposition(|c| *c == ' ') {
                    let s = start + 1 + pos;
                    if s > start + 32 {
                        end = s + 1;
                    }
                }
            }
            let seg: String = chars[start..end].iter().collect();
            let bl = eng.block(&seg);
            let m = seg.chars().count();
            let mut i = 0usize;
            while i < m {
                if !self.opened {
                    let off = start + i;
                    let ind = if off == 0 { self.indent } else { 0.0 };
                    self.open(off, ind);
                }
                let remain = self.col_h - *self.cum.last().unwrap();
                let idx = bisect_right_from(&bl.cum_all, remain + bl.cum_all[i], i);
                let mut k = idx.saturating_sub(1).saturating_sub(i);
                if k == 0 {
                    if !self.text.is_empty() {
                        self.flush(true);
                        continue;
                    }
                    // 新列连一个字都放不下：只能硬塞一个，该列会超出 col_h。
                    // 不这么写会死循环（flush 出空列 → i 不前进）。标记出来，
                    // 通过 Metrics::overflow / layout JSON 让宿主知道发生了什么。
                    self.overflow = true;
                    k = 1;
                }
                if k > m - i {
                    k = m - i;
                }
                if k < m - i {
                    // 只按**空白**断列，先把列填满（v2.2 第一版按标点也能断，
                    // 结果中文列被“就近的一个逗号”截断、底下空一大截——这是回归，已撤回）。
                    let mut s = i;
                    for j in (i + 1..i + k).rev() {
                        if crate::ctype::is_break(chars[start + j])
                            && !crate::ctype::is_no_line_end(chars[start + j])
                        {
                            s = j;
                            break;
                        }
                    }
                    if s > i {
                        k = s - i + 1;
                    } else if !self.text.is_empty() {
                        self.flush(true);
                        continue;
                    }
                }
                // 避头：下一列的第一个字不能是标点（句号/逗号/收尾括号），
                // 就少放一个字，让它跟着下一列走。只挪一个字符，不会把列挖空。
                while k > 1
                    && i + k < m
                    && crate::ctype::is_no_line_start(chars[start + i + k])
                {
                    k -= 1;
                }
                // 避尾：本列最后一个字不能是开括号/开引号（会和后文拆开）。
                while k > 1
                    && i + k < m
                    && crate::ctype::is_no_line_end(chars[start + i + k - 1])
                {
                    k -= 1;
                }
                self.append(&bl, &chars[start..end], i, k);
                i += k;
            }
            start = end;
        }
        if self.opened || self.cols.is_empty() {
            self.flush(false);
        }
        std::mem::take(&mut self.cols)
    }
}