// =============================================================================
// EH3D-PHOENIX-PNP - tests/nodeorder.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! `node-order` and `node-job` against nodes on a computer that are reached over real HTTP on this machine: what is sent and what is not, the second link and the stop.

use eh3d_phoenix_pnp::nodelink::{LinkError, NodeLink};
use eh3d_phoenix_pnp::nodesim::{SimFeeders, SimHead};
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::Duration;

const BIN: &str = env!("CARGO_BIN_EXE_phoenix-pnp");

/// Serves a node on this computer: every connection is one request, as the common client sends it.
fn serve<N: NodeLink + Clone + Send + 'static>(node: N) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut node = node.clone();
            std::thread::spawn(move || {
                let mut reader = BufReader::new(stream);
                let mut first = String::new();
                if reader.read_line(&mut first).is_err() {
                    return;
                }
                let mut words = first.split(' ');
                let (method, path) = (
                    words.next().unwrap_or("").to_string(),
                    words.next().unwrap_or("").to_string(),
                );
                let mut auth = false;
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).is_err() || line.trim().is_empty() {
                        break;
                    }
                    if line.to_ascii_lowercase().starts_with("authorization:") {
                        auth = line.trim().ends_with(" t");
                    }
                }
                let (status, body) = match node.call(&method, &path, auth) {
                    Ok(body) => (200, body),
                    Err(LinkError::Unauthorized) => (401, "{\"error\":\"unauthorized\"}".into()),
                    Err(LinkError::Refused { status, why }) => (
                        status,
                        format!("{{\"why\":\"{}\"}}", why.unwrap_or_default()),
                    ),
                    Err(_) => return,
                };
                let _ = write!(
                    reader.get_mut(),
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            });
        }
    });
    address
}

struct Bench {
    head: SimHead,
    feeders: SimFeeders,
    dir: PathBuf,
}

impl Bench {
    fn new(name: &str, orders: bool) -> Bench {
        let head = SimHead::new(1, "t");
        let feeders = SimFeeders::new(8, Some(100), "t");
        let dir =
            std::env::temp_dir().join(format!("eh3d-nodeorder-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let settings = format!(
            "node_orders = {}\nnode_head_address = {}\nnode_feeder_address = {}\nnode_head_token = t\nnode_feeder_token = t\nnode_order_timeout_s = 20\n",
            if orders { "on" } else { "off" },
            serve(head.clone()),
            serve(feeders.clone()),
        );
        std::fs::write(dir.join("machine.cfg"), settings).unwrap();
        Bench { head, feeders, dir }
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(BIN);
        command
            .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")))
            .args(args)
            .args(["--config"])
            .arg(self.dir.join("machine.cfg"));
        command
    }

    fn run(&self, args: &[&str]) -> Output {
        self.command(args).stdin(Stdio::null()).output().unwrap()
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn said(o: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

const JOB: [&str; 14] = [
    "node-job",
    "examples/board.pos",
    "examples/feeders.csv",
    "examples/driver_marlin.cfg",
    "--packages",
    "examples/packages.csv",
    "--slot",
    "F1=1",
    "--slot",
    "F2=2",
    "--slot",
    "F3=3",
    "--slot",
    "F4=4",
];

#[test]
fn an_order_is_sent_only_with_the_switch_on_and_the_confirmation() {
    let off = Bench::new("off", false);
    let o = off.run(&["node-order", "feeder", "advance", "1"]);
    assert_eq!(o.status.code(), Some(0), "{}", said(&o));
    assert!(said(&o).contains("nothing was sent"), "{}", said(&o));
    let o = off.run(&["node-order", "feeder", "advance", "1", "--confirm"]);
    assert_eq!(o.status.code(), Some(1), "{}", said(&o));
    assert!(said(&o).contains("node_orders is off"), "{}", said(&o));
    assert_eq!((off.head.requests(), off.feeders.requests()), (0, 0));
    // a question and a stop do not need the switch
    let o = off.run(&["node-order", "head", "status"]);
    assert_eq!(o.status.code(), Some(0), "{}", said(&o));
    assert!(said(&o).contains("clear to move yes"), "{}", said(&o));
    let o = off.run(&["node-order", "feeder", "stop"]);
    assert_eq!(o.status.code(), Some(0), "{}", said(&o));
    assert_eq!(off.feeders.stops(), 1);
}

#[test]
fn an_order_that_is_confirmed_is_done_by_the_node() {
    let on = Bench::new("one", true);
    let o = on.run(&["node-order", "head", "pick", "1", "--confirm"]);
    assert_eq!(o.status.code(), Some(0), "{}", said(&o));
    assert_eq!(on.head.picks(1), 1);
    let o = on.run(&["node-order", "head", "pick", "2", "--confirm"]);
    assert_eq!(o.status.code(), Some(1), "{}", said(&o));
    for wrong in [
        &["node-order", "head", "advance", "1"][..],
        &["node-order", "feeder", "advance", "40"],
        &["node-order", "head", "pick", "1", "9"],
        &["node-order"],
    ] {
        assert_ne!(on.run(wrong).status.code(), Some(0), "{wrong:?}");
    }
}

#[test]
fn a_job_is_listed_without_confirmation_and_done_with_it_while_the_nodes_hear_a_second_link() {
    let on = Bench::new("job", true);
    let o = on.run(&JOB);
    assert_eq!(o.status.code(), Some(0), "{}", said(&o));
    assert!(said(&o).contains("feeder advance 1"), "{}", said(&o));
    assert_eq!((on.head.requests(), on.feeders.requests()), (0, 0));
    // an advance that takes longer than a third of the watch of the feeder node, so that the second link asks while it is waited for
    on.feeders.set_server_lost_ms(600);
    on.feeders.set_delay(Duration::from_millis(300));
    let mut with = JOB.to_vec();
    with.push("--confirm");
    let o = on.run(&with);
    assert_eq!(o.status.code(), Some(0), "{}", said(&o));
    assert!(said(&o).contains("6 parts: every order"), "{}", said(&o));
    assert_eq!(on.head.picks(1), 6);
    assert!(said(&o).contains("second link"), "{}", said(&o));
    assert!(!said(&o).contains("the feeders 0 times"), "{}", said(&o));
}

#[test]
fn a_line_on_the_input_stops_the_nodes_and_the_job() {
    let on = Bench::new("stop", true);
    // every request of the feeder node takes a while, so that the line arrives in the middle of the job
    on.feeders.set_delay(Duration::from_millis(400));
    let mut with = JOB.to_vec();
    with.push("--confirm");
    let mut child = on
        .command(&with)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let start = std::time::Instant::now();
    while on.feeders.requests() < 2 && start.elapsed() < Duration::from_secs(30) {
        std::thread::sleep(Duration::from_millis(5));
    }
    child.stdin.take().unwrap().write_all(b"\n").unwrap();
    let o = child.wait_with_output().unwrap();
    assert_eq!(o.status.code(), Some(1), "{}", said(&o));
    assert!(said(&o).contains("stopped at"), "{}", said(&o));
    assert!(on.feeders.stops() >= 1 && on.head.stops() >= 1);
    assert!(on.head.picks(1) < 6);
}

#[test]
fn a_feeder_with_no_position_on_the_chain_refuses_the_job_before_anything_is_sent() {
    let on = Bench::new("slot", true);
    let o = on.run(&[JOB[0], JOB[1], JOB[2], JOB[3], JOB[4], JOB[5], "--confirm"]);
    assert_ne!(o.status.code(), Some(0), "{}", said(&o));
    assert!(said(&o).contains("--slot F"), "{}", said(&o));
    assert_eq!((on.head.requests(), on.feeders.requests()), (0, 0));
}

#[test]
fn the_tokens_of_the_nodes_and_the_key_of_the_station_are_never_shown_by_a_comparison() {
    let diff = eh3d_phoenix_pnp::configdiff::diff(
        "node_head_token = first\n",
        "node_head_token = second\nnode_feeder_token = third\nserver_station_key = eh3dst_fourth\n",
    )
    .unwrap();
    let text = diff.text();
    assert!(text.contains("node_head_token: (set) -> (set)"), "{text}");
    for secret in ["first", "second", "third", "fourth"] {
        assert!(!text.contains(secret), "{text}");
    }
}
