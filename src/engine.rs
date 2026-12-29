// Inti engine: tidak membaca input, tidak mencetak, tidak menulis file.
use crate::{arc::{cstr, u32le, Arc, R}, scene, stage::Stage};
use std::{collections::HashMap, path::Path};

struct Script { code: Vec<u8>, text: Vec<String>, mess: Vec<String> }

#[derive(Clone, Debug)]
pub enum V { I(i32), F(f32), S(String) }
impl V {
    pub fn i(&self) -> i32 { match self { V::I(x) => *x, V::F(x) => *x as i32, V::S(_) => 0 } }
    fn f(&self) -> f32 { match self { V::I(x) => *x as f32, V::F(x) => *x, V::S(_) => 0.0 } }
    fn truthy(&self) -> bool { match self { V::I(x) => *x != 0, V::F(x) => *x != 0.0, V::S(s) => !s.is_empty() } }
}


fn lines(b: &[u8], table: usize, count: usize, base: usize, xor: u8) -> R<Vec<String>> {
    (0..count).map(|i| {
        let s = b.get(base + u32le(b, table + 4 * i)? as usize..).ok_or("teks rusak")?;
        let bytes: Vec<u8> = s.iter().take_while(|&&c| c != xor).map(|c| c ^ xor).collect();
        Ok(cstr(&bytes))
    }).collect()
}

fn load(arc: &mut Arc, name: &str) -> R<Script> {
    let b = arc.read(&format!("{name}.bin"))?;
    if !b.starts_with(b"@code:__") { return Err(format!("{name}: bukan file @code")); }
    let (size, count) = (u32le(&b, 8)? as usize, u32le(&b, 12)? as usize);
    let table = 24 + size;
    let text = lines(&b, table, count, table + 4 * count, 0)?;
    let m = arc.read(&format!("{name}.001")).unwrap_or_default();
    let mess = if m.starts_with(b"@mess:__") {
        let n = u32le(&m, 8)? as usize;
        lines(&m, 16, n, 16 + 4 * n, 0x55)?
    } else { Vec::new() };
    Ok(Script { code: b.get(24..table).ok_or("kode terpotong")?.to_vec(), text, mess })
}

/// Hal yang perlu ditangani tampilan. Engine berhenti setiap mengembalikan satu.
pub enum Event {
    /// satu pesan masuk ke halaman (untuk log/backlog)
    Text { name: Option<(String, u32)>, text: String },
    /// halaman lengkap, tunggu pemain
    Page { speaker: Option<(String, u32)>, text: String },
    /// jawab dengan `choose`
    Choice(Vec<String>),
    /// pindah script
    Jump(String),
    End(&'static str),
}

pub struct Engine {
    pub stage: Stage,
    arc: Arc,
    files: Vec<String>,
    names: Vec<(String, u32)>,
    s: Script,
    cur: usize,
    st: Vec<V>,
    g: HashMap<i32, i32>,
    pc: usize,
    bp: usize,
    ret: V,
    choices: Vec<(i32, i32, i32)>, // id, mess, pc
    waiting: bool,                 // menunggu `choose`
    name: usize,
    speaker: usize,
    page: String,
}

impl Engine {
    pub fn open(dir: &Path, start: &str) -> R<Engine> {
        let mut data = Arc::open(&dir.join("data.bin"))?;
        let gfx = scene::mdb(&data.read("db_graphics.bin")?)?;
        let mut db = scene::mdb(&data.read("db_scripts.bin")?)?;
        let files: Vec<String> = db.remove("スクリプト").unwrap_or_default().into_iter()
            .map(|r| r.get(1).cloned().unwrap_or_default()).collect();
        // kolom 0 nama, kolom 1 warna RGB
        let names = db.remove("登場人物").unwrap_or_default().into_iter()
            .map(|r| (r.first().cloned().unwrap_or_default(), r.get(1).and_then(|c| c.parse().ok()).unwrap_or(0xffffff)))
            .collect();
        let mut arc = Arc::open(&dir.join("script.bin"))?;
        let s = load(&mut arc, start)?;
        let cur = files.iter().position(|f| f == start).unwrap_or(0);
        Ok(Engine {
            stage: Stage::new(dir.to_path_buf(), gfx), arc, files, names, s, cur,
            st: Vec::new(), g: HashMap::new(), pc: 0, bp: 0, ret: V::I(0),
            choices: Vec::new(), waiting: false, name: 0, speaker: 0, page: String::new(),
        })
    }

    fn who(&self, i: usize) -> (String, u32) {
        self.names.get(i).cloned().unwrap_or_else(|| ("?".into(), 0xffffff))
    }

    fn choice_event(&self) -> Event {
        Event::Choice(self.choices.iter()
            .map(|c| self.s.mess.get(c.1 as usize).cloned().unwrap_or_default()).collect())
    }

    /// Jawab menu (indeks mulai 0). Tidak berbuat apa-apa jika tidak sedang menunggu.
    pub fn choose(&mut self, n: usize) {
        if !self.waiting { return; }
        let (id, _, target) = self.choices[n.min(self.choices.len() - 1)];
        if target > 0 { self.pc = target as usize; }
        self.ret = V::I(id);
        self.g.insert(7, id); // VAR_SELECT
        self.choices.clear();
        self.waiting = false;
    }

    /// Jalankan VM sampai ada event.
    pub fn step(&mut self) -> R<Event> {
        if self.waiting { return Ok(self.choice_event()); }
        let (mut pc, mut bp, mut ret, mut cur) = (self.pc, self.bp, self.ret.clone(), self.cur);
        let (mut name, mut speaker, mut page) = (self.name, self.speaker, std::mem::take(&mut self.page));
        macro_rules! pop { () => { self.st.pop().ok_or(format!("stack kosong di {:06X}", pc))? } }
        // simpan seluruh register ke self sebelum mengembalikan kendali
        macro_rules! yield_now { ($event:expr) => {{
            self.pc = pc; self.bp = bp; self.ret = ret; self.cur = cur;
            self.name = name; self.speaker = speaker; self.page = page;
            return Ok($event);
        }} }
        for _ in 0..5_000_000u32 {
            if pc >= self.s.code.len() {
                yield_now!(Event::End("akhir kode"));
            }
        let op = self.s.code[pc];
        pc += 1;
        let n = match op { 2 | 4 | 5 | 7..=13 | 15..=17 | 40 | 41 | 44 | 45 => 1, 43 => 2, _ => 0 };
        let mut a = [0i32; 2];
        for x in a.iter_mut().take(n) { *x = u32le(&self.s.code, pc)? as i32; pc += 4; }
        let p = a[0];
        match op {
            1 => { pop!(); }
            2 => { let l = self.st.len().checked_sub(p as usize).ok_or("POP_N")?; self.st.truncate(l); }
            // seperti VM asli: di frame kosong, nilai old-bp tetap utuh di memori
            3 => ret = if self.st.len() > bp { pop!() } else { self.st.last().cloned().unwrap_or(V::I(0)) },
            4 | 8 => self.st.push(V::I(p)),
            5 => self.st.push(V::F(f32::from_bits(p as u32))),
            6 => self.st.push(ret.clone()),
            7 => self.st.push(V::S(self.s.text.get(p as usize).cloned().unwrap_or_default())),
            9 => self.st.push(V::I(*self.g.get(&p).unwrap_or(&0))),
            10 => { let v = self.st.get((bp as i64 + p as i64) as usize).ok_or("PUSH_LVAR")?.clone(); self.st.push(v); }
            11 => { let v = pop!().i(); self.g.insert(p, v); self.st.push(V::I(v)); }
            12 => { let v = self.st.last().ok_or("STORE_LVAR")?.clone();
                    *self.st.get_mut((bp as i64 + p as i64) as usize).ok_or("STORE_LVAR")? = v; }
            13 => { self.st.push(V::I(bp as i32)); bp = self.st.len(); self.st.resize(bp + p as usize, V::I(0)); }
            14 => { self.st.truncate(bp); bp = pop!().i() as usize; }
            15 => pc = p as usize,
            16 => { if !pop!().truthy() { pc = p as usize; } }
            17 => { self.st.push(V::I(pc as i32)); pc = p as usize; }
            18 => {
                if self.st.is_empty() { yield_now!(Event::End("return")); }
                let data = pop!().i() as usize;
                if data >> 20 != 0 { cur = data >> 20; self.s = load(&mut self.arc, self.files.get(cur).ok_or("id script salah")?)?; }
                pc = data & 0xfffff;
            }
            21 => { let v = pop!(); self.st.push(V::I(!v.truthy() as i32)); }
            25 => { let v = pop!().i(); self.st.push(V::I(!v)); }
            39 => { let v = pop!(); self.st.push(match v { V::F(x) => V::F(-x), v => V::I(v.i().wrapping_neg()) }); }
            19 | 20 | 22..=24 | 26..=38 => {
                let r = pop!();
                let l = pop!();
                let flt = matches!(l, V::F(_)) || matches!(r, V::F(_));
                let (x, y) = (l.i(), r.i());
                let ord = match (&l, &r) {
                    (V::S(a), V::S(b)) => a.partial_cmp(b),
                    _ if flt => l.f().partial_cmp(&r.f()),
                    _ => x.partial_cmp(&y),
                };
                use std::cmp::Ordering::*;
                if (37..=38).contains(&op) && r.f() == 0.0 { return Err(format!("bagi nol di {:06X}", pc)); }
                self.st.push(match op {
                    19 => V::I((l.truthy() || r.truthy()) as i32),
                    20 => V::I((l.truthy() && r.truthy()) as i32),
                    22 => V::I(x | y), 23 => V::I(x ^ y), 24 => V::I(x & y),
                    26 => V::I((ord == Some(Equal)) as i32),
                    27 => V::I((ord != Some(Equal)) as i32),
                    28 => V::I((ord == Some(Less)) as i32),
                    29 => V::I(matches!(ord, Some(Less | Equal)) as i32),
                    30 => V::I((ord == Some(Greater)) as i32),
                    31 => V::I(matches!(ord, Some(Greater | Equal)) as i32),
                    32 => V::I(x.wrapping_shl(y as u32)), 33 => V::I(x.wrapping_shr(y as u32)),
                    34 if flt => V::F(l.f() + r.f()), 34 => V::I(x.wrapping_add(y)),
                    35 if flt => V::F(l.f() - r.f()), 35 => V::I(x.wrapping_sub(y)),
                    36 if flt => V::F(l.f() * r.f()), 36 => V::I(x.wrapping_mul(y)),
                    37 if flt => V::F(l.f() / r.f()), 37 => V::I(x.wrapping_div(y)),
                    _ if flt => V::F(l.f() % r.f()), _ => V::I(x.wrapping_rem(y)),
                });
            }
            40 => name = p as usize,
            41 => {
                let m = self.s.mess.get(p as usize).cloned().unwrap_or_default();
                if page.is_empty() { speaker = name; }
                page.push_str(&m);
                let who = (name != 0).then(|| self.who(name));
                name = 0;
                yield_now!(Event::Text { name: who, text: m });
            }
            42 => {
                let who = (speaker > 0).then(|| self.who(speaker)).filter(|n| !n.0.is_empty());
                let text = std::mem::take(&mut page);
                yield_now!(Event::Page { speaker: who, text });
            }
            43 => { let id = pop!().i(); self.choices.push((id, p, a[1])); }
            44 => {
                let argc = self.st.last().map_or(0, V::i);
                let arg = |i: i32| if i < argc { self.st.get(self.st.len().wrapping_sub(i as usize + 2)).map_or(0, V::i) } else { 0 };
                ret = V::I(0);
                match p {
                    // dt(n): tandai n sebagai nilai relatif untuk cg/path
                    40 => {
                        let v = arg(0);
                        ret = V::I(if v == i32::MIN { v } else { (v & 0xffff) | 0x4000_0000 });
                    }
                    41 => {
                        let args: Vec<V> = (0..argc.max(0) as usize).filter_map(|i| self.st.len().checked_sub(i + 2).map(|k| self.st[k].clone())).collect();
                        ret = V::I(self.stage.ps(&args));
                    }
                    43 | 50 | 60 => {
                        let args: Vec<V> = (0..argc.max(0) as usize).filter_map(|i| self.st.len().checked_sub(i + 2).map(|k| self.st[k].clone())).collect();
                        match p {
                            43 => self.stage.parts(&args),
                            50 => self.stage.path(&args),
                            // auto_kill: hapus layer setelah animasinya selesai
                            _ => if args.get(1).map_or(0, V::i) != 0 { self.stage.clear(&args[0]); }
                        }
                    }
                    42 | 48 => {
                        let args: Vec<V> = (0..argc.max(0) as usize).filter_map(|i| self.st.len().checked_sub(i + 2).map(|k| self.st[k].clone())).collect();
                        if p == 42 { self.stage.cg(&args); } else { self.stage.clear(args.first().unwrap_or(&V::I(0))); }
                    }
                    11 => {
                        // rgb(r, g, b, a) -> ARGB
                        let c = |i| arg(i) as u32 & 255;
                        ret = V::I((c(3) << 24 | c(0) << 16 | c(1) << 8 | c(2)) as i32);
                    }
                    57 => {
                        let args: Vec<V> = (0..argc.max(0)).map(|i| V::I(arg(i))).collect();
                        self.stage.set_filter(&args);
                    }
                    0 => yield_now!(Event::End("end")),
                    86 | 1 => {
                        let id = arg(0) as usize;
                        let file = self.files.get(id).filter(|f| !f.is_empty()).ok_or(format!("script #{id} tidak ada"))?;
                        let next = load(&mut self.arc, file)?;
                        if p == 86 { self.st.clear(); bp = 0; self.choices.clear(); pc = 0; }
                        else { self.st.push(V::I(((cur << 20) | pc) as i32)); pc = 0; }
                        cur = id;
                        self.s = next;
                        let file = self.files[id].clone();
                        yield_now!(Event::Jump(file));
                    }
                    34 if !self.choices.is_empty() => {
                        self.waiting = true;
                        let event = self.choice_event();
                        yield_now!(event);
                    }
                    _ => {} // fungsi gambar/suara: belum diimplementasi
                }
            }
            45 => {}
            _ => return Err(format!("opcode {op} tak dikenal")),
        }
        }
        Err("batas langkah tercapai (kemungkinan loop)".into())
    }
}
