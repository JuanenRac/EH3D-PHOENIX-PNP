// =============================================================================
// EH3D-PHOENIX-PNP - src/cmd_rows.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// EH3D-PHOENIX-PNP - the commands gerber-paste and reel-code.
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D). GPL-3.0-or-later.
//
// Each one reads its file, calls the library and prints; neither moves a machine nor opens a valve, and a file named by --out that exists is never written over.

use crate::cli_args::{finish, flag};
use crate::cmd_flow::deliver;
use crate::cmd_nodes::fail;
use crate::cmd_tools::language_and_config;
use crate::commands::read_text;
use eh3d_phoenix_pnp::error::Lang;
use eh3d_phoenix_pnp::msg8::say;
use eh3d_phoenix_pnp::{dispenser, gerberpaste, reelcode, stencil};

/// `gerber-paste LAYER [--out F]`: the openings of the paste layer of a Gerber file and, with `paste_dispenser = yes`, the pulses of the generic dispenser for them (simulated: nothing is
/// sent to a machine). `--out` writes the pulses when the dispenser is on and the openings when it is off.
pub fn gerber_paste(mut args: Vec<String>) -> Result<(), String> {
    let (lang, cfg) = language_and_config(&mut args)?;
    let out = flag(&mut args, "--out")?;
    finish(&args, 1)?;
    let path = args
        .first()
        .ok_or("gerber-paste needs the paste layer of a Gerber file")?
        .clone();
    let found = gerberpaste::parse(
        &read_text(&path, cfg.max_file_bytes)?,
        cfg.stencil_thickness_mm,
    )
    .map_err(|e| e.localized(lang))?;
    let head: [&str; 8] = [
        "{n} openings read; {s} flashes of a polygon or a macro left out",
        "{n} aperturas leídas; {s} destellos de polígono o macro omitidos",
        "{n} Öffnungen gelesen; {s} Blitze mit Polygon oder Makro ausgelassen",
        "{n} ouvertures lues ; {s} éclairs de polygone ou de macro laissés de côté",
        "{n} aperture lette; {s} flash di poligono o macro lasciati fuori",
        "開口部 {n} 個を読み取りました。多角形またはマクロのフラッシュ {s} 個は除外しました",
        "读取了 {n} 个开口；忽略了 {s} 个多边形或宏闪绘",
        "{n} aberturas lidas; {s} flashes de polígono ou macro deixados de fora",
    ];
    println!(
        "{}",
        say(
            lang,
            &head,
            &[
                ("n", found.apertures.len().to_string()),
                ("s", found.skipped.to_string())
            ]
        )
    );
    let table = if cfg.paste_dispenser {
        let pulses = dispenser::DispenserProfile::from_config(&cfg).pulses(&found.apertures);
        let line: [&str; 8] = [
            "simulated dispenser: {n} pulses at {p} kPa, {t} ms in all without the moves; nothing was sent to a machine",
            "dosificador simulado: {n} pulsos a {p} kPa, {t} ms en total sin los desplazamientos; no se envió nada a ninguna máquina",
            "simulierter Dosierer: {n} Impulse bei {p} kPa, insgesamt {t} ms ohne die Wege; an keine Maschine wurde etwas gesendet",
            "doseur simulé : {n} impulsions à {p} kPa, {t} ms en tout sans les déplacements ; rien n'a été envoyé à une machine",
            "dosatore simulato: {n} impulsi a {p} kPa, {t} ms in tutto senza gli spostamenti; nulla è stato inviato a una macchina",
            "模擬ディスペンサー: {p} kPa で {n} パルス、移動を除き合計 {t} ms。機械には何も送っていません",
            "模拟点胶机：{p} kPa 下 {n} 个脉冲，不含移动共 {t} ms；未向任何机器发送内容",
            "doseador simulado: {n} impulsos a {p} kPa, {t} ms no total sem as deslocações; nada foi enviado a uma máquina",
        ];
        println!(
            "{}",
            say(
                lang,
                &line,
                &[
                    ("n", pulses.len().to_string()),
                    ("p", cfg.paste_dispenser_pressure_kpa.to_string()),
                    ("t", dispenser::total_ms(&pulses).to_string()),
                ]
            )
        );
        dispenser::csv(&pulses)
    } else {
        stencil::Stencil {
            apertures: found.apertures,
            warnings: Vec::new(),
        }
        .csv()
    };
    print!("{table}");
    if let Some(o) = &out {
        deliver(&table, Some(o), std::slice::from_ref(&path), lang)?;
    }
    Ok(())
}

/// Whether the bytes of a file are a picture: a PNG or a binary PGM.
fn is_picture(bytes: &[u8]) -> bool {
    bytes.starts_with(b"\x89PNG\r\n\x1a\n") || bytes.starts_with(b"P5")
}

/// The text of the code in a picture. Without the feature `reel-image` the program says that this build cannot read it.
#[cfg(feature = "reel-image")]
fn text_of_picture(bytes: &[u8], lang: Lang) -> Result<String, String> {
    eh3d_phoenix_pnp::reelimage::read(bytes).or_else(|e| fail(e.localized(lang)))
}

#[cfg(not(feature = "reel-image"))]
fn text_of_picture(_bytes: &[u8], lang: Lang) -> Result<String, String> {
    let no: [&str; 8] = [
        "this build cannot read a code from a picture (it is built without the feature reel-image)",
        "esta compilación no puede leer un código de una imagen (está compilada sin la característica reel-image)",
        "diese Version kann keinen Code aus einem Bild lesen (sie ist ohne das Feature reel-image gebaut)",
        "cette version ne peut pas lire un code dans une image (elle est compilée sans la fonction reel-image)",
        "questa versione non può leggere un codice da un'immagine (è compilata senza la funzione reel-image)",
        "このビルドは画像からコードを読み取れません（reel-image 機能なしでビルドされています）",
        "此版本无法从图片读取代码（编译时未启用 reel-image 功能）",
        "esta compilação não consegue ler um código de uma imagem (está compilada sem a funcionalidade reel-image)",
    ];
    fail(say(lang, &no, &[]))
}

/// The most bytes of a picture that are read.
const MAX_PICTURE_BYTES: u64 = 8 * 1024 * 1024;

/// The text of the code of `path`: the text of the file itself, or, when the file is a picture, the text of the code in it.
fn code_text(path: &str, max_text_bytes: u64, lang: Lang) -> Result<String, String> {
    use std::io::Read as _;
    let mut head = Vec::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(8).read_to_end(&mut head))
        .map_err(|e| format!("{path}: {e}"))?;
    if !is_picture(&head) {
        return read_text(path, max_text_bytes);
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(MAX_PICTURE_BYTES + 1).read_to_end(&mut bytes))
        .map_err(|e| format!("{path}: {e}"))?;
    if bytes.len() as u64 > MAX_PICTURE_BYTES {
        return Err(format!("{path}: larger than {MAX_PICTURE_BYTES} bytes"));
    }
    text_of_picture(&bytes, lang)
}

/// `reel-code FILE [--expect PART]`: the fields of the code of a reel, from the text a decoder gave, saved in a file, or from a picture of the code (PNG or PGM, with the feature `reel-image`). With `--expect` the exit code is 1 when the code does not name the part.
pub fn reel_code(mut args: Vec<String>) -> Result<(), String> {
    let (lang, cfg) = language_and_config(&mut args)?;
    let expect = flag(&mut args, "--expect")?;
    finish(&args, 1)?;
    let path = args
        .first()
        .ok_or("reel-code needs a file with the text of the code")?;
    let code = reelcode::parse(&code_text(path, cfg.max_file_bytes, lang)?)?;
    let fields: [(&str, Option<String>); 7] = [
        ("maker_part", code.maker_part.clone()),
        ("customer_part", code.customer_part.clone()),
        ("seller_part", code.seller_part.clone()),
        ("quantity", code.quantity.map(|q| q.to_string())),
        ("lot", code.lot.clone()),
        ("date_code", code.date_code.clone()),
        ("country", code.country.clone()),
    ];
    for (name, value) in fields {
        if let Some(v) = value {
            println!("{name},{v}");
        }
    }
    if let Some(wanted) = &expect {
        if !code.is_part(wanted) {
            let no: [&str; 8] = [
                "the code does not name the part {p}",
                "el código no nombra la pieza {p}",
                "der Code nennt das Bauteil {p} nicht",
                "le code ne désigne pas le composant {p}",
                "il codice non indica il componente {p}",
                "このコードは部品 {p} を示していません",
                "该代码未指明元件 {p}",
                "o código não indica a peça {p}",
            ];
            return fail(say(lang, &no, &[("p", wanted.clone())]));
        }
    }
    Ok(())
}
