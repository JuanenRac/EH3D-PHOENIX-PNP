// =============================================================================
// EH3D-PHOENIX-PNP - src/mechcheck.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// EH3D-PHOENIX-PNP - the mechanical causes of a bad accuracy.
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D). GPL-3.0-or-later.
//! A short checklist of the mechanical things that make a machine for placing parts inaccurate, to read before a calibration is blamed or the software is: belts, pulleys, rails, frame,
//! the board and its support, the nozzle, the vacuum, the cables, the camera and the feeders. It is part of the setup sheet, in the eight languages of the suite. Plain text: nothing is
//! read or written here and nothing moves a machine.

use crate::error::Lang;
use crate::msg8::pick;

/// The heading of the section.
pub const TITLE: [&str; 8] = [
    "Mechanical checks (before a calibration or the software is blamed)",
    "Comprobaciones mecánicas (antes de culpar a la calibración o al programa)",
    "Mechanische Prüfungen (bevor man die Kalibrierung oder die Software verantwortlich macht)",
    "Contrôles mécaniques (avant d'accuser l'étalonnage ou le logiciel)",
    "Controlli meccanici (prima di dare la colpa alla calibrazione o al software)",
    "機械の点検（キャリブレーションやソフトウェアを疑う前に）",
    "机械检查（在怪罪校准或软件之前）",
    "Verificações mecânicas (antes de culpar a calibração ou o programa)",
];

/// The checks, one row of eight texts each, in the order of `Lang::ALL`.
pub const CHECKS: [[&str; 8]; 10] = [
    [
        "The belts are tight, equally on both sides, and none slips on its pulley.",
        "Las correas están tensas, por igual en los dos lados, y ninguna patina en su polea.",
        "Die Riemen sind straff, auf beiden Seiten gleich, und keiner rutscht auf seiner Riemenscheibe.",
        "Les courroies sont tendues, de la même façon des deux côtés, et aucune ne glisse sur sa poulie.",
        "Le cinghie sono tese, allo stesso modo sui due lati, e nessuna slitta sulla sua puleggia.",
        "ベルトは両側で同じように張られ、プーリー上で滑るものはありません。",
        "皮带两侧张紧程度相同，没有任何一条在皮带轮上打滑。",
        "As correias estão tensas, por igual nos dois lados, e nenhuma patina na sua polia.",
    ],
    [
        "The set screws of the pulleys and the couplers are tight and sit on the flat of the shaft.",
        "Los tornillos de las poleas y de los acoples están apretados y apoyan en el plano del eje.",
        "Die Madenschrauben der Riemenscheiben und Kupplungen sind fest und sitzen auf der Abflachung der Welle.",
        "Les vis des poulies et des accouplements sont serrées et appuient sur le méplat de l'arbre.",
        "Le viti dei grani delle pulegge e dei giunti sono strette e poggiano sulla spianatura dell'albero.",
        "プーリーとカップリングの止めネジは締まっていて、軸の平面に当たっています。",
        "皮带轮和联轴器的紧定螺钉已拧紧，并顶在轴的平面上。",
        "Os parafusos das polias e dos acoplamentos estão apertados e apoiam no plano do veio.",
    ],
    [
        "The rails and the carriages move without play and without sticking, and the gantry is square.",
        "Los carriles y los carros se mueven sin holgura y sin atascarse, y el pórtico está a escuadra.",
        "Schienen und Schlitten laufen ohne Spiel und ohne Haken, und das Portal steht rechtwinklig.",
        "Les rails et les chariots bougent sans jeu et sans point dur, et le portique est d'équerre.",
        "Le guide e i carrelli si muovono senza gioco e senza impuntarsi, e il portale è squadrato.",
        "レールとキャリッジはがたつきや引っ掛かりなく動き、ガントリーは直角です。",
        "导轨和滑块运动时没有间隙也不卡滞，龙门架保持垂直。",
        "As calhas e os carros movem-se sem folga e sem prender, e o pórtico está em esquadria.",
    ],
    [
        "The frame is rigid and bolted, and stands on a flat table that does not bend.",
        "El bastidor es rígido y está atornillado, y se apoya en una mesa plana que no se flexa.",
        "Der Rahmen ist steif und verschraubt und steht auf einem ebenen Tisch, der sich nicht durchbiegt.",
        "Le châssis est rigide et boulonné, et repose sur une table plane qui ne fléchit pas.",
        "Il telaio è rigido e imbullonato e poggia su un tavolo piano che non flette.",
        "フレームは剛性があってボルトで固定され、たわまない平らな机の上に置かれています。",
        "机架刚性好并用螺栓固定，放在不会弯曲的平整桌面上。",
        "A estrutura é rígida e está aparafusada, e assenta numa mesa plana que não verga.",
    ],
    [
        "The board is held flat and does not lift or slide, and its supports are at the same height.",
        "La placa está sujeta plana, no se levanta ni se desliza, y sus apoyos están a la misma altura.",
        "Die Platine liegt flach, hebt sich nicht und rutscht nicht, und ihre Auflagen sind gleich hoch.",
        "La carte est tenue à plat, ne se soulève pas et ne glisse pas, et ses appuis sont à la même hauteur.",
        "La scheda è tenuta piana, non si solleva né scivola, e i suoi appoggi sono alla stessa altezza.",
        "基板は平らに固定されて浮いたりずれたりせず、支えの高さも揃っています。",
        "电路板被平整固定，不会翘起或滑动，各支撑点高度一致。",
        "A placa está presa plana, não levanta nem desliza, e os seus apoios estão à mesma altura.",
    ],
    [
        "The nozzle is clean and not bent, sits fully in its holder and has no air leak.",
        "La boquilla está limpia y recta, asienta del todo en su soporte y no tiene fugas de aire.",
        "Die Düse ist sauber und nicht verbogen, sitzt voll in ihrer Aufnahme und hat keine Luftlecks.",
        "La buse est propre et droite, bien enfoncée dans son support et sans fuite d'air.",
        "L'ugello è pulito e dritto, ben inserito nel suo supporto e senza perdite d'aria.",
        "ノズルは清潔で曲がっておらず、ホルダーに奥まで入り、空気漏れがありません。",
        "吸嘴干净且没有弯曲，完全插入吸嘴座，没有漏气。",
        "O bico está limpo e direito, assenta por completo no suporte e não tem fugas de ar.",
    ],
    [
        "The vacuum hose is not kinked or pulled by the head, and the pump reaches its pressure.",
        "La manguera de vacío no está doblada ni tirada por el cabezal, y la bomba alcanza su presión.",
        "Der Vakuumschlauch ist nicht geknickt und wird nicht vom Kopf gezogen, und die Pumpe erreicht ihren Druck.",
        "Le tuyau de vide n'est ni plié ni tiré par la tête, et la pompe atteint sa pression.",
        "Il tubo del vuoto non è piegato né tirato dalla testa, e la pompa raggiunge la sua pressione.",
        "真空ホースは折れたりヘッドに引かれたりしておらず、ポンプは所定の圧力に達します。",
        "真空软管没有打折，也没有被吸头拉扯，真空泵能达到规定压力。",
        "A mangueira de vácuo não está dobrada nem é puxada pela cabeça, e a bomba atinge a sua pressão.",
    ],
    [
        "The cables and the drag chains do not pull the head at any point of its travel.",
        "Los cables y las cadenas portacables no tiran del cabezal en ningún punto de su recorrido.",
        "Kabel und Schleppketten ziehen den Kopf an keiner Stelle seines Verfahrwegs.",
        "Les câbles et les chaînes porte-câbles ne tirent la tête en aucun point de sa course.",
        "I cavi e le catene portacavi non tirano la testa in nessun punto della corsa.",
        "ケーブルとケーブルチェーンは、移動範囲のどの位置でもヘッドを引っ張りません。",
        "电缆和拖链在行程的任何位置都不会拉扯机头。",
        "Os cabos e as cadeias porta-cabos não puxam a cabeça em nenhum ponto do seu curso.",
    ],
    [
        "The camera is fixed and in focus at a constant distance, and the light does not change.",
        "La cámara está fija y enfocada a una distancia constante, y la luz no cambia.",
        "Die Kamera ist fest und scharf in gleichbleibendem Abstand, und das Licht ändert sich nicht.",
        "La caméra est fixe et nette à une distance constante, et la lumière ne change pas.",
        "La telecamera è fissa e a fuoco a una distanza costante, e la luce non cambia.",
        "カメラは固定され、一定の距離でピントが合っており、照明は変わりません。",
        "相机固定，在恒定距离上对焦清晰，光照保持不变。",
        "A câmara está fixa e focada a uma distância constante, e a luz não muda.",
    ],
    [
        "The feeders are seated and clamped in their slots, and the tape lies flat and its cover film peels clean.",
        "Los alimentadores están asentados y sujetos en sus ranuras, la cinta queda plana y su película se pela limpia.",
        "Die Zuführungen sitzen fest in ihren Plätzen, das Gurtband liegt flach und die Deckfolie löst sich sauber.",
        "Les alimentateurs sont bien posés et serrés dans leurs emplacements, la bande est à plat et son film se retire proprement.",
        "Gli alimentatori sono ben inseriti e bloccati nelle loro sedi, il nastro è piano e la pellicola si stacca pulita.",
        "フィーダーはスロットにしっかり固定され、テープは平らで、カバーフィルムはきれいに剥がれます。",
        "供料器已牢固装入槽位并夹紧，料带平整，盖带能干净地揭开。",
        "Os alimentadores estão assentes e presos nas suas ranhuras, a fita fica plana e a película descola limpa.",
    ],
];

/// The checks in a language, each as a line that begins with its number.
pub fn lines(lang: Lang) -> Vec<String> {
    CHECKS
        .iter()
        .enumerate()
        .map(|(i, row)| format!("{}. {}", i + 1, pick(lang, row)))
        .collect()
}

/// The section for the setup sheet: an empty line, its heading and the checks, each on a line of its own.
pub fn section(lang: Lang) -> String {
    let mut out = format!("\n{}\n", pick(lang, &TITLE));
    for line in lines(lang) {
        out.push_str(&format!("  {line}\n"));
    }
    out
}
