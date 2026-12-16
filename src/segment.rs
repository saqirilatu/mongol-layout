use crate::ctype::{char_type, Ctype};

pub fn segment(text: &str) -> Vec<(Ctype, String)> {
    let mut runs: Vec<(Ctype, String)> = Vec::new();
    let mut it = text.chars();
    let first = match it.next() {
        Some(c) => c,
        None => return runs,
    };
    let mut cur_type = char_type(first);
    let mut cur = String::new();
    cur.push(first);
    for ch in it {
        let t = char_type(ch);
        if t == cur_type {
            cur.push(ch);
        } else {
            runs.push((cur_type, std::mem::take(&mut cur)));
            cur_type = t;
            cur.push(ch);
        }
    }
    runs.push((cur_type, cur));
    runs
}

pub fn split_long_run(seg: &str, ctype: Ctype, limit: usize) -> Vec<String> {
    let chars: Vec<char> = seg.chars().collect();
    if chars.len() <= limit {
        return vec![seg.to_string()];
    }
    let n = chars.len();
    // CJK 没有空格，原来整段不切块，会形成一个 O(n) 的巨型 BlockLayout
    // 且永远淘汰不掉（淘汰循环一次只删一个键）。这里按 limit 硬切。
    if ctype == Ctype::Cjk || ctype == Ctype::Rotated {
        return chars.chunks(limit).map(|c| c.iter().collect()).collect();
    }
    let mut out = Vec::new();
    let mut start = 0usize;
    while start < n {
        let mut end = (start + limit).min(n);
        if end < n {
            if let Some(pos) = chars[start + 1..end].iter().rposition(|c| *c == ' ') {
                let s = start + 1 + pos;
                if s > start + 32 {
                    end = s + 1;
                }
            }
        }
        out.push(chars[start..end].iter().collect());
        start = end;
    }
    out
}

/// 第一个 `a[i] >= x` 的下标。用标准库的二分，O(log n)；
/// 旧实现是线性扫描，名字叫 bisect 但实际 O(n)。
pub fn bisect_left(a: &[f32], x: f32) -> usize {
    if x.is_nan() { return 0; }
    a.partition_point(|v| *v < x)
}

/// 从 `lo` 开始找第一个 `a[i] > x` 的下标（`lo` 之前的元素不参与比较）。
pub fn bisect_right_from(a: &[f32], x: f32, lo: usize) -> usize {
    if lo >= a.len() { return a.len(); }
    if x.is_nan() { return lo; }
    lo + a[lo..].partition_point(|v| *v <= x)
}