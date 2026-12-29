// Daftar layer seperti adv/proc_gfx.inc: VM mengubahnya, compositor menggambarnya.
use crate::{arc::{Arc, R}, scene::{self, Canvas, Row}, engine::V};
use std::{collections::HashMap, path::PathBuf};

const OMIT: i32 = i32::MIN;

/// Nilai parameter layer. 0x4000nnnn (hasil dt()) = relatif terhadap nilai sekarang,
/// selain itu nnnn = relatif terhadap titik asal `base`.
fn resolve(v: i32, current: i32, base: i32) -> i32 {
    let n = v as i16 as i32;
    if (v as u32) >> 16 == 0x4000 { current + n } else { base + n }
}
const KIND: i32 = 100000;
const LAYERS: usize = 17;
const ETC: i32 = 4; // CG_ETC: file disebut langsung, tidak ada di database
const SHEETS: [&str; 3] = ["背景", "イベント", "立ち"];

#[derive(Clone, Default)]
struct Layer { key: Option<(String, i32)>, id: i32, face: i32, v: i32, z: i32, x: i32, y: i32, ox: i32, oy: i32, alpha: i32, sx: i32, sy: i32, flt: i32, extra: String, file: String, parts: Vec<(u8, u8)> }

pub struct Stage { db: HashMap<String, Vec<Row>>, dir: PathBuf, arcs: HashMap<&'static str, Arc>, layers: Vec<Layer>, last: u32, filters: HashMap<i32, scene::Filter>, pub dirty: bool }

impl Stage {
    pub fn new(dir: PathBuf, db: HashMap<String, Vec<Row>>) -> Stage {
        Stage { db, dir, arcs: HashMap::new(), layers: vec![Layer::default(); LAYERS], last: 0, filters: HashMap::new(), dirty: false }
    }

    // pemilih layer: 0 = latar, -1 = yang terakhir, bit 31 = mask, lainnya = nama/angka
    fn select(&mut self, sel: &V, create: bool) -> u32 {
        let key = match sel {
            V::S(s) if !s.is_empty() => (s.clone(), 0),
            v => match v.i() {
                0 => return 1,
                -1 => return self.last,
                n if n < 0 => return n as u32 & ((1 << LAYERS) - 1),
                n => (String::new(), n),
            },
        };
        if let Some(i) = (1..LAYERS).find(|&i| self.layers[i].key.as_ref() == Some(&key)) { return 1 << i; }
        match (1..LAYERS).find(|&i| create && self.layers[i].id == 0) {
            Some(i) => { self.layers[i].key = Some(key); 1 << i }
            None => 0,
        }
    }

    fn id_of(&self, name: &str) -> i32 {
        for (kind, sheet) in SHEETS.iter().enumerate() {
            if let Some(i) = self.db.get(*sheet).and_then(|t| t.iter().position(|r| r[0] == name)) {
                return kind as i32 * KIND + i as i32;
            }
        }
        OMIT
    }

    /// PROC cg: layer, id, face, v, flt, z, x, y, sx, sy, r, a
    pub fn cg(&mut self, args: &[V]) {
        let int = |i: usize| args.get(i).map_or(OMIT, V::i);
        let bits = self.select(args.first().unwrap_or(&V::I(0)), true);
        self.last = bits;
        let (mut id, mut extra, mut direct) = (int(1), String::new(), String::new());
        if let Some(V::S(s)) = args.get(1) {
            let (name, state) = s.split_once('@').unwrap_or((s, ""));
            id = self.id_of(name);
            extra = state.to_string();
            if id == OMIT {
                // seperti adv/proc_gfx.inc: "nama@state" yang tidak terdaftar = file di etc.bin
                if s.contains('@') { direct = name.to_string(); } else { eprintln!("(cg belum didukung: {name})"); }
            }
        }
        for i in (0..LAYERS).filter(|i| bits & (1 << i) != 0) {
            let id = if direct.is_empty() { id } else { ETC * KIND + i as i32 };
            let l = &mut self.layers[i];
            if l.id == 0 {
                if id == OMIT || id == 0 { continue; }
                let oy = if id / KIND == 2 { 720 } else { 360 };
                *l = Layer { key: l.key.take(), ox: 640, oy, x: 640, y: oy, alpha: 100, sx: 100, sy: 100, ..Layer::default() };
            }
            if id == 0 { *l = Layer::default(); self.dirty = true; continue; }
            if id != OMIT { l.id = id; l.extra = extra.clone(); l.file = direct.clone(); l.parts.clear(); }
            if int(2) != OMIT { l.face = int(2); }
            if int(3) != OMIT { l.v = int(3); }
            if int(4) != OMIT { l.flt = int(4); }
            if int(5) != OMIT { l.z = int(5); }
            if int(6) != OMIT { l.x = resolve(int(6), l.x, l.ox); }
            if int(7) != OMIT { l.y = resolve(int(7), l.y, l.oy); }
            if int(8) != OMIT { l.sx = resolve(int(8), l.sx, 0).max(0); }
            if int(9) != OMIT { l.sy = resolve(int(9), l.sy, 0).max(0); }
            if int(11) != OMIT { l.alpha = resolve(int(11), l.alpha, 0).clamp(0, 100); }
            self.dirty = true;
        }
    }

    /// PROC ps: kumpulkan beberapa layer jadi satu pemilih
    pub fn ps(&mut self, args: &[V]) -> i32 {
        let bits = args.iter().fold(0, |bits, a| bits | self.select(a, true));
        (bits | 0x8000_0000) as i32
    }

    /// PROC cg_p: layer, nilai... (nilai/256 = indeks part, nilai%256 = state)
    pub fn parts(&mut self, args: &[V]) {
        let bits = self.select(args.first().unwrap_or(&V::I(0)), false);
        for i in (0..LAYERS).filter(|i| bits & (1 << i) != 0) {
            for v in &args[1.min(args.len())..] {
                let v = v.i();
                if let Ok(index) = u8::try_from(v / 256) { self.layers[i].parts.push((index, (v % 256) as u8)); }
            }
            self.dirty = true;
        }
    }

    /// PROC path: layer, waktu, x, y, sx, sy, r, a. Animasi belum ada, jadi langsung ke nilai akhir.
    pub fn path(&mut self, args: &[V]) {
        let bits = self.select(args.first().unwrap_or(&V::I(0)), false);
        for i in (0..LAYERS).filter(|i| bits & (1 << i) != 0) {
            let l = &mut self.layers[i];
            if l.id == 0 { continue; }
            let (ox, oy) = (l.ox, l.oy);
            for (k, field) in [&mut l.x, &mut l.y, &mut l.sx, &mut l.sy, &mut l.alpha].into_iter().enumerate() {
                // urutan argumen: x y sx sy r a (rotasi dilewati)
                let v = args.get(if k == 4 { 7 } else { 2 + k }).map_or(OMIT, V::i);
                if v == OMIT { continue; }
                let base = [ox, oy, 0, 0, 0][k];
                *field = resolve(v, *field, base);
            }
            l.sx = l.sx.max(0);
            l.sy = l.sy.max(0);
            l.alpha = l.alpha.clamp(0, 100);
            self.dirty = true;
        }
    }

    /// PROC flt: id, mode, warna, blur_x, blur_y (blur belum didukung)
    pub fn set_filter(&mut self, args: &[V]) {
        let int = |i: usize| args.get(i).map_or(0, V::i);
        let f = scene::Filter { mode: int(1), color: int(2) as u32 };
        if !f.supported() { eprintln!("(mode filter {} belum didukung)", f.mode); }
        self.filters.insert(int(0), f);
        self.dirty = true;
    }

    pub fn clear(&mut self, sel: &V) {
        let bits = self.select(sel, false);
        for i in (0..LAYERS).filter(|i| bits & (1 << i) != 0) {
            self.layers[i] = Layer::default();
            self.dirty = true;
        }
    }

    pub fn render(&mut self) -> R<Canvas> {
        let mut cv = Canvas { w: 1280, h: 720, px: [0, 0, 0, 255].repeat(1280 * 720) };
        let mut order: Vec<usize> = (0..LAYERS).filter(|&i| self.layers[i].id > 0 || (i == 0 && self.layers[0].alpha > 0)).collect();
        order.sort_by_key(|&i| (i != 0, self.layers[i].z, i));
        // filter milik latar/event diwariskan ke sprite (adv/view.inc)
        let mut scene_filter = scene::Filter::default();
        for i in order {
            let l = self.layers[i].clone();
            let kind = (l.id / KIND) as usize;
            let row = if kind == ETC as usize {
                vec![l.file.clone(), l.file.clone(), String::new()] // nama, file, opsi
            } else {
                let Some(row) = SHEETS.get(kind).and_then(|s| self.db.get(*s)).and_then(|t| t.get((l.id % KIND) as usize)) else {
                    eprintln!("(gambar id {} belum didukung)", l.id);
                    continue;
                };
                row.clone()
            };
            let mut st = [0u8; 256];
            scene::states(&row[2], &mut st);
            if let Some(f) = self.db.get("表情").and_then(|t| t.get(l.face as usize)).filter(|_| l.face > 0) {
                scene::states(&f[1], &mut st);
            }
            layer_state(&l.extra, &mut st);
            for &(index, state) in &l.parts { st[index as usize] = state; }
            let file = row[1].clone();
            if file.is_empty() { continue; }
            eprintln!("  layer {i}: {} ({},{}) v{} skala {}x{}%", row[0], l.x, l.y, l.v, l.sx, l.sy);
            let arc_name = ["bg.bin", "ev.bin", "st.bin", "", "etc.bin"][kind];
            if !self.arcs.contains_key(arc_name) {
                match Arc::open(&self.dir.join(arc_name)) {
                    Ok(a) => { self.arcs.insert(arc_name, a); }
                    Err(e) => { eprintln!("  {e}"); continue; }
                }
            }
            let arc = self.arcs.get_mut(arc_name).unwrap();
            let alpha = (l.alpha * 255 / 100) as u8;
            let num = |c: usize| row.get(c).and_then(|v| v.parse::<u32>().ok()).unwrap_or(0);
            let mut filter = self.filters.get(&l.flt).copied().unwrap_or_default();
            if kind < 2 {
                // kolom 4 = フィルタ, 5 = 色
                scene_filter = scene::Filter { mode: num(4) as i32, color: num(5) };
            } else if kind == 2 && num(4) != 0 && filter.mode == 0 {
                filter = scene_filter;
            }
            if let Err(e) = scene::draw_lsf(&mut cv, arc, &format!("{}/{file}", l.v), &st, l.x, l.y, (l.sx as f32 / 100.0, l.sy as f32 / 100.0), alpha, filter) {
                eprintln!("  {e}");
            }
        }
        self.dirty = false;
        Ok(cv)
    }
}

// format "@12_3#4": angka = state, '_' = indeks berikutnya, '#' = lompat ke puluhan berikutnya
fn layer_state(text: &str, st: &mut [u8; 256]) {
    let (mut index, mut num) = (0usize, None::<u32>);
    for c in text.chars().chain(std::iter::once('\0')) {
        if let Some(d) = c.to_digit(10) { num = Some(num.unwrap_or(0).saturating_mul(10) + d); continue; }
        if let (Some(n), true) = (num.take(), index < 256) { st[index] = n as u8; }
        match c { '#' => index = (index + 10) / 10 * 10, '_' => index += 1, _ => break }
    }
}
