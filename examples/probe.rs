//! 命令行探针：量排版指标，可选渲染一张 PNG。
//!
//! ```sh
//! cargo run --example probe -- \
//!     --font MQG8200.ttf --cjk C:/Windows/Fonts/simhei.ttf --px 24 \
//!     --col 600 --indent 48 --text "ᠮᠣᠩᠭᠣᠯ ᠪᠢᠴᠢᠭ᠌" --png out.png
//! ```
//!
//! 不加 `--horizontal` 是竖排；加了是横排。

use std::env;
use std::fs::File;
use std::io::BufWriter;

use mongol_layout::render::{draw_page, u32_to_rgba, Canvas};
use mongol_layout::Engine;

struct Args {
    font: String,
    cjk: Option<String>,
    px: f32,
    col: f32,
    indent: f32,
    justify: bool,
    horizontal: bool,
    text: String,
    png: Option<String>,
    width: u32,
    height: u32,
}

fn parse() -> Result<Args, String> {
    let mut a = Args {
        font: String::new(),
        cjk: None,
        px: 24.0,
        col: 600.0,
        indent: 0.0,
        justify: false,
        horizontal: false,
        text: String::new(),
        png: None,
        width: 800,
        height: 700,
    };
    let mut it = env::args().skip(1);
    while let Some(k) = it.next() {
        let mut val = || it.next().ok_or_else(|| format!("{k} 缺少参数值"));
        match k.as_str() {
            "--font" => a.font = val()?,
            "--cjk" => a.cjk = Some(val()?),
            "--px" => a.px = val()?.parse().map_err(|_| "--px 不是数字")?,
            "--col" => a.col = val()?.parse().map_err(|_| "--col 不是数字")?,
            "--indent" => a.indent = val()?.parse().map_err(|_| "--indent 不是数字")?,
            "--text" => a.text = val()?,
            "--png" => a.png = Some(val()?),
            "--width" => a.width = val()?.parse().map_err(|_| "--width 不是数字")?,
            "--height" => a.height = val()?.parse().map_err(|_| "--height 不是数字")?,
            "--justify" => a.justify = true,
            "--horizontal" => a.horizontal = true,
            "-h" | "--help" => {
                println!("用法见文件头注释");
                std::process::exit(0);
            }
            other => return Err(format!("未知参数 {other}")),
        }
    }
    if a.font.is_empty() {
        return Err("--font 必填".into());
    }
    if a.text.is_empty() {
        return Err("--text 必填".into());
    }
    Ok(a)
}

fn main() {
    let a = match parse() {
        Ok(v) => v,
        Err(e) => {
            eprintln!("参数错误: {e}");
            std::process::exit(2);
        }
    };

    let mut eng = match Engine::new(&a.font, a.cjk.as_deref(), a.px) {
        Ok(e) => e,
        Err(e) => {
            eprintln!("加载字体失败: {e}");
            std::process::exit(1);
        }
    };

    let m = eng.layout(&a.text, a.col, a.indent, a.justify, a.horizontal);
    println!(
        "direction={} chars={} columns={} pitch={:.2} content_width={:.2} ink_len={:.2} ink_x0={:.2} overflow={}",
        if a.horizontal { "horizontal" } else { "vertical" },
        a.text.chars().count(),
        m.columns.len(),
        m.pitch,
        m.content_width(),
        m.ink_len,
        m.ink_x0,
        m.overflow
    );
    for (i, c) in m.columns.iter().enumerate() {
        let head: String = c.text.chars().take(16).collect();
        println!(
            "  col[{i}] start={} chars={} para_first={} {head}",
            c.start,
            c.text.chars().count(),
            c.is_para_first
        );
    }
    let (x, y, w, h) = m.caret_rect(a.text.chars().count());
    println!("caret_end=({x:.1},{y:.1}) {w:.1}x{h:.1}");

    if let Some(path) = a.png {
        let n = (a.width as usize) * (a.height as usize);
        let mut buf = vec![0u32; n];
        {
            let mut cv = Canvas::new(&mut buf, a.width as i32, a.height as i32);
            draw_page(&mut cv, &mut eng, &m, 24.0, 24.0, 0.0, None, true);
        }
        let mut rgba = vec![0u8; n * 4];
        u32_to_rgba(&buf, &mut rgba);

        match File::create(&path) {
            Ok(f) => {
                let mut enc = png::Encoder::new(BufWriter::new(f), a.width, a.height);
                enc.set_color(png::ColorType::Rgba);
                enc.set_depth(png::BitDepth::Eight);
                match enc.write_header().and_then(|mut wr| wr.write_image_data(&rgba)) {
                    Ok(()) => println!("png -> {path}"),
                    Err(e) => eprintln!("写 PNG 失败: {e}"),
                }
            }
            Err(e) => eprintln!("建文件失败 {path}: {e}"),
        }
    }
}
