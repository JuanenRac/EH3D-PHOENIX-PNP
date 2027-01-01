// =============================================================================
// EH3D-PHOENIX-PNP - src/gui/outside.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The files the window has written and somebody else changed since: a spreadsheet or an editor that saved over the report or the load sheet. What is remembered is a mark of the
//! content, not the date of the file, so a file that was only copied or touched is not taken for a changed one.

use crate::error::Lang;
use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

fn mark(bytes: &[u8]) -> u64 {
    let mut h = DefaultHasher::new();
    bytes.hash(&mut h);
    h.finish()
}

/// What each file held the last time the window wrote it.
#[derive(Debug, Default)]
pub struct Seen {
    files: HashMap<PathBuf, u64>,
}

impl Seen {
    /// Remembers what the file holds now; a file that cannot be read is forgotten.
    pub fn remember(&mut self, path: &Path) {
        match std::fs::read(path) {
            Ok(bytes) => {
                self.files.insert(path.to_path_buf(), mark(&bytes));
            }
            Err(_) => {
                self.files.remove(path);
            }
        }
    }

    /// Whether this window wrote or looked at the file before.
    pub fn knows(&self, path: &Path) -> bool {
        self.files.contains_key(path)
    }

    /// Whether the file holds something else than what was remembered. A file that was never remembered, or that is gone, has not changed: there is nothing to write over.
    pub fn changed(&self, path: &Path) -> bool {
        match (self.files.get(path), std::fs::read(path)) {
            (Some(known), Ok(bytes)) => *known != mark(&bytes),
            _ => false,
        }
    }
}

/// What the person is told when a save was not done because a file that is there cannot be read (another program holds it, or it is a folder).
pub fn unreadable(names: &str, lang: Lang) -> String {
    let text = match lang {
        Lang::En => "is there and cannot be read. Nothing was saved; close the program that holds it and save again",
        Lang::Es => "está ahí y no se puede leer. No se ha guardado nada; cierra el programa que lo tiene abierto y guarda otra vez",
        Lang::It => "è presente e non può essere letto. Non è stato salvato nulla; chiudi il programma che lo tiene aperto e salva di nuovo",
        Lang::De => "ist vorhanden und kann nicht gelesen werden. Nichts wurde gespeichert; schließe das Programm, das sie offen hält, und speichere erneut",
        Lang::Fr => "est présent et ne peut pas être lu. Rien n’a été enregistré ; fermez le programme qui le tient ouvert et enregistrez à nouveau",
        Lang::Pt => "está lá e não pode ser lido. Nada foi guardado; fecha o programa que o tem aberto e guarda outra vez",
        Lang::Zh => "已存在但无法读取。未保存任何内容；请关闭占用它的程序后重新保存",
        Lang::Ja => "は存在しますが読み取れません。何も保存していません。使用中のプログラムを閉じて、もう一度保存してください",
    };
    format!("{names}: {text}")
}

/// What the person is told when a save was not done because of files changed outside.
pub fn refusal(names: &str, lang: Lang) -> String {
    let text = match lang {
        Lang::En => "changed outside this window since it was written. Nothing was saved; save again to write over it",
        Lang::Es => "cambiado fuera de esta ventana desde que se escribió. No se ha guardado nada; guarda otra vez para sobrescribirlo",
        Lang::It => "modificato fuori da questa finestra da quando è stato scritto. Non è stato salvato nulla; salva di nuovo per sovrascriverlo",
        Lang::De => "seit dem Schreiben außerhalb dieses Fensters geändert. Nichts wurde gespeichert; erneut speichern, um es zu überschreiben",
        Lang::Fr => "modifié hors de cette fenêtre depuis son écriture. Rien n’a été enregistré ; enregistrez à nouveau pour l’écraser",
        Lang::Pt => "alterado fora desta janela desde que foi escrito. Nada foi guardado; guarde outra vez para o substituir",
        Lang::Zh => "写入后已在本窗口之外被修改。未保存任何内容；再次保存即可覆盖",
        Lang::Ja => "書き込んだ後にこのウィンドウの外で変更されました。何も保存していません。上書きするにはもう一度保存してください",
    };
    format!("{names}: {text}")
}
