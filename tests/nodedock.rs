// =============================================================================
// EH3D-PHOENIX-PNP - tests/nodedock.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The panels of the slots and of the nodes, without a screen: they are in the frame, hidden at the start, named in the eight languages and reachable from the menus; the arrangement a person
//! saved before they existed still loads; and the bench behind them (a head node and a feeder node that are made up, the banks and the holds) behaves as the rules say.

use eh3d_dock::core::DockCore;
use eh3d_dock::menu::{Chosen, DockAction};
use eh3d_dock::model::PanelState;
use eh3d_dock::texts::Text8;
use eh3d_dock::workspaces::WarnKind;
use eh3d_phoenix_pnp::config::MachineConfig;
use eh3d_phoenix_pnp::error::Lang;
use eh3d_phoenix_pnp::gui::app::AppState;
use eh3d_phoenix_pnp::gui::docking::{menu_bar, panel_defs, workspaces, NODES, SLOTS};
use eh3d_phoenix_pnp::gui::nodeview::{
    bank_text, light_of, state_text, Bench, Light, StopState, EXAMPLE_TABLE, STOP_RETRY_S,
};
use eh3d_phoenix_pnp::gui::samples::mini;
use eh3d_phoenix_pnp::gui::settings::UiSettings;
use eh3d_phoenix_pnp::gui::texts::{table, tr, Text};
use eh3d_phoenix_pnp::gui::theme::{contrast, ink_on, ThemeId};
use eh3d_phoenix_pnp::nodelink::{Hold, LinkError};
use eh3d_phoenix_pnp::slotbank::{Bank, State};
use std::time::{Duration, Instant};

fn core() -> DockCore {
    DockCore::new(panel_defs(), workspaces())
}

#[test]
fn the_panels_of_the_slots_and_of_the_nodes_are_in_the_frame_hidden_and_named_in_eight_languages() {
    let defs = panel_defs();
    for id in [SLOTS, NODES] {
        let d = defs
            .iter()
            .find(|d| d.id == id)
            .unwrap_or_else(|| panic!("{id}"));
        assert!(eh3d_dock::model::valid_id(id));
        let Text8(words) = &d.title;
        assert!(words.iter().all(|w| !w.trim().is_empty()), "{id}");
    }
    let mut c = core();
    for name in ["Setup", "Run", "Compact"] {
        let layout = c.workspaces().factory_layout(name).unwrap();
        for id in [SLOTS, NODES] {
            assert_eq!(layout.state_of(id), Some(PanelState::Hidden), "{name} {id}");
        }
    }
    for id in [SLOTS, NODES] {
        c.apply(&DockAction::ShowPanel(id.to_string())).unwrap();
        assert_eq!(c.layout().state_of(id), Some(PanelState::Docked));
    }
    assert!(c.layout_is_sound());
}

#[test]
fn the_tools_menu_opens_both_panels() {
    let bar = menu_bar();
    let c = core();
    let built = bar.resolve(&c.menu_context());
    let tools = built
        .iter()
        .find(|m| m.id == "tools")
        .expect("a tools menu");
    for id in ["tools.slots", "tools.nodes"] {
        let entry = tools
            .items
            .iter()
            .find(|i| i.id == id)
            .unwrap_or_else(|| panic!("{id}"));
        assert!(
            matches!(
                entry.activate(),
                Some(Chosen::Dock(DockAction::ShowPanel(_)))
            ),
            "{id}"
        );
    }
}

#[test]
fn an_arrangement_saved_before_the_panels_existed_loads_with_the_new_ones_hidden_and_keeps_its_shape(
) {
    // the frame as it was: every panel but the two new ones
    let old_defs: Vec<_> = panel_defs()
        .into_iter()
        .filter(|d| d.id != SLOTS && d.id != NODES)
        .collect();
    let mut old = DockCore::new(old_defs, workspaces());
    old.apply(&DockAction::HidePanel("parts".into())).unwrap();
    old.apply(&DockAction::SwitchWorkspace("Run".into()))
        .unwrap();
    old.apply(&DockAction::AutoHidePanel(
        "job".into(),
        eh3d_dock::geom::Side::Right,
    ))
    .unwrap();
    let saved = old.config_text("");
    assert!(saved.lines().all(|l| l.starts_with("dock.")), "{saved}");
    let mut now = core();
    now.load_config(&saved);
    // the frame tells that it put the two panels it did not find among the hidden ones (a repair); it does not refuse the arrangement, and nothing else is wrong with it
    let warned = now.take_warnings();
    assert!(
        warned.iter().all(|w| w.kind == WarnKind::Repaired),
        "the saved arrangement was refused: {warned:?}"
    );
    assert_eq!(now.workspaces().current_name(), "Run");
    assert!(matches!(
        now.layout().state_of("job"),
        Some(PanelState::AutoHidden(_))
    ));
    assert_eq!(now.layout().state_of(SLOTS), Some(PanelState::Hidden));
    assert_eq!(now.layout().state_of(NODES), Some(PanelState::Hidden));
    assert!(now.layout_is_sound());
    // and the first arrangement kept the change that was made in it
    now.apply(&DockAction::SwitchWorkspace("Setup".into()))
        .unwrap();
    assert_eq!(now.layout().state_of("parts"), Some(PanelState::Hidden));
    // what is saved now comes back too, with the new panel shown
    now.apply(&DockAction::ShowPanel(SLOTS.into())).unwrap();
    let again = now.config_text("");
    let mut third = core();
    third.load_config(&again);
    assert!(
        third.take_warnings().is_empty(),
        "an arrangement saved by this version is taken whole"
    );
    assert_eq!(third.layout().state_of(SLOTS), Some(PanelState::Docked));
}

#[test]
fn the_new_words_are_all_there_in_every_language_and_the_old_unused_one_has_its_row() {
    // every variant from the warning of the arrangement on has a row; the table is as long as the words
    assert_eq!(table().len(), Text::COUNT);
    for lang in Lang::ALL {
        for w in [
            Text::DockLayoutWarning,
            Text::SlotsPanel,
            Text::NodesPanel,
            Text::NodeSimOnly,
            Text::NodeXyBlocked,
        ] {
            assert!(!tr(w, lang).is_empty());
        }
    }
    assert_eq!(tr(Text::NodeAsk, Lang::Es), "Preguntar a los nodos");
    assert_eq!(tr(Text::NodeAsk, Lang::Pt), "Perguntar aos nós");
    assert_eq!(tr(Text::SlotJammed, Lang::De), "verklemmt");
    assert_eq!(tr(Text::NodesPanel, Lang::Ja), "ノード");
    // the words of the four states and of the five lights are different from one another in English
    let states: Vec<&str> = State::ALL
        .iter()
        .map(|s| tr(state_text(*s), Lang::En))
        .collect();
    let lights: Vec<&str> = Light::ALL.iter().map(|l| tr(l.text(), Lang::En)).collect();
    for set in [states, lights] {
        let mut sorted = set.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), set.len(), "{set:?}");
    }
    assert_ne!(
        tr(bank_text(Bank::Left), Lang::En),
        tr(bank_text(Bank::Right), Lang::En)
    );
}

#[test]
fn the_light_of_a_node_follows_how_the_last_question_ended_and_a_hold_wins() {
    let ok: Result<u8, LinkError> = Ok(1);
    let silent: Result<u8, LinkError> = Err(LinkError::Silent);
    let denied: Result<u8, LinkError> = Err(LinkError::Unauthorized);
    let refused: Result<u8, LinkError> = Err(LinkError::Refused {
        status: 409,
        why: None,
    });
    assert_eq!(light_of::<u8>(None, None), Light::Unknown);
    assert_eq!(light_of(Some(&ok), None), Light::Answers);
    assert_eq!(light_of(Some(&silent), None), Light::Silent);
    assert_eq!(light_of(Some(&denied), None), Light::Denied);
    assert_eq!(light_of(Some(&refused), None), Light::Answers);
    for hold in [Hold::Silent, Hold::Safe] {
        for r in [&ok, &silent, &denied] {
            assert_eq!(light_of(Some(r), Some(hold)), Light::Held);
        }
        assert_eq!(light_of::<u8>(None, Some(hold)), Light::Held);
    }
}

#[test]
fn the_bench_shows_the_banks_and_loads_a_table_or_says_why_not() {
    let cfg = MachineConfig::default();
    let mut b = Bench::new(&cfg);
    let cells = b.cells(Bank::Left);
    assert_eq!(cells.len(), 60);
    assert_eq!(cells[0].id.as_deref(), Some("F1"));
    assert!(cells[0].first && !cells[1].first && !cells[2].first && cells[3].first);
    assert_eq!(cells[0].state, State::Occupied);
    assert_eq!(cells[40].state, State::Free);
    assert!(cells[40].id.is_none());
    assert_eq!(b.cells(Bank::Right)[0].id.as_deref(), Some("F5"));
    // a table that is wrong leaves the one on show and says why
    assert!(!b.load_table("id,bank\nA,left\n", &cfg));
    assert!(b.message.as_deref().unwrap_or("").contains("exactly"));
    assert_eq!(b.layout.entries().len(), 6);
    assert!(b.load_table(
        "id,bank,first_slot,tape_mm,state,chain\nZ,right,1,8,,\n",
        &cfg
    ));
    assert!(b.message.is_none());
    assert_eq!(b.layout.entries().len(), 1);
    assert!(b.load_table(EXAMPLE_TABLE, &cfg));
    assert_eq!(b.layout.entries().len(), 6);
}

#[test]
fn the_machine_may_move_only_while_the_head_answers_clear_and_a_cut_link_holds_until_a_person_acknowledges(
) {
    let cfg = MachineConfig::default();
    let mut b = Bench::new(&cfg);
    assert_eq!(
        (b.head_light, b.feeders_light, b.xy_clear),
        (Light::Unknown, Light::Unknown, false)
    );
    b.ask();
    b.settle();
    assert_eq!(
        (b.head_light, b.feeders_light, b.xy_clear),
        (Light::Answers, Light::Answers, true)
    );
    // a nozzle goes down: the head answers, the machine must stay still
    b.lower_nozzle(true);
    b.ask();
    b.settle();
    assert_eq!((b.head_light, b.xy_clear), (Light::Answers, false));
    b.lower_nozzle(false);
    b.ask();
    b.settle();
    assert!(b.xy_clear);
    // the link is cut: silent until the limit of the settings, then held
    b.cut_head(true);
    for _ in 1..cfg.node_silence_limit {
        b.ask();
        b.settle();
        assert_eq!((b.head_light, b.xy_clear), (Light::Silent, false));
    }
    b.ask();
    b.settle();
    assert_eq!(b.head_light, Light::Held);
    assert!(b.held());
    // acknowledging while it is still cut does not take
    b.acknowledge();
    b.settle();
    assert_eq!((b.head_light, b.xy_clear), (Light::Held, false));
    // the link is back, but the machine stays still until a person acknowledges
    b.cut_head(false);
    b.ask();
    b.settle();
    assert_eq!((b.head_light, b.xy_clear), (Light::Held, false));
    b.acknowledge();
    b.settle();
    assert_eq!(
        (b.head_light, b.xy_clear, b.held()),
        (Light::Answers, true, false)
    );
}

#[test]
fn a_safe_head_is_read_while_it_is_held_and_the_person_sees_that_it_is_still_waiting() {
    let cfg = MachineConfig::default();
    let mut b = Bench::new(&cfg);
    b.sim_head().set_safe(true);
    b.ask();
    b.settle();
    assert_eq!(b.head_light, Light::Held);
    // at once the head does not take it, and that is said
    b.acknowledge();
    b.settle();
    assert!(b.head_still_waiting());
    assert_eq!(
        (b.head_light, b.xy_clear, b.held()),
        (Light::Held, false, true)
    );
    // nobody asks anything: the head is read by itself, and nothing is let go without the person
    std::thread::sleep(Duration::from_millis(3800));
    b.poll();
    assert_eq!((b.head_light, b.held()), (Light::Held, true));
    b.acknowledge();
    b.settle();
    assert_eq!(
        (b.head_light, b.held(), b.head_still_waiting()),
        (Light::Answers, false, false)
    );
}

#[test]
fn a_safe_feeder_node_is_acknowledged_only_by_the_person_and_a_refusal_is_told() {
    let cfg = MachineConfig::default();
    let mut b = Bench::new(&cfg);
    b.sim_feeders().set_stop_button(true);
    b.ask();
    b.settle();
    assert_eq!(b.feeders_light, Light::Held);
    b.acknowledge();
    b.settle();
    assert!(b.feeders_stop_pressed());
    assert_eq!((b.feeders_light, b.held()), (Light::Held, true));
    // the button is released: asking alone lets nothing go
    b.sim_feeders().set_stop_button(false);
    b.ask();
    b.settle();
    assert_eq!(b.feeders_light, Light::Held);
    b.acknowledge();
    b.settle();
    assert_eq!(
        (b.feeders_light, b.held(), b.feeders_stop_pressed()),
        (Light::Answers, false, false)
    );
    // and it stays so at the next read
    b.ask();
    b.settle();
    assert_eq!((b.feeders_light, b.held()), (Light::Answers, false));
    assert_eq!(b.sim_feeders().advances(1), 0);
}

/// A bench whose feeder node lost the server and was then acknowledged by the person: the node is let go and its feeders stay in their safe state.
fn bench_with_safe_feeders() -> Bench {
    let mut b = Bench::new(&MachineConfig::default());
    b.sim_feeders().set_safe(true);
    b.ask();
    b.settle();
    assert_eq!(b.safe_feeders, (1..=8).collect::<Vec<u8>>());
    // while the node is held no feeder is confirmed
    assert!(!b.can_confirm_feeder() && !b.confirm_feeder(1));
    b.acknowledge();
    b.settle();
    assert!(!b.held());
    b
}

#[test]
fn each_safe_feeder_is_confirmed_by_its_own_press_and_nothing_moves() {
    let mut b = bench_with_safe_feeders();
    // the acknowledgement of the node and the reads confirm no feeder
    b.ask();
    b.settle();
    assert_eq!(b.safe_feeders.len(), 8);
    assert!(b.confirm_feeder(3));
    // one at a time
    assert!(!b.confirm_feeder(4));
    b.settle();
    assert_eq!(b.safe_feeders, vec![1, 2, 4, 5, 6, 7, 8]);
    assert!(b.feeder_refused.is_none() && b.can_confirm_feeder());
    // a feeder that is not listed is not sent
    assert!(!b.confirm_feeder(3) && !b.confirm_feeder(0) && !b.confirm_feeder(9));
    assert!((1..=8).all(|slot| b.sim_feeders().advances(slot) == 0));
}

#[test]
fn a_refused_confirmation_of_a_feeder_is_told() {
    let mut b = bench_with_safe_feeders();
    // the feeder stops answering between the read and the press
    b.sim_feeders().set_online(2, false);
    assert!(b.confirm_feeder(2));
    b.settle();
    let (slot, why) = b.feeder_refused.clone().expect("the refusal is kept");
    assert_eq!((slot, why.why()), (2, Some("offline")));
    // the node goes safe again between the read and the press
    b.sim_feeders().set_safe(true);
    assert!(b.confirm_feeder(5));
    b.settle();
    let (slot, why) = b.feeder_refused.clone().expect("the refusal is kept");
    assert_eq!((slot, why.why()), (5, Some("safe_state")));
    assert!(b.held() && b.safe_feeders.contains(&5));
    // a stop forgets the message and no feeder is confirmed while it is not acknowledged
    b.stop();
    b.settle();
    assert!(b.feeder_refused.is_none() && !b.confirm_feeder(5));
}

#[test]
fn a_feeder_that_jams_in_the_chain_turns_its_slot_red_and_clears_when_the_cause_goes() {
    let cfg = MachineConfig::default();
    let mut b = Bench::new(&cfg);
    b.ask();
    assert_eq!(b.settle(), 0);
    b.jam_feeder(true);
    b.ask();
    assert_eq!(b.settle(), 1);
    assert_eq!(b.layout.find("F2").unwrap().state, State::Jammed);
    assert_eq!(b.cells(Bank::Left)[4].state, State::Jammed);
    // asking again changes nothing more
    b.ask();
    assert_eq!(b.settle(), 0);
    b.jam_feeder(false);
    b.ask();
    assert_eq!(b.settle(), 1);
    assert_eq!(b.layout.find("F2").unwrap().state, State::Occupied);
}

fn table_file(tag: &str, text: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("phoenix_pnp_bench_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let p = d.join("banks.csv");
    std::fs::write(&p, text).unwrap();
    p
}

#[test]
fn the_bench_reads_a_table_from_a_file_edits_it_in_place_and_saves_it_back_with_its_revision() {
    use eh3d_phoenix_pnp::gui::workspace::{classify, FileKind};
    use eh3d_phoenix_pnp::revision::token_of;
    let cfg = MachineConfig::default();
    let path = table_file("save", EXAMPLE_TABLE);
    // the window tells the table of the banks from the other tables
    assert_eq!(classify("banks.csv", EXAMPLE_TABLE), Some(FileKind::Banks));
    assert_eq!(
        classify("x.csv", "id,value,package,x,y,count\n"),
        Some(FileKind::Feeders)
    );
    let mut b = Bench::new(&cfg);
    assert!(b.source.is_none() && !b.dirty);
    assert!(b.open_file(&path, &cfg), "{:?}", b.message);
    let read = b.source.clone().unwrap();
    assert_eq!(read.revision, token_of(EXAMPLE_TABLE));
    assert!(!b.dirty);
    // an edit marks the table as changed; the rules say which edits are allowed
    assert!(b.set_state("F1", State::Depleted));
    assert!(b.dirty);
    assert_eq!(b.layout.find("F1").unwrap().state, State::Depleted);
    assert!(
        !b.set_state("F1", State::Jammed),
        "a depleted tape does not jam"
    );
    assert!(b.message.is_some());
    assert!(!b.set_state("NOBODY", State::Free));
    // the file has not changed until it is saved
    assert_eq!(std::fs::read_to_string(&path).unwrap(), EXAMPLE_TABLE);
    let new = b.save(&cfg).unwrap();
    assert_ne!(new, read.revision);
    assert!(!b.dirty);
    let saved = std::fs::read_to_string(&path).unwrap();
    assert_eq!(token_of(&saved), new);
    assert!(
        saved.contains("F1,left") && saved.contains("depleted"),
        "{saved}"
    );
    // and what was saved reads back as the same banks
    let mut again = Bench::new(&cfg);
    assert!(again.open_file(&path, &cfg));
    assert_eq!(again.layout, b.layout);
    // the next save is held to the new revision
    assert!(b.set_state("F1", State::Occupied));
    assert!(b.save(&cfg).is_ok());
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn a_save_is_refused_when_the_file_changed_since_it_was_read_and_nothing_is_lost() {
    let cfg = MachineConfig::default();
    let path = table_file("held", EXAMPLE_TABLE);
    let mut b = Bench::new(&cfg);
    assert!(b.open_file(&path, &cfg));
    assert!(b.set_state("F2", State::Jammed));
    // somebody else edits the file with a text editor
    let theirs = format!("{EXAMPLE_TABLE}Z9,right,30,8,,\n");
    std::fs::write(&path, &theirs).unwrap();
    let e = b.save(&cfg).unwrap_err();
    assert!(e.contains("changed since it was read"), "{e}");
    // their file is as they left it, and the edit on show is still there, marked as not saved
    assert_eq!(std::fs::read_to_string(&path).unwrap(), theirs);
    assert!(b.dirty);
    assert_eq!(b.layout.find("F2").unwrap().state, State::Jammed);
    assert!(b.message.as_deref().unwrap_or("").contains("changed since"));
    // reading it again takes their change and drops the edit that was not saved
    assert!(b.read_again(&cfg));
    assert!(b.layout.find("Z9").is_some());
    assert_eq!(b.layout.find("F2").unwrap().state, State::Occupied);
    assert!(!b.dirty);
    assert!(b.set_state("F2", State::Jammed));
    assert!(b.save(&cfg).is_ok());
    // a file that is gone is refused too, and a table of text was never a file
    std::fs::remove_file(&path).unwrap();
    assert!(b.set_state("F2", State::Occupied));
    assert!(b.save(&cfg).unwrap_err().contains("no file to replace"));
    assert!(b.load_table(EXAMPLE_TABLE, &cfg));
    assert!(b.source.is_none());
    assert!(b.save(&cfg).is_err());
    assert!(!b.read_again(&cfg));
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn a_table_that_cannot_be_read_leaves_the_one_on_show() {
    let cfg = MachineConfig::default();
    let path = table_file("wrong", "id,bank\nA,left\n");
    let mut b = Bench::new(&cfg);
    assert!(!b.open_file(&path, &cfg));
    assert!(b.message.is_some());
    assert_eq!(b.layout.entries().len(), 6);
    assert!(b.source.is_none());
    assert!(!b.open_file(&path.with_file_name("missing.csv"), &cfg));
    assert_eq!(b.layout.entries().len(), 6);
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn the_panel_of_the_nodes_has_the_watch_of_each_node_once_it_was_asked() {
    let cfg = MachineConfig::default();
    let mut bench = Bench::new(&cfg);
    assert_eq!(bench.watches(), [None, None]);
    bench.ask();
    bench.settle();
    // with the default time of a question, one that gets lost does not use up the watch of any node
    assert_eq!(bench.watches(), [Some((2000, false)), Some((5000, false))]);
    // with a question that may take as long as the head's watch, one is enough for the head and not for the feeder node
    let mut slow = cfg.clone();
    slow.node_timeout_s = 2.0;
    let mut bench = Bench::new(&slow);
    bench.ask();
    bench.settle();
    assert_eq!(bench.watches(), [Some((2000, true)), Some((5000, false))]);
}

#[test]
fn the_stop_button_stops_both_nodes_and_holds_them_until_a_person_acknowledges() {
    let cfg = MachineConfig::default();
    let mut b = Bench::new(&cfg);
    assert!(!b.stop_pending());
    assert_eq!(b.stops_delivered(), 0);
    b.ask();
    b.settle();
    assert!(b.xy_clear);
    b.stop();
    b.settle();
    // the stop reached both nodes and nothing is left to send
    assert!(!b.stop_pending());
    assert_eq!(b.stops_delivered(), 2);
    assert_eq!(
        (b.head_light, b.feeders_light, b.xy_clear),
        (Light::Held, Light::Held, false)
    );
    assert!(b.held());
    // asking again does not let the nodes go
    b.ask();
    b.settle();
    assert!(b.held() && !b.xy_clear);
    // a person acknowledges and the machine may move again
    b.acknowledge();
    b.settle();
    assert!(!b.held());
    assert_eq!(
        (b.head_light, b.feeders_light, b.xy_clear),
        (Light::Answers, Light::Answers, true)
    );
    // another press is another stop
    b.stop();
    b.settle();
    assert_eq!(b.stops_delivered(), 4);
    assert!(b.held() && !b.xy_clear);
}

#[test]
fn a_stop_that_does_not_reach_a_cut_head_is_sent_again_and_nobody_can_acknowledge_before() {
    let cfg = MachineConfig::default();
    let mut b = Bench::new(&cfg);
    b.ask();
    b.settle();
    b.cut_head(true);
    b.stop();
    b.settle();
    // the feeder node heard it, the head did not: the stop stays asked for and the machine stays still
    assert!(b.stop_pending());
    assert_eq!(b.stops_delivered(), 1);
    assert!(b.held() && !b.xy_clear);
    // acknowledging does not take while the stop has not arrived
    b.acknowledge();
    b.settle();
    assert!(b.held() && b.stop_pending());
    // the link is back: the stop goes out with the next question and the nodes are still held
    b.cut_head(false);
    b.ask();
    b.settle();
    assert!(!b.stop_pending());
    assert_eq!(b.stops_delivered(), 2);
    assert!(b.held() && !b.xy_clear);
    b.acknowledge();
    b.settle();
    assert!(!b.held() && b.xy_clear);
}

#[test]
fn whatever_is_pressed_in_any_order_a_stop_that_was_asked_for_holds_the_nodes_until_it_arrives() {
    let cfg = MachineConfig::default();
    // a fixed seed: the same presses every run
    let mut state: u64 = 0x39_2026;
    let mut next = move || {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (state >> 33) as usize
    };
    for round in 0..40 {
        let mut b = Bench::new(&cfg);
        let mut delivered = 0;
        for step in 0..30 {
            let op = next() % 7;
            let pending_before = b.stop_pending();
            match op {
                0 => {
                    b.ask();
                    b.settle();
                }
                1 => b.stop(),
                2 => b.acknowledge(),
                3 => b.cut_head(true),
                4 => b.cut_head(false),
                5 => b.lower_nozzle(true),
                _ => b.lower_nozzle(false),
            }
            b.settle();
            let at = format!("round {round}, step {step}, op {op}");
            // the stops that arrived are never taken back
            assert!(b.stops_delivered() >= delivered, "{at}");
            delivered = b.stops_delivered();
            // a stop that has not arrived always holds the nodes
            if b.stop_pending() {
                assert!(b.held() && !b.xy_clear, "{at}");
            }
            // a press of the stop always leaves the machine still and held
            if op == 1 {
                assert!(b.held() && !b.xy_clear, "{at}");
            }
            // nobody acknowledges a stop that had not arrived
            if op == 2 && pending_before {
                assert!(b.held() && !b.xy_clear, "{at}");
            }
        }
    }
}

#[test]
fn the_stop_button_and_its_warning_are_said_in_the_eight_languages() {
    assert_eq!(tr(Text::NodeStop, Lang::En), "Stop the nodes");
    assert_eq!(tr(Text::NodeStop, Lang::Es), "Parar los nodos");
    assert_eq!(tr(Text::NodeStop, Lang::Pt), "Parar os nós");
    for w in [Text::NodeStop, Text::NodeStopPending] {
        let said: std::collections::BTreeSet<&str> = Lang::ALL.iter().map(|l| tr(w, *l)).collect();
        assert_eq!(said.len(), 8, "{w:?}");
    }
}

#[test]
fn the_general_stop_is_only_said_to_have_arrived_when_both_nodes_answered_and_is_sent_again_by_itself(
) {
    let cfg = MachineConfig::default();
    let mut b = Bench::new(&cfg);
    assert_eq!(b.stop_state(), StopState::Idle);
    b.cut_head(true);
    b.stop();
    b.settle();
    let only_head = StopState::NotArrived {
        head: true,
        feeders: false,
    };
    assert_eq!(b.stop_state(), only_head);
    // nobody presses anything: time passing sends it again, no more often than the pause between tries
    assert!(b.retry_stop(10.0));
    b.settle();
    assert!(b.retry_stop(10.0 + STOP_RETRY_S / 2.0));
    assert_eq!(b.stop_state(), only_head);
    b.cut_head(false);
    assert!(
        b.retry_stop(10.0 + STOP_RETRY_S / 2.0),
        "too soon for another try"
    );
    b.retry_stop(10.0 + STOP_RETRY_S);
    b.settle();
    assert!(!b.stop_pending());
    // it arrived: the nodes are held until a person confirms
    assert_eq!(b.stop_state(), StopState::Held);
    b.ask();
    b.settle();
    assert_eq!(b.stop_state(), StopState::Held);
    b.acknowledge();
    b.settle();
    assert_eq!(b.stop_state(), StopState::Idle);
    assert!(!b.held());
}

#[test]
fn the_general_stop_of_the_window_pauses_the_job_and_tells_the_log_and_its_words_are_in_eight_languages(
) {
    let mut s = AppState::new(UiSettings::default());
    s.bench.cut_head(true);
    s.stop_nodes();
    assert!(s.bench.stop_pending());
    assert!(!s.session.is_running());
    s.bench.settle();
    s.poll_stop(0.0);
    s.bench.settle();
    let said = |s: &AppState, w: Text| {
        s.log
            .entries()
            .iter()
            .any(|e| e.text.contains(tr(w, Lang::En)))
    };
    assert!(said(&s, Text::NodeStopPending));
    assert!(!said(&s, Text::NodeStopArrived), "nothing says stopped yet");
    s.bench.cut_head(false);
    s.poll_stop(1.0);
    s.bench.settle();
    assert!(!s.poll_stop(1.1));
    assert!(said(&s, Text::NodeStopArrived));
    for w in [
        Text::NodeStopAll,
        Text::NodeStopNotArrived,
        Text::NodeStopArrived,
        Text::NodeStopHelp,
    ] {
        let words: std::collections::BTreeSet<&str> = Lang::ALL.iter().map(|l| tr(w, *l)).collect();
        assert_eq!(words.len(), 8, "{w:?}");
    }
    for lang in Lang::ALL {
        assert!(tr(Text::NodeStopAll, lang).contains("Esc"), "{lang:?}");
    }
}

/// How long the slow nodes of these tests take for each request, and the most a call of the window may take with them.
const SLOW: Duration = Duration::from_millis(1500);
const AT_ONCE: Duration = Duration::from_millis(500);

#[test]
fn slow_nodes_never_hold_the_thread_that_draws() {
    let mut s = AppState::new(UiSettings::default());
    s.bench.slow_nodes(SLOW, SLOW);
    let start = Instant::now();
    s.bench.ask();
    s.poll_stop(0.0);
    s.stop_nodes();
    s.bench.acknowledge();
    s.poll_stop(1.0);
    assert!(start.elapsed() < AT_ONCE, "{:?}", start.elapsed());
    assert!(s.bench.busy() && s.bench.halted() && !s.bench.xy_clear);
    assert_eq!(s.bench.stop_state(), BOTH_PENDING);
    s.bench.slow_nodes(Duration::ZERO, Duration::ZERO);
    s.bench.settle();
    assert_eq!(s.bench.stop_state(), StopState::Held);
    assert!(s.bench.held() && !s.bench.xy_clear);
}

const BOTH_PENDING: StopState = StopState::NotArrived {
    head: true,
    feeders: true,
};

#[test]
fn a_slow_head_does_not_delay_the_stop_of_the_feeder_node() {
    let mut b = Bench::new(&MachineConfig::default());
    b.slow_nodes(SLOW, Duration::ZERO);
    let start = Instant::now();
    b.stop();
    while b.stops_delivered() == 0 && start.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(5));
    }
    b.poll();
    assert_eq!(b.stops_delivered(), 1);
    assert_eq!(
        b.stop_state(),
        StopState::NotArrived {
            head: true,
            feeders: false
        }
    );
    b.settle();
    assert_eq!(b.stops_delivered(), 2);
}

#[test]
fn a_stop_pressed_while_a_confirmation_is_on_its_way_is_not_confirmed_with_it() {
    // the press moves from before the node is asked to well after it has been
    for round in 0..12u64 {
        let mut b = Bench::new(&MachineConfig::default());
        b.stop();
        b.settle();
        b.slow_nodes(Duration::from_millis(10), Duration::from_millis(10));
        b.acknowledge();
        std::thread::sleep(Duration::from_millis(round * 4));
        b.poll();
        b.stop();
        b.settle();
        assert!(b.halted() && b.held() && !b.xy_clear, "round {round}");
        assert_eq!(b.stop_state(), StopState::Held, "round {round}");
    }
}

fn planned() -> AppState {
    let mut s = AppState::new(UiSettings::default());
    s.load_sample(&mini());
    assert!(s.can_run_job());
    s
}

#[test]
fn nothing_starts_or_goes_on_while_the_nodes_are_stopped_or_held() {
    let mut s = planned();
    s.start();
    assert!(s.session.is_running());
    s.stop_nodes();
    assert!(!s.session.is_running() && !s.can_run_job());
    let before = s.session.progress();
    s.start();
    s.step();
    assert_eq!(s.run_steps(5), 0);
    assert!(!s.session.is_running());
    assert_eq!(s.session.progress(), before);
    assert!(s
        .log
        .entries()
        .iter()
        .any(|e| e.text.contains(tr(Text::JobHeld, Lang::En))));
    s.queue_run();
    assert_eq!(s.tools.queue.error, tr(Text::JobHeld, Lang::En));
    s.bench.settle();
    s.start();
    assert!(!s.session.is_running(), "arrived is not confirmed");
    s.bench.acknowledge();
    s.bench.settle();
    assert!(s.can_run_job());
    s.start();
    assert!(s.session.is_running());
    // a node that becomes held by itself pauses the job
    s.bench.cut_head(true);
    for _ in 0..10 {
        s.bench.ask();
        s.bench.settle();
    }
    s.poll_stop(0.0);
    assert!(!s.session.is_running() && !s.can_run_job());
}

#[test]
fn the_words_of_a_refused_start_and_of_a_stopped_command_are_in_eight_languages() {
    for w in [Text::JobHeld, Text::CmdStopped] {
        let words: std::collections::BTreeSet<&str> = Lang::ALL.iter().map(|l| tr(w, *l)).collect();
        assert_eq!(words.len(), 8, "{w:?}");
    }
}

#[test]
fn the_words_of_the_stop_button_are_read_well_on_every_theme() {
    for theme in ThemeId::ALL {
        let fill = theme.palette().danger;
        let ratio = contrast(fill, ink_on(fill));
        assert!(ratio >= 4.5, "{theme:?}: {ratio}");
    }
}

// a script that waits stands for the program of the queue
#[cfg(unix)]
#[test]
fn the_general_stop_ends_a_run_of_the_queue_and_takes_the_first_press_back() {
    use eh3d_phoenix_pnp::queue::{write_file, Entry, Kind, Queue};
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("phoenix_pnp_stopqueue_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let script = dir.join("waits.sh");
    std::fs::write(&script, "#!/bin/sh\nexec sleep 60\n").unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    let file = dir.join("queue.csv").display().to_string();
    let mut queue = Queue::new();
    queue
        .add(Entry::new("a", Kind::Parts, "p.csv", "f.csv", 1))
        .unwrap();
    write_file(&file, &queue).unwrap();

    let mut s = AppState::new(UiSettings::default());
    s.tools.queue.file = file.clone();
    s.tools.queue.program = Some(script);
    s.queue_run();
    assert!(s.tools.queue.run_armed);
    s.stop_nodes();
    assert!(!s.tools.queue.run_armed);

    s.bench.settle();
    s.bench.acknowledge();
    s.bench.settle();
    s.queue_run();
    s.queue_run();
    assert!(s.tools.queue.running(), "{}", s.tools.queue.error);
    let lock = format!("{file}.lock");
    std::fs::write(&lock, "").unwrap();
    // the box of the file is changed during the run: the lock of the run is still the one taken away
    s.tools.queue.file = "elsewhere.csv".to_string();
    let start = Instant::now();
    s.stop_nodes();
    assert!(!s.tools.queue.running());
    assert!(start.elapsed() < Duration::from_secs(10));
    assert!(!std::path::Path::new(&lock).exists());
    let _ = std::fs::remove_dir_all(&dir);
}
