use std::sync::RwLock;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Ctype {
    Space,
    Mongol,
    Cjk,
    Latin,
    Other,
    Rotated,
}

const BREAK_CHARS: [char; 4] = [' ', '\u{3000}', '\u{00A0}', '\t'];

pub fn is_break(ch: char) -> bool {
    BREAK_CHARS.contains(&ch)
}

// ---------------------------------------------------------------
// 避头尾（断列）规则
// ---------------------------------------------------------------
// 默认表只覆盖中英文常用标点；宿主可以调 `mongol_set_break_chars`
// 在运行时整表替换（面板里编辑、点应用即生效），不需要重新编译 DLL。
// 规则放在进程级 `RwLock`：宿主可能在 A 线程设规则、在 B 线程渲染，
// thread_local 会导致“在面板里改了但没生效”这种极难查的问题。

const DEFAULT_NO_START: &[char] = &[
    '，', '。', '、', '；', '：', '？', '！', '…', '—', '～',
    '）', '】', '》', '」', '』', '〉', '〕', '｝', '〗', '〙', '〛',
    '”', '’',
    ',', '.', ';', ':', '?', '!', ')', ']', '}', '%',
];

const DEFAULT_NO_END: &[char] = &[
    '（', '【', '《', '「', '『', '〈', '〔', '｛', '〖', '〘', '〚',
    '“', '‘',
    '(', '[', '{',
];

/// `None` = 用内置默认表；`Some(v)` = 宿主整表替换过（空 Vec = 该类规则关闭）。
static RULES: RwLock<(Option<Vec<char>>, Option<Vec<char>>)> = RwLock::new((None, None));

fn with_rules<T>(f: impl FnOnce(&[char], &[char]) -> T) -> T {
    let g = RULES.read().unwrap_or_else(|e| e.into_inner());
    let a: &[char] = match &g.0 {
        Some(v) => v.as_slice(),
        None => DEFAULT_NO_START,
    };
    let b: &[char] = match &g.1 {
        Some(v) => v.as_slice(),
        None => DEFAULT_NO_END,
    };
    f(a, b)
}

/// 不能出现在列首的字符（避头）。
pub fn is_no_line_start(c: char) -> bool {
    with_rules(|a, _| a.contains(&c))
}

/// 不能留在列尾的字符（避尾）。
pub fn is_no_line_end(c: char) -> bool {
    with_rules(|_, b| b.contains(&c))
}

/// 该字符之后可以断列（当前实现不主动用标点断列，保留给宿主/未来扩展）。
#[allow(dead_code)]
pub fn is_break_after(c: char) -> bool {
    is_no_line_start(c) && !is_no_line_end(c)
}

/// 运行时整表替换规则。传空串 = 该类规则关闭。
/// 返回 (生效的避头字数, 生效的避尾字数)。
pub fn set_break_rules(no_start: &str, no_end: &str) -> (usize, usize) {
    let a: Vec<char> = no_start.chars().filter(|c| !c.is_whitespace()).collect();
    let b: Vec<char> = no_end.chars().filter(|c| !c.is_whitespace()).collect();
    let n = (a.len(), b.len());
    let mut g = RULES.write().unwrap_or_else(|e| e.into_inner());
    g.0 = Some(a);
    g.1 = Some(b);
    n
}

/// 恢复内置默认表。
pub fn reset_break_rules() {
    let mut g = RULES.write().unwrap_or_else(|e| e.into_inner());
    g.0 = None;
    g.1 = None;
}

/// 取当前生效的规则（`mongol_get_break_chars` 用）。
pub fn current_rules() -> (String, String) {
    with_rules(|a, b| (a.iter().collect(), b.iter().collect()))
}

/// 宿主 “恢复默认” 时用它拿默认值填面板。
pub fn default_rules() -> (String, String) {
    (
        DEFAULT_NO_START.iter().copied().collect(),
        DEFAULT_NO_END.iter().copied().collect(),
    )
}

fn is_rotated_char(ch: char) -> bool {
    let o = ch as u32;
    (0x2460..=0x24FF).contains(&o)
        || (0x2776..=0x2793).contains(&o)
        || (0x3251..=0x32BF).contains(&o)
        || (0x32D0..=0x32FE).contains(&o)
        || (0x1F100..=0x1F1FF).contains(&o)
        || (0x1F300..=0x1F5FF).contains(&o)
        || (0x1F600..=0x1F64F).contains(&o)
        || (0x1F680..=0x1F6FF).contains(&o)
        || (0x1F900..=0x1F9FF).contains(&o)
        || (0x1FA70..=0x1FAFF).contains(&o)
        || (0x2600..=0x27BF).contains(&o)
        || (0x2B00..=0x2BFF).contains(&o)
}

pub fn char_type(ch: char) -> Ctype {
    if is_break(ch) {
        return Ctype::Space;
    }
    // U+180E MONGOLIAN VOWEL SEPARATOR 不能当空格：当成空格会把 run 切断，
    // 前后字母退回独立形态（ᠰᠠᠷ᠎ᠠ᠎ᠶᠢᠨ 的 a 会变成词首形），看起来"控制符不管用"。
    // 它继续走蒙古文分支参与选形（HarfBuzz 视其为默认忽略字符，连写形态正确），
    // 只额外加一点可见间隙——见 fonts::cum_widths 里的 MVG 处理。
    if is_rotated_char(ch) {
        return Ctype::Rotated;
    }
    let o = ch as u32;
    if (0x1800..=0x18AF).contains(&o) || (0xE234..=0xE34F).contains(&o) {
        return Ctype::Mongol;
    }
    if (0x4E00..=0x9FFF).contains(&o) || (0x3400..=0x4DBF).contains(&o) {
        return Ctype::Cjk;
    }
    // ASCII 可打印字符（字母、数字、标点）统一按拉丁处理：走中文字体的正体字形。
    // 只把字母划成 Latin 会让数字/符号落到 Other，用到蒙古文字体里那套斜体拉丁，
    // 表现为“英文正了、数字还是斜的”。
    if (0x0021..=0x007E).contains(&o) || (0x00C0..=0x024F).contains(&o) {
        return Ctype::Latin;
    }
    Ctype::Other
}