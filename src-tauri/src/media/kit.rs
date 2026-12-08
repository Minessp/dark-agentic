//! Channel visual kit (banner, avatar) and video thumbnails, drawn locally.
use ab_glyph::{FontVec, PxScale};
use image::{imageops::FilterType, DynamicImage, Rgba, RgbaImage};
use imageproc::drawing::{draw_text_mut, text_size};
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

/// Diagonal gradient with a soft vignette.
fn gradient(w: u32, h: u32, a: Rgba<u8>, b: Rgba<u8>) -> RgbaImage {
    RgbaImage::from_fn(w, h, |x, y| {
        let t = (x as f32 / w as f32 * 0.6 + y as f32 / h as f32 * 0.4).clamp(0.0, 1.0);
        let (dx, dy) = (x as f32 / w as f32 - 0.5, y as f32 / h as f32 - 0.5);
        let vignette = 1.0 - (dx * dx + dy * dy).sqrt() * 0.9;
        let c = mix(a, b, t);
        Rgba([(c[0] as f32 * vignette) as u8, (c[1] as f32 * vignette) as u8, (c[2] as f32 * vignette) as u8, 255])
    })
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
pub fn banner(name: &str, tagline: &str, a: &str, b: &str, out: &Path) -> Result<(), String> {
    let f = display_font()?;
    let mut img = gradient(2560, 1440, hex(a), hex(b));
    let title = fit(&f, name, 1400, 210.0);
    centered(&mut img, &f, name, 1280, 680, title, Rgba([255, 255, 255, 255]), 0);
    if !tagline.is_empty() {
        let sub = font("segoeuib.ttf").unwrap_or(f);
        let s = fit(&sub, tagline, 1300, 64.0);
        centered(&mut img, &sub, tagline, 1280, 820, s, Rgba([235, 235, 235, 255]), 0);
    }
    img.save(out).map_err(|e| e.to_string())
}

/// 800x800 avatar with the channel initials.
pub fn avatar(name: &str, a: &str, b: &str, out: &Path) -> Result<(), String> {
    let f = display_font()?;
    let mut img = gradient(800, 800, hex(b), hex(a));
    let initials: String = name.split_whitespace().filter_map(|w| w.chars().next()).take(2).collect::<String>().to_uppercase();
    let s = fit(&f, &initials, 560, 420.0);
    centered(&mut img, &f, &initials, 400, 380, s, Rgba([255, 255, 255, 255]), 0);
    img.save(out).map_err(|e| e.to_string())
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
    let mut img = base.to_rgba8();
    for (x, _, p) in img.enumerate_pixels_mut() {
        let k = 0.35 + 0.65 * (x as f32 / 1280.0).powf(0.8); // darker on the left, where the text sits
        for c in 0..3 {
            p[c] = (p[c] as f32 * k) as u8;
        }
    }
    let text = text.to_uppercase();
    let mut scale = PxScale::from(150.0);
    let mut lines = wrap(&f, &text, scale, 760);
    while lines.len() > 3 && scale.x > 50.0 {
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
    let rgb = DynamicImage::ImageRgba8(img).to_rgb8();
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
        banner("Mistérios Ocultos", "Casos que ninguém explicou", "#1b1030", "#e8743b", &dir.join("b.png")).unwrap();
        avatar("Mistérios Ocultos", "#1b1030", "#e8743b", &dir.join("a.png")).unwrap();
        assert_eq!(image::image_dimensions(dir.join("b.png")).unwrap(), (2560, 1440));
        assert_eq!(image::image_dimensions(dir.join("a.png")).unwrap(), (800, 800));
        thumbnail(&dir.join("b.png"), "O caso que ninguém resolveu", "#FFD60A", &dir.join("t.jpg")).unwrap();
        assert_eq!(image::image_dimensions(dir.join("t.jpg")).unwrap(), (1280, 720));
    }
}
