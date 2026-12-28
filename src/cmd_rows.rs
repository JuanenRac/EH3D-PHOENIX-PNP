// =============================================================================
// EH3D-PHOENIX-PNP - src/cmd_rows.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// EH3D-PHOENIX-PNP - the commands gerber-paste and reel-code.
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D). GPL-3.0-or-later.
//
// Each one reads its file, calls the library and prints; neither moves a machine nor opens a valve, and a file named by --out that exists is never written over.

use crate::cli_args::{finish, flag, switch};
use crate::cmd_flow::deliver;
use crate::cmd_nodes::fail;
use crate::cmd_tools::language_and_config;
use crate::commands::read_text;
use eh3d_phoenix_pnp::config::MachineConfig;
use eh3d_phoenix_pnp::error::Lang;
use eh3d_phoenix_pnp::msg8::{num, say};
use eh3d_phoenix_pnp::parts::parse_all;
use eh3d_phoenix_pnp::{dispenser, gerberpaste, pasteplan, reelcode, stencil};

/// `gerber-paste LAYER [--mirror] [--offset X,Y] [--order layer|nearest] [--strokes] [--parts FILE] [--svg FILE] [--out F]`: the openings of the paste layer of a Gerber file and, with
/// `paste_dispenser = yes`, the pulses of the generic dispenser for them (simulated: nothing is sent to a machine). `--out` writes the pulses when the dispenser is on and the openings
/// when it is off.
pub fn gerber_paste(mut args: Vec<String>) -> Result<(), String> {
    let (lang, cfg) = language_and_config(&mut args)?;
    let out = flag(&mut args, "--out")?;
    let svg = flag(&mut args, "--svg")?;
    let parts = flag(&mut args, "--parts")?;
    let offset = flag(&mut args, "--offset")?;
    let order = flag(&mut args, "--order")?;
    let mirror = switch(&mut args, "--mirror");
    let strokes = switch(&mut args, "--strokes");
    finish(&args, 1)?;
    let path = args
        .first()
        .ok_or("gerber-paste needs the paste layer of a Gerber file")?
        .clone();
    let mut to = pasteplan::Placement {
        mirror,
        ..Default::default()
    };
    if let Some(t) = &offset {
        to.offset = pasteplan::parse_offset(t)
            .ok_or_else(|| format!("--offset '{t}' needs X,Y in millimetres (see help)"))?;
    }
    let nearest = match order.as_deref() {
        None | Some("layer") => false,
        Some("nearest") => true,
        Some(o) => return Err(format!("--order '{o}' needs layer or nearest (see help)")),
    };
    let mut found = gerberpaste::parse_with(
        &read_text(&path, cfg.max_file_bytes)?,
        cfg.stencil_thickness_mm,
        gerberpaste::Options { strokes },
    )
    .map_err(|e| e.localized(lang))?;
    pasteplan::place(&mut found, &to);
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
    report_layer(&found, &cfg, lang);
    if nearest {
        let before = pasteplan::path_mm(&found);
        if pasteplan::order_nearest(&mut found) {
            let line: [&str; 8] = [
                "order by the nearest opening: the path goes from {a} mm to {b} mm",
                "orden por la apertura más cercana: el recorrido pasa de {a} mm a {b} mm",
                "Reihenfolge nach der nächsten Öffnung: der Weg geht von {a} mm auf {b} mm",
                "ordre par l'ouverture la plus proche : le trajet passe de {a} mm à {b} mm",
                "ordine per l'apertura più vicina: il percorso passa da {a} mm a {b} mm",
                "最も近い開口部の順: 経路は {a} mm から {b} mm になります",
                "按最近开口排序：路径由 {a} mm 变为 {b} mm",
                "ordem pela abertura mais próxima: o percurso passa de {a} mm para {b} mm",
            ];
            println!(
                "{}",
                say(
                    lang,
                    &line,
                    &[("a", num(before)), ("b", num(pasteplan::path_mm(&found)))]
                )
            );
        }
    }
    let table = if cfg.paste_dispenser {
        let profile = dispenser::DispenserProfile::from_config(&cfg);
        let pulses: Vec<dispenser::Pulse> = found
            .apertures
            .iter()
            .zip(&found.shapes)
            .map(|(a, s)| profile.pulse(a, s.area_mm2))
            .collect();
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
            apertures: found.apertures.clone(),
            warnings: Vec::new(),
        }
        .csv()
    };
    print!("{table}");
    let inputs: Vec<String> = std::iter::once(path.clone())
        .chain(parts.iter().cloned())
        .collect();
    if let Some(o) = &out {
        deliver(&table, Some(o), &inputs, lang)?;
    }
    if let Some(o) = &svg {
        deliver(&pasteplan::svg(&found), Some(o), &inputs, lang)?;
    }
    match &parts {
        Some(p) => compare_parts(&found, p, &cfg, lang),
        None => Ok(()),
    }
}

/// What the layer holds besides its openings: what it says it is, what was left out, the shapes, the paste they take and the openings with a small area ratio.
fn report_layer(found: &gerberpaste::GerberPaste, cfg: &MachineConfig, lang: Lang) {
    if !found.function.is_empty() && !found.function.starts_with("Paste") {
        let line: [&str; 8] = [
            "warning: the file says it is '{f}', not a paste layer",
            "aviso: el archivo dice ser '{f}', no una capa de pasta",
            "Warnung: die Datei gibt sich als '{f}' aus, nicht als Pastenlage",
            "attention : le fichier se dit '{f}', ce n'est pas une couche de pâte",
            "attenzione: il file si dichiara '{f}', non è un livello di pasta",
            "警告: このファイルは '{f}' であり、ペースト層ではありません",
            "警告：文件自称为 '{f}'，不是锡膏层",
            "aviso: o ficheiro diz ser '{f}', não é uma camada de pasta",
        ];
        println!("{}", say(lang, &line, &[("f", found.function.clone())]));
    }
    if found.drawn + found.cleared + found.repeated > 0 {
        let line: [&str; 8] = [
            "left out: {d} drawn lines, {c} of clear polarity, {r} given twice",
            "omitido: {d} líneas dibujadas, {c} de polaridad clara, {r} repetidas",
            "ausgelassen: {d} gezeichnete Linien, {c} mit heller Polarität, {r} doppelt",
            "laissé de côté : {d} lignes tracées, {c} de polarité claire, {r} en double",
            "lasciati fuori: {d} linee disegnate, {c} di polarità chiara, {r} doppie",
            "除外: 描画線 {d}、クリア極性 {c}、重複 {r}",
            "已忽略：绘制线 {d}，清除极性 {c}，重复 {r}",
            "deixado de fora: {d} linhas desenhadas, {c} de polaridade clara, {r} em duplicado",
        ];
        println!(
            "{}",
            say(
                lang,
                &line,
                &[
                    ("d", found.drawn.to_string()),
                    ("c", found.cleared.to_string()),
                    ("r", found.repeated.to_string()),
                ]
            )
        );
    }
    let stats = pasteplan::stats(found, cfg.stencil_thickness_mm, cfg.stencil_area_ratio_min);
    if stats.forms[5] + stats.forms[6] > 0 {
        let line: [&str; 8] = [
            "also {p} polygons and {s} drawn strokes",
            "además {p} polígonos y {s} trazos dibujados",
            "außerdem {p} Vielecke und {s} gezeichnete Striche",
            "ainsi que {p} polygones et {s} traits dessinés",
            "inoltre {p} poligoni e {s} tratti disegnati",
            "ほかに多角形 {p} 個、描画した線 {s} 本",
            "另有 {p} 个多边形和 {s} 条绘制线段",
            "além de {p} polígonos e {s} traços desenhados",
        ];
        println!(
            "{}",
            say(
                lang,
                &line,
                &[
                    ("p", stats.forms[5].to_string()),
                    ("s", stats.forms[6].to_string())
                ]
            )
        );
    }
    let line: [&str; 8] = [
        "shapes: {c} circles, {q} rectangles, {o} obrounds, {u} rounded rectangles, {g} regions; {a} mm2 of openings, {v} mm3 of paste at {t} mm",
        "formas: {c} círculos, {q} rectángulos, {o} oblongas, {u} rectángulos redondeados, {g} regiones; {a} mm2 de aperturas, {v} mm3 de pasta con {t} mm",
        "Formen: {c} Kreise, {q} Rechtecke, {o} Langformen, {u} abgerundete Rechtecke, {g} Flächen; {a} mm2 Öffnungen, {v} mm3 Paste bei {t} mm",
        "formes : {c} cercles, {q} rectangles, {o} oblongs, {u} rectangles arrondis, {g} régions ; {a} mm2 d'ouvertures, {v} mm3 de pâte à {t} mm",
        "forme: {c} cerchi, {q} rettangoli, {o} oblunghe, {u} rettangoli arrotondati, {g} regioni; {a} mm2 di aperture, {v} mm3 di pasta con {t} mm",
        "形状: 円 {c}、長方形 {q}、長円 {o}、角丸長方形 {u}、領域 {g}。開口面積 {a} mm2、厚さ {t} mm でペースト {v} mm3",
        "形状：圆 {c}，矩形 {q}，长圆 {o}，圆角矩形 {u}，区域 {g}；开口面积 {a} mm2，厚度 {t} mm 时锡膏 {v} mm3",
        "formas: {c} círculos, {q} retângulos, {o} oblongas, {u} retângulos arredondados, {g} regiões; {a} mm2 de aberturas, {v} mm3 de pasta com {t} mm",
    ];
    println!(
        "{}",
        say(
            lang,
            &line,
            &[
                ("c", stats.forms[0].to_string()),
                ("q", stats.forms[1].to_string()),
                ("o", stats.forms[2].to_string()),
                ("u", stats.forms[3].to_string()),
                ("g", stats.forms[4].to_string()),
                ("a", num(stats.area_mm2)),
                ("v", num(stats.volume_mm3)),
                ("t", num(cfg.stencil_thickness_mm)),
            ]
        )
    );
    if !stats.thin.is_empty() {
        let line: [&str; 8] = [
            "{n} openings have an area ratio under {m}: {l}",
            "{n} aperturas tienen una relación de áreas menor que {m}: {l}",
            "{n} Öffnungen haben ein Flächenverhältnis unter {m}: {l}",
            "{n} ouvertures ont un rapport de surfaces inférieur à {m} : {l}",
            "{n} aperture hanno un rapporto tra le aree inferiore a {m}: {l}",
            "面積比が {m} 未満の開口部が {n} 個あります: {l}",
            "{n} 个开口的面积比低于 {m}：{l}",
            "{n} aberturas têm uma razão de áreas inferior a {m}: {l}",
        ];
        let list: Vec<String> = stats
            .thin
            .iter()
            .take(10)
            .map(|(id, r)| format!("{id} {}", num(*r)))
            .collect();
        println!(
            "{}",
            say(
                lang,
                &line,
                &[
                    ("n", stats.thin.len().to_string()),
                    ("m", num(cfg.stencil_area_ratio_min)),
                    ("l", list.join(", ")),
                ]
            )
        );
    }
}

/// `--parts`: the components that the layer names against the references of a position file; ends with 1 when one of the two has a component that the other has not.
fn compare_parts(
    found: &gerberpaste::GerberPaste,
    path: &str,
    cfg: &MachineConfig,
    lang: Lang,
) -> Result<(), String> {
    let parsed = parse_all(&read_text(path, cfg.max_file_bytes)?, &cfg.profile)?;
    let Some(m) = pasteplan::compare(found, &parsed.parts) else {
        let line: [&str; 8] = [
            "the layer does not name the component of its openings: it cannot be compared with the parts",
            "la capa no dice de qué componente es cada apertura: no se puede comparar con las piezas",
            "die Lage nennt nicht das Bauteil ihrer Öffnungen: sie lässt sich nicht mit den Teilen vergleichen",
            "la couche ne nomme pas le composant de ses ouvertures : elle ne peut pas être comparée aux pièces",
            "il livello non indica il componente delle sue aperture: non si può confrontare con i componenti",
            "この層には開口部の部品名がないため、部品表と比較できません",
            "该层未标明开口所属元件：无法与元件表比较",
            "a camada não indica o componente das suas aberturas: não se pode comparar com as peças",
        ];
        return fail(say(lang, &line, &[]));
    };
    let line: [&str; 8] = [
        "parts without paste: {a}; components with paste that are not in the table: {b}",
        "piezas sin pasta: {a}; componentes con pasta que no están en la tabla: {b}",
        "Teile ohne Paste: {a}; Bauteile mit Paste, die nicht in der Tabelle stehen: {b}",
        "pièces sans pâte : {a} ; composants avec pâte absents du tableau : {b}",
        "componenti senza pasta: {a}; componenti con pasta non presenti nella tabella: {b}",
        "ペーストのない部品: {a}。表にないペースト付き部品: {b}",
        "无锡膏的元件：{a}；有锡膏但不在表中的元件：{b}",
        "peças sem pasta: {a}; componentes com pasta que não estão na tabela: {b}",
    ];
    let list = |v: &[String]| {
        if v.is_empty() {
            "0".to_string()
        } else {
            let shown: Vec<&str> = v.iter().take(20).map(String::as_str).collect();
            format!("{} ({})", v.len(), shown.join(" "))
        }
    };
    let text = say(
        lang,
        &line,
        &[("a", list(&m.without_paste)), ("b", list(&m.not_in_table))],
    );
    if m.without_paste.is_empty() && m.not_in_table.is_empty() {
        println!("{text}");
        Ok(())
    } else {
        fail(text)
    }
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
