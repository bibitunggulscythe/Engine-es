use crate::arc::{cstr, u32le, Arc, R};
use std::collections::HashMap;

pub type Row = Vec<String>; // kolom teks saja; kolom angka jadi string angka

pub fn mdb(b: &[u8]) -> R<HashMap<String, Vec<Row>>> {
    if !b.starts_with(b"mdb\0") { return Err("bukan mdb".into()); }
    let (mut p, mut out) = (4, HashMap::new());
    while p < b.len() && u32le(b, p)? != 0 {
        let h = p + 4; p = h + u32le(b, p)? as usize;
        let dn = u32le(b, p)? as usize; let data = p + 4; p = data + dn;
        let tn = u32le(b, p)? as usize; let text = p + 4; p = text + tn;
        let s = |o: u32| b.get(text + o as usize..).map(cstr).unwrap_or_default();
        let mut cols = Vec::new();
        for i in 0..u32le(b, h + 4)? as usize {
            let v = u32le(b, h + 8 + 8 * i)?;
            cols.push((v & 0xffff, (v >> 16) as usize));
        }
        let width: usize = cols.iter().map(|c| c.1).sum();
        let mut rows = Vec::new();
        for r in 0..dn.checked_div(width).unwrap_or(0) {
            let mut o = data + r * width;
            let mut row = Row::new();
            for &(ty, size) in &cols {
                let raw = b.get(o..o + size).ok_or("mdb terpotong")?;
                let v = raw.iter().rev().fold(0u32, |a, &c| (a << 8) | c as u32);
                row.push(if ty == 4 { s(v) } else { v.to_string() });
                o += size;
            }
            rows.push(row);
        }
        out.insert(s(u32le(b, h)?), rows);
    }
    Ok(out)
}

pub struct Canvas { pub w: i32, pub h: i32, pub px: Vec<u8> }

impl Canvas {
    // gelapkan baris mulai `top` (pengganti bingkai teks)
    pub fn shade(&mut self, top: i32, alpha: u32) {
        let from = (top.clamp(0, self.h) * self.w * 4) as usize;
        for p in self.px[from..].chunks_mut(4) {
            for c in &mut p[..3] { *c = (*c as u32 * (255 - alpha) / 255) as u8; }
        }
    }

    // Gambar img pada kiri-atas (x,y) dengan skala (kx,ky), sampling bilinear.
    // mode LSF: 3 = multiply, 10 = add, lainnya alpha biasa
    pub fn blend(&mut self, x: f32, y: f32, kx: f32, ky: f32, img: &[u8], w: i32, h: i32, mode: u8, opacity: u8) {
        if kx <= 0.0 || ky <= 0.0 || w <= 0 || h <= 0 { return; }
        let (x0, x1) = ((x.round() as i32).max(0), ((x + w as f32 * kx).round() as i32).min(self.w));
        let (y0, y1) = ((y.round() as i32).max(0), ((y + h as f32 * ky).round() as i32).min(self.h));
        for dy in y0..y1 {
            let v = ((dy as f32 + 0.5 - y) / ky - 0.5).clamp(0.0, (h - 1) as f32);
            let (v0, fv) = (v as i32, v.fract());
            for dx in x0..x1 {
                let u = ((dx as f32 + 0.5 - x) / kx - 0.5).clamp(0.0, (w - 1) as f32);
                let (u0, fu) = (u as i32, u.fract());
                // rata-rata 4 piksel, warna dibobot alpha agar tepi tidak menghitam
                let mut sum = [0f32; 4];
                for (px, py, k) in [(u0, v0, (1.0 - fu) * (1.0 - fv)), (u0 + 1, v0, fu * (1.0 - fv)),
                                    (u0, v0 + 1, (1.0 - fu) * fv), (u0 + 1, v0 + 1, fu * fv)] {
                    let p = &img[((py.min(h - 1) * w + px.min(w - 1)) * 4) as usize..][..4];
                    let ak = p[3] as f32 * k;
                    for c in 0..3 { sum[c] += p[c] as f32 * ak; }
                    sum[3] += ak;
                }
                if sum[3] <= 0.0 { continue; }
                let a = sum[3].round().min(255.0) as u32 * opacity as u32 / 255;
                let d = &mut self.px[((dy * self.w + dx) * 4) as usize..][..4];
                for c in 0..3 {
                    let (s, dc) = ((sum[c] / sum[3]).round() as u32, d[c] as u32);
                    let mixed = match mode { 3 => s * dc / 255, 10 => (s + dc).min(255), _ => s };
                    d[c] = ((mixed * a + dc * (255 - a)) / 255) as u8;
                }
            }
        }
    }
}

pub fn decode(data: &[u8]) -> R<(i32, i32, Vec<u8>)> {
    let mut dec = png::Decoder::new(data);
    dec.set_transformations(png::Transformations::normalize_to_color8());
    let mut r = dec.read_info().map_err(|e| e.to_string())?;
    let mut buf = vec![0; r.output_buffer_size()];
    let info = r.next_frame(&mut buf).map_err(|e| e.to_string())?;
    let n = info.color_type.samples();
    let mut rgba = Vec::new();
    for p in buf[..info.buffer_size()].chunks(n) {
        let v = match n { 1 => [p[0], p[0], p[0], 255], 2 => [p[0], p[0], p[0], p[1]],
                          3 => [p[0], p[1], p[2], 255], _ => [p[0], p[1], p[2], p[3]] };
        rgba.extend_from_slice(&v);
    }
    Ok((info.width as i32, info.height as i32, rgba))
}

pub fn states(text: &str, st: &mut [u8; 256]) {
    for part in text.split_whitespace() {
        if let Some((i, v)) = part.strip_prefix('p').and_then(|p| p.split_once(':')) {
            if let (Ok(i), Ok(v)) = (i.parse::<u8>(), v.parse::<u8>()) { st[i as usize] = v; }
        }
    }
}

/// Gambar satu .lsf dengan titik jangkar (bx,by) diletakkan di (x,y).
/// Filter warna engine asli (FILTER: mode + warna ARGB).
#[derive(Clone, Copy, Default)]
pub struct Filter { pub mode: i32, pub color: u32 }

impl Filter {
    pub fn supported(&self) -> bool { matches!(self.mode, 0..=5 | 7) }
    fn apply(&self, img: &mut [u8]) {
        let strength = self.color >> 24;
        if self.mode == 0 || strength == 0 || !self.supported() { return; }
        let tint = [(self.color >> 16) & 255, (self.color >> 8) & 255, self.color & 255];
        for p in img.chunks_mut(4) {
            // bobot persis dari monotone() di haison2.exe (0x44d2c0)
            let luma = (p[0] as u32 * 0x4c8b + p[1] as u32 * 0x9646 + p[2] as u32 * 0x1d2f) >> 16;
            for c in 0..3 {
                let (d, t) = (p[c] as u32, tint[c]);
                let v = match self.mode {
                    1 => luma * t / 255,
                    2 => t,
                    3 => (d + t).min(255),
                    4 => d.saturating_sub(t),
                    5 => d * t / 255,
                    _ => 255 - (255 - d) * (255 - t) / 255,
                };
                p[c] = ((v * strength + d * (255 - strength)) / 255) as u8;
            }
        }
    }
}

// Tempel satu bagian ke kanvas gabungan (RGBA), seperti P_BLEND di misc/anime.c:
// multiply/add hanya mengubah piksel yang sudah terisi, alpha kanvas tetap.
fn part(cv: &mut Canvas, x: i32, y: i32, img: &[u8], w: i32, h: i32, mode: u8) {
    for sy in 0.max(-y)..h.min(cv.h - y) {
        for sx in 0.max(-x)..w.min(cv.w - x) {
            let s = &img[((sy * w + sx) * 4) as usize..][..4];
            let sa = s[3] as u32;
            if sa == 0 { continue; }
            let d = &mut cv.px[(((y + sy) * cv.w + x + sx) * 4) as usize..][..4];
            let da = d[3] as u32;
            if mode == 3 || mode == 10 {
                for c in 0..3 {
                    let (s, dc) = (s[c] as u32, d[c] as u32);
                    let mixed = if mode == 3 { s * dc / 255 } else { (s + dc).min(255) };
                    d[c] = ((mixed * sa + dc * (255 - sa)) / 255) as u8;
                }
            } else {
                let under = da * (255 - sa) / 255;
                let a = sa + under;
                for c in 0..3 { d[c] = ((s[c] as u32 * sa + d[c] as u32 * under) / a) as u8; }
                d[3] = a as u8;
            }
        }
    }
}

/// Seperti engine asli: semua bagian digabung dulu jadi satu gambar seukuran LSF,
/// baru difilter, diskalakan, dan ditaruh dengan jangkar (bx,by) di (x,y).
pub fn draw_lsf(cv: &mut Canvas, a: &mut Arc, stem: &str, st: &[u8; 256], x: i32, y: i32, scale: (f32, f32), opacity: u8, filter: Filter) -> R<()> {
    let name = a.find(&format!("{stem}.lsf")).ok_or(format!("{stem}.lsf tidak ada"))?;
    let b = a.read(&name)?;
    let count = u16::from_le_bytes(b.get(10..12).ok_or("lsf pendek")?.try_into().unwrap()) as usize;
    if b.len() < 28 + count * 164 { return Err(format!("format lsf tidak cocok: {name}")); }
    let (w, h) = (u32le(&b, 12)? as i32, u32le(&b, 16)? as i32);
    let (bx, by) = (u32le(&b, 20)? as i32, u32le(&b, 24)? as i32);
    if !(1..=8192).contains(&w) || !(1..=8192).contains(&h) { return Err(format!("ukuran lsf tidak wajar: {name}")); }
    eprintln!("    {name}: {w}x{h} jangkar ({bx},{by})");
    let mut full = Canvas { w, h, px: vec![0; (w * h * 4) as usize] };
    let dir = name.rsplit_once('/').map_or(String::new(), |d| format!("{}/", d.0));
    for l in b[28..28 + count * 164].chunks(164) {
        let file = cstr(&l[..64]);
        let (index, state) = (l[152], l[153]);
        if file.is_empty() || !((index == 0 && state == 0) || state == st[index as usize]) { continue; }
        let (iw, ih, img) = decode(&a.read(&format!("{dir}{file}.png"))?)?;
        let (lx, ly) = (u32le(l, 128)? as i32, u32le(l, 132)? as i32);
        eprintln!("      {file} p{index}:{state} mode {} di ({lx},{ly}) {iw}x{ih}", l[154]);
        part(&mut full, lx, ly, &img, iw, ih, l[154]);
    }
    filter.apply(&mut full.px);
    let (ox, oy) = (x as f32 - bx as f32 * scale.0, y as f32 - by as f32 * scale.1);
    cv.blend(ox, oy, scale.0, scale.1, &full.px, w, h, 0, opacity);
    Ok(())
}

pub fn save(cv: &Canvas, path: &str) -> R<()> {
    let f = std::fs::File::create(path).map_err(|e| format!("{path}: {e}"))?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(f), cv.w as u32, cv.h as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header().and_then(|mut w| w.write_image_data(&cv.px)).map_err(|e| e.to_string())
}
