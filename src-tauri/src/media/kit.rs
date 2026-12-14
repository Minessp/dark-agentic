//! Channel visual kit (banner, avatar) and video thumbnails, drawn locally.
use ab_glyph::{FontVec, PxScale};
use image::{imageops, imageops::FilterType, DynamicImage, Rgba, RgbaImage};
use imageproc::drawing::{draw_filled_circle_mut, draw_filled_rect_mut, draw_hollow_circle_mut, draw_line_segment_mut, draw_text_mut, text_size, Blend};
use imageproc::rect::Rect;
use std::path::Path;

fn font(file: &str) -> Result<FontVec, String> {
    let bytes = std::fs::read(format!("C:\\Windows\\Fonts\\{file}")).map_err(|e| format!("fonte {file}: {e}"))?;
    FontVec::try_from_vec(bytes).map_err(|e| e.to_string())
}

/// Heaviest available display font.
fn display_font() -> Result<FontVec, String> {
    font("seguibl.ttf").or_else(|_| font("ariblk.ttf")).or_else(|_| font("arialbd.ttf"))
}

pub fn hex(s: &str) -> Rgba<u8> {
    let s = s.trim_start_matches('#');
    let p = |i: usize| s.get(i..i + 2).and_then(|h| u8::from_str_radix(h, 16).ok()).unwrap_or(40);
    Rgba([p(0), p(2), p(4), 255])
}

fn mix(a: Rgba<u8>, b: Rgba<u8>, t: f32) -> Rgba<u8> {
    let l = |i: usize| (a[i] as f32 + (b[i] as f32 - a[i] as f32) * t) as u8;
    Rgba([l(0), l(1), l(2), 255])
}

fn lum(c: Rgba<u8>) -> f32 {
    (0.2126 * c[0] as f32 + 0.7152 * c[1] as f32 + 0.0722 * c[2] as f32) / 255.0
}

/// Keeps the palette usable whatever the AI returned: dark base, luminous accent.
fn palette(a: &str, b: &str) -> (Rgba<u8>, Rgba<u8>) {
    let (mut dark, mut accent) = (hex(a), hex(b));
    if lum(dark) > 0.18 {
        dark = mix(dark, Rgba([0, 0, 0, 255]), 0.75);
    }
    if lum(accent) < 0.4 {
        accent = mix(accent, Rgba([255, 255, 255, 255]), 0.5);
    }
    (dark, accent)
}

fn line(l: &mut Blend<RgbaImage>, a: (f32, f32), b: (f32, f32), c: Rgba<u8>) {
    for (dx, dy) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)] {
        draw_line_segment_mut(l, (a.0 + dx, a.1 + dy), (b.0 + dx, b.1 + dy), c);
    }
}

/// Faint geometric texture chosen by the channel's mood.
fn pattern(img: &mut RgbaImage, motif: &str, accent: Rgba<u8>, focus: (f32, f32)) {
    let (w, h) = img.dimensions();
    let (wf, hf) = (w as f32, h as f32);
    let unit = wf.min(hf);
    let ink = Rgba([255, 255, 255, 20]);
    let tint = Rgba([accent[0], accent[1], accent[2], 48]);
    let mut l = Blend(RgbaImage::from_pixel(w, h, Rgba([0, 0, 0, 0])));
    let (fx, fy) = (focus.0 * wf, focus.1 * hf);
    match motif {
        "grid" => {
            let step = unit / 18.0;
            let mut x = 0.0;
            while x < wf {
                line(&mut l, (x, 0.0), (x, hf), ink);
                x += step;
            }
            let mut y = 0.0;
            while y < hf {
                line(&mut l, (0.0, y), (wf, y), ink);
                y += step;
            }
        }
        "diagonal" => {
            let step = unit / 16.0;
            let mut k = -hf;
            while k < wf {
                line(&mut l, (k, hf), (k + hf, 0.0), ink);
                k += step;
            }
        }
        "dots" => {
            let step = unit / 22.0;
            let r = (unit / 380.0).max(2.0) as i32;
            let mut y = step / 2.0;
            while y < hf {
                let mut x = step / 2.0;
                while x < wf {
                    draw_filled_circle_mut(&mut l, (x as i32, y as i32), r, ink);
                    x += step;
                }
                y += step;
            }
        }
        "rays" => {
            for i in 0..48 {
                let a = i as f32 * std::f32::consts::PI / 24.0;
                line(&mut l, (fx, fy), (fx + a.cos() * unit * 2.5, fy + a.sin() * unit * 2.5), tint);
            }
        }
        _ => {
            let mut r = unit / 10.0;
            while r < unit * 1.8 {
                for t in 0..3 {
                    draw_hollow_circle_mut(&mut l, (fx as i32, fy as i32), r as i32 + t, tint);
                }
                r += unit / 10.0;
            }
        }
    }
    imageops::overlay(img, &l.0, 0, 0);
}

/// Dark base lit by an accent glow around `focus`, textured by `motif`, with a vignette.
fn backdrop(w: u32, h: u32, dark: Rgba<u8>, accent: Rgba<u8>, motif: &str, focus: (f32, f32)) -> RgbaImage {
    let top = mix(dark, accent, 0.12);
    let aspect = w as f32 / h as f32;
    let mut img = RgbaImage::from_fn(w, h, |x, y| {
        let (fx, fy) = (x as f32 / w as f32, y as f32 / h as f32);
        let base = mix(dark, top, fy);
        let d = (((fx - focus.0) * aspect).powi(2) + (fy - focus.1).powi(2)).sqrt();
        let glow = (1.0 - d / 0.85).clamp(0.0, 1.0).powi(2) * 0.5;
        let c = mix(base, accent, glow);
        let v = 1.0 - ((fx - 0.5).powi(2) + (fy - 0.5).powi(2)).sqrt() * 0.75;
        Rgba([(c[0] as f32 * v) as u8, (c[1] as f32 * v) as u8, (c[2] as f32 * v) as u8, 255])
    });
    pattern(&mut img, motif, accent, focus);
    img
}

/// Centered text with a soft drop shadow.
fn shadowed(img: &mut RgbaImage, f: &FontVec, text: &str, cx: u32, cy: u32, scale: PxScale, fill: Rgba<u8>) {
    let (w, h) = text_size(scale, f, text);
    let (x, y) = (cx as i32 - w as i32 / 2, cy as i32 - h as i32 / 2);
    let mut l = Blend(RgbaImage::from_pixel(img.width(), img.height(), Rgba([0, 0, 0, 0])));
    for (dx, dy, a) in [(10, 14, 40u8), (7, 10, 60), (4, 6, 90)] {
        draw_text_mut(&mut l, Rgba([0, 0, 0, a]), x + dx, y + dy, scale, f, text);
    }
    imageops::overlay(img, &l.0, 0, 0);
    draw_text_mut(img, fill, x, y, scale, f, text);
}

/// Largest scale (<= `max`) at which `text` fits in `width`.
fn fit(f: &FontVec, text: &str, width: u32, max: f32) -> PxScale {
    let mut s = max;
    while s > 12.0 && text_size(PxScale::from(s), f, text).0 > width {
        s *= 0.94;
    }
    PxScale::from(s)
}

fn outlined(img: &mut RgbaImage, f: &FontVec, text: &str, x: i32, y: i32, scale: PxScale, fill: Rgba<u8>, outline: i32) {
    if outline > 0 {
        let black = Rgba([0, 0, 0, 255]);
        for dx in (-outline..=outline).step_by(outline.max(1) as usize / 2 + 1) {
            for dy in (-outline..=outline).step_by(outline.max(1) as usize / 2 + 1) {
                draw_text_mut(img, black, x + dx, y + dy, scale, f, text);
            }
        }
    }
    draw_text_mut(img, fill, x, y, scale, f, text);
}

fn centered(img: &mut RgbaImage, f: &FontVec, text: &str, cx: u32, cy: u32, scale: PxScale, fill: Rgba<u8>, outline: i32) {
    let (w, h) = text_size(scale, f, text);
    outlined(img, f, text, cx as i32 - w as i32 / 2, cy as i32 - h as i32 / 2, scale, fill, outline);
}

/// 2560x1440 banner; text stays inside YouTube's 1546x423 safe area.
pub fn banner(name: &str, tagline: &str, a: &str, b: &str, motif: &str, out: &Path) -> Result<(), String> {
    let f = display_font()?;
    let (dark, accent) = palette(a, b);
    let mut img = backdrop(2560, 1440, dark, accent, motif, (0.5, 0.5));
    let title_text = name.to_uppercase();
    let title = fit(&f, &title_text, 1380, 200.0);
    draw_filled_rect_mut(&mut img, Rect::at(1280 - 70, 585).of_size(140, 10), accent);
    shadowed(&mut img, &f, &title_text, 1280, 700, title, Rgba([255, 255, 255, 255]));
    if !tagline.is_empty() {
        let sub = font("segoeuib.ttf").unwrap_or(font("arialbd.ttf")?);
        let s = fit(&sub, tagline, 1300, 66.0);
        shadowed(&mut img, &sub, tagline, 1280, 830, s, mix(Rgba([255, 255, 255, 255]), accent, 0.35));
    }
    img.save(out).map_err(|e| e.to_string())
}

/// 800x800 avatar: monogram inside an accent ring (drawn at 2x, then downsampled for clean edges).
pub fn avatar(monogram: &str, a: &str, b: &str, motif: &str, out: &Path) -> Result<(), String> {
    let f = display_font()?;
    let (dark, accent) = palette(a, b);
    let mut img = backdrop(1600, 1600, dark, accent, motif, (0.5, 0.5));
    for t in 0..16 {
        draw_hollow_circle_mut(&mut img, (800, 800), 640 - t, accent);
    }
    let mono = monogram.trim().to_uppercase();
    let s = fit(&f, &mono, 760, 700.0);
    shadowed(&mut img, &f, &mono, 800, 780, s, Rgba([255, 255, 255, 255]));
    imageops::resize(&img, 800, 800, FilterType::Lanczos3).save(out).map_err(|e| e.to_string())
}

/// 150x150 transparent video watermark: accent disc with the monogram.
pub fn watermark(monogram: &str, a: &str, b: &str, out: &Path) -> Result<(), String> {
    let f = display_font()?;
    let (dark, accent) = palette(a, b);
    let mut img = RgbaImage::from_pixel(600, 600, Rgba([0, 0, 0, 0]));
    draw_filled_circle_mut(&mut img, (300, 300), 290, accent);
    draw_filled_circle_mut(&mut img, (300, 300), 250, mix(accent, dark, 0.12));
    let mono = monogram.trim().to_uppercase();
    let s = fit(&f, &mono, 300, 260.0);
    centered(&mut img, &f, &mono, 300, 290, s, dark, 0);
    imageops::resize(&img, 150, 150, FilterType::Lanczos3).save(out).map_err(|e| e.to_string())
}

/// Greedy word wrap at `scale` into lines no wider than `width`.
fn wrap(f: &FontVec, text: &str, scale: PxScale, width: u32) -> Vec<String> {
    let mut lines: Vec<String> = vec![];
    for word in text.split_whitespace() {
        match lines.last_mut() {
            Some(l) if text_size(scale, f, &format!("{l} {word}")).0 <= width => {
                l.push(' ');
                l.push_str(word);
            }
            _ => lines.push(word.to_owned()),
        }
    }
    lines
}

/// 1280x720 JPEG: photo, dark gradient on the left, big outlined text.
pub fn thumbnail(photo: &Path, text: &str, accent: &str, out: &Path) -> Result<(), String> {
    let f = display_font()?;
    let base = image::open(photo).map_err(|e| e.to_string())?.resize_to_fill(1280, 720, FilterType::Lanczos3);
    let mut img = base.into_rgba8();
    for (x, _, p) in img.enumerate_pixels_mut() {
        let k = 0.35 + 0.65 * (x as f32 / 1280.0).powf(0.8); // darker on the left, where the text sits
        for c in 0..3 {
            p[c] = (p[c] as f32 * k) as u8;
        }
    }
    let text = text.to_uppercase();
    let mut scale = PxScale::from(150.0);
    let mut lines = wrap(&f, &text, scale, 760);
    while scale.x > 12.0 && (lines.len() > 3 || lines.iter().any(|line| text_size(scale, &f, line).0 > 760)) {
        scale = PxScale::from(scale.x * 0.9);
        lines = wrap(&f, &text, scale, 760);
    }
    let lh = (scale.y * 1.02) as i32;
    let mut y = 360 - lh * lines.len() as i32 / 2;
    for (i, l) in lines.iter().enumerate() {
        let fill = if i == lines.len() - 1 { hex(accent) } else { Rgba([255, 255, 255, 255]) };
        outlined(&mut img, &f, l, 64, y, scale, fill, 7);
        y += lh;
    }
    let rgb = DynamicImage::ImageRgba8(img).into_rgb8();
    let file = std::fs::File::create(out).map_err(|e| e.to_string())?;
    image::codecs::jpeg::JpegEncoder::new_with_quality(std::io::BufWriter::new(file), 90).encode_image(&rgb).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kit_images_have_youtube_sizes() {
        let dir = std::env::temp_dir().join("dark-hub-kit-test");
        std::fs::create_dir_all(&dir).unwrap();
        banner("Vorlune", "Casos que ninguém explicou", "#1b1030", "#e8743b", "rings", &dir.join("b.png")).unwrap();
        avatar("VL", "#1b1030", "#e8743b", "grid", &dir.join("a.png")).unwrap();
        watermark("VL", "#1b1030", "#e8743b", &dir.join("w.png")).unwrap();
        assert_eq!(image::image_dimensions(dir.join("w.png")).unwrap(), (150, 150));
        assert_eq!(image::image_dimensions(dir.join("b.png")).unwrap(), (2560, 1440));
        assert_eq!(image::image_dimensions(dir.join("a.png")).unwrap(), (800, 800));
        thumbnail(&dir.join("b.png"), "O caso que ninguém resolveu", "#FFD60A", &dir.join("t.jpg")).unwrap();
        assert_eq!(image::image_dimensions(dir.join("t.jpg")).unwrap(), (1280, 720));
    }
}
