// =============================================================================
// EH3D-PHOENIX-PNP - src/gui/ribbon.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! What the ribbon of the window holds, without the window. The ribbon has four views (prepare, produce, machine and tools); each one shows its own captioned groups of buttons, every
//! button with its words, and only what can be done at that moment: a button that would do nothing is not there. The general stop is not part of this list: the window draws it first in
//! every view. What does not exist yet is not in the ribbon either; `NOT_YET` lists it for a window of its own.

use super::cmdpanel::Command;
use super::docking;
use super::glyphs::Glyph;
use super::texts::{tr, Text};
use super::toolbox::Tool;
use crate::error::Lang;

/// A word of the ribbon in the eight languages, in the order of `Lang::ALL`: en es de fr it ja zh pt.
pub type Word = [&'static str; 8];

/// The word in a language.
pub fn say(word: &Word, lang: Lang) -> &'static str {
    word[lang as usize]
}

/// The four views of the ribbon.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum View {
    #[default]
    Prepare,
    Produce,
    Machine,
    Tools,
}

impl View {
    pub const ALL: [View; 4] = [View::Prepare, View::Produce, View::Machine, View::Tools];

    /// The name of the view on the command line (`--view`).
    pub fn key(self) -> &'static str {
        match self {
            View::Prepare => "prepare",
            View::Produce => "produce",
            View::Machine => "machine",
            View::Tools => "tools",
        }
    }

    pub fn from_key(text: &str) -> Option<View> {
        let t = text.trim().to_ascii_lowercase();
        View::ALL.into_iter().find(|v| v.key() == t)
    }

    pub fn word(self) -> &'static Word {
        match self {
            View::Prepare => &W_PREPARE,
            View::Produce => &W_PRODUCE,
            View::Machine => &W_MACHINE,
            View::Tools => &W_TOOLS,
        }
    }

    pub fn glyph(self) -> Glyph {
        match self {
            View::Prepare => Glyph::Prepare,
            View::Produce => Glyph::Produce,
            View::Machine => Glyph::Gantry,
            View::Tools => Glyph::Wrench,
        }
    }

    /// The arrangement of panels that goes with the view; the views of the machine and of the tools keep the one in use.
    pub fn workspace(self) -> Option<&'static str> {
        match self {
            View::Prepare => Some("Setup"),
            View::Produce => Some("Run"),
            View::Machine | View::Tools => None,
        }
    }

    /// The panel that comes to the front when the view is chosen.
    pub fn front_panel(self) -> &'static str {
        match self {
            View::Prepare => docking::BOARD_VIEW,
            View::Produce => docking::JOB,
            View::Machine => docking::MACHINE,
            View::Tools => docking::TOOLS,
        }
    }
}

/// The samples the ribbon offers.
pub use super::docking::SampleKind;

/// What a button does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    Show(View),
    Open,
    Sample(SampleKind),
    Paths,
    Save,
    Undo,
    Plan,
    Start,
    Pause,
    Step,
    Reset,
    CopyReport,
    /// Show a panel and bring it to the front.
    Panel(&'static str),
    /// Open a tool of the Tools panel.
    Tool(Tool),
    FitView,
    ToggleTheme,
    Guide,
    NotYet,
}

/// The colour of the drawing of a button: each family has its own, so that it is found at a glance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tint {
    Plain,
    Accent,
    Amber,
    Green,
    Blue,
    Violet,
    Red,
}

/// A tall button with the words under the drawing, or a short one with the words beside it (two of them make a column).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Size {
    Big,
    Small,
}

/// The words of a button: a word of the ribbon, or one the window already has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Label {
    Word(&'static Word),
    Text(Text),
}

impl Label {
    pub fn get(self, lang: Lang) -> &'static str {
        match self {
            Label::Word(w) => say(w, lang),
            Label::Text(t) => tr(t, lang),
        }
    }
}

/// A button of the ribbon. One with entries in `menu` opens a list; the others do `act`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub label: Label,
    /// The longer words shown under the pointer.
    pub hint: Option<Label>,
    pub glyph: Glyph,
    pub tint: Tint,
    pub size: Size,
    pub act: Option<Act>,
    pub menu: Vec<(Label, Act)>,
    /// The main action of the view.
    pub primary: bool,
    /// In use now.
    pub on: bool,
}

/// A captioned group of buttons.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    pub caption: &'static Word,
    pub items: Vec<Item>,
}

/// What decides which buttons are there.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Facts {
    pub view: View,
    pub can_plan: bool,
    pub can_run: bool,
    /// A paused or stopped job can go on.
    pub resumable: bool,
    pub running: bool,
    pub can_step: bool,
    pub has_job: bool,
    pub can_export: bool,
    pub can_undo: bool,
    /// The view of the board was moved or zoomed.
    pub view_moved: bool,
    pub problems: bool,
    pub light: bool,
    pub guide_open: bool,
}

fn big(word: &'static Word, glyph: Glyph, tint: Tint, act: Act) -> Item {
    Item {
        label: Label::Word(word),
        hint: None,
        glyph,
        tint,
        size: Size::Big,
        act: Some(act),
        menu: Vec::new(),
        primary: false,
        on: false,
    }
}

fn small(word: &'static Word, glyph: Glyph, tint: Tint, act: Act) -> Item {
    Item {
        size: Size::Small,
        ..big(word, glyph, tint, act)
    }
}

impl Item {
    fn hint(mut self, text: Text) -> Item {
        self.hint = Some(Label::Text(text));
        self
    }

    fn primary(mut self) -> Item {
        self.primary = true;
        self
    }

    fn on(mut self, on: bool) -> Item {
        self.on = on;
        self
    }

    fn list(mut self, entries: Vec<(Label, Act)>) -> Item {
        self.act = None;
        self.menu = entries;
        self
    }
}

/// The families of the tools of the Tools panel, in the order they are listed. The three tools of the camera have the Camera panel.
pub const TOOL_FAMILIES: [(&Word, Glyph, &[Tool]); 4] = [
    (
        &W_BOARDS_LISTS,
        Glyph::Table,
        &[
            Tool::Bom,
            Tool::BomMerge,
            Tool::ImportAssembler,
            Tool::Compare,
            Tool::PartsDiff,
            Tool::ConfigDiff,
            Tool::BoardStats,
            Tool::Preview,
            Tool::Polarity,
            Tool::Panel,
            Tool::PanelFids,
        ],
    ),
    (
        &W_FEEDERS_STOCK,
        Glyph::Reel,
        &[
            Tool::Feeders,
            Tool::FeederCheck,
            Tool::FeederSlots,
            Tool::FeederDeplete,
            Tool::FeederRefill,
            Tool::Stock,
            Tool::Setup,
            Tool::ReelRunway,
            Tool::TapeSteps,
        ],
    ),
    (
        &W_CALIBRATION,
        Glyph::Target,
        &[
            Tool::Backlash,
            Tool::Runout,
            Tool::NozzleLife,
            Tool::NozzleCompare,
            Tool::NozzleZ,
            Tool::FidCheck,
        ],
    ),
    (
        &W_PRODUCTION,
        Glyph::Chart,
        &[
            Tool::Queue,
            Tool::QueueStock,
            Tool::QueueChangeover,
            Tool::Journal,
            Tool::Runs,
            Tool::ShiftOee,
            Tool::Hotspots,
            Tool::Inspect,
            Tool::AsideSheet,
            Tool::JobDiff,
            Tool::ServerMachine,
        ],
    ),
];

/// The commands that help to prepare a job: they are in the view of the tools.
pub const ASSISTANTS: [Command; 7] = [
    Command::ImportOpenpnp,
    Command::Assist,
    Command::TestBoardGen,
    Command::ToolpathHash,
    Command::Equivalents,
    Command::GerberPaste,
    Command::ReelCode,
];

/// The commands that calibrate: they are in the view of the machine.
pub const CALIBRATIONS: [Command; 4] = [
    Command::AlignIterate,
    Command::VacuumCalibrate,
    Command::HeightMap,
    Command::DragPlan,
];

fn command_entry(command: Command) -> (Label, Act) {
    (Label::Text(command.title()), Act::Panel(command.panel_id()))
}

fn command_button(word: &'static Word, glyph: Glyph, tint: Tint, command: Command) -> Item {
    big(word, glyph, tint, Act::Panel(command.panel_id())).hint(command.title())
}

/// The group of the four views.
fn views(now: View) -> Group {
    Group {
        caption: &C_VIEWS,
        items: View::ALL
            .into_iter()
            .map(|v| {
                let tint = if v == now { Tint::Accent } else { Tint::Plain };
                big(v.word(), v.glyph(), tint, Act::Show(v)).on(v == now)
            })
            .collect(),
    }
}

fn plan_item(f: &Facts) -> Option<Item> {
    f.can_plan
        .then(|| big(&W_PLAN, Glyph::Route, Tint::Blue, Act::Plan).hint(Text::Plan))
}

fn save_item(f: &Facts) -> Option<Item> {
    f.can_export
        .then(|| big(&W_SAVE, Glyph::SaveOut, Tint::Blue, Act::Save).hint(Text::SaveFiles))
}

fn prepare_groups(f: &Facts) -> Vec<Group> {
    let sample = |kind, text: Text| (Label::Text(text), Act::Sample(kind));
    let mut files = vec![
        big(&W_OPEN, Glyph::OpenFiles, Tint::Amber, Act::Open).hint(Text::Load),
        big(&W_EXAMPLES, Glyph::Example, Tint::Green, Act::Open)
            .hint(Text::Sample)
            .list(vec![
                (Label::Word(&W_SAMPLE_BOARD), Act::Sample(SampleKind::Board)),
                sample(SampleKind::Mini, Text::SampleMini),
                sample(SampleKind::Files, Text::SampleFiles),
                sample(SampleKind::Large, Text::SampleLarge),
            ]),
        big(&W_PATHS, Glyph::Paths, Tint::Plain, Act::Paths).hint(Text::OutFolder),
    ];
    files.extend(save_item(f));
    if f.can_undo {
        files.push(big(&W_UNDO, Glyph::Undo, Tint::Plain, Act::Undo));
    }
    let panel = |word, glyph, tint, id| small(word, glyph, tint, Act::Panel(id));
    let data = vec![
        panel(&W_PARTS, Glyph::Chip, Tint::Green, docking::PARTS),
        panel(&W_FEEDERS, Glyph::Reel, Tint::Blue, docking::FEEDERS),
        panel(
            &W_PACKAGES,
            Glyph::Footprint,
            Tint::Violet,
            docking::PACKAGES,
        ),
        panel(&W_PANELS, Glyph::PanelArray, Tint::Violet, docking::PANELS),
        panel(&W_BOARDS, Glyph::BoardStack, Tint::Green, docking::BOARDS),
        panel(
            &W_LOAD_SHEET,
            Glyph::Checklist,
            Tint::Amber,
            docking::LOAD_SHEET,
        ),
        panel(
            &W_ATTACHMENTS,
            Glyph::Clip,
            Tint::Plain,
            docking::ATTACHMENTS,
        ),
    ];
    let mut check: Vec<Item> = plan_item(f).into_iter().collect();
    if let Some(first) = check.first_mut() {
        first.primary = true;
    }
    if f.problems {
        check.push(big(
            &W_PROBLEMS,
            Glyph::Alert,
            Tint::Amber,
            Act::Panel(docking::PROBLEMS),
        ));
    }
    vec![
        Group {
            caption: &C_FILES,
            items: files,
        },
        Group {
            caption: &C_BOARD_DATA,
            items: data,
        },
        Group {
            caption: &C_PLAN,
            items: check,
        },
    ]
}

fn produce_groups(f: &Facts) -> Vec<Group> {
    let mut job: Vec<Item> = plan_item(f).into_iter().collect();
    if f.can_run && !f.running {
        let word = if f.resumable { &W_RESUME } else { &W_START };
        job.push(big(word, Glyph::Play, Tint::Green, Act::Start).primary());
    }
    if f.running {
        job.push(big(&W_PAUSE, Glyph::Pause, Tint::Amber, Act::Pause).primary());
    }
    if f.can_step {
        job.push(big(&W_STEP, Glyph::Step, Tint::Blue, Act::Step).hint(Text::Step));
    }
    if f.has_job {
        job.push(big(&W_RESET, Glyph::Restart, Tint::Red, Act::Reset).hint(Text::Reset));
    }
    let panel = |word, glyph, tint, id| small(word, glyph, tint, Act::Panel(id));
    let mut follow = vec![
        panel(&W_JOB, Glyph::Checklist, Tint::Green, docking::JOB),
        panel(
            &W_BOARD_VIEW,
            Glyph::Example,
            Tint::Green,
            docking::BOARD_VIEW,
        ),
        panel(&W_PROBLEMS, Glyph::Alert, Tint::Amber, docking::PROBLEMS),
        panel(&W_LOG, Glyph::Terminal, Tint::Plain, docking::CONSOLE),
        panel(
            &W_LOAD_SHEET,
            Glyph::Table,
            Tint::Amber,
            docking::LOAD_SHEET,
        ),
    ];
    if f.has_job {
        follow.push(
            small(&W_COPY_REPORT, Glyph::CopyText, Tint::Blue, Act::CopyReport)
                .hint(Text::CopyReport),
        );
    }
    vec![
        Group {
            caption: &C_JOB,
            items: job,
        },
        Group {
            caption: &C_FOLLOW,
            items: follow,
        },
        Group {
            caption: &C_RESULTS,
            items: save_item(f).into_iter().collect(),
        },
    ]
}

fn machine_groups() -> Vec<Group> {
    let panel = |word, glyph, tint, id| big(word, glyph, tint, Act::Panel(id));
    let mut calibrate: Vec<(Label, Act)> = CALIBRATIONS.into_iter().map(command_entry).collect();
    calibrate.extend(
        [Tool::Backlash, Tool::Runout, Tool::NozzleZ]
            .into_iter()
            .map(|t| (Label::Text(t.text()), Act::Tool(t))),
    );
    vec![
        Group {
            caption: &C_MACHINE,
            items: vec![
                panel(&W_SETTINGS, Glyph::Sliders, Tint::Plain, docking::MACHINE),
                panel(&W_CAMERA, Glyph::Camera, Tint::Blue, docking::CAMERA),
                panel(&W_NODES, Glyph::Nodes, Tint::Violet, docking::NODES),
                panel(&W_SLOTS, Glyph::SlotRail, Tint::Green, docking::SLOTS),
            ],
        },
        Group {
            caption: &C_DRIVER,
            items: vec![
                command_button(
                    &W_PROFILE,
                    Glyph::DriverCheck,
                    Tint::Green,
                    Command::DriverCheck,
                ),
                command_button(
                    &W_TEST,
                    Glyph::DriverTest,
                    Tint::Violet,
                    Command::DriverTest,
                ),
                command_button(&W_RUN, Glyph::DriverRun, Tint::Blue, Command::DriverRun),
            ],
        },
        Group {
            caption: &C_FIRST_START,
            items: vec![
                command_button(&W_SAFETY, Glyph::Shield, Tint::Red, Command::SafetyReplay),
                command_button(&W_HOMING, Glyph::Home, Tint::Amber, Command::HomingRepeat),
                command_button(&W_BRINGUP, Glyph::Power, Tint::Green, Command::Bringup),
            ],
        },
        Group {
            caption: &C_CALIBRATE,
            items: vec![big(&W_CALIBRATE, Glyph::Target, Tint::Blue, Act::NotYet).list(calibrate)],
        },
    ]
}

fn tools_groups() -> Vec<Group> {
    let families = TOOL_FAMILIES
        .into_iter()
        .map(|(word, glyph, tools)| {
            let entries = tools
                .iter()
                .map(|t| (Label::Text(t.text()), Act::Tool(*t)))
                .collect();
            big(word, glyph, Tint::Blue, Act::NotYet).list(entries)
        })
        .collect();
    vec![
        Group {
            caption: &C_TOOLS,
            items: families,
        },
        Group {
            caption: &C_ASSISTANTS,
            items: vec![
                big(&W_ASSISTANTS, Glyph::Wand, Tint::Violet, Act::NotYet)
                    .list(ASSISTANTS.into_iter().map(command_entry).collect()),
                big(
                    &W_SERVER,
                    Glyph::Server,
                    Tint::Green,
                    Act::Panel(docking::MACHINE),
                ),
                big(&W_LATER, Glyph::Later, Tint::Plain, Act::NotYet),
            ],
        },
    ]
}

/// The groups of the ribbon for what is going on: the four views, those of the view in use and the window. A group with nothing in it is left out.
pub fn groups(f: &Facts) -> Vec<Group> {
    let mut out = vec![views(f.view)];
    out.extend(match f.view {
        View::Prepare => prepare_groups(f),
        View::Produce => produce_groups(f),
        View::Machine => machine_groups(),
        View::Tools => tools_groups(),
    });
    let mut window = Vec::new();
    if f.view_moved {
        window.push(small(&W_FIT, Glyph::FitScreen, Tint::Blue, Act::FitView).hint(Text::FitView));
    }
    let (word, glyph) = if f.light {
        (&W_DARK, Glyph::Moon)
    } else {
        (&W_LIGHT, Glyph::Sun)
    };
    window.push(small(word, glyph, Tint::Plain, Act::ToggleTheme));
    window.push(small(&W_GUIDE, Glyph::Question, Tint::Plain, Act::Guide).on(f.guide_open));
    out.push(Group {
        caption: &C_WINDOW,
        items: window,
    });
    out.retain(|g| !g.items.is_empty());
    out
}

/// What is not in the program yet (`docs/NOT_YET.md`), in short words: it is listed in a window of its own, turned off.
pub const NOT_YET: [Word; 12] = [
    [
        "Connect to a real controller (serial or network)",
        "Conectar a un controlador real (serie o red)",
        "Echte Steuerung anbinden (seriell oder Netz)",
        "Connecter un contrôleur réel (série ou réseau)",
        "Collegare un controller reale (seriale o rete)",
        "実機コントローラーへの接続(シリアル/ネットワーク)",
        "连接真实控制器(串口或网络)",
        "Ligar a um controlador real (série ou rede)",
    ],
    [
        "Real nodes of the head and of the feeders",
        "Nodos reales del cabezal y de los alimentadores",
        "Echte Knoten für Kopf und Zuführungen",
        "Nœuds réels de la tête et des chargeurs",
        "Nodi reali della testa e degli alimentatori",
        "ヘッドとフィーダーの実ノード",
        "贴装头和供料器的真实节点",
        "Nós reais da cabeça e dos alimentadores",
    ],
    [
        "Live camera",
        "Cámara en directo",
        "Live-Kamera",
        "Caméra en direct",
        "Telecamera dal vivo",
        "ライブカメラ",
        "实时相机",
        "Câmara em direto",
    ],
    [
        "Move the head with the keys",
        "Mover el cabezal con las teclas",
        "Kopf mit den Tasten verfahren",
        "Déplacer la tête au clavier",
        "Muovere la testa con i tasti",
        "キー操作でヘッドを移動",
        "用按键移动贴装头",
        "Mover a cabeça com as teclas",
    ],
    [
        "Dispense solder paste",
        "Dispensar pasta de soldadura",
        "Lotpaste dosieren",
        "Déposer la pâte à braser",
        "Dosare la pasta saldante",
        "はんだペーストの塗布",
        "点焊锡膏",
        "Dispensar pasta de solda",
    ],
    [
        "Authorise a job of the server from the window",
        "Autorizar un trabajo del servidor desde la ventana",
        "Serverauftrag im Fenster freigeben",
        "Autoriser un travail du serveur depuis la fenêtre",
        "Autorizzare un lavoro del server dalla finestra",
        "ウィンドウからサーバーのジョブを承認",
        "在窗口中授权服务器作业",
        "Autorizar um trabalho do servidor na janela",
    ],
    [
        "Height map applied to the placements of a job",
        "Mapa de alturas aplicado a las colocaciones",
        "Höhenkarte beim Bestücken anwenden",
        "Carte des hauteurs appliquée aux poses",
        "Mappa delle altezze applicata ai piazzamenti",
        "実装への高さマップの適用",
        "将高度图用于贴装",
        "Mapa de alturas aplicado às colocações",
    ],
    [
        "Pick places of a drag feeder in the plan",
        "Puntos de toma de un alimentador de arrastre en el plan",
        "Abholorte eines Schleppfeeders im Plan",
        "Points de prise d'un chargeur à traction dans le plan",
        "Punti di prelievo di un alimentatore a trascinamento nel piano",
        "ドラッグフィーダーの吸着位置を計画に反映",
        "在计划中使用拖料供料器的取料点",
        "Pontos de recolha de um alimentador de arrasto no plano",
    ],
    [
        "Marks next to a part, read in the window",
        "Marcas junto a una pieza, leídas en la ventana",
        "Marken am Bauteil im Fenster lesen",
        "Repères locaux lus dans la fenêtre",
        "Riferimenti locali letti nella finestra",
        "部品近傍のマークをウィンドウで読み取り",
        "在窗口中读取元件旁的标记",
        "Marcas junto a uma peça, lidas na janela",
    ],
    [
        "Variants of a board from the design program",
        "Variantes de una placa desde el programa de diseño",
        "Varianten aus dem Entwurfsprogramm",
        "Variantes venant du logiciel de conception",
        "Varianti dal programma di progettazione",
        "設計ツールからの基板バリアント",
        "从设计软件获取电路板变体",
        "Variantes de uma placa a partir do programa de desenho",
    ],
    [
        "Write a machine file for OpenPnP",
        "Escribir un fichero de máquina para OpenPnP",
        "Maschinendatei für OpenPnP schreiben",
        "Écrire un fichier machine pour OpenPnP",
        "Scrivere un file macchina per OpenPnP",
        "OpenPnP用マシンファイルの書き出し",
        "写出 OpenPnP 机器文件",
        "Escrever um ficheiro de máquina para o OpenPnP",
    ],
    [
        "Real light tower and door interlocks",
        "Torre de luces y enclavamientos reales",
        "Echte Signalsäule und Türschalter",
        "Colonne lumineuse et verrouillages réels",
        "Torretta luminosa e interblocchi reali",
        "実際の表示灯とインターロック",
        "真实的指示灯塔和门联锁",
        "Torre de luzes e encravamentos reais",
    ],
];

// the windows of the ribbon
pub const W_PATHS_TITLE: Word = [
    "Files and output folder",
    "Archivos y carpeta de salida",
    "Dateien und Ausgabeordner",
    "Fichiers et dossier de sortie",
    "File e cartella di uscita",
    "ファイルと出力フォルダー",
    "文件和输出文件夹",
    "Ficheiros e pasta de saída",
];
pub const W_NOT_YET_TITLE: Word = [
    "Not available yet",
    "Aún no disponible",
    "Noch nicht verfügbar",
    "Pas encore disponible",
    "Non ancora disponibile",
    "まだ利用できません",
    "尚未提供",
    "Ainda não disponível",
];
pub const W_NOT_YET_HINT: Word = [
    "Planned and not in this version. Nothing here can be pressed.",
    "Previsto y todavía no incluido en esta versión. Nada de aquí se puede pulsar.",
    "Geplant, aber nicht in dieser Version. Nichts davon lässt sich anklicken.",
    "Prévu mais absent de cette version. Rien ici ne peut être activé.",
    "Previsto ma non presente in questa versione. Nulla qui si può premere.",
    "予定されていますが、この版にはありません。ここは押せません。",
    "已列入计划,本版本尚未提供。此处按钮无法点击。",
    "Previsto mas ainda não incluído nesta versão. Nada aqui pode ser premido.",
];
pub const W_CLOSE: Word = [
    "Close",
    "Cerrar",
    "Schließen",
    "Fermer",
    "Chiudi",
    "閉じる",
    "关闭",
    "Fechar",
];
pub const W_SAFETY_STOP: Word = [
    "Always at hand",
    "Siempre a mano",
    "Immer griffbereit",
    "Toujours à portée",
    "Sempre a portata",
    "常時使用可能",
    "随时可用",
    "Sempre à mão",
];
pub const W_ASCENDING: Word = [
    "Ascending",
    "Ascendente",
    "Aufsteigend",
    "Croissant",
    "Crescente",
    "昇順",
    "升序",
    "Ascendente",
];
pub const W_DESCENDING: Word = [
    "Descending",
    "Descendente",
    "Absteigend",
    "Décroissant",
    "Decrescente",
    "降順",
    "降序",
    "Descendente",
];
pub const W_LOAD_BOARD: Word = [
    "Load the example board",
    "Cargar la placa de ejemplo",
    "Beispielplatine laden",
    "Charger la carte d'exemple",
    "Carica la scheda di esempio",
    "サンプル基板を読み込む",
    "载入示例电路板",
    "Carregar a placa de exemplo",
];
pub const W_EMPTY_TITLE: Word = [
    "No board loaded",
    "No hay ninguna placa cargada",
    "Keine Platine geladen",
    "Aucune carte chargée",
    "Nessuna scheda caricata",
    "基板が読み込まれていません",
    "尚未载入电路板",
    "Nenhuma placa carregada",
];

// the captions of the groups
pub const C_VIEWS: Word = [
    "Views",
    "Vistas",
    "Ansichten",
    "Vues",
    "Viste",
    "ビュー",
    "视图",
    "Vistas",
];
pub const C_FILES: Word = [
    "Files",
    "Archivos",
    "Dateien",
    "Fichiers",
    "File",
    "ファイル",
    "文件",
    "Ficheiros",
];
pub const C_BOARD_DATA: Word = [
    "Board data",
    "Datos de la placa",
    "Platinendaten",
    "Données de la carte",
    "Dati della scheda",
    "基板データ",
    "电路板数据",
    "Dados da placa",
];
pub const C_PLAN: Word = [
    "Plan", "Plan", "Plan", "Plan", "Piano", "計画", "计划", "Plano",
];
pub const C_JOB: Word = [
    "Job (simulated)",
    "Trabajo (simulado)",
    "Auftrag (simuliert)",
    "Travail (simulé)",
    "Lavoro (simulato)",
    "ジョブ(模擬)",
    "作业(仿真)",
    "Trabalho (simulado)",
];
pub const C_FOLLOW: Word = [
    "Follow",
    "Seguimiento",
    "Verfolgen",
    "Suivi",
    "Controllo",
    "確認",
    "跟踪",
    "Acompanhar",
];
pub const C_RESULTS: Word = [
    "Results",
    "Resultados",
    "Ergebnisse",
    "Résultats",
    "Risultati",
    "結果",
    "结果",
    "Resultados",
];
pub const C_MACHINE: Word = [
    "Machine",
    "Máquina",
    "Maschine",
    "Machine",
    "Macchina",
    "マシン",
    "机器",
    "Máquina",
];
pub const C_DRIVER: Word = [
    "Driver (simulated)",
    "Controlador (simulado)",
    "Treiber (simuliert)",
    "Pilote (simulé)",
    "Driver (simulato)",
    "ドライバー(模擬)",
    "驱动(仿真)",
    "Controlador (simulado)",
];
pub const C_FIRST_START: Word = [
    "First start",
    "Puesta en marcha",
    "Inbetriebnahme",
    "Mise en service",
    "Primo avvio",
    "初回起動",
    "首次启动",
    "Arranque inicial",
];
pub const C_CALIBRATE: Word = [
    "Calibrate",
    "Calibrar",
    "Kalibrieren",
    "Étalonner",
    "Calibrare",
    "較正",
    "校准",
    "Calibrar",
];
pub const C_TOOLS: Word = [
    "Tools",
    "Herramientas",
    "Werkzeuge",
    "Outils",
    "Strumenti",
    "ツール",
    "工具",
    "Ferramentas",
];
pub const C_ASSISTANTS: Word = [
    "More",
    "Más",
    "Mehr",
    "Plus",
    "Altro",
    "その他",
    "更多",
    "Mais",
];
pub const C_WINDOW: Word = [
    "Window",
    "Ventana",
    "Fenster",
    "Fenêtre",
    "Finestra",
    "ウィンドウ",
    "窗口",
    "Janela",
];

// the words of the buttons
pub const W_PREPARE: Word = [
    "Prepare",
    "Preparar",
    "Rüsten",
    "Préparer",
    "Prepara",
    "準備",
    "准备",
    "Preparar",
];
pub const W_PRODUCE: Word = [
    "Produce", "Producir", "Fertigen", "Produire", "Produci", "生産", "生产", "Produzir",
];
pub const W_MACHINE: Word = [
    "Machine",
    "Máquina",
    "Maschine",
    "Machine",
    "Macchina",
    "マシン",
    "机器",
    "Máquina",
];
pub const W_TOOLS: Word = [
    "Tools",
    "Utilidades",
    "Werkzeuge",
    "Outils",
    "Strumenti",
    "ツール",
    "工具",
    "Utilitários",
];
pub const W_OPEN: Word = [
    "Open", "Abrir", "Öffnen", "Ouvrir", "Apri", "開く", "打开", "Abrir",
];
pub const W_EXAMPLES: Word = [
    "Examples",
    "Ejemplos",
    "Beispiele",
    "Exemples",
    "Esempi",
    "サンプル",
    "示例",
    "Exemplos",
];
pub const W_SAMPLE_BOARD: Word = [
    "Controller board (86 parts)",
    "Placa controladora (86 piezas)",
    "Steuerplatine (86 Teile)",
    "Carte contrôleur (86 composants)",
    "Scheda di controllo (86 parti)",
    "制御基板(86部品)",
    "控制板(86个元件)",
    "Placa controladora (86 peças)",
];
pub const W_PATHS: Word = [
    "Paths", "Rutas", "Pfade", "Chemins", "Percorsi", "パス", "路径", "Caminhos",
];
pub const W_SAVE: Word = [
    "Save plan",
    "Guardar plan",
    "Plan speichern",
    "Enregistrer",
    "Salva piano",
    "計画を保存",
    "保存计划",
    "Guardar plano",
];
pub const W_UNDO: Word = [
    "Undo",
    "Deshacer",
    "Rückgängig",
    "Annuler",
    "Annulla",
    "元に戻す",
    "撤销",
    "Anular",
];
pub const W_PARTS: Word = [
    "Parts",
    "Piezas",
    "Bauteile",
    "Composants",
    "Parti",
    "部品",
    "元件",
    "Peças",
];
pub const W_FEEDERS: Word = [
    "Feeders",
    "Alimentadores",
    "Zuführungen",
    "Chargeurs",
    "Alimentatori",
    "フィーダー",
    "供料器",
    "Alimentadores",
];
pub const W_PACKAGES: Word = [
    "Packages",
    "Encapsulados",
    "Gehäuse",
    "Boîtiers",
    "Package",
    "パッケージ",
    "封装",
    "Encapsulamentos",
];
pub const W_PANELS: Word = [
    "Panel",
    "Panel",
    "Nutzen",
    "Flan",
    "Pannello",
    "面付け",
    "拼板",
    "Painel",
];
pub const W_BOARDS: Word = [
    "Boards",
    "Placas",
    "Platinen",
    "Cartes",
    "Schede",
    "基板",
    "电路板",
    "Placas",
];
pub const W_LOAD_SHEET: Word = [
    "Load sheet",
    "Hoja de carga",
    "Rüstliste",
    "Chargement",
    "Foglio di carico",
    "段取り表",
    "装料表",
    "Folha de carga",
];
pub const W_ATTACHMENTS: Word = [
    "Attachments",
    "Adjuntos",
    "Anhänge",
    "Pièces jointes",
    "Allegati",
    "添付",
    "附件",
    "Anexos",
];
pub const W_PLAN: Word = [
    "Plan",
    "Planificar",
    "Planen",
    "Planifier",
    "Pianifica",
    "計画",
    "规划",
    "Planear",
];
pub const W_PROBLEMS: Word = [
    "Problems",
    "Problemas",
    "Probleme",
    "Problèmes",
    "Problemi",
    "問題",
    "问题",
    "Problemas",
];
pub const W_START: Word = [
    "Start",
    "Iniciar",
    "Starten",
    "Démarrer",
    "Avvia",
    "開始",
    "开始",
    "Iniciar",
];
pub const W_RESUME: Word = [
    "Resume",
    "Reanudar",
    "Fortsetzen",
    "Reprendre",
    "Riprendi",
    "再開",
    "继续",
    "Retomar",
];
pub const W_PAUSE: Word = [
    "Pause",
    "Pausa",
    "Pause",
    "Pause",
    "Pausa",
    "一時停止",
    "暂停",
    "Pausa",
];
pub const W_STEP: Word = [
    "One step",
    "Un paso",
    "Ein Schritt",
    "Un pas",
    "Un passo",
    "1ステップ",
    "单步",
    "Um passo",
];
pub const W_RESET: Word = [
    "Restart",
    "Reiniciar",
    "Neu starten",
    "Recommencer",
    "Ricomincia",
    "リセット",
    "重置",
    "Reiniciar",
];
pub const W_JOB: Word = [
    "Job",
    "Trabajo",
    "Auftrag",
    "Travail",
    "Lavoro",
    "ジョブ",
    "作业",
    "Trabalho",
];
pub const W_BOARD_VIEW: Word = [
    "Board view",
    "Vista de placa",
    "Platinenansicht",
    "Vue carte",
    "Vista scheda",
    "基板表示",
    "板视图",
    "Vista da placa",
];
pub const W_LOG: Word = [
    "Console",
    "Consola",
    "Konsole",
    "Console",
    "Console",
    "コンソール",
    "控制台",
    "Consola",
];
pub const W_COPY_REPORT: Word = [
    "Copy report",
    "Copiar informe",
    "Bericht kopieren",
    "Copier rapport",
    "Copia rapporto",
    "報告をコピー",
    "复制报告",
    "Copiar relatório",
];
pub const W_SETTINGS: Word = [
    "Settings",
    "Ajustes",
    "Einstellungen",
    "Réglages",
    "Impostazioni",
    "設定",
    "设置",
    "Definições",
];
pub const W_CAMERA: Word = [
    "Camera",
    "Cámara",
    "Kamera",
    "Caméra",
    "Telecamera",
    "カメラ",
    "相机",
    "Câmara",
];
pub const W_NODES: Word = [
    "Nodes",
    "Nodos",
    "Knoten",
    "Nœuds",
    "Nodi",
    "ノード",
    "节点",
    "Nós",
];
pub const W_SLOTS: Word = [
    "Slots",
    "Ranuras",
    "Steckplätze",
    "Emplacements",
    "Slot",
    "スロット",
    "槽位",
    "Ranhuras",
];
pub const W_PROFILE: Word = [
    "Check profile",
    "Revisar perfil",
    "Profil prüfen",
    "Vérifier profil",
    "Controlla profilo",
    "プロファイル確認",
    "检查配置",
    "Verificar perfil",
];
pub const W_TEST: Word = [
    "Replay test",
    "Ensayo",
    "Testlauf",
    "Essai",
    "Prova",
    "テスト",
    "测试",
    "Ensaio",
];
pub const W_RUN: Word = [
    "Run driver",
    "Ejecutar",
    "Ausführen",
    "Exécuter",
    "Esegui",
    "実行",
    "运行",
    "Executar",
];
pub const W_SAFETY: Word = [
    "Safety",
    "Seguridad",
    "Sicherheit",
    "Sécurité",
    "Sicurezza",
    "安全",
    "安全",
    "Segurança",
];
pub const W_HOMING: Word = [
    "Homing",
    "Origen",
    "Referenzfahrt",
    "Origine",
    "Azzeramento",
    "原点復帰",
    "回零",
    "Origem",
];
pub const W_BRINGUP: Word = [
    "Bring-up",
    "Primer arranque",
    "Erststart",
    "Démarrage",
    "Avvio guidato",
    "立ち上げ",
    "启动步骤",
    "Primeiro arranque",
];
pub const W_CALIBRATE: Word = [
    "Calibrate",
    "Calibrar",
    "Kalibrieren",
    "Étalonner",
    "Calibra",
    "較正する",
    "校准",
    "Calibrar",
];
pub const W_BOARDS_LISTS: Word = [
    "Boards and lists",
    "Placas y listas",
    "Platinen, Listen",
    "Cartes et listes",
    "Schede e liste",
    "基板と部品表",
    "板和清单",
    "Placas e listas",
];
pub const W_FEEDERS_STOCK: Word = [
    "Feeders and stock",
    "Alimentadores",
    "Zuführungen",
    "Chargeurs, stock",
    "Alimentatori",
    "フィーダー在庫",
    "供料与库存",
    "Alimentadores",
];
pub const W_CALIBRATION: Word = [
    "Calibration",
    "Calibración",
    "Kalibrierung",
    "Étalonnage",
    "Calibrazione",
    "較正",
    "校准",
    "Calibração",
];
pub const W_PRODUCTION: Word = [
    "Production",
    "Producción",
    "Fertigung",
    "Production",
    "Produzione",
    "生産管理",
    "生产",
    "Produção",
];
pub const W_ASSISTANTS: Word = [
    "Assistants",
    "Asistentes",
    "Assistenten",
    "Assistants",
    "Assistenti",
    "アシスタント",
    "助手",
    "Assistentes",
];
pub const W_SERVER: Word = [
    "Server",
    "Servidor",
    "Server",
    "Serveur",
    "Server",
    "サーバー",
    "服务器",
    "Servidor",
];
pub const W_LATER: Word = [
    "Not yet",
    "Aún no",
    "Noch nicht",
    "Pas encore",
    "Non ancora",
    "未対応",
    "尚未提供",
    "Ainda não",
];
pub const W_FIT: Word = [
    "Fit view",
    "Ajustar vista",
    "Einpassen",
    "Ajuster vue",
    "Adatta vista",
    "全体表示",
    "适应窗口",
    "Ajustar vista",
];
pub const W_LIGHT: Word = [
    "Light theme",
    "Tema claro",
    "Helles Design",
    "Thème clair",
    "Tema chiaro",
    "明るい表示",
    "浅色主题",
    "Tema claro",
];
pub const W_DARK: Word = [
    "Dark theme",
    "Tema oscuro",
    "Dunkles Design",
    "Thème sombre",
    "Tema scuro",
    "暗い表示",
    "深色主题",
    "Tema escuro",
];
pub const W_GUIDE: Word = [
    "Guide",
    "Guía",
    "Anleitung",
    "Guide",
    "Guida",
    "ガイド",
    "向导",
    "Guia",
];

/// Every word and caption of the ribbon, for the tests.
pub fn all_words() -> Vec<&'static Word> {
    let mut out: Vec<&'static Word> = vec![
        &C_VIEWS,
        &C_FILES,
        &C_BOARD_DATA,
        &C_PLAN,
        &C_JOB,
        &C_FOLLOW,
        &C_RESULTS,
        &C_MACHINE,
        &C_DRIVER,
        &C_FIRST_START,
        &C_CALIBRATE,
        &C_TOOLS,
        &C_ASSISTANTS,
        &C_WINDOW,
        &W_PREPARE,
        &W_PRODUCE,
        &W_MACHINE,
        &W_TOOLS,
        &W_OPEN,
        &W_EXAMPLES,
        &W_SAMPLE_BOARD,
        &W_PATHS,
        &W_SAVE,
        &W_UNDO,
        &W_PARTS,
        &W_FEEDERS,
        &W_PACKAGES,
        &W_PANELS,
        &W_BOARDS,
        &W_LOAD_SHEET,
        &W_ATTACHMENTS,
        &W_PLAN,
        &W_PROBLEMS,
        &W_START,
        &W_RESUME,
        &W_PAUSE,
        &W_STEP,
        &W_RESET,
        &W_JOB,
        &W_BOARD_VIEW,
        &W_LOG,
        &W_COPY_REPORT,
        &W_SETTINGS,
        &W_CAMERA,
        &W_NODES,
        &W_SLOTS,
        &W_PROFILE,
        &W_TEST,
        &W_RUN,
        &W_SAFETY,
        &W_HOMING,
        &W_BRINGUP,
        &W_CALIBRATE,
        &W_BOARDS_LISTS,
        &W_FEEDERS_STOCK,
        &W_CALIBRATION,
        &W_PRODUCTION,
        &W_ASSISTANTS,
        &W_SERVER,
        &W_LATER,
        &W_FIT,
        &W_LIGHT,
        &W_DARK,
        &W_GUIDE,
    ];
    out.extend([
        &W_PATHS_TITLE,
        &W_NOT_YET_TITLE,
        &W_NOT_YET_HINT,
        &W_CLOSE,
        &W_SAFETY_STOP,
        &W_ASCENDING,
        &W_DESCENDING,
        &W_LOAD_BOARD,
        &W_EMPTY_TITLE,
    ]);
    out.extend(NOT_YET.iter());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn acts(f: &Facts) -> Vec<Act> {
        groups(f)
            .iter()
            .flat_map(|g| &g.items)
            .flat_map(|i| i.act.into_iter().chain(i.menu.iter().map(|(_, a)| *a)))
            .collect()
    }

    #[test]
    fn every_word_is_written_in_the_eight_languages() {
        for word in all_words() {
            for lang in Lang::ALL {
                assert!(!say(word, lang).trim().is_empty(), "{lang:?} {word:?}");
            }
        }
    }

    #[test]
    fn every_button_of_every_view_has_its_words_and_does_something() {
        for view in View::ALL {
            let facts = Facts {
                view,
                ..Facts::default()
            };
            for g in groups(&facts) {
                assert!(!g.items.is_empty(), "{view:?}");
                for item in &g.items {
                    for lang in Lang::ALL {
                        assert!(!item.label.get(lang).is_empty(), "{view:?} {item:?}");
                    }
                    assert_ne!(item.act.is_some(), !item.menu.is_empty(), "{item:?}");
                }
            }
        }
    }

    /// A button that would do nothing is not in the ribbon: it appears when it can be used.
    #[test]
    fn a_button_is_there_only_when_it_can_be_used() {
        let nothing = Facts {
            view: View::Produce,
            ..Facts::default()
        };
        let now = acts(&nothing);
        for act in [
            Act::Plan,
            Act::Start,
            Act::Pause,
            Act::Step,
            Act::Reset,
            Act::Save,
            Act::CopyReport,
            Act::FitView,
        ] {
            assert!(!now.contains(&act), "{act:?}");
        }
        let paused = Facts {
            can_plan: true,
            can_run: true,
            resumable: true,
            can_step: true,
            has_job: true,
            can_export: true,
            view_moved: true,
            ..nothing
        };
        let now = acts(&paused);
        for act in [
            Act::Plan,
            Act::Start,
            Act::Step,
            Act::Reset,
            Act::Save,
            Act::CopyReport,
            Act::FitView,
        ] {
            assert!(now.contains(&act), "{act:?}");
        }
        assert!(!now.contains(&Act::Pause));
        // while it runs, Pause takes the place of Start
        let running = acts(&Facts {
            running: true,
            ..paused
        });
        assert!(running.contains(&Act::Pause) && !running.contains(&Act::Start));
        let prepare = Facts::default();
        assert!(!acts(&prepare).contains(&Act::Undo));
        assert!(acts(&Facts {
            can_undo: true,
            ..prepare
        })
        .contains(&Act::Undo));
    }

    /// Every panel of the program that the ribbon names exists, and every command and tool can be reached from one of the views.
    #[test]
    fn the_four_views_reach_every_command_every_tool_and_the_panels_they_name() {
        let all: Vec<Act> = View::ALL
            .into_iter()
            .flat_map(|view| {
                acts(&Facts {
                    view,
                    problems: true,
                    ..Facts::default()
                })
            })
            .collect();
        let panels: Vec<String> = docking::panel_defs().into_iter().map(|d| d.id).collect();
        for act in &all {
            if let Act::Panel(id) = act {
                assert!(panels.iter().any(|p| p == id), "{id}");
            }
        }
        for command in Command::ALL {
            assert!(all.contains(&Act::Panel(command.panel_id())), "{command:?}");
        }
        let in_families: Vec<Tool> = TOOL_FAMILIES
            .iter()
            .flat_map(|(_, _, tools)| tools.iter().copied())
            .collect();
        for tool in in_families {
            assert!(all.contains(&Act::Tool(tool)), "{tool:?}");
        }
        for view in View::ALL {
            assert_eq!(View::from_key(view.key()), Some(view));
            assert!(panels.iter().any(|p| p == view.front_panel()));
        }
        assert_eq!(View::from_key("desk"), None);
    }
}
