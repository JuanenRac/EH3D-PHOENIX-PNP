// =============================================================================
// EH3D-PHOENIX-PNP - src/gui/userkeys.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The keys of the entries of the menus of the program, changed by the person in `window.cfg`: `key.<name of the entry> = <shortcut>`, or `none` for no key. A line that would take
//! the key of another entry or of the frame, that could be typed into a text box, or that uses a key the window reads by itself is refused, the usual key stays and the log says why.

use eh3d_dock::menu::{Act, Entry, Item, MenuBar};
use eh3d_dock::shortcuts::{DockKeys, Shortcut};

/// What every line of a key starts with.
pub const PREFIX: &str = "key.";
/// The most lines of keys that are read.
pub const MAX_LINES: usize = 200;
/// The keys the window reads by itself (stop, and the jog of the head), with or without modifiers.
pub const RESERVED: [&str; 9] = [
    "Escape", "Left", "Right", "Up", "Down", "PageUp", "PageDown", "Plus", "Minus",
];

/// Why a line was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// No entry of the program has that name.
    Unknown,
    /// The value is not a shortcut.
    Unreadable,
    /// A key that would be typed into a text box: it needs Ctrl or Alt, or it is F1 to F24.
    Alone,
    /// The window reads that key by itself.
    Reserved,
    /// Another entry or the frame of panels has that shortcut.
    Taken,
}

/// A line that was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refused {
    /// The line, cut short.
    pub line: String,
    /// Why.
    pub why: Why,
}

/// What the log says of a refused line, in the language with that two-letter code.
pub fn message(refused: &Refused, code: &str) -> String {
    let at = match code {
        "es" => 1,
        "it" => 2,
        "de" => 3,
        "fr" => 4,
        "pt" => 5,
        "zh" => 6,
        "ja" => 7,
        _ => 0,
    };
    let head = [
        "Key not changed",
        "Tecla no cambiada",
        "Tasto non cambiato",
        "Taste nicht geändert",
        "Touche non modifiée",
        "Tecla não alterada",
        "按键未更改",
        "キーは変更されていません",
    ][at];
    let why = match refused.why {
        Why::Unknown => [
            "no entry of the program has that name",
            "ninguna entrada del programa tiene ese nombre",
            "nessuna voce del programma ha quel nome",
            "kein Eintrag des Programms hat diesen Namen",
            "aucune entrée du programme ne porte ce nom",
            "nenhuma entrada do programa tem esse nome",
            "程序中没有该名称的菜单项",
            "その名前の項目はプログラムにありません",
        ],
        Why::Unreadable => [
            "this is not a shortcut",
            "esto no es un atajo",
            "non è una scorciatoia",
            "das ist kein Tastenkürzel",
            "ce n’est pas un raccourci",
            "isto não é um atalho",
            "这不是快捷键",
            "ショートカットではありません",
        ],
        Why::Alone => [
            "it needs Ctrl or Alt, or a function key",
            "necesita Ctrl o Alt, o una tecla de función",
            "serve Ctrl o Alt, o un tasto funzione",
            "es braucht Strg oder Alt oder eine Funktionstaste",
            "il faut Ctrl ou Alt, ou une touche de fonction",
            "precisa de Ctrl ou Alt, ou de uma tecla de função",
            "需要 Ctrl 或 Alt，或使用功能键",
            "Ctrl か Alt、またはファンクションキーが必要です",
        ],
        Why::Reserved => [
            "the window uses that key itself",
            "la ventana usa esa tecla",
            "la finestra usa già quel tasto",
            "das Fenster verwendet diese Taste selbst",
            "la fenêtre utilise déjà cette touche",
            "a janela já usa essa tecla",
            "窗口自身使用该键",
            "そのキーはウィンドウが使用しています",
        ],
        Why::Taken => [
            "another entry already has that shortcut",
            "otra entrada ya tiene ese atajo",
            "un’altra voce ha già quella scorciatoia",
            "ein anderer Eintrag hat dieses Kürzel bereits",
            "une autre entrée a déjà ce raccourci",
            "outra entrada já tem esse atalho",
            "另一个菜单项已使用该快捷键",
            "別の項目がそのショートカットを使っています",
        ],
    }[at];
    format!("{head} ({}): {why}", refused.line)
}

/// The shortcuts of the frame of panels, with what the person changed in its `dock.key.` lines.
pub fn frame_keys(dock_text: &str) -> Vec<Shortcut> {
    let pairs: Vec<(String, String)> = dock_text
        .lines()
        .filter_map(|l| l.split_once('='))
        .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
        .collect();
    DockKeys::from_pairs(&pairs)
        .0
        .named()
        .into_iter()
        .map(|(_, s)| s)
        .collect()
}

fn each<A>(items: &mut [Item<A>], f: &mut dyn FnMut(&mut Entry<A>)) {
    for item in items {
        match item {
            Item::Entry(e) => f(e),
            Item::Submenu(m) => each(&mut m.items, f),
            _ => {}
        }
    }
}

struct Known {
    id: String,
    own: bool,
    key: Option<Shortcut>,
}

struct Wanted {
    at: usize,
    key: Option<Shortcut>,
    line: String,
}

fn read_value(value: &str) -> Result<Option<Shortcut>, Why> {
    if value.eq_ignore_ascii_case("none") {
        return Ok(None);
    }
    let s = Shortcut::parse(value).map_err(|_| Why::Unreadable)?;
    if RESERVED.contains(&s.key.as_str()) {
        return Err(Why::Reserved);
    }
    let function = s.key.len() > 1 && s.key.starts_with('F');
    if !s.has_modifier() && !function {
        return Err(Why::Alone);
    }
    Ok(Some(s))
}

/// Puts the keys of the lines of `text` on the entries of the program in `bar`. `frame` holds the shortcuts of the frame of panels. Gives the lines that were refused.
pub fn apply<A>(bar: &mut MenuBar<A>, text: &str, frame: &[Shortcut]) -> Vec<Refused> {
    let mut known: Vec<Known> = Vec::new();
    for menu in &mut bar.menus {
        each(&mut menu.items, &mut |e| {
            known.push(Known {
                id: e.id.clone(),
                own: matches!(e.action, Act::App(_)),
                key: e.shortcut.clone(),
            });
        });
    }
    let mut refused = Vec::new();
    let mut wanted: Vec<Wanted> = Vec::new();
    let lines = text
        .lines()
        .map(str::trim)
        .filter(|l| l.starts_with(PREFIX))
        .take(MAX_LINES);
    for line in lines {
        let shown: String = line.chars().take(80).collect();
        let Some((name, value)) = line[PREFIX.len()..].split_once('=') else {
            refused.push(Refused {
                line: shown,
                why: Why::Unreadable,
            });
            continue;
        };
        let name = name.trim();
        let Some(at) = known.iter().position(|k| k.own && k.id == name) else {
            refused.push(Refused {
                line: shown,
                why: Why::Unknown,
            });
            continue;
        };
        match read_value(value.trim()) {
            Ok(key) => {
                // the last line of an entry is the one that counts
                wanted.retain(|w| w.at != at);
                wanted.push(Wanted {
                    at,
                    key,
                    line: shown,
                });
            }
            Err(why) => refused.push(Refused { line: shown, why }),
        }
    }
    // a refused line gives its entry the usual key again, which may clash with another line: so this goes on until nothing clashes
    loop {
        let now = |i: usize| {
            wanted
                .iter()
                .find(|w| w.at == i)
                .map_or(known[i].key.as_ref(), |w| w.key.as_ref())
        };
        let clash = wanted.iter().rposition(|w| {
            w.key.as_ref().is_some_and(|s| {
                frame.contains(s) || (0..known.len()).any(|i| i != w.at && now(i) == Some(s))
            })
        });
        let Some(position) = clash else {
            break;
        };
        let gone = wanted.remove(position);
        refused.push(Refused {
            line: gone.line,
            why: Why::Taken,
        });
    }
    for w in wanted {
        let id = &known[w.at].id;
        for menu in &mut bar.menus {
            each(&mut menu.items, &mut |e| {
                if &e.id == id {
                    e.shortcut = w.key.clone();
                }
            });
        }
    }
    refused
}
