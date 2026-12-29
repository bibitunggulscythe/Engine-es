// Kotak teks, mengikuti adv/adv_text.inc dan misc/text.c.
use crate::{arc::{Arc, R}, scene::{self, Canvas}};
use ab_glyph::{Font, FontVec, PxScale, ScaleFont};
use std::path::Path;

const SIZE: f32 = 24.0;
const RUBY: f32 = 12.0;
const LEFT: f32 = 283.0;
const TOP: f32 = 573.0;
const WIDTH: f32 = 816.0; // 24 * 34
const LINE: f32 = SIZE + RUBY;
const WHITE: u32 = 0xffffff;

// dari db_localize (LT_TXT_LBC_HEAD_WEEK, _HEAD, _TAIL)
const WEAK: &str = ".:;?!、。，．：；゛゜‐’”）〕］｝〉》」』】";
const HEAD: &str = ".:;?!、。，．：；゛゜‐’”）〕］｝〉》」』】ぁぃぅぇぉゃゅょっァィゥェォッャュョヮヵヶー？！";
const TAIL: &str = "‘“（〔［｛〈《「『【";

#[derive(Clone, Copy)]
struct Ch { c: char, w: f32, ruby: Option<usize> }

pub struct TextBox { font: FontVec, frame: Option<(i32, i32, Vec<u8>)> }

impl TextBox {
    pub fn open(path: &Path, game: &Path) -> R<TextBox> {
        let data = std::fs::read(path).map_err(|e| format!("font {}: {e}", path.display()))?;
        let font = FontVec::try_from_vec_and_index(data, 0).map_err(|e| format!("font {}: {e}", path.display()))?;
        let frame = Arc::open(&game.join("gfx.bin"))
            .and_then(|mut a| a.read("adv/text_frame01.png"))
            .and_then(|b| scene::decode(&b));
        let frame = frame.map_err(|e| eprintln!("(bingkai teks diganti kotak polos: {e})")).ok();
        Ok(TextBox { font, frame })
    }

    // ukuran dalam engine = tinggi em, sedangkan ab_glyph memakai tinggi ascent-descent
    fn scale(&self, size: f32) -> PxScale {
        PxScale::from(size * self.font.height_unscaled() / self.font.units_per_em().unwrap_or(1000.0))
    }

    fn width(&self, c: char, size: f32) -> f32 {
        if c as u32 > 0xff { return size; } // huruf lebar penuh
        self.font.as_scaled(self.scale(size)).h_advance(self.font.glyph_id(c)).round()
    }

    fn glyph(&self, cv: &mut Canvas, c: char, x: f32, y: f32, size: f32, rgb: u32, alpha: f32) {
        let scale = self.scale(size);
        let ascent = self.font.as_scaled(scale).ascent();
        // baris huruf setinggi `size`, dipusatkan pada ascent-descent font
        let base = y + ascent - (self.font.as_scaled(scale).height() - size) / 2.0;
        let g = self.font.glyph_id(c).with_scale_and_position(scale, ab_glyph::point(x, base));
        let Some(o) = self.font.outline_glyph(g) else { return };
        let b = o.px_bounds();
        o.draw(|px, py, cov| {
            let (px, py) = (b.min.x as i32 + px as i32, b.min.y as i32 + py as i32);
            if px < 0 || py < 0 || px >= cv.w || py >= cv.h { return; }
            let a = (cov * alpha).clamp(0.0, 1.0);
            let d = &mut cv.px[((py * cv.w + px) * 4) as usize..][..3];
            for (i, v) in d.iter_mut().enumerate() {
                let s = ((rgb >> (16 - 8 * i)) & 255) as f32;
                *v = (s * a + *v as f32 * (1.0 - a)).round() as u8;
            }
        });
    }

    // bayangan hitam 50% di (+2,+2), lalu huruf
    fn shadowed(&self, cv: &mut Canvas, c: char, x: f32, y: f32, size: f32, rgb: u32) {
        self.glyph(cv, c, x + 2.0, y + 2.0, size, 0, 0.5);
        self.glyph(cv, c, x, y, size, rgb, 1.0);
    }

    fn parse(&self, text: &str) -> (Vec<Option<Ch>>, Vec<String>) {
        let (mut out, mut rubies, mut ruby) = (Vec::new(), Vec::new(), None);
        let mut rest = text;
        while let Some(c) = rest.chars().next() {
            if c == '<' {
                if let Some(end) = rest.find('>') {
                    let tag = &rest[1..end];
                    if tag == "r" { out.push(None); }
                    else if tag == "/ruby" { ruby = None; }
                    else if let Some(t) = tag.strip_prefix("ruby text=") {
                        ruby = Some(rubies.len());
                        rubies.push(t.trim_matches(|c| c == '\'' || c == '"').to_string());
                    }
                    rest = &rest[end + 1..];
                    continue;
                }
            }
            out.push(Some(Ch { c, w: self.width(c, SIZE), ruby }));
            rest = &rest[c.len_utf8()..];
        }
        (out, rubies)
    }

    /// Pecah jadi baris. Tiap baris = (indentasi, huruf).
    fn layout(chars: &[Option<Ch>]) -> Vec<(f32, Vec<Ch>)> {
        // dialog berkurung: baris lanjutan menjorok selebar kurung; narasi: menjorok 24
        let close = chars.first().copied().flatten().and_then(|f| match f.c { '「' => Some('」'), '（' => Some('）'), _ => None });
        let mut indent = if close.is_some() { SIZE } else { 24.0 };
        let mut lines = Vec::new();
        let mut line: Vec<Ch> = Vec::new();
        let (mut start, mut x) = (if close.is_some() { 0.0 } else { 24.0 }, 0.0);
        x += start;
        let mut closed = false;
        for item in chars {
            let Some(ch) = *item else {
                lines.push((start, std::mem::take(&mut line)));
                start = if closed { 0.0 } else { indent };
                x = start;
                continue;
            };
            let limit = if WEAK.contains(ch.c) { WIDTH } else { WIDTH - ch.w };
            if x + ch.w > limit && !line.is_empty() {
                let mut cut = line.len(); // huruf mulai `cut` pindah ke baris baru
                if ch.c == ' ' {
                } else if (ch.c as u32) <= 0xff {
                    if let Some(i) = line.iter().rposition(|c| c.c == ' ' || c.c as u32 > 0xff) { cut = i + 1; }
                } else {
                    let tail = |i: usize| TAIL.contains(line[i].c);
                    if cut > 1 && tail(cut - 1) { cut -= if cut > 2 && tail(cut - 2) { 2 } else { 1 }; }
                    else if cut > 1 && HEAD.contains(ch.c) { cut -= if cut > 2 && HEAD.contains(line[cut - 1].c) { 2 } else { 1 }; }
                }
                let moved = line.split_off(cut);
                lines.push((start, std::mem::take(&mut line)));
                if closed { indent = 0.0; }
                start = indent;
                x = start + moved.iter().map(|c| c.w).sum::<f32>();
                line = moved;
                if ch.c == ' ' { continue; }
            }
            if Some(ch.c) == close { closed = true; }
            x += ch.w;
            line.push(ch);
        }
        lines.push((start, line));
        lines
    }

    pub fn draw(&self, cv: &mut Canvas, name: Option<(&str, u32)>, text: &str) {
        match &self.frame {
            // sprite 1380x278, pusat (690,228) diletakkan di tengah bawah layar
            Some((w, h, img)) => cv.blend(-50.0, 492.0, 1.0, 1.0, img, *w, *h, 0, 255),
            None => cv.shade(540, 160),
        }
        if let Some((name, color)) = name {
            let mut x = 282.0;
            for c in name.chars() {
                self.shadowed(cv, c, x, 547.0, SIZE, color);
                x += self.width(c, SIZE);
            }
        }
        let (chars, rubies) = self.parse(text);
        for (row, (start, line)) in Self::layout(&chars).iter().enumerate() {
            let y = TOP + row as f32 * LINE + RUBY;
            let mut x = LEFT + start;
            let mut i = 0;
            while i < line.len() {
                let group = line[i].ruby;
                let (from, mut to) = (x, i);
                while to < line.len() && (to == i || (group.is_some() && line[to].ruby == group)) {
                    self.shadowed(cv, line[to].c, x, y, SIZE, WHITE);
                    x += line[to].w;
                    to += 1;
                }
                // ruby dipusatkan di atas kata dasarnya
                if let Some(r) = group {
                    let w: f32 = rubies[r].chars().map(|c| self.width(c, RUBY)).sum();
                    let mut rx = from + (x - from - w) / 2.0;
                    for c in rubies[r].chars() {
                        self.shadowed(cv, c, rx, y - RUBY, RUBY, WHITE);
                        rx += self.width(c, RUBY);
                    }
                }
                i = to;
            }
        }
    }
}
