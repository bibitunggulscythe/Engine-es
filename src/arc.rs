// Pembaca arsip ESC-ARC2: hanya indeks di memori, isi dibaca saat diminta.
use std::{fs::File, io::{Read, Seek, SeekFrom}, path::Path};
pub type R<T> = Result<T, String>;

pub fn u32le(b: &[u8], o: usize) -> R<u32> {
    b.get(o..o + 4).map(|s| u32::from_le_bytes(s.try_into().unwrap())).ok_or("data terpotong".into())
}
pub fn cstr(b: &[u8]) -> String {
    let n = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    encoding_rs::SHIFT_JIS.decode(&b[..n]).0.into_owned()
}
fn step(k: u32) -> u32 {
    let k = k ^ 0x65ac9365;
    k ^ (((k >> 1) ^ k) >> 3) ^ (((k << 1) ^ k) << 3)
}

pub struct Arc { file: File, entries: Vec<(String, u32, u32)> }

impl Arc {
    pub fn open(path: &Path) -> R<Arc> {
        let err = |e: std::io::Error| format!("{}: {e}", path.display());
        let mut file = File::open(path).map_err(err)?;
        let mut h = [0u8; 20];
        file.read_exact(&mut h).map_err(err)?;
        if &h[..8] != b"ESC-ARC2" { return Err("bukan ESC-ARC2".into()); }
        let mut k = step(u32le(&h, 8)?);
        let n = (u32le(&h, 12)? ^ k) as usize;
        k = step(k);
        let names_len = (u32le(&h, 16)? ^ k) as usize;
        if n > 200_000 || names_len > 16 << 20 { return Err("indeks tidak wajar".into()); }
        let mut t = vec![0u8; n * 12];
        file.read_exact(&mut t).map_err(err)?;
        for c in t.chunks_mut(4) {
            k = step(k);
            let v = u32le(c, 0)? ^ k;
            c.copy_from_slice(&v.to_le_bytes());
        }
        let mut names = vec![0u8; names_len];
        file.read_exact(&mut names).map_err(err)?;
        let mut entries = Vec::with_capacity(n);
        for i in 0..n {
            let at = u32le(&t, i * 12)? as usize;
            let name = cstr(names.get(at..).ok_or("nama rusak")?).replace('\\', "/");
            entries.push((name, u32le(&t, i * 12 + 4)?, u32le(&t, i * 12 + 8)?));
        }
        Ok(Arc { file, entries })
    }

    /// Cari nama tanpa membedakan huruf besar, dengan atau tanpa folder.
    pub fn find(&self, want: &str) -> Option<String> {
        let w = want.to_lowercase();
        self.entries.iter().map(|e| &e.0)
            .find(|n| { let n = n.to_lowercase(); n == w || n.ends_with(&format!("/{w}")) })
            .cloned()
    }

    pub fn read(&mut self, name: &str) -> R<Vec<u8>> {
        let full = self.find(name).ok_or(format!("{name} tidak ada di arsip"))?;
        let (_, off, size) = self.entries.iter().find(|e| e.0 == full).unwrap().clone();
        let mut b = vec![0u8; size as usize];
        self.file.seek(SeekFrom::Start(off as u64)).map_err(|e| e.to_string())?;
        self.file.read_exact(&mut b).map_err(|e| e.to_string())?;
        if b.starts_with(b"acp\0") { unacp(&b) } else { Ok(b) }
    }
}

fn unacp(b: &[u8]) -> R<Vec<u8>> {
    let size = u32::from_be_bytes(b.get(4..8).ok_or("acp pendek")?.try_into().unwrap()) as usize;
    let s = &b[8..];
    let (mut pos, mut width) = (0usize, 9usize);
    let mut out: Vec<u8> = Vec::new();
    let mut dic: Vec<usize> = Vec::new();
    while out.len() < size {
        if pos + width > s.len() * 8 || width > 24 { return Err("acp rusak".into()); }
        let mut t = 0usize;
        for _ in 0..width {
            t = (t << 1) | ((s[pos >> 3] >> (7 - (pos & 7))) & 1) as usize;
            pos += 1;
        }
        match t {
            0x100 => break,
            0x101 => width += 1,
            0x102 => { width = 9; dic.clear(); }
            _ => {
                dic.push(out.len());
                if t < 0x100 { out.push(t as u8); continue; }
                let i = t - 0x103;
                if i + 1 >= dic.len() { return Err("acp rusak".into()); }
                let (a, len) = (dic[i], dic[i + 1] - dic[i] + 1);
                for j in 0..len { let c = out[a + j]; out.push(c); }
            }
        }
    }
    if out.len() != size { return Err("ukuran acp tidak cocok".into()); }
    Ok(out)
}
