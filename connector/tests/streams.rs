//! Terminal streams at the connector (M08 slice S7; control streams: tests/control.rs): `stream.open` attaches as an
//! observer with the crate's fixed params, output leaves only within the Hub's credit and the core
//! channel is credited only for what the Hub's socket took, `stream.close` detaches, the core's
//! end becomes `stream.closed`, and input from the Hub never reaches the core.

mod common;

use common::*;
use futures_util::SinkExt;
use rea_protocol::hc::Stream;
use rea_protocol::wire_connector::{ConnectorMsg, HubMsg, LocalPolicy, StreamCredit, StreamOpened, StreamRef, decode_data, encode_data};
use serde_json::{Value, json};
use std::time::Duration;
use tokio_tungstenite::tungstenite::Message;

fn open_params(stream_id: u32, address: &str, want: &str) -> Value {
    json!({"stream_id": stream_id, "address": address, "cols": 120, "rows": 40, "want": want, "fit": "keep", "history": 500, "resumed": false, "epoch": null})
}

/// DATA frames (and the text messages between them) until `quiet` passes with nothing new.
async fn drain(conn: &mut HubConn, quiet: Duration) -> (Vec<(u32, Vec<u8>)>, Vec<ConnectorMsg>) {
    let (mut data, mut texts) = (Vec::new(), Vec::new());
    loop {
        match tokio::time::timeout(quiet, futures_util::StreamExt::next(&mut conn.ws)).await {
            Ok(Some(Ok(Message::Binary(b)))) => {
                let (id, p) = decode_data(&b).unwrap();
                data.push((id, p.to_vec()));
            }
            Ok(Some(Ok(Message::Text(t)))) => texts.push(serde_json::from_str(&t).unwrap()),
            Ok(Some(Ok(_))) => {}
            _ => return (data, texts),
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn observe_streams_flow_within_credit_and_detach_on_close() {
    let mut env = start(LocalPolicy::default(), "streams").await;
    env.core.add_terminal("t2", json!({}));
    let (mut conn, _, _) = env.online().await;

    conn.request(1, "stream.open", open_params(7, "t2", "observe"), None, now()).await;
    let res = conn.res(1).await;
    assert!(res.ok, "{res:?}");
    let o: StreamOpened = serde_json::from_value(res.result.unwrap()).unwrap();
    assert_eq!((o.mode, o.terminal.pid, o.terminal.cols, o.terminal.rows, o.resize_notifications), (rea_protocol::wire_connector::StreamMode::Observe, Some(4242), 80, 24, true));
    // Attached as an observer at the terminal's own size, with the crate's fixed params only.
    let (_, attach) = env.core.calls().into_iter().find(|(m, _)| m == "terminal.attach").expect("attached");
    assert_eq!(attach, json!({"terminal": "t2", "cols": 80, "rows": 24, "history": 500, "observe": true, "resumed": false, "resize_notifications": true}));
    let channel = 100;

    // 300 KiB of output against the initial 256 KiB credit: 64 KiB frames, and the frame that would
    // pass the credit waits.
    for _ in 0..3 {
        env.core.stream(channel, Stream::Data(vec![b'x'; 100 * 1024]));
    }
    let (data, _) = drain(&mut conn, Duration::from_millis(400)).await;
    let sent: usize = data.iter().map(|(_, p)| p.len()).sum();
    assert!(data.iter().all(|(id, p)| *id == 7 && p.len() <= 64 * 1024));
    assert_eq!(sent, 204_800, "two core frames fit, the third's first 64 KiB does not");
    assert_eq!(env.core.credited(channel), sent, "the core is credited for exactly what the Hub's socket took");
    // More credit from the Hub: the rest follows, and nothing more.
    conn.send(&HubMsg::StreamCredit(StreamCredit { stream_id: 7, bytes: 100 * 1024 })).await;
    let (more, _) = drain(&mut conn, Duration::from_millis(400)).await;
    assert_eq!(more.iter().map(|(_, p)| p.len()).sum::<usize>(), 102_400);
    assert_eq!(env.core.credited(channel), 307_200);

    // A core RESIZE becomes stream.size; input from the Hub never reaches the core.
    env.core.stream(channel, Stream::Resize { cols: 90, rows: 33 });
    let msgs = conn.until(5, |m| matches!(m, ConnectorMsg::StreamSize(_))).await;
    assert!(matches!(msgs.last(), Some(ConnectorMsg::StreamSize(s)) if (s.stream_id, s.cols, s.rows) == (7, 90, 33)));
    let calls = env.core.call_count();
    conn.ws.send(Message::Binary(encode_data(7, b"rm -rf ~\r").unwrap().into())).await.unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(env.core.call_count(), calls, "no core call for observer input");
    assert!(env.audit().iter().any(|l| l["kind"] == "input_refused"));

    // stream.close: the core channel is detached (the program keeps running).
    conn.send(&HubMsg::StreamClose(StreamRef { stream_id: 7 })).await;
    assert!(tokio::time::timeout(Duration::from_secs(3), async {
        while !env.core.detached.lock().unwrap().contains(&channel) {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .is_ok());
    assert_eq!(env.core.state.lock().unwrap().terminals["t2"]["state"], "live");

    // A control request (with the capability) for a terminal the desktop does not show is
    // granted by the auto rule (S10; tests/control.rs has the lease cases); the program's exit
    // becomes stream.closed with its code.
    env.core.add_terminal("t3", json!({}));
    let mut pol = LocalPolicy::default();
    pol.capabilities.control = true;
    herdr_rea_connector::policy::save(&env.home, &pol).unwrap();
    tokio::time::sleep(Duration::from_millis(1500)).await;
    conn.request(2, "stream.open", open_params(8, "t3", "control"), None, now()).await;
    let res = conn.res(2).await;
    assert!(res.ok, "{res:?}");
    assert_eq!(res.result.unwrap()["mode"], "control");
    let ch3 = 101;
    env.core.stream(ch3, Stream::Closed(json!({"exit_code": 3})));
    let msgs = conn.until(5, |m| matches!(m, ConnectorMsg::StreamClosed(_))).await;
    match msgs.last() {
        Some(ConnectorMsg::StreamClosed(c)) => assert_eq!((c.stream_id, c.reason, c.exit_code), (8, rea_protocol::wire_connector::ClosedReason::Exit, Some(3))),
        other => panic!("{other:?}"),
    }
    // HERDR REA post-S19 (gate 21): a core that stops closes its channels and then drops its
    // link. That CLOSE is the core lost (stream.closed reason error: the Hub tells the browser
    // `lost`/core_lost and it re-attaches), never the program's exit.
    env.core.add_terminal("t5", json!({}));
    conn.request(6, "stream.open", open_params(11, "t5", "observe"), None, now()).await;
    assert!(conn.res(6).await.ok);
    let ch5 = 102;
    env.core.stream(ch5, Stream::Closed(json!({"exit_code": 143})));
    env.core.alive.store(false, std::sync::atomic::Ordering::SeqCst);
    let msgs = conn.until(5, |m| matches!(m, ConnectorMsg::StreamClosed(c) if c.stream_id == 11)).await;
    match msgs.last() {
        Some(ConnectorMsg::StreamClosed(c)) => assert_eq!((c.reason, c.exit_code), (rea_protocol::wire_connector::ClosedReason::Error, None)),
        other => panic!("{other:?}"),
    }
    env.core.alive.store(true, std::sync::atomic::Ordering::SeqCst);
    // A stream id in use, and a missing terminal.
    env.core.add_terminal("t4", json!({}));
    conn.request(3, "stream.open", open_params(9, "t4", "observe"), None, now()).await;
    assert!(conn.res(3).await.ok);
    conn.request(4, "stream.open", open_params(9, "t4", "observe"), None, now()).await;
    assert_eq!(conn.res(4).await.error.unwrap().code.as_str(), "invalid");
    conn.request(5, "stream.open", open_params(10, "t9", "observe"), None, now()).await;
    assert_eq!(conn.res(5).await.error.unwrap().code.as_str(), "not_found");
    assert_eq!(env.stop().await, 0);
}
