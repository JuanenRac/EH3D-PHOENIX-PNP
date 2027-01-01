// =============================================================================
// EH3D-PHOENIX-PNP - tests/nodelink.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The link to the head node and to the feeder node, tried against nodes on a computer that speak their contract: the states read from the answers, the orders and their refusals, a refused
//! token, silence, the hold that keeps a machine still, faults drawn from a fixed seed, and the interlock of the axes that reads whether the head is clear.

use eh3d_phoenix_pnp::driver::{Kind, Session};
use eh3d_phoenix_pnp::error::Lang;
use eh3d_phoenix_pnp::gcodedriver::{DriverProfile, Target};
use eh3d_phoenix_pnp::gcodesim::{Faults, GcodeSim, SimLink};
use eh3d_phoenix_pnp::nodelink::{
    beat_period_ms, one_lost_question_is_enough, xy_clear_signal, ChainStatus, Feeders, Head,
    HeadStatus, Hold, LinkError, NodeLink, NodeTimes, ScNodeLink, StopHandle, XY_CLEAR,
};
use eh3d_phoenix_pnp::nodesim::{Inject, Injection, SimFeeders, SimHead};
use eh3d_phoenix_pnp::slotbank::Seen;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const BIN: &str = env!("CARGO_BIN_EXE_phoenix-pnp");
const MARLIN: &str = include_str!("../examples/driver_marlin.cfg");

fn over_http(sim: &SimHead, token: &str) -> ScNodeLink {
    ScNodeLink::new(
        "sim:1",
        token,
        NodeTimes::default(),
        0,
        Box::new(sim.clone()),
    )
    .without_waiting()
}

fn refused(e: LinkError) -> (u16, Option<String>) {
    match e {
        LinkError::Refused { status, why } => (status, why),
        other => panic!("not a refusal: {other:?}"),
    }
}

#[test]
fn the_state_of_the_head_is_read_from_its_answer() {
    let sim = SimHead::new(2, "t");
    let mut head = Head::new(sim.clone(), 3);
    let s = head.refresh().unwrap().clone();
    assert!(s.xy_clear && !s.safe && !s.xy_moving);
    assert_eq!(s.nozzles.len(), 2);
    assert_eq!(s.nozzles[0].n, 1);
    assert!(s.nozzles[0].raised && !s.nozzles[0].part);
    assert_eq!(s.selfcheck, "ok");
    assert!(s.blocking.is_empty());
    sim.set_z(2, 0.0);
    let s = head.refresh().unwrap().clone();
    assert!(!s.xy_clear);
    assert_eq!(s.blocking, [2]);
    assert!(!s.nozzles[1].raised);
}

#[test]
fn the_machine_may_move_only_while_every_nozzle_is_raised_and_the_head_keeps_it_so() {
    let sim = SimHead::new(2, "t");
    let mut head = Head::new(sim.clone(), 3);
    sim.set_z(1, 1.0);
    let (status, why) = refused(head.set_xy_moving(true).unwrap_err());
    assert_eq!(
        (status, why.as_deref()),
        (409, Some("interlock_xy_nozzle_low"))
    );
    assert!(!sim.xy_moving());
    sim.set_z(1, 5.0);
    head.set_xy_moving(true).unwrap();
    assert!(sim.xy_moving());
    // while the machine holds the permission a nozzle is not lowered
    let (status, why) = refused(head.move_z(1, 0.0).unwrap_err());
    assert_eq!((status, why.as_deref()), (409, Some("interlock_xy_moving")));
    head.move_z(1, 6.0).unwrap();
    head.set_xy_moving(false).unwrap();
    head.move_z(1, 0.0).unwrap();
    assert!(!head.xy_clear());
}

#[test]
fn a_pick_a_place_and_the_refusals_of_the_vacuum() {
    let sim = SimHead::new(2, "t");
    let mut head = Head::new(sim.clone(), 3);
    head.pick(1).unwrap();
    assert_eq!(sim.picks(1), 1);
    assert!(head.refresh().unwrap().nozzles[0].part);
    assert_eq!(
        refused(head.pick(1).unwrap_err()).1.as_deref(),
        Some("busy")
    );
    head.place(1).unwrap();
    assert_eq!(
        refused(head.place(1).unwrap_err()).1.as_deref(),
        Some("not_holding")
    );
    sim.set_no_part(2, true);
    assert_eq!(
        refused(head.pick(2).unwrap_err()).1.as_deref(),
        Some("vacuum_not_reached")
    );
    // a nozzle that does not exist is not asked
    let asked = sim.requests();
    for n in [0u8, 7, 200] {
        assert!(matches!(head.pick(n), Err(LinkError::Bad(_))));
    }
    assert_eq!(sim.requests(), asked);
    // the node itself refuses a number that is not one of its nozzles
    let mut raw = sim.clone();
    let e = raw.call("POST", "/api/nozzle/pick?n=3", true).unwrap_err();
    assert_eq!(refused(e).0, 400);
}

#[test]
fn a_refused_token_is_told_and_the_state_is_still_read_without_it() {
    let sim = SimHead::new(2, "t");
    let mut head = Head::new(over_http(&sim, "wrong"), 3);
    // the state needs no token
    assert!(head.refresh().unwrap().xy_clear);
    assert_eq!(head.pick(1), Err(LinkError::Unauthorized));
    assert_eq!(sim.picks(1), 0);
    // a node with no token refuses every order, even with the right word
    let none = SimHead::new(2, "");
    let mut head = Head::new(over_http(&none, "t"), 3);
    assert_eq!(head.set_xy_moving(true), Err(LinkError::Unauthorized));
    assert_eq!(head.refresh().unwrap().selfcheck, "warn");
    // a refusal is not silence: the guard does not count it
    assert_eq!(head.guard().silent_run(), 0);
}

#[test]
fn a_head_that_cannot_be_heard_is_never_taken_to_be_clear_and_is_held_until_it_answers_and_a_person_acknowledges(
) {
    let sim = SimHead::new(2, "t");
    sim.set_injection(Injection::scripted(vec![Some(Inject::Silence); 3]));
    let mut head = Head::new(over_http(&sim, "t"), 3);
    for i in 1..=3 {
        assert!(!head.xy_clear(), "{i}");
    }
    assert_eq!(head.guard().held(), Some(Hold::Silent));
    // held: an order does not even reach the node
    let asked = sim.requests();
    assert_eq!(head.pick(1), Err(LinkError::Held(Hold::Silent)));
    assert_eq!(head.set_xy_moving(true), Err(LinkError::Held(Hold::Silent)));
    assert_eq!(sim.requests(), asked);
    // the head answers again, but is not taken for clear until a person acknowledges
    assert!(!head.xy_clear());
    assert_eq!(head.guard().silent_run(), 0);
    assert!(head.acknowledge());
    assert!(head.xy_clear());
    head.pick(1).unwrap();
    // an acknowledgement while the node is silent does not take
    sim.set_injection(Injection::scripted(vec![Some(Inject::Silence); 3]));
    for _ in 0..3 {
        head.refresh().unwrap_err();
    }
    assert_eq!(head.guard().held(), Some(Hold::Silent));
    sim.set_injection(Injection::scripted(vec![Some(Inject::Silence)]));
    head.refresh().unwrap_err();
    assert!(!head.acknowledge());
    // letting the permission go is always tried, even when held
    assert!(head.set_xy_moving(false).is_ok());
}

#[test]
fn a_head_in_its_safe_state_is_held_and_its_own_acknowledgement_lets_it_go() {
    let sim = SimHead::new(2, "t");
    let mut head = Head::new(sim.clone(), 3);
    sim.set_safe(true);
    assert!(!head.xy_clear());
    assert_eq!(head.guard().held(), Some(Hold::Safe));
    assert_eq!(head.last().map(|s| s.safe), Some(true));
    assert_eq!(head.pick(1), Err(LinkError::Held(Hold::Safe)));
    // the program has been reading the head for some seconds
    for _ in 0..3 {
        sim.elapse(1000);
        head.refresh().unwrap();
    }
    sim.elapse(1000);
    head.refresh().unwrap();
    head.acknowledge_node().unwrap();
    assert_eq!(head.guard().held(), None);
    assert!(head.xy_clear());
    head.pick(1).unwrap();
}

#[test]
fn a_safe_head_takes_the_acknowledgement_only_after_it_has_been_read_for_some_seconds() {
    let sim = SimHead::new(2, "t");
    let mut head = Head::new(over_http(&sim, "t"), 3);
    assert_eq!(head.held_read_every(), None);
    sim.set_safe(true);
    head.refresh().unwrap();
    assert_eq!(head.held_read_every(), Some(Duration::from_millis(666)));
    let still = |head: &mut Head<ScNodeLink>| {
        assert_eq!(
            refused(head.acknowledge_node().unwrap_err()),
            (409, Some("still_active".to_string()))
        );
        assert_eq!(head.guard().held(), Some(Hold::Safe));
    };
    // at once, and after reads that are not old enough
    still(&mut head);
    for _ in 0..2 {
        sim.elapse(1000);
        head.refresh().unwrap();
        still(&mut head);
    }
    // a gap longer than the watch starts the run again
    sim.elapse(2001);
    head.refresh().unwrap();
    still(&mut head);
    // reads without the token are not heard
    let mut open = sim.clone();
    for _ in 0..3 {
        sim.elapse(1000);
        open.call("GET", "/api/status", false).unwrap();
    }
    still(&mut head);
    // the reads go on, about every second: nothing is let go by them alone
    head.refresh().unwrap();
    for _ in 0..4 {
        sim.elapse(1000);
        assert!(head.refresh().unwrap().safe);
    }
    assert_eq!(head.guard().held(), Some(Hold::Safe));
    head.acknowledge_node().unwrap();
    assert_eq!((head.guard().held(), head.held_read_every()), (None, None));

    // a head that becomes safe again starts its own run
    sim.set_safe(true);
    head.refresh().unwrap();
    still(&mut head);
    // and one whose settings ask for nothing takes it at once
    sim.set_ack_wait(0, 0);
    head.acknowledge_node().unwrap();
}

#[test]
fn a_held_head_is_read_about_every_second_and_sooner_when_its_watch_is_short() {
    for (watch, every) in [(30_000, 1000), (2000, 666), (600, 200)] {
        let sim = SimHead::new(2, "t");
        sim.set_link_lost_ms(watch);
        let mut head = Head::new(sim.clone(), 3);
        head.stop().unwrap();
        sim.set_safe(true);
        head.refresh().unwrap();
        assert_eq!(head.held_read_every(), Some(Duration::from_millis(every)));
    }
}

#[test]
fn the_faults_drawn_from_a_seed_come_the_same_every_time_and_a_run_ends_in_a_sound_state() {
    fn run(seed: u64) -> (Vec<String>, u64) {
        let sim = SimHead::new(2, "t");
        sim.set_injection(Injection::seeded(seed, 80, 60, 100));
        // the client does not ask again, so every fault is seen
        let mut head = Head::new(over_http(&sim, "t"), 1000);
        let mut log = Vec::new();
        for step in 0..300u32 {
            let line = match step % 3 {
                0 => format!("{:?}", head.set_xy_moving(true).map_err(|e| e.to_string())),
                1 => format!("{:?}", head.pick(1).map_err(|e| e.to_string())),
                _ => format!("{:?}", head.set_xy_moving(false).map_err(|e| e.to_string())),
            };
            log.push(line);
        }
        (log, sim.requests())
    }
    let (a, n) = run(7);
    let (b, m) = run(7);
    assert_eq!(a, b);
    assert_eq!(n, m);
    assert_ne!(a, run(8).0);
    let silent = a.iter().filter(|l| l.contains("does not answer")).count();
    let token = a.iter().filter(|l| l.contains("refuses the token")).count();
    let interlock = a.iter().filter(|l| l.contains("refuses (409)")).count();
    assert!(
        silent > 5 && token > 5 && interlock > 5,
        "{silent} {token} {interlock}"
    );
    // about the rates asked for, with a seed that is fixed
    assert!(silent < 60 && token < 50, "{silent} {token}");
}

#[test]
fn the_answers_of_a_node_that_cannot_be_read_are_refused_not_guessed() {
    let ok = r#"{"safe":false,"xy_clear":true,"xy_moving":false,"xy_blocking":"","z_safe_mm":5.0,"selfcheck":"ok","nozzles":[]}"#;
    assert!(HeadStatus::from_body(ok).is_ok());
    for bad in [
        "",
        "not json",
        "{}",
        r#"{"safe":"yes","xy_clear":true,"xy_moving":false,"xy_blocking":"","z_safe_mm":5.0,"selfcheck":"ok"}"#,
        r#"{"safe":false,"xy_clear":true,"xy_moving":false,"xy_blocking":"a,b","z_safe_mm":5.0,"selfcheck":"ok"}"#,
        r#"{"safe":false,"xy_clear":true,"xy_moving":false,"xy_blocking":"","selfcheck":"ok"}"#,
    ] {
        assert!(
            matches!(HeadStatus::from_body(bad), Err(LinkError::Bad(_))),
            "{bad:?}"
        );
    }
    let many: Vec<String> = (1..=7)
        .map(|n| format!(r#"{{"n":{n},"phase":"idle","part":false,"vacuum_ok":false,"raised":true,"z_mm":5.0}}"#))
        .collect();
    let seven = ok.replace(
        r#""nozzles":[]"#,
        &format!(r#""nozzles":[{}]"#, many.join(",")),
    );
    assert!(matches!(
        HeadStatus::from_body(&seven),
        Err(LinkError::Bad(_))
    ));
    assert!(matches!(
        ChainStatus::from_body("{}"),
        Err(LinkError::Bad(_))
    ));
    // a key the program does not know is ignored
    let extra = ok.replace(
        r#""selfcheck":"ok""#,
        r#""selfcheck":"ok","something_new":1"#,
    );
    assert!(HeadStatus::from_body(&extra).is_ok());
}

#[test]
fn the_feeders_advance_run_out_jam_and_are_cleared_through_the_link() {
    let sim = SimFeeders::new(4, Some(3), "t");
    let mut node = Feeders::new(sim.clone(), 3);
    let s = node.refresh().unwrap().clone();
    assert_eq!((s.slots, s.online, s.safe), (4, 4, false));
    assert_eq!(s.feeders[0].remaining, Some(3));
    node.advance(1, 2).unwrap();
    assert_eq!(sim.advances(1), 2);
    assert_eq!(node.refresh().unwrap().feeders[0].remaining, Some(1));
    assert!(node.refresh().unwrap().feeders[0].low);
    node.advance(1, 1).unwrap();
    assert_eq!(
        refused(node.advance(1, 1).unwrap_err()).1.as_deref(),
        Some("empty")
    );
    assert_eq!(node.refresh().unwrap().feeders[0].seen(), Seen::Empty);
    // a feeder that does not answer is a 503, and is not taken for a fault
    sim.set_online(2, false);
    let (status, why) = refused(node.advance(2, 1).unwrap_err());
    assert_eq!((status, why.as_deref()), (503, Some("offline")));
    assert_eq!(node.refresh().unwrap().feeders[1].seen(), Seen::Unknown);
    // a jam stays until its cause is gone
    sim.jam(3);
    assert_eq!(
        refused(node.advance(3, 1).unwrap_err()).1.as_deref(),
        Some("fault")
    );
    assert_eq!(node.refresh().unwrap().feeders[2].seen(), Seen::Fault);
    assert_eq!(
        refused(node.ack(3).unwrap_err()).1.as_deref(),
        Some("still_active")
    );
    sim.clear_cause(3);
    node.ack(3).unwrap();
    node.advance(3, 1).unwrap();
    // arguments that make no sense are not asked
    let asked = sim.requests();
    for (slot, count) in [(0u8, 1u8), (33, 1), (1, 0), (1, 9)] {
        assert!(
            matches!(node.advance(slot, count), Err(LinkError::Bad(_))),
            "{slot} {count}"
        );
    }
    assert!(matches!(node.ack(0), Err(LinkError::Bad(_))));
    assert_eq!(sim.requests(), asked);
}

#[test]
fn a_feeder_node_that_goes_silent_or_safe_is_held_and_no_tape_moves() {
    let sim = SimFeeders::new(4, None, "t");
    let link = ScNodeLink::new("sim:2", "t", NodeTimes::default(), 0, Box::new(sim.clone()))
        .without_waiting();
    let mut node = Feeders::new(link, 2);
    sim.set_injection(Injection::scripted(vec![Some(Inject::Silence); 2]));
    node.refresh().unwrap_err();
    node.refresh().unwrap_err();
    assert_eq!(node.guard().held(), Some(Hold::Silent));
    let asked = sim.requests();
    assert_eq!(node.advance(1, 1), Err(LinkError::Held(Hold::Silent)));
    assert_eq!(sim.requests(), asked);
    node.refresh().unwrap();
    assert!(node.acknowledge());
    node.advance(1, 1).unwrap();
    sim.set_safe(true);
    node.refresh().unwrap();
    assert_eq!(node.guard().held(), Some(Hold::Safe));
    assert_eq!(node.advance(1, 1), Err(LinkError::Held(Hold::Safe)));
    assert_eq!(sim.advances(1), 1);
}

fn profile() -> DriverProfile {
    DriverProfile::parse(&format!("{MARLIN}\ninterlock = {XY_CLEAR} | on | xy\n")).unwrap()
}

fn ready() -> Session<SimLink> {
    let p = profile();
    let mut s = Session::new(&p, SimLink::new(GcodeSim::new(&p, Faults::default(), 1)));
    s.connect().unwrap();
    // the homing moves X and Y, so it is made while the head says it is clear
    assert!(s.set_signal(XY_CLEAR, true));
    s.home().unwrap();
    s
}

fn xy(x: f64, y: f64) -> Target {
    Target {
        x: Some(x),
        y: Some(y),
        z: None,
        rot: None,
    }
}

#[test]
fn the_axes_of_the_machine_move_only_while_the_head_says_it_is_clear() {
    let sim = SimHead::new(2, "t");
    sim.set_injection(Injection::none());
    let mut head = Head::new(over_http(&sim, "t"), 3);
    // clear: the move is made
    let mut s = ready();
    assert!(s.set_signal(XY_CLEAR, xy_clear_signal(&mut head)));
    s.move_to(&xy(5.0, 5.0), 6000.0).unwrap();
    // a nozzle goes down: the next reading is no, and the move is refused and stops the session
    sim.set_z(2, 1.0);
    assert!(s.set_signal(XY_CLEAR, xy_clear_signal(&mut head)));
    let f = s.move_to(&xy(9.0, 9.0), 6000.0).unwrap_err();
    assert_eq!(f.kind, Kind::Interlock);
    assert!(f.detail.contains(XY_CLEAR));
    assert!(s.is_halted());
    // a head that does not answer is no either
    let mut s = ready();
    sim.set_z(2, 5.0);
    sim.set_injection(Injection::scripted(vec![Some(Inject::Silence)]));
    assert!(s.set_signal(XY_CLEAR, xy_clear_signal(&mut head)));
    assert_eq!(s.signals.get(XY_CLEAR), Some(&false));
    assert_eq!(
        s.move_to(&xy(9.0, 9.0), 6000.0).unwrap_err().kind,
        Kind::Interlock
    );
    // and it is yes again once the head is heard and clear
    let mut s = ready();
    assert!(s.set_signal(XY_CLEAR, xy_clear_signal(&mut head)));
    s.move_to(&xy(9.0, 9.0), 6000.0).unwrap();
    // before anyone asked, the signal is unknown and does not satisfy the rule, for the homing or for a move
    let p = profile();
    let unasked = || {
        let mut s = Session::new(&p, SimLink::new(GcodeSim::new(&p, Faults::default(), 1)));
        s.connect().unwrap();
        s
    };
    assert_eq!(unasked().home().unwrap_err().kind, Kind::Interlock);
    assert_eq!(
        unasked().move_to(&xy(1.0, 1.0), 6000.0).unwrap_err().kind,
        Kind::Interlock
    );
}

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn node_sim(args: &[&str]) -> (i32, String) {
    let out = Command::new(BIN)
        .arg("node-sim")
        .args(args)
        .current_dir(root())
        .output()
        .unwrap();
    (
        out.status.code().unwrap(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
    )
}

#[test]
fn the_command_runs_a_job_on_made_up_nodes_with_the_same_text_for_the_same_seed() {
    let (code, a) = node_sim(&["--seed", "7", "--steps", "10"]);
    assert_eq!(code, 0, "{a}");
    assert!(
        a.contains("10 steps: 10 moved, 0 refused, 0 not clear"),
        "{a}"
    );
    assert_eq!(node_sim(&["--seed", "7", "--steps", "10"]).1, a);
    // faults drawn from the seed: the same every time, the machine stays still on the steps it could not be sure
    let (_, b) = node_sim(&[
        "--seed",
        "3",
        "--steps",
        "60",
        "--silence",
        "120",
        "--interlock",
        "150",
    ]);
    assert_eq!(
        node_sim(&[
            "--seed",
            "3",
            "--steps",
            "60",
            "--silence",
            "120",
            "--interlock",
            "150"
        ])
        .1,
        b
    );
    assert!(b.contains("not clear") && b.contains("refused"), "{b}");
    // a node that never answers is held, and the command says the check was not passed
    let (code, c) = node_sim(&["--steps", "10", "--silence", "1000"]);
    assert_eq!(code, 1, "{c}");
    assert!(c.contains("head silent"), "{c}");
    // an option that is wrong is an error of the arguments
    assert_eq!(node_sim(&["--steps", "0"]).0, 1);
    assert_eq!(node_sim(&["--oops"]).0, 2);
}

/// A node that answers every question with one status and one body, to see what the common client lets through of a refusal.
struct Fixed(u16, &'static str);

impl eh3d_serverclient::Transport for Fixed {
    fn send(
        &self,
        _request: &eh3d_serverclient::Request,
    ) -> Result<eh3d_serverclient::Reply, eh3d_serverclient::TransportError> {
        Ok(eh3d_serverclient::Reply::new(self.0, self.1))
    }
}

fn link_to(status: u16, body: &'static str) -> ScNodeLink {
    ScNodeLink::new(
        "node:1",
        "t",
        NodeTimes::default(),
        0,
        Box::new(Fixed(status, body)),
    )
    .without_waiting()
}

#[test]
fn a_node_that_refuses_the_token_is_asked_again_with_it_and_a_link_that_is_fixed_is_never_logged_out(
) {
    let mut l = link_to(401, "{\"error\":\"unauthorized\"}");
    // refused, and refused again: the token of a node is fixed in the settings, so the client forgetting it after the first refusal must not turn the second into silence or a login error
    for _ in 0..3 {
        assert_eq!(
            l.call("POST", "/api/stop", true).unwrap_err(),
            LinkError::Unauthorized
        );
    }
    // the answer of a node that accepts it comes back whole
    let mut ok = link_to(200, "{\"ok\":true}");
    assert_eq!(ok.call("POST", "/api/stop", true).unwrap(), "{\"ok\":true}");
}

#[test]
fn the_watch_of_a_node_is_read_from_its_status_and_a_firmware_that_does_not_say_it_is_none() {
    let sim = SimHead::new(2, "t");
    let mut head = Head::new(sim.clone(), 3);
    assert_eq!(head.watch_ms(), None);
    assert_eq!(head.refresh().unwrap().watch_ms, Some(2000));
    assert_eq!(head.watch_ms(), Some(2000));
    let feeders = SimFeeders::new(4, None, "t");
    feeders.set_server_lost_ms(9000);
    let mut node = Feeders::new(feeders.clone(), 3);
    assert_eq!(node.refresh().unwrap().watch_ms, Some(9000));
    assert_eq!(node.watch_ms(), Some(9000));
    let body = r#"{"safe":false,"xy_clear":true,"xy_moving":false,"xy_blocking":"","z_safe_mm":5.0,"selfcheck":"ok","nozzles":[]}"#;
    assert_eq!(HeadStatus::from_body(body).unwrap().watch_ms, None);
    for (text, watch) in [
        ("500", Some(500)),
        ("0", None),
        ("600001", None),
        ("-5", None),
        ("\"2000\"", None),
    ] {
        let with = body.replace(
            "\"selfcheck\"",
            &format!("\"link_lost_ms\":{text},\"selfcheck\""),
        );
        assert_eq!(
            HeadStatus::from_body(&with).unwrap().watch_ms,
            watch,
            "{text}"
        );
    }
    assert_eq!(beat_period_ms(2000), 666);
    assert_eq!(beat_period_ms(60), 50);
    assert!(one_lost_question_is_enough(2000, 2.0));
    assert!(!one_lost_question_is_enough(5000, 2.0));
    assert!(!one_lost_question_is_enough(2000, 0.5));
}

#[test]
fn asking_for_the_state_with_the_token_keeps_a_node_from_its_safe_state() {
    // a program that only reads the state, more often than the watch, is heard
    let sim = SimHead::new(2, "t");
    let mut head = Head::new(over_http(&sim, "t"), 3);
    let feeders = SimFeeders::new(4, None, "t");
    let mut node = Feeders::new(feeders.clone(), 3);
    for _ in 0..10 {
        assert!(!head.refresh().unwrap().safe);
        assert!(!node.refresh().unwrap().safe);
        sim.elapse(1500);
        feeders.elapse(1500);
    }
    // one that is quiet longer than the watch finds the node safe and holds it
    sim.elapse(2001);
    feeders.elapse(5001);
    assert!(head.refresh().unwrap().safe);
    assert!(node.refresh().unwrap().safe);
    assert_eq!(head.guard().held(), Some(Hold::Safe));
    assert_eq!(node.guard().held(), Some(Hold::Safe));
    for _ in 0..4 {
        sim.elapse(1000);
        head.refresh().unwrap();
    }
    head.acknowledge_node().unwrap();
    assert!(head.xy_clear());
}

#[test]
fn a_state_asked_without_the_token_is_read_but_does_not_count_as_being_heard() {
    let sim = SimHead::new(2, "t");
    let mut link = over_http(&sim, "t");
    link.call("GET", "/api/status", true).unwrap();
    for _ in 0..3 {
        sim.elapse(900);
        link.call("GET", "/api/status", false).unwrap();
    }
    let body = link.call("GET", "/api/status", false).unwrap();
    assert!(HeadStatus::from_body(&body).unwrap().safe, "{body}");
    // a program with the wrong token still reads the state
    let other = SimHead::new(2, "t");
    let mut head = Head::new(over_http(&other, "wrong"), 3);
    assert!(head.refresh().unwrap().xy_clear);
    assert_eq!(head.watch_ms(), Some(2000));
}

/// A link whose orders take until the second link has asked the node twice (or ten seconds), and a second link that counts what it asks.
struct SlowOrders {
    node: SimHead,
    asked: Arc<AtomicU32>,
}

impl NodeLink for SlowOrders {
    fn call(&mut self, method: &str, path: &str, auth: bool) -> Result<String, LinkError> {
        if method == "POST" {
            let start = Instant::now();
            while self.asked.load(Ordering::SeqCst) < 2 && start.elapsed().as_secs() < 10 {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        self.node.call(method, path, auth)
    }
}

struct Counting {
    node: SimHead,
    asked: Arc<AtomicU32>,
}

impl NodeLink for Counting {
    fn call(&mut self, method: &str, path: &str, auth: bool) -> Result<String, LinkError> {
        assert_eq!((method, path, auth), ("GET", "/api/status", true));
        let answer = self.node.call(method, path, auth);
        self.asked.fetch_add(1, Ordering::SeqCst);
        answer
    }
}

#[test]
fn the_node_is_asked_on_a_second_link_while_an_order_is_waited_for() {
    let sim = SimHead::new(2, "t");
    sim.set_link_lost_ms(600);
    let asked = Arc::new(AtomicU32::new(0));
    let slow = SlowOrders {
        node: sim.clone(),
        asked: asked.clone(),
    };
    let mut head = Head::new(slow, 3).keep_alive(Box::new(Counting {
        node: sim.clone(),
        asked: asked.clone(),
    }));
    // before the state was read the watch is not known and nothing is asked
    assert_eq!(head.beats(), (0, 0));
    head.refresh().unwrap();
    head.pick(1).unwrap();
    let (answered, missed) = head.beats();
    assert!(answered >= 2, "{answered}");
    assert_eq!(missed, 0);
    // nothing goes on being asked once the order is over
    let after = asked.load(Ordering::SeqCst);
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(asked.load(Ordering::SeqCst), after);
}

#[test]
fn the_command_says_the_watches_and_a_pause_longer_than_them_leaves_the_nodes_safe() {
    let (code, said) = node_sim(&["--steps", "3", "--pause-ms", "1500"]);
    assert_eq!(code, 0, "{said}");
    assert!(
        said.contains(
            "head: safe after 2000 ms without a question with the token; asked every 666 ms"
        ),
        "{said}"
    );
    assert!(said.contains("feeders: safe after 5000 ms"), "{said}");
    // with the default time of a question, one that gets lost does not use up the watch of any node
    assert!(!said.contains("node_timeout_s"), "{said}");
    let slow = std::env::temp_dir().join(format!("pnp_slow_node_{}.cfg", std::process::id()));
    std::fs::write(&slow, "node_timeout_s = 2\n").unwrap();
    let (code, warned) = node_sim(&["--steps", "3", "--config", slow.to_str().unwrap()]);
    let _ = std::fs::remove_file(&slow);
    assert_eq!(code, 0, "{warned}");
    assert!(warned.contains("node_timeout_s"), "{warned}");
    let (code, said) = node_sim(&["--steps", "3", "--pause-ms", "2500"]);
    assert_eq!(code, 1, "{said}");
    assert!(said.contains("head safe"), "{said}");
    assert_eq!(node_sim(&["--pause-ms", "x"]).0, 1);
}

// ---- the answers of the nodes to an order that did not end well

fn feeders_over_http(sim: &SimFeeders) -> Feeders<ScNodeLink> {
    Feeders::new(
        ScNodeLink::new("sim:1", "t", NodeTimes::default(), 0, Box::new(sim.clone()))
            .without_waiting(),
        3,
    )
}

#[test]
fn the_reason_of_the_feeder_node_is_read_over_the_link_when_it_comes_as_an_error_word() {
    let sim = SimFeeders::new(4, Some(100), "t");
    let mut node = feeders_over_http(&sim);
    sim.set_busy(true);
    assert_eq!(
        refused(node.advance(1, 1).unwrap_err()),
        (409, Some("busy".to_string()))
    );
    assert_eq!(node.guard().held(), None, "busy is no fault");
    sim.set_busy(false);
    sim.set_safe(true);
    assert_eq!(
        refused(node.advance(1, 1).unwrap_err()),
        (409, Some("safe_state".to_string()))
    );
    // the refusal says it is safe: the node is held at once and nothing more is asked of it
    assert_eq!(node.guard().held(), Some(Hold::Safe));
    let before = sim.requests();
    assert_eq!(node.advance(1, 1), Err(LinkError::Held(Hold::Safe)));
    assert_eq!(sim.requests(), before);
}

#[test]
fn a_head_that_refuses_with_safe_state_is_held_at_once_and_busy_is_no_fault() {
    let sim = SimHead::new(2, "t");
    let mut head = Head::new(sim.clone(), 3);
    sim.set_busy(true);
    assert_eq!(head.pick(1).unwrap_err().why(), Some("busy"));
    assert_eq!(head.guard().held(), None);
    sim.set_busy(false);
    sim.set_safe(true);
    assert_eq!(head.pick(1).unwrap_err().why(), Some("safe_state"));
    assert_eq!(head.guard().held(), Some(Hold::Safe));
}

#[test]
fn an_order_with_no_answer_is_followed_by_a_stop_and_a_stop_can_be_asked_while_held() {
    let sim = SimHead::new(2, "t");
    let mut head = Head::new(sim.clone(), 3);
    sim.set_injection(Injection::scripted(vec![Some(Inject::Silence)]));
    assert_eq!(head.pick(1), Err(LinkError::Silent));
    assert_eq!(sim.stops(), 1);
    sim.set_safe(true);
    head.refresh().unwrap();
    assert!(head.guard().held().is_some());
    head.stop().unwrap();
    assert_eq!(sim.stops(), 2);

    let sim = SimFeeders::new(4, Some(100), "t");
    let mut node = Feeders::new(sim.clone(), 3);
    sim.set_injection(Injection::scripted(vec![Some(Inject::Silence)]));
    assert_eq!(node.advance(1, 1), Err(LinkError::Silent));
    assert_eq!(sim.stops(), 1);
    assert_eq!(node.unsure(), [1]);
    node.stop().unwrap();
    assert_eq!(sim.stops(), 2);
}

#[test]
fn a_feeder_whose_advance_did_not_end_well_takes_no_other_until_it_is_acknowledged() {
    for why in ["stopped", "timeout", "no_answer"] {
        let sim = SimFeeders::new(4, Some(100), "t");
        let mut node = Feeders::new(sim.clone(), 3);
        sim.set_next_advance(why);
        assert_eq!(node.advance(2, 1).unwrap_err().why(), Some(why));
        assert_eq!(node.unsure(), [2]);
        let before = sim.requests();
        assert_eq!(node.advance(2, 1), Err(LinkError::Unsure(2)), "{why}");
        assert_eq!(sim.requests(), before, "nothing is sent");
        assert_eq!(sim.advances(2), 0);
        node.advance(1, 1).unwrap();
        node.ack(2).unwrap();
        assert!(node.unsure().is_empty());
        node.advance(2, 1).unwrap();
        assert_eq!(sim.advances(2), 1);
    }
    // a refusal before anything moved leaves the feeder as it was
    let sim = SimFeeders::new(4, Some(100), "t");
    let mut node = Feeders::new(sim.clone(), 3);
    sim.jam(1);
    node.advance(1, 1).unwrap_err();
    assert!(node.unsure().is_empty());
}

#[test]
fn the_errors_of_a_node_are_said_in_the_eight_languages() {
    use eh3d_phoenix_pnp::error::Lang;
    let errors = [
        LinkError::Silent,
        LinkError::Unauthorized,
        LinkError::Refused {
            status: 409,
            why: Some("busy".into()),
        },
        LinkError::Refused {
            status: 403,
            why: None,
        },
        LinkError::Bad("x".into()),
        LinkError::Held(Hold::Safe),
        LinkError::Held(Hold::Silent),
        LinkError::Unsure(3),
    ];
    for e in &errors {
        let said: std::collections::BTreeSet<String> =
            Lang::ALL.iter().map(|l| e.localized(*l)).collect();
        assert_eq!(said.len(), 8, "{e:?}");
        assert!(said.iter().all(|t| !t.contains('{')), "{said:?}");
        assert_eq!(e.to_string(), e.localized(Lang::En));
    }
    assert_eq!(
        LinkError::Held(Hold::Safe).to_string(),
        "the node is held: safe"
    );
}

#[test]
fn the_command_speaks_the_language_asked_and_picks_nothing_when_the_feeder_did_not_advance() {
    let (code, text) = node_sim(&["--seed", "7", "--steps", "3", "--lang", "es"]);
    assert_eq!(code, 0, "{text}");
    assert!(
        text.contains("paso 1: movido; toma true") && text.contains("3 pasos: 3 movidos"),
        "{text}"
    );
    assert!(text.contains("pasa a seguro tras"), "{text}");
    // with every request silent but the ones of the head nothing can be told apart, so the faults are drawn at a high rate
    let (_, text) = node_sim(&["--seed", "5", "--steps", "40", "--silence", "250"]);
    for line in text.lines().filter(|l| l.contains("did not advance")) {
        assert!(line.contains("nothing is picked"), "{line}");
    }
}

// ---- the time of a question and the time of an order

/// A node that keeps the method and the time it was given for each request.
struct Clock(Arc<std::sync::Mutex<Vec<(String, Duration)>>>);

impl eh3d_serverclient::Transport for Clock {
    fn send(
        &self,
        request: &eh3d_serverclient::Request,
    ) -> Result<eh3d_serverclient::Reply, eh3d_serverclient::TransportError> {
        self.0
            .lock()
            .unwrap()
            .push((request.method.clone(), request.timeout));
        Ok(eh3d_serverclient::Reply::new(200, "{}".to_string()))
    }
}

#[test]
fn a_question_has_the_time_of_a_question_and_an_order_keeps_its_own() {
    let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
    let node = Box::new(Clock(seen.clone()));
    let mut link = ScNodeLink::new("node:1", "t", NodeTimes::default(), 0, node).without_waiting();
    link.call("GET", "/api/status", true).unwrap();
    link.call("POST", "/api/z?n=1&mm=1.000", true).unwrap();
    assert_eq!(
        *seen.lock().unwrap(),
        vec![
            ("GET".to_string(), Duration::from_millis(500)),
            ("POST".to_string(), Duration::from_secs(2)),
        ]
    );
}

#[test]
fn half_a_second_for_a_question_is_the_default_and_the_settings_accept_it() {
    use eh3d_phoenix_pnp::config::MachineConfig;
    let d = MachineConfig::default();
    assert_eq!((d.node_timeout_s, d.node_order_timeout_s), (0.5, 2.0));
    // under the 2000 ms of the watch of the head
    assert!(!one_lost_question_is_enough(2000, d.node_timeout_s));
    let c = MachineConfig::parse("node_timeout_s = 0.5\nnode_order_timeout_s = 7.5\n").unwrap();
    assert_eq!((c.node_timeout_s, c.node_order_timeout_s), (0.5, 7.5));
    for bad in [
        "node_timeout_s = 0",
        "node_timeout_s = 121",
        "node_order_timeout_s = 0.2",
    ] {
        assert!(MachineConfig::parse(bad).is_err(), "{bad}");
    }
}

// ---- a stop asked for in the middle of an order

/// A link whose orders wait, up to ten seconds, until the node has been asked to stop, and then end as the node says: stopped.
struct WaitsForStop {
    node: SimHead,
}

impl NodeLink for WaitsForStop {
    fn call(&mut self, method: &str, path: &str, auth: bool) -> Result<String, LinkError> {
        if method == "POST" && path != "/api/stop" {
            let before = self.node.stops();
            let start = Instant::now();
            while self.node.stops() == before && start.elapsed().as_secs() < 10 {
                std::thread::sleep(Duration::from_millis(5));
            }
            if self.node.stops() > before {
                return Err(LinkError::Refused {
                    status: 409,
                    why: Some("stopped".to_string()),
                });
            }
        }
        self.node.call(method, path, auth)
    }
}

/// The same for the feeder node.
struct FeedersWaitForStop {
    node: SimFeeders,
}

impl NodeLink for FeedersWaitForStop {
    fn call(&mut self, method: &str, path: &str, auth: bool) -> Result<String, LinkError> {
        if method == "POST" && path.starts_with("/api/feeder/advance") {
            let before = self.node.stops();
            let start = Instant::now();
            while self.node.stops() == before && start.elapsed().as_secs() < 10 {
                std::thread::sleep(Duration::from_millis(5));
            }
            if self.node.stops() > before {
                return Err(LinkError::Refused {
                    status: 409,
                    why: Some("stopped".to_string()),
                });
            }
        }
        self.node.call(method, path, auth)
    }
}

/// A link on which somebody asks for the stop while an order is waited for, and which has no second link.
struct AsksDuringOrder {
    node: SimHead,
    handle: StopHandle,
}

impl NodeLink for AsksDuringOrder {
    fn call(&mut self, method: &str, path: &str, auth: bool) -> Result<String, LinkError> {
        if method == "POST" && path != "/api/stop" {
            self.handle.request();
        }
        self.node.call(method, path, auth)
    }
}

/// A link that loses the first stops that are asked.
struct LosesStops {
    node: SimHead,
    lose: u32,
}

impl NodeLink for LosesStops {
    fn call(&mut self, method: &str, path: &str, auth: bool) -> Result<String, LinkError> {
        if path == "/api/stop" && self.lose > 0 {
            self.lose -= 1;
            return Err(LinkError::Silent);
        }
        self.node.call(method, path, auth)
    }
}

#[test]
fn a_stop_asked_for_in_the_middle_of_an_order_reaches_the_head_at_once_and_holds_it() {
    let sim = SimHead::new(2, "t");
    // a watch of thirty seconds: the second link asks every ten, so only the wake-up of the request can bring the stop in time
    sim.set_link_lost_ms(30_000);
    let handle = StopHandle::new();
    let mut head = Head::new(WaitsForStop { node: sim.clone() }, 3)
        .keep_alive(Box::new(sim.clone()))
        .with_stop(handle.clone());
    head.refresh().unwrap();
    assert_eq!(head.watch_ms(), Some(30_000));
    let asker = handle.clone();
    let thread = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(100));
        asker.request();
    });
    let start = Instant::now();
    let err = head.pick(1).unwrap_err();
    thread.join().unwrap();
    assert_eq!(err.why(), Some("stopped"), "{err}");
    assert!(
        start.elapsed() < Duration::from_secs(5),
        "{:?}",
        start.elapsed()
    );
    assert_eq!(sim.stops(), 1);
    assert_eq!((handle.delivered(), handle.failed()), (1, 0));
    assert!(!handle.is_requested());
    assert_eq!(head.guard().held(), Some(Hold::Stopped));
    // nothing that moves is asked of it now, and the interlock does not take it for clear
    let before = sim.requests();
    assert_eq!(head.pick(1), Err(LinkError::Held(Hold::Stopped)));
    assert_eq!(sim.requests(), before);
    assert!(!head.xy_clear());
    // a person acknowledges and the hold goes
    assert!(head.acknowledge());
    assert_eq!(head.guard().held(), None);
}

#[test]
fn a_stop_asked_for_in_the_middle_of_an_advance_holds_the_node_and_leaves_the_tape_unsure() {
    let sim = SimFeeders::new(4, Some(100), "t");
    sim.set_server_lost_ms(30_000);
    let handle = StopHandle::new();
    let mut feeders = Feeders::new(FeedersWaitForStop { node: sim.clone() }, 3)
        .keep_alive(Box::new(sim.clone()))
        .with_stop(handle.clone());
    feeders.refresh().unwrap();
    assert_eq!(feeders.watch_ms(), Some(30_000));
    let asker = handle.clone();
    let thread = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(100));
        asker.request();
    });
    let err = feeders.advance(2, 1).unwrap_err();
    thread.join().unwrap();
    assert_eq!(err.why(), Some("stopped"), "{err}");
    assert_eq!(sim.stops(), 1);
    assert_eq!((handle.delivered(), handle.failed()), (1, 0));
    assert_eq!(feeders.guard().held(), Some(Hold::Stopped));
    assert_eq!(feeders.unsure(), vec![2]);
    // no other feeder is advanced while the node is held
    assert_eq!(feeders.advance(3, 1), Err(LinkError::Held(Hold::Stopped)));
    assert!(feeders.acknowledge());
    // and the tape of the one that was stopped waits for a person to look at it
    assert_eq!(feeders.advance(2, 1), Err(LinkError::Unsure(2)));
    feeders.ack(2).unwrap();
    assert!(feeders.unsure().is_empty());
}

#[test]
fn without_a_second_link_the_stop_is_sent_as_soon_as_the_order_is_over() {
    let sim = SimHead::new(2, "t");
    let handle = StopHandle::new();
    let mut head = Head::new(
        AsksDuringOrder {
            node: sim.clone(),
            handle: handle.clone(),
        },
        3,
    )
    .with_stop(handle.clone());
    // the order itself ends well: nobody could stop it half way
    assert!(head.pick(1).is_ok());
    assert_eq!(sim.stops(), 1);
    assert_eq!((handle.delivered(), handle.failed()), (1, 0));
    assert!(!handle.is_requested());
    assert_eq!(head.guard().held(), Some(Hold::Stopped));
    assert_eq!(head.pick(1), Err(LinkError::Held(Hold::Stopped)));
}

#[test]
fn a_stop_asked_for_before_an_order_comes_before_it_and_the_order_is_not_sent() {
    let sim = SimHead::new(2, "t");
    let handle = StopHandle::new();
    let mut head = Head::new(sim.clone(), 3).with_stop(handle.clone());
    let before = sim.requests();
    handle.request();
    assert_eq!(head.pick(1), Err(LinkError::Held(Hold::Stopped)));
    // the only thing that was asked of the node is the stop
    assert_eq!(sim.requests(), before + 1);
    assert_eq!(sim.stops(), 1);
    assert!(!handle.is_requested());
    // a head that is held for another reason is stopped all the same
    let other = SimHead::new(2, "t");
    let handle = StopHandle::new();
    let mut held = Head::new(other.clone(), 3).with_stop(handle.clone());
    other.set_safe(true);
    assert_eq!(held.pick(1).unwrap_err().why(), Some("safe_state"));
    assert_eq!(held.guard().held(), Some(Hold::Safe));
    handle.request();
    assert_eq!(held.pick(1), Err(LinkError::Held(Hold::Safe)));
    assert_eq!(other.stops(), 1);
}

#[test]
fn a_stop_that_does_not_arrive_is_asked_again_before_anything_else_and_cannot_be_acknowledged() {
    let sim = SimHead::new(2, "t");
    let handle = StopHandle::new();
    let mut head = Head::new(
        LosesStops {
            node: sim.clone(),
            lose: 1,
        },
        3,
    )
    .with_stop(handle.clone());
    handle.request();
    assert_eq!(head.pick(1), Err(LinkError::Held(Hold::Stopped)));
    assert_eq!((handle.delivered(), handle.failed()), (0, 1));
    assert!(handle.is_requested());
    assert_eq!(sim.stops(), 0);
    // the head is held and a person cannot let it go while the stop has not arrived
    assert!(!head.acknowledge());
    assert_eq!(head.guard().held(), Some(Hold::Stopped));
    // the next order finds the request and sends the stop first
    assert_eq!(head.pick(1), Err(LinkError::Held(Hold::Stopped)));
    assert_eq!((handle.delivered(), handle.failed()), (1, 1));
    assert!(!handle.is_requested());
    assert_eq!(sim.stops(), 1);
    assert!(head.acknowledge());
    assert_eq!(head.guard().held(), None);
}

#[test]
fn a_stop_that_the_second_link_loses_is_tried_again_at_its_next_question() {
    let sim = SimHead::new(2, "t");
    // a watch of 600 ms: the second link asks every 200 ms
    sim.set_link_lost_ms(600);
    let handle = StopHandle::new();
    let mut head = Head::new(WaitsForStop { node: sim.clone() }, 3)
        .keep_alive(Box::new(LosesStops {
            node: sim.clone(),
            lose: 1,
        }))
        .with_stop(handle.clone());
    head.refresh().unwrap();
    let asker = handle.clone();
    let thread = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(100));
        asker.request();
    });
    let err = head.pick(1).unwrap_err();
    thread.join().unwrap();
    assert_eq!(err.why(), Some("stopped"), "{err}");
    // the first try was lost, the second one arrived
    assert_eq!(sim.stops(), 1);
    assert_eq!((handle.delivered(), handle.failed()), (1, 1));
    assert!(!handle.is_requested());
    assert_eq!(head.guard().held(), Some(Hold::Stopped));
}

#[test]
fn a_plain_stop_clears_the_request_and_holds_nothing() {
    let sim = SimHead::new(2, "t");
    let handle = StopHandle::new();
    let mut head = Head::new(sim.clone(), 3).with_stop(handle.clone());
    handle.request();
    head.stop().unwrap();
    assert!(!handle.is_requested());
    assert_eq!(sim.stops(), 1);
    assert!(head.pick(1).is_ok());
    assert_eq!(head.guard().held(), None);
}

#[test]
fn the_copies_of_a_handle_share_the_request_and_the_hold_is_said_in_eight_languages() {
    let a = StopHandle::new();
    let b = a.clone();
    assert!(!a.is_requested() && !b.is_requested());
    b.request();
    assert!(a.is_requested());
    assert_eq!((a.delivered(), a.failed()), (0, 0));
    let words: Vec<&str> = Lang::ALL
        .iter()
        .map(|l| Hold::Stopped.localized(*l))
        .collect();
    assert_eq!(
        words,
        vec![
            "stopped",
            "parado",
            "gestoppt",
            "arrêté",
            "fermato",
            "停止",
            "已停止",
            "parado"
        ]
    );
    assert_eq!(Hold::Stopped.name(), "stopped");
    for lang in Lang::ALL {
        let said = LinkError::Held(Hold::Stopped).localized(lang);
        assert!(said.contains(Hold::Stopped.localized(lang)), "{said}");
    }
}

// ---- the second link and the stop in the command that drives the made-up nodes

#[test]
fn a_head_that_was_asked_to_stop_is_not_clear_and_the_stop_goes_out_with_the_next_question() {
    let sim = SimHead::new(2, "t");
    let handle = StopHandle::new();
    let mut head = Head::new(sim.clone(), 3).with_stop(handle.clone());
    assert!(head.xy_clear());
    handle.request();
    // the head says it is clear, but it was asked to stop: it is not clear, and the stop reached it
    assert!(!head.xy_clear());
    assert_eq!(sim.stops(), 1);
    assert_eq!(head.guard().held(), Some(Hold::Stopped));
    assert!(!handle.is_requested());
}

#[test]
fn reading_the_state_sends_the_stop_that_was_asked_for_first() {
    let sim = SimHead::new(2, "t");
    let handle = StopHandle::new();
    let mut head = Head::new(sim.clone(), 3).with_stop(handle.clone());
    handle.request();
    head.refresh().unwrap();
    assert_eq!(sim.stops(), 1);
    assert_eq!(head.guard().held(), Some(Hold::Stopped));
    let feed = SimFeeders::new(4, Some(100), "t");
    let handle = StopHandle::new();
    let mut feeders = Feeders::new(feed.clone(), 3).with_stop(handle.clone());
    handle.request();
    feeders.refresh().unwrap();
    assert_eq!(feed.stops(), 1);
    assert_eq!(feeders.guard().held(), Some(Hold::Stopped));
    assert!(!handle.is_requested());
}

#[test]
fn the_command_asks_the_nodes_on_a_second_link_while_an_advance_is_waited_for() {
    // the watches are 300 ms, so the second link asks every 100 ms while the advance takes 700 ms
    let args = ["--steps", "1", "--order-ms", "700", "--watch-ms", "300"];
    let (code, plain) = node_sim(&args);
    assert_eq!(code, 0, "{plain}");
    assert!(!plain.contains("second link"), "{plain}");
    let mut with = args.to_vec();
    with.push("--second-link");
    let (code, said) = node_sim(&with);
    assert_eq!(code, 0, "{said}");
    let line = said
        .lines()
        .find(|l| l.starts_with("second link: the head was asked"))
        .unwrap_or_else(|| panic!("{said}"));
    let feeders_asked: u32 = line
        .split("and the feeders ")
        .nth(1)
        .and_then(|rest| rest.split(' ').next())
        .and_then(|n| n.parse().ok())
        .unwrap_or_else(|| panic!("{line}"));
    assert!(feeders_asked >= 2, "{line}");
    // in Spanish it says the same in Spanish
    with.extend(["--lang", "es"]);
    let (_, spanish) = node_sim(&with);
    assert!(
        spanish.contains("segundo enlace: se preguntó al cabezal"),
        "{spanish}"
    );
}

#[test]
fn a_stop_pressed_during_an_advance_arrives_at_once_on_the_second_link_and_holds_both_nodes() {
    let start = Instant::now();
    let (code, said) = node_sim(&[
        "--steps",
        "3",
        "--order-ms",
        "2000",
        "--watch-ms",
        "3000",
        "--second-link",
        "--stop-at-step",
        "1",
    ]);
    // the advance was to take two seconds and the stop ended it long before
    assert!(
        start.elapsed() < Duration::from_millis(1500),
        "{:?}",
        start.elapsed()
    );
    assert_eq!(code, 1, "{said}");
    assert!(
        said.contains("step 1: moved; the feeder did not advance and nothing is picked"),
        "{said}"
    );
    assert!(said.contains("stopped"), "{said}");
    assert!(said.contains("step 2: the head is not clear"), "{said}");
    assert!(said.contains("head stopped, feeders stopped"), "{said}");
}

#[test]
fn without_a_second_link_the_stop_waits_for_the_advance_and_then_holds_the_nodes() {
    let (code, said) = node_sim(&["--steps", "2", "--order-ms", "300", "--stop-at-step", "1"]);
    assert_eq!(code, 1, "{said}");
    // the advance ended well, the head was asked to stop before it picked, and nothing was picked
    assert!(
        said.contains("step 1: moved; pick false, place false"),
        "{said}"
    );
    assert!(said.contains("step 2: the head is not clear"), "{said}");
    assert!(said.contains("head stopped, feeders stopped"), "{said}");
    // the stop of the last step goes out too
    let (code, last) = node_sim(&[
        "--steps",
        "2",
        "--stop-at-step",
        "2",
        "--second-link",
        "--order-ms",
        "200",
    ]);
    assert_eq!(code, 1, "{last}");
    assert!(last.contains("head stopped, feeders stopped"), "{last}");
}

#[test]
fn the_options_of_the_second_link_and_of_the_stop_are_checked() {
    assert_eq!(node_sim(&["--steps", "3", "--stop-at-step", "4"]).0, 1);
    assert_eq!(node_sim(&["--stop-at-step", "0"]).0, 1);
    assert_eq!(node_sim(&["--order-ms", "x"]).0, 1);
    assert_eq!(node_sim(&["--order-ms", "60001"]).0, 1);
    assert_eq!(node_sim(&["--watch-ms", "0"]).0, 1);
    // without the new options the command says what it said before
    let (code, said) = node_sim(&["--seed", "7", "--steps", "10"]);
    assert_eq!(code, 0, "{said}");
    assert!(
        !said.contains("second link") && !said.contains("stopped"),
        "{said}"
    );
}

// ---- the races between the general stop and an order or a confirmation

/// A head link on which the order is asked for the stop and then held back until the stop has reached the head: the order arrives after the stop.
struct OrderAfterStop {
    node: SimHead,
    handle: StopHandle,
}

impl NodeLink for OrderAfterStop {
    fn call(&mut self, method: &str, path: &str, auth: bool) -> Result<String, LinkError> {
        if method == "POST" && path.starts_with("/api/nozzle/") {
            let before = self.node.stops();
            self.handle.request();
            let start = Instant::now();
            while self.node.stops() == before && start.elapsed() < Duration::from_secs(5) {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        self.node.call(method, path, auth)
    }
}

#[test]
fn an_order_that_reaches_the_head_after_the_stop_is_followed_by_the_stop_again() {
    let sim = SimHead::new(2, "t");
    let handle = StopHandle::new();
    let mut head = Head::new(
        OrderAfterStop {
            node: sim.clone(),
            handle: handle.clone(),
        },
        3,
    )
    .keep_alive(Box::new(sim.clone()))
    .with_stop(handle.clone());
    assert!(head.pick(1).is_ok());
    // the second link stopped the head before the order got there, so the stop is the last thing it hears
    assert_eq!(sim.stops(), 2);
    assert_eq!((handle.delivered(), handle.failed()), (2, 0));
    assert!(!handle.is_requested());
    assert_eq!(head.guard().held(), Some(Hold::Stopped));
}

/// A link on which somebody looks at the handle while the stop is on its way.
struct LooksWhileSending {
    node: SimHead,
    handle: StopHandle,
    seen: Arc<AtomicBool>,
}

impl NodeLink for LooksWhileSending {
    fn call(&mut self, method: &str, path: &str, auth: bool) -> Result<String, LinkError> {
        if path == "/api/stop" {
            self.seen
                .store(self.handle.is_requested(), Ordering::SeqCst);
        }
        self.node.call(method, path, auth)
    }
}

#[test]
fn a_stop_on_its_way_is_not_taken_for_one_that_arrived() {
    let sim = SimHead::new(2, "t");
    let handle = StopHandle::new();
    let seen = Arc::new(AtomicBool::new(false));
    let mut head = Head::new(
        LooksWhileSending {
            node: sim.clone(),
            handle: handle.clone(),
            seen: seen.clone(),
        },
        3,
    )
    .with_stop(handle.clone());
    handle.request();
    head.refresh().unwrap();
    assert!(
        seen.load(Ordering::SeqCst),
        "pending until the head answered"
    );
    assert!(!handle.is_requested());
    assert_eq!(handle.asked(), 1);
}

/// A link on which the stop is asked for while the person's confirmation is on its way.
struct StopDuringAck {
    node: SimHead,
    handle: StopHandle,
}

impl NodeLink for StopDuringAck {
    fn call(&mut self, method: &str, path: &str, auth: bool) -> Result<String, LinkError> {
        if path == "/api/ack" {
            self.handle.request();
        }
        self.node.call(method, path, auth)
    }
}

#[test]
fn a_stop_that_comes_while_a_person_confirms_is_not_confirmed_with_it() {
    let sim = SimHead::new(2, "t");
    let handle = StopHandle::new();
    let mut head = Head::new(
        StopDuringAck {
            node: sim.clone(),
            handle: handle.clone(),
        },
        3,
    )
    .with_stop(handle.clone());
    assert!(head.acknowledge_node().is_err());
    assert_eq!(sim.stops(), 1);
    assert_eq!(head.guard().held(), Some(Hold::Stopped));
    // a stop that was asked for before the confirmation goes out instead of it
    handle.request();
    assert!(head.acknowledge_node().is_err());
    assert_eq!(sim.stops(), 2);
    assert_eq!(head.guard().held(), Some(Hold::Stopped));
}

#[test]
fn the_tape_of_a_feeder_is_not_confirmed_while_a_stop_is_on_its_way() {
    let sim = SimFeeders::new(4, Some(100), "t");
    let handle = StopHandle::new();
    let mut feeders = Feeders::new(sim.clone(), 3).with_stop(handle.clone());
    handle.request();
    assert_eq!(feeders.ack(2), Err(LinkError::Held(Hold::Stopped)));
    assert_eq!(sim.stops(), 1);
    assert_eq!(feeders.guard().held(), Some(Hold::Stopped));
    assert!(feeders.ack(2).is_ok());
}

#[test]
fn whenever_the_stop_comes_while_orders_run_the_head_ends_stopped_and_held() {
    // the moment of the press moves from before the first order to well into the run
    for round in 0..40u64 {
        let sim = SimHead::new(2, "t");
        let handle = StopHandle::new();
        let mut head = Head::new(sim.clone(), 3)
            .keep_alive(Box::new(sim.clone()))
            .with_stop(handle.clone());
        let asker = handle.clone();
        let thread = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_micros(round * 50));
            asker.request();
        });
        let mut orders = 0;
        while head.guard().held().is_none() && orders < 100_000 {
            let _ = head.move_z(1, 5.0);
            orders += 1;
        }
        thread.join().unwrap();
        // a request that came after the last order goes out with the next question
        let _ = head.refresh();
        assert!(sim.stops() >= 1, "round {round}");
        assert!(!handle.is_requested(), "round {round}");
        assert_eq!(head.guard().held(), Some(Hold::Stopped), "round {round}");
        assert_eq!(
            head.pick(1),
            Err(LinkError::Held(Hold::Stopped)),
            "round {round}"
        );
    }
}

/// A head link that never answers an order of a nozzle and loses the first `lose` stops.
struct SilentOrderAndStops {
    node: SimHead,
    lose: u32,
}

impl NodeLink for SilentOrderAndStops {
    fn call(&mut self, method: &str, path: &str, auth: bool) -> Result<String, LinkError> {
        if path.starts_with("/api/nozzle/") {
            return Err(LinkError::Silent);
        }
        if path == "/api/stop" && self.lose > 0 {
            self.lose -= 1;
            return Err(LinkError::Silent);
        }
        self.node.call(method, path, auth)
    }
}

#[test]
fn a_stop_that_gets_no_answer_after_a_silent_order_holds_the_head_and_is_sent_again() {
    // the rescue stop and the try that follows it are both lost
    let sim = SimHead::new(2, "t");
    let handle = StopHandle::new();
    let mut head = Head::new(
        SilentOrderAndStops {
            node: sim.clone(),
            lose: 2,
        },
        3,
    )
    .with_stop(handle.clone());
    assert_eq!(head.pick(1), Err(LinkError::Silent));
    assert!(handle.is_requested());
    assert_eq!((handle.delivered(), handle.failed()), (0, 2));
    assert_eq!(head.guard().held(), Some(Hold::Stopped));
    assert!(!head.acknowledge());
    // it goes out with the next question
    head.refresh().unwrap();
    assert!(!handle.is_requested());
    assert_eq!(sim.stops(), 1);
    assert_eq!(head.guard().held(), Some(Hold::Stopped));

    // a head with no handle of its own does not forget the stop either
    let sim = SimHead::new(2, "t");
    let mut head = Head::new(
        SilentOrderAndStops {
            node: sim.clone(),
            lose: 1,
        },
        3,
    );
    assert_eq!(head.pick(1), Err(LinkError::Silent));
    assert_eq!(sim.stops(), 1, "tried again at once");
    assert_eq!(head.guard().held(), Some(Hold::Stopped));
    assert_eq!(head.pick(1), Err(LinkError::Held(Hold::Stopped)));
}

#[test]
fn the_paste_dispenser_of_the_head_is_asked_pulsed_and_stopped() {
    let sim = SimHead::new(1, "t");
    let mut head = Head::new(over_http(&sim, "t"), 3);
    // with no actuator named there is no dispenser
    assert!(!head.dispenser().unwrap().configured);
    assert_eq!(
        refused(head.dispenser_pulse().unwrap_err()),
        (409, Some("not_configured".into()))
    );
    sim.set_dispenser(100, 0);
    let s = head.dispenser_pulse().unwrap();
    assert_eq!((s.phase.as_str(), s.busy, s.pulses), ("pulsing", true, 1));
    // a pulse never starts while one runs, and a priming of 0 ms is none
    assert_eq!(
        refused(head.dispenser_pulse().unwrap_err()),
        (409, Some("busy".into()))
    );
    sim.elapse(100);
    assert!(!head.dispenser().unwrap().busy);
    assert_eq!(
        refused(head.dispenser_prime().unwrap_err()),
        (409, Some("no_priming".into()))
    );
    sim.set_dispenser(100, 500);
    assert_eq!(head.dispenser_prime().unwrap().phase, "priming");
    assert_eq!(head.dispenser_stop().unwrap().phase, "idle");
    // a safe head starts nothing
    sim.set_safe(true);
    assert_eq!(
        refused(head.dispenser_pulse().unwrap_err()),
        (409, Some("safe_state".into()))
    );
    assert_eq!(head.dispenser().unwrap().pulses, 1);
}

#[test]
fn a_held_head_is_not_asked_for_paste() {
    let sim = SimHead::new(1, "t");
    sim.set_dispenser(100, 0);
    let mut head = Head::new(over_http(&sim, "t"), 3);
    head.stop().unwrap();
    sim.set_safe(true);
    assert!(head.refresh().unwrap().safe);
    let asked = sim.requests();
    assert!(matches!(head.dispenser_pulse(), Err(LinkError::Held(_))));
    assert_eq!(sim.requests(), asked);
}

#[test]
fn node_sim_with_dispense_gives_a_pulse_at_each_step_that_moves() {
    let out = Command::new(BIN)
        .args(["node-sim", "--steps", "3", "--dispense"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
    let said = String::from_utf8_lossy(&out.stdout);
    assert_eq!(said.matches("paste pulse true").count(), 3, "{said}");
}

#[test]
fn a_safe_feeder_node_is_let_go_only_by_its_own_acknowledgement_and_its_feeders_stay_safe() {
    let sim = SimFeeders::new(2, None, "t");
    let link = ScNodeLink::new("sim:2", "t", NodeTimes::default(), 0, Box::new(sim.clone()))
        .without_waiting();
    let mut node = Feeders::new(link, 3);
    sim.set_safe(true);
    assert!(node.refresh().unwrap().safe);
    // releasing the hold of the program alone does not last: the next read holds the node again
    assert!(node.acknowledge());
    node.refresh().unwrap();
    assert_eq!(node.guard().held(), Some(Hold::Safe));
    node.acknowledge_node().unwrap();
    assert_eq!(node.guard().held(), None);
    let chain = node.refresh().unwrap().clone();
    assert!(!chain.safe);
    assert_eq!(node.guard().held(), None);
    // each feeder is still in its own safe state and nothing has moved
    assert!(chain
        .feeders
        .iter()
        .all(|f| f.state == "safe" && f.fault == "FDR-L01"));
    assert_eq!((sim.advances(1), sim.advances(2)), (0, 0));
    node.ack(1).unwrap();
    assert_eq!(node.refresh().unwrap().feeders[0].state, "idle");
}

#[test]
fn a_feeder_node_with_its_stop_button_open_refuses_the_acknowledgement() {
    let sim = SimFeeders::new(2, None, "t");
    let link = ScNodeLink::new("sim:2", "t", NodeTimes::default(), 0, Box::new(sim.clone()))
        .without_waiting();
    let mut node = Feeders::new(link, 3);
    sim.set_stop_button(true);
    node.refresh().unwrap();
    assert_eq!(
        node.acknowledge_node().unwrap_err().why(),
        Some("stop_pressed")
    );
    assert_eq!(node.guard().held(), Some(Hold::Safe));
    assert_eq!(node.ack(1).unwrap_err().why(), Some("safe_state"));
    sim.set_stop_button(false);
    node.acknowledge_node().unwrap();
    assert_eq!(node.guard().held(), None);
}

#[test]
fn a_stop_that_the_second_link_loses_is_sent_again_without_waiting_for_the_next_question() {
    let sim = SimHead::new(2, "t");
    // the next question of the second link is ten seconds away
    sim.set_link_lost_ms(30_000);
    let handle = StopHandle::new();
    let mut head = Head::new(WaitsForStop { node: sim.clone() }, 3)
        .keep_alive(Box::new(LosesStops {
            node: sim.clone(),
            lose: 1,
        }))
        .with_stop(handle.clone());
    head.refresh().unwrap();
    let asker = handle.clone();
    let thread = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(100));
        asker.request();
    });
    let start = Instant::now();
    let _ = head.pick(1);
    thread.join().unwrap();
    assert!(
        start.elapsed() < Duration::from_secs(5),
        "{:?}",
        start.elapsed()
    );
    assert!(sim.stops() >= 1);
}

#[test]
fn a_good_status_with_ok_false_in_the_answer_is_a_refusal() {
    use eh3d_phoenix_pnp::nodelink::answer;
    let no = r#"{"ok":false,"why":"busy"}"#;
    assert_eq!(
        answer(200, no.to_string()).unwrap_err(),
        LinkError::Refused {
            status: 200,
            why: Some("busy".to_string())
        }
    );
    // the same through the link that speaks with a node
    assert!(matches!(
        link_to(200, r#"{"ok":false,"why":"busy"}"#).call("POST", "/api/stop", true),
        Err(LinkError::Refused { status: 200, .. })
    ));
    // an answer that says yes, and a state that says nothing about it, are no refusal
    for good in [r#"{"ok":true}"#, r#"{"safe":false}"#, ""] {
        assert_eq!(answer(200, good.to_string()).unwrap(), good);
    }
}
