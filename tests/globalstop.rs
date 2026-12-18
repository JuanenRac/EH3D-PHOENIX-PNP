// =============================================================================
// EH3D-PHOENIX-PNP - tests/globalstop.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The general stop read from Esc while the window is in the background: off by default, one stop for each press (a key held down repeats the event), and a system that cannot give the
//! hook says so and leaves the key working with the focus. The press of a real key is not injected here: that is a test on the machine.

use eh3d_phoenix_pnp::error::Lang;
use eh3d_phoenix_pnp::globalstop::{supported, Edge, GlobalStop, StartError};
use eh3d_phoenix_pnp::gui::settings::UiSettings;
use eh3d_phoenix_pnp::gui::texts::{tr, Text};

#[test]
fn the_background_stop_is_off_until_it_is_asked_for() {
    assert!(!UiSettings::default().global_stop_key);
    assert!(!UiSettings::parse("").global_stop_key);
    // a value that is not a yes or a no changes nothing
    assert!(!UiSettings::parse("global_stop_key = maybe\n").global_stop_key);
    let on = UiSettings::parse("global_stop_key = yes\n");
    assert!(on.global_stop_key);
    assert!(on.to_text().contains("global_stop_key = yes\n"));
    assert!(UiSettings::default()
        .to_text()
        .contains("global_stop_key = no\n"));
}

#[test]
fn a_key_held_down_is_one_press() {
    let mut e = Edge::default();
    // down, repeats, up, down again: two presses
    let presses: Vec<bool> = [true, true, true, false, true, true, false, false]
        .into_iter()
        .map(|d| e.feed(d))
        .collect();
    assert_eq!(
        presses,
        [true, false, false, false, true, false, false, false]
    );
    // a release with nothing pressed is nothing
    assert!(!Edge::default().feed(false));
}

#[test]
fn the_reader_starts_where_the_system_has_a_hook_and_says_why_where_it_has_none() {
    let started = GlobalStop::start(|| {});
    if !supported() {
        assert_eq!(started.err(), Some(StartError::Unsupported));
        return;
    }
    // on Windows the hook is given on a desktop and may be refused where there is none (a service, a session without one)
    match started {
        Ok(reader) => {
            assert!(!reader.take(), "no key was pressed");
            assert!(reader.alive());
            // dropping removes the hook and joins the thread
            drop(reader);
        }
        Err(why) => assert_eq!(why, StartError::Refused),
    }
}

#[test]
fn the_warning_and_the_failures_are_said_in_the_eight_languages() {
    let langs = [
        Lang::En,
        Lang::Es,
        Lang::De,
        Lang::Fr,
        Lang::It,
        Lang::Ja,
        Lang::Zh,
        Lang::Pt,
    ];
    for t in [
        Text::GlobalStopKey,
        Text::GlobalStopWarn,
        Text::GlobalStopFailed,
        Text::GlobalStopUnsupported,
    ] {
        let en = tr(t, Lang::En);
        for l in langs {
            let w = tr(t, l);
            assert!(!w.is_empty());
            if l != Lang::En {
                assert_ne!(w, en, "{l:?}");
            }
        }
    }
    // the warning names what is read and what is not done with it
    assert!(tr(Text::GlobalStopWarn, Lang::En).contains("every Esc"));
    assert!(tr(Text::GlobalStopWarn, Lang::En).contains("off by default"));
}
