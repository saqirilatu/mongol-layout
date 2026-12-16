//! 纯逻辑测试：不需要字体、不需要渲染。
//!
//! 注意：避头尾规则是进程级全局状态，所有会改规则的断言都放在
//! `break_rules_roundtrip` 一个测试里，避免和其他测试并发互相踩。

use mongol_layout::ctype::{
    char_type, current_rules, default_rules, is_break, reset_break_rules, set_break_rules, Ctype,
};
use mongol_layout::segment::{bisect_left, bisect_right_from, segment, split_long_run};

#[test]
fn classifies_scripts() {
    assert_eq!(char_type('ᠮ'), Ctype::Mongol);
    assert_eq!(char_type('\u{180E}'), Ctype::Mongol); // MVS 不是空格
    assert_eq!(char_type('᠍'), Ctype::Mongol); // FVS3
    assert_eq!(char_type('中'), Ctype::Cjk);
    assert_eq!(char_type('A'), Ctype::Latin);
    assert_eq!(char_type('7'), Ctype::Latin); // 数字跟字母一起走正体
    assert_eq!(char_type('，'), Ctype::Other); // 中文标点靠避头尾规则管
    assert_eq!(char_type('①'), Ctype::Rotated); // 圈号不旋转
    assert_eq!(char_type(' '), Ctype::Space);
    assert!(is_break('\u{3000}'));
    assert!(!is_break('\u{180E}'));
}

#[test]
fn segments_by_char_type() {
    let runs = segment("ᠮᠣᠩᠭᠣᠯ ABC 中文");
    let types: Vec<Ctype> = runs.iter().map(|r| r.0).collect();
    assert_eq!(
        types,
        vec![Ctype::Mongol, Ctype::Space, Ctype::Latin, Ctype::Space, Ctype::Cjk]
    );
    assert_eq!(runs[0].1, "ᠮᠣᠩᠭᠣᠯ");
    assert_eq!(runs.iter().map(|r| r.1.len()).sum::<usize>(), "ᠮᠣᠩᠭᠣᠯ ABC 中文".len());
}

#[test]
fn long_cjk_run_is_chunked() {
    let text = "中".repeat(700);
    let parts = split_long_run(&text, Ctype::Cjk, 512);
    assert_eq!(parts.len(), 2);
    assert_eq!(parts[0].chars().count(), 512);
    assert_eq!(parts[1].chars().count(), 188);
}

#[test]
fn does_not_split_short_run() {
    let parts = split_long_run("ᠮᠣᠩᠭᠣᠯ", Ctype::Mongol, 512);
    assert_eq!(parts, vec!["ᠮᠣᠩᠭᠣᠯ".to_string()]);
}

#[test]
fn bisect_helpers() {
    let a = [0.0f32, 10.0, 20.0, 30.0];
    assert_eq!(bisect_left(&a, -1.0), 0);
    assert_eq!(bisect_left(&a, 10.0), 1);
    assert_eq!(bisect_left(&a, 15.0), 2);
    assert_eq!(bisect_left(&a, 99.0), 4);
    assert_eq!(bisect_right_from(&a, 10.0, 1), 2);
    assert_eq!(bisect_right_from(&a, 10.0, 2), 2);
    assert_eq!(bisect_right_from(&a, 99.0, 0), 4);
}

#[test]
fn break_rules_roundtrip() {
    // 默认表：右括号不能起列，左括号不能收列
    assert!(mongol_layout::ctype::is_no_line_start('，'));
    assert!(mongol_layout::ctype::is_no_line_end('（'));

    let (no_start, no_end) = default_rules();
    assert!(no_start.contains('。'));
    assert!(no_end.contains('《'));

    // 整表替换
    let (a, b) = set_break_rules("。", "");
    assert_eq!((a, b), (1, 0));
    assert!(mongol_layout::ctype::is_no_line_start('。'));
    assert!(!mongol_layout::ctype::is_no_line_start('，'));
    assert!(!mongol_layout::ctype::is_no_line_end('（'));

    let (cur_a, cur_b) = current_rules();
    assert_eq!(cur_a, "。");
    assert_eq!(cur_b, "");

    // 恢复默认
    reset_break_rules();
    assert_eq!(current_rules(), default_rules());
    assert!(mongol_layout::ctype::is_no_line_start('，'));
}
