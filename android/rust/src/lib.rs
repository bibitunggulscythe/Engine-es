// Jembatan JNI: Java hanya mengurus layar dan sentuhan, semua logika di crate `vn`.
use jni::{objects::{JByteBuffer, JClass, JString}, sys::{jint, jstring}, JNIEnv};
use std::{panic::{catch_unwind, AssertUnwindSafe}, path::Path, sync::Mutex};
use vn::{arc::R, engine::{Engine, Event}, scene::Canvas, text::TextBox};

struct Game { engine: Engine, tb: TextBox, choices: Vec<String> }

static GAME: Mutex<Option<Game>> = Mutex::new(None);

// panic tidak boleh menyeberang ke Java; ubah jadi exception
fn guard<T>(env: &mut JNIEnv, fallback: T, f: impl FnOnce(&mut JNIEnv) -> R<T>) -> T {
    let result = catch_unwind(AssertUnwindSafe(|| f(env))).unwrap_or_else(|_| Err("panic di engine".into()));
    result.unwrap_or_else(|e| { let _ = env.throw_new("java/lang/RuntimeException", e); fallback })
}

#[no_mangle]
pub extern "system" fn Java_id_vn_port_MainActivity_nativeOpen(mut env: JNIEnv, _: JClass, dir: JString, font: JString) {
    guard(&mut env, (), |env| {
        let dir: String = env.get_string(&dir).map_err(|e| e.to_string())?.into();
        let font: String = env.get_string(&font).map_err(|e| e.to_string())?.into();
        let engine = Engine::open(Path::new(&dir), "a_prologue_01")?;
        let tb = TextBox::open(Path::new(&font), Path::new(&dir))?;
        *GAME.lock().map_err(|_| "game rusak, buka ulang aplikasi")? = Some(Game { engine, tb, choices: Vec::new() });
        Ok(())
    })
}

/// Maju sampai halaman berikutnya dan gambar ke `out` (RGBA 1280x720).
/// Hasil: 0 = halaman, 1 = ada pilihan, -1 = tamat.
#[no_mangle]
pub extern "system" fn Java_id_vn_port_MainActivity_nativeAdvance(mut env: JNIEnv, _: JClass, out: JByteBuffer) -> jint {
    guard(&mut env, -1, |env| {
        let mut lock = GAME.lock().map_err(|_| "game rusak, buka ulang aplikasi")?;
        let game = lock.as_mut().ok_or("game belum dibuka")?;
        loop {
            match game.engine.step()? {
                Event::Page { speaker, text } => {
                    let mut cv: Canvas = game.engine.stage.render()?;
                    game.tb.draw(&mut cv, speaker.as_ref().map(|n| (n.0.as_str(), n.1)), &text);
                    let ptr = env.get_direct_buffer_address(&out).map_err(|e| e.to_string())?;
                    let len = env.get_direct_buffer_capacity(&out).map_err(|e| e.to_string())?;
                    if len < cv.px.len() { return Err("buffer layar terlalu kecil".into()); }
                    // aman: buffer milik Java, panjangnya sudah dicek
                    unsafe { std::ptr::copy_nonoverlapping(cv.px.as_ptr(), ptr, cv.px.len()) };
                    return Ok(0);
                }
                Event::Choice(list) => { game.choices = list; return Ok(1); }
                Event::End(_) => return Ok(-1),
                Event::Text { .. } | Event::Jump(_) => {}
            }
        }
    })
}

/// Teks pilihan, satu per baris.
#[no_mangle]
pub extern "system" fn Java_id_vn_port_MainActivity_nativeChoices(mut env: JNIEnv, _: JClass) -> jstring {
    guard(&mut env, std::ptr::null_mut(), |env| {
        let lock = GAME.lock().map_err(|_| "game rusak")?;
        let text = lock.as_ref().map_or(String::new(), |g| g.choices.join("\n"));
        Ok(env.new_string(text).map_err(|e| e.to_string())?.into_raw())
    })
}

#[no_mangle]
pub extern "system" fn Java_id_vn_port_MainActivity_nativeChoose(mut env: JNIEnv, _: JClass, n: jint) {
    guard(&mut env, (), |_| {
        if let Some(g) = GAME.lock().map_err(|_| "game rusak")?.as_mut() { g.engine.choose(n.max(0) as usize); }
        Ok(())
    })
}
