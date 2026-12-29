// Tampilan Termux: baca stdin, cetak dialog, tulis PNG. Logika game ada di engine.rs.
use std::{io, path::PathBuf};
use vn::{arc::R, engine::{Engine, Event}, scene, text::TextBox};

fn input() -> R<Option<String>> {
    let mut t = String::new();
    let n = io::stdin().read_line(&mut t).map_err(|e| e.to_string())?;
    Ok((n > 0).then_some(t))
}

fn option(args: &mut Vec<String>, key: &str) -> R<Option<String>> {
    let Some(i) = args.iter().position(|a| a == key) else { return Ok(None) };
    let v = args.get(i + 1).cloned().ok_or(format!("{key} butuh nama file"))?;
    args.drain(i..i + 2);
    Ok(Some(v))
}

fn run() -> R<()> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let auto = args.iter().any(|a| a == "--auto");
    args.retain(|a| a != "--auto");
    let out = option(&mut args, "--out")?.unwrap_or_else(|| "scene.png".into());
    let font = option(&mut args, "--font")?.map(PathBuf::from);
    let dir = PathBuf::from(args.first().ok_or("pakai: vn FOLDER_GAME [script] [--out file.png] [--font file.ttf] [--auto]")?);
    let start = args.get(1).map_or("a_prologue_01", |s| s.as_str());

    let mut engine = Engine::open(&dir, start)?;
    let tb = if auto { None } else {
        let font = font.or_else(|| ["/system/fonts/NotoSansCJK-Regular.ttc", "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc"]
            .iter().map(PathBuf::from).find(|p| p.exists()));
        Some(TextBox::open(&font.ok_or("font Jepang tidak ketemu, pakai --font file.ttf")?, &dir)?)
    };

    let why = loop {
        match engine.step()? {
            Event::Text { name, text } => {
                if let Some((n, _)) = name { println!("[{n}]"); }
                println!("{text}");
            }
            Event::Page { speaker, text } => {
                if let Some(tb) = &tb {
                    let mut cv = engine.stage.render()?;
                    tb.draw(&mut cv, speaker.as_ref().map(|n| (n.0.as_str(), n.1)), &text);
                    scene::save(&cv, &out)?;
                    if input()?.is_none() { break "input habis"; }
                }
            }
            Event::Choice(list) => {
                for (i, c) in list.iter().enumerate() { println!("  {}. {c}", i + 1); }
                let t = if auto { None } else { input()? };
                let k = t.and_then(|t| t.trim().parse::<usize>().ok()).unwrap_or(1);
                engine.choose(k.saturating_sub(1));
            }
            Event::Jump(file) => eprintln!("== {file} =="),
            Event::End(why) => break why,
        }
    };
    eprintln!("selesai ({why})");
    Ok(())
}

fn main() {
    if let Err(e) = run() { eprintln!("ERROR: {e}"); std::process::exit(1); }
}
