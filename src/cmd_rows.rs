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

/// `reel-code FILE [--expect PART]`: the fields of the code of a reel, from the text a decoder gave, saved in a file. With `--expect` the exit code is 1 when the code does not name the part.
pub fn reel_code(mut args: Vec<String>) -> Result<(), String> {
    let (lang, cfg) = language_and_config(&mut args)?;
    let expect = flag(&mut args, "--expect")?;
    finish(&args, 1)?;
    let path = args
        .first()
        .ok_or("reel-code needs a file with the text of the code")?;
    let code = reelcode::parse(&read_text(path, cfg.max_file_bytes)?)?;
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
