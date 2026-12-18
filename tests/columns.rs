//! 列序断言：竖排的列是**自左向右**推进的。
//!
//! 这是蒙古文竖排与中日竖排最关键的一处差别（GB/T 26233：字序自上而下、行序从左到右；
//! CSS 里对应 `vertical-lr`，中日文是 `vertical-rl`）。方向和排版几何绑在一起，
//! 光在文档里写没用，所以在这里写成可执行的断言：只要有人把列推进方向写反，
//! 第 0 列就不再贴着左缘，这个测试立刻红。
//!
//! 这个测试要加载真实字体，而仓库不带字体（`cargo test` 在 CI 上只跑不依赖字体的
//! `tests/logic.rs`），所以默认 `#[ignore]`，本地显式跑：
//!
//! ```text
//! set MONGOL_FONT=E:\path\MQG8200.ttf
//! set MONGOL_CJK=C:\Windows\Fonts\simhei.ttf
//! cargo test --test columns -- --ignored --nocapture
//! ```

use mongol_layout::Engine;

fn engine() -> Engine {
    let font = std::env::var("MONGOL_FONT")
        .expect("请设 MONGOL_FONT 指向蒙古文字体（例如 MQG8200.ttf）");
    let cjk = std::env::var("MONGOL_CJK").ok();
    Engine::new(&font, cjk.as_deref(), 24.0).expect("加载字体失败")
}

#[test]
#[ignore = "需要真实蒙古文字体（仓库不带字体），用 --ignored 显式运行"]
fn columns_advance_left_to_right() {
    let mut eng = engine();

    // 12 个词，col_h 取 120px，保证排成多列
    let text = "ᠮᠣᠩᠭᠣᠯ ".repeat(12);
    let m = eng.layout(&text, 120.0, 0.0, false, false);

    assert!(
        m.columns.len() >= 3,
        "样本没排成多列（列数={}），请调小 col_h 或加长文本",
        m.columns.len()
    );

    // 每列首字符的光标 x（竖排里 x 是列推进方向）
    let xs: Vec<f32> = m.col_starts.iter().map(|&p| m.caret_rect(p).0).collect();

    // ① 列号越大，x 越大 —— 自左向右
    for (i, w) in xs.windows(2).enumerate() {
        assert!(
            w[1] > w[0],
            "第 {} 列与第 {} 列的 x 不是递增（自左向右被破坏）：x = {:?}",
            i,
            i + 1,
            xs
        );
    }

    // ② 第 0 列贴着左缘
    assert!(
        (xs[0] - m.ink_x0).abs() < 0.5,
        "第 0 列 x={} 应等于 ink_x0={}",
        xs[0],
        m.ink_x0
    );

    // ③ 最后一列在 (列数-1)*pitch 处
    let expect_last = (m.columns.len() - 1) as f32 * m.pitch + m.ink_x0;
    assert!(
        (xs[xs.len() - 1] - expect_last).abs() < 0.5,
        "最后一列 x={} 应等于 (列数-1)*pitch+ink_x0={}",
        xs[xs.len() - 1],
        expect_last
    );

    println!("列数={} pitch={:.2} 各列 x={:?}", m.columns.len(), m.pitch, xs);
}

#[test]
#[ignore = "需要真实蒙古文字体（仓库不带字体），用 --ignored 显式运行"]
fn rows_advance_top_to_bottom() {
    let mut eng = engine();

    let text = "ᠮᠣᠩᠭᠣᠯ ".repeat(12);
    let m = eng.layout(&text, 120.0, 0.0, false, true);

    assert!(m.columns.len() >= 3, "横排样本没排成多行（行数={}）", m.columns.len());

    // 横排里 y 是行推进方向，行号越大越靠下
    let ys: Vec<f32> = m.col_starts.iter().map(|&p| m.caret_rect(p).1).collect();
    for (i, w) in ys.windows(2).enumerate() {
        assert!(
            w[1] > w[0],
            "第 {} 行与第 {} 行的 y 不是递增（自上而下被破坏）：y = {:?}",
            i,
            i + 1,
            ys
        );
    }
}
