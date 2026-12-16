use std::collections::{HashMap, VecDeque};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use crate::ctype::Ctype;
use crate::fonts::Fonts;
use crate::layout::{BlockLayout, Metrics, RawCol};
use crate::segment::{segment, split_long_run};

pub const CACHE_MAX_CHARS: usize = 800_000;
pub const PARA_CACHE_CHARS: usize = 2_000_000;

/// shaping 结果的缓存上限（字符数）。一条 run 平均十几到几十字符，
/// 200 K 字符大约几万条，占用可控，但足以覆盖整屏 + 上下翻页的预热。
pub const SHAPE_CACHE_CHARS: usize = 200_000;

pub struct Engine {
    pub f: Fonts,
    pub(crate) blk: HashMap<Arc<str>, Arc<BlockLayout>>,
    pub(crate) blk_chars: usize,
    /// 插入顺序（FIFO）。淘汰按这个顺序从老到新，不再是 `HashMap::keys().next()`
    /// 那种哈希顺序——哈希顺序与访问局部性无关，会把正在反复编辑的段落误杀。
    pub(crate) blk_order: VecDeque<Arc<str>>,
    pub(crate) para: HashMap<Arc<str>, Arc<Vec<RawCol>>>,
    pub(crate) para_chars: usize,
    pub(crate) para_order: VecDeque<Arc<str>>,
    pub(crate) para_sig: (i32, i32, bool, i32),
    /// 二级表：外层按字符类型分桶，内层用 `Arc<str>` 做键。
    /// 查找时直接 `get(&str)`（`Arc<str>: Borrow<str>`），不再为每次查询复制一份 String。
    pub(crate) cum_cache: HashMap<Ctype, HashMap<Arc<str>, Arc<Vec<f32>>>>,
    pub(crate) cum_chars: usize,
    pub(crate) cum_order: VecDeque<(Ctype, Arc<str>)>,
    /// 调用占用标记。FFI 层用 `swap` 抢占：同一个 Engine 被两个线程同时进来时，
    /// 后来的直接返回错误，而不是让两个 `&mut Engine` 指向同一块内存（那是 UB）。
    pub(crate) busy: Arc<AtomicBool>,
}

impl Engine {
    /// `cjk_path` 传 `None` 表示不加载中文字体（汉字按空白占位排版）。
    pub fn new(font_path: &str, cjk_path: Option<&str>, px: f32) -> Result<Self, String> {
        Ok(Engine {
            f: Fonts::new(font_path, cjk_path, px)?,
            blk: HashMap::new(),
            blk_chars: 0,
            blk_order: VecDeque::new(),
            para: HashMap::new(),
            para_chars: 0,
            para_order: VecDeque::new(),
            para_sig: (-1, -1, false, -1),
            cum_cache: HashMap::new(),
            cum_chars: 0,
            cum_order: VecDeque::new(),
            busy: Arc::new(AtomicBool::new(false)),
        })
    }

    /// 换字号：不重新读字体文件，只重算度量、清空字形与布局缓存。
    /// 返回后下一次 layout 会整篇重排。
    pub fn set_px(&mut self, px: f32) -> Result<(), String> {
        self.f.set_px(px)?;
        self.clear_layout_caches();
        Ok(())
    }

    pub fn clear_layout_caches(&mut self) {
        self.blk.clear();
        self.blk_chars = 0;
        self.blk_order.clear();
        self.para.clear();
        self.para_chars = 0;
        self.para_order.clear();
        self.para_sig = (-1, -1, false, -1);
        self.cum_cache.clear();
        self.cum_chars = 0;
        self.cum_order.clear();
    }

    pub fn cum(&mut self, text: &str, ctype: Ctype) -> Arc<Vec<f32>> {
        if let Some(bucket) = self.cum_cache.get(&ctype) {
            if let Some(v) = bucket.get(text) {
                return v.clone();
            }
        }
        let v = Arc::new(self.f.cum_widths(text, ctype));
        let key: Arc<str> = Arc::from(text);
        self.cum_chars += text.chars().count();
        self.cum_cache.entry(ctype).or_default().insert(key.clone(), v.clone());
        self.cum_order.push_back((ctype, key));
        self.evict_cum();
        v
    }

    /// 与 block/para 一致的 FIFO 淘汰。原来是超限直接整表清空，
    /// 清空那一刻所有正在编辑的列都要重新 shaping，表现为周期性卡顿。
    fn evict_cum(&mut self) {
        while self.cum_chars > CACHE_MAX_CHARS * 2 {
            let (ct, k) = match self.cum_order.pop_front() {
                Some(x) => x,
                None => break,
            };
            let mut removed = false;
            if let Some(bucket) = self.cum_cache.get_mut(&ct) {
                removed = bucket.remove(&k).is_some();
                if bucket.is_empty() {
                    self.cum_cache.remove(&ct);
                }
            }
            if removed {
                self.cum_chars = self.cum_chars.saturating_sub(k.chars().count());
            }
        }
    }

    pub fn block(&mut self, text: &str) -> Arc<BlockLayout> {
        if let Some(b) = self.blk.get(text) {
            return b.clone();
        }
        let mut runs = Vec::new();
        let mut cum_all: Vec<f32> = vec![0.0];
        let mut off = 0usize;
        for (ctype, seg0) in segment(text) {
            for seg in split_long_run(&seg0, ctype, crate::layout::BLOCK_LIMIT) {
                let cum = self.cum(&seg, ctype);
                runs.push((ctype, seg.clone(), off));
                let base = *cum_all.last().unwrap();
                let n = seg.chars().count();
                for j in 0..n {
                    cum_all.push(base + cum[j + 1]);
                }
                off += n;
            }
        }
        let b = Arc::new(BlockLayout { runs, cum_all });
        // 计数口径必须与淘汰对称：插入 +（字符数+开销），淘汰 −（同一个键的字符数+开销）。
        self.blk_chars += text.chars().count() + 64;
        let key: Arc<str> = Arc::from(text);
        self.blk.insert(key.clone(), b.clone());
        self.blk_order.push_back(key);
        self.evict_blk();
        b
    }

    pub(crate) fn evict_blk(&mut self) {
        while self.blk_chars > CACHE_MAX_CHARS && self.blk.len() > 1 {
            let k = match self.blk_order.pop_front() {
                Some(k) => k,
                None => break,
            };
            if self.blk.remove(&k).is_some() {
                self.blk_chars = self.blk_chars.saturating_sub(k.chars().count() + 64);
            }
        }
    }

    /// FIFO 淘汰。
    /// 注意 `len() > 1` 这个条件：如果**单个条目本身**就超过上限（超长段落、超长块），
    /// 只留下它一个，不再继续淘汰——否则会把刚算好、马上要用的那一项删掉，
    /// 且循环永远退不出去。代价是这种“巨块”会长期驻留，属于已知限制。
    pub(crate) fn evict_para(&mut self) {
        while self.para_chars > PARA_CACHE_CHARS && self.para.len() > 1 {
            let k = match self.para_order.pop_front() {
                Some(k) => k,
                None => break,
            };
            if self.para.remove(&k).is_some() {
                self.para_chars = self.para_chars.saturating_sub(k.chars().count() + 96);
            }
        }
    }

    /// 一次排版：返回 Metrics（含所有列 / 光标 / 选区需要的几何）
    pub fn layout(&mut self, text: &str, col_h: f32, indent: f32, justify: bool, horizontal: bool) -> Metrics {
        let mut m = Metrics::new(self, text, col_h, indent, justify, horizontal);
        while m.build_chunk(self, 1e9) {}
        m
    }
}