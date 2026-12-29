//! `--engine-selftest [DIR]`: runs the engine on the synthetic desktop and checks
//! every rule of the slice. No permissions needed. Journal and frames go to DIR.

use super::frames::FrameHub; use super::fresh::FreshConfig;
use super::protocol::{Inbound, Outbound, Status, StepSpec, Words};
use super::runner::{Engine, EngineConfig};
use super::world::{World, WorldAx, WorldHands, WorldOcr, WorldSource};
use super::{Clock, Rect};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

fn ready(step: u64, frame: Option<u64>, cmd: &str) -> StepSpec {
    StepSpec { step, frame_id: frame, cmd: Some(cmd.into()), target: None, expect: vec![], wait_for: vec![], until: None, still_ms: None, timeout_ms: None, barrier: None, allow_no_effect: false, element: None, pointer: false }
}

fn expect(json: &str) -> Vec<super::probes::Expect> {
    serde_json::from_str(json).expect("expect json")
}

pub struct Report {
    pub lines: Vec<String>,
    pub passed: usize,
    pub failed: usize,
}

pub fn run(out_dir: Option<PathBuf>) -> Report {
    if let Some(d) = &out_dir {
        let _ = std::fs::remove_file(d.join("journal.jsonl"));
        let _ = std::fs::remove_dir_all(d.join("frames"));
    }
    let w = World::new();
    let hub = FrameHub::new(Box::new(WorldSource(w.clone())), Clock::new());
    let outs: Arc<Mutex<Vec<Outbound>>> = Arc::new(Mutex::new(Vec::new()));
    let sink_outs = outs.clone();
    crate::forbidden::for_check(Some(false));
    let cfg = EngineConfig { out_dir: out_dir.clone(), frame_interval_ms: 30, ..Default::default() };
    let mut eng = Engine::new(
        cfg,
        hub.clone(),
        Box::new(WorldHands(w.clone())),
        Box::new(WorldAx(w.clone())),
        Box::new(WorldOcr(w.clone())),
        Box::new(move |o: &Outbound| sink_outs.lock().unwrap().push(o.clone())),
    );
    let mut rep = Report { lines: Vec::new(), passed: 0, failed: 0 };
    let ok = |rep: &mut Report, name: &str, pass: bool, detail: String| {
        rep.lines.push(format!("{} {} — {}", if pass { "PASS" } else { "FAIL" }, name, detail));
        if pass {
            rep.passed += 1;
        } else {
            rep.failed += 1;
        }
    };
    let take = |outs: &Arc<Mutex<Vec<Outbound>>>| std::mem::take(&mut *outs.lock().unwrap());
    let results = |v: &[Outbound]| -> Vec<super::protocol::StepResult> {
        v.iter().filter_map(|o| if let Outbound::Result(r) = o { Some(r.clone()) } else { None }).collect()
    };
    let frame_id = |hub: &Arc<FrameHub>| hub.grab_now().map(|f| f.meta.id).unwrap_or(0);
    let status_of = |rs: &[super::protocol::StepResult], step: u64| {
        rs.iter().find(|r| r.step == step).map(|r| format!("{:?}{}", r.status, r.code.as_ref().map(|c| format!("/{}", c)).unwrap_or_default())).unwrap_or("—".into())
    };

    // 1. Happy path: barrier after a click, expect by AX and OCR, timings.
    let f0 = frame_id(&hub);
    let mut s2 = ready(2, Some(f0), "click");
    s2.expect = expect(r#"[{"ax":{"window_title":"Dialog"}},{"ocr":{"text":"Done","region":[300,240,700,440]}}]"#);
    eng.feed(vec![
        Inbound::Start { scenario: "s1-happy".into(), ignore: vec![] },
        Inbound::Ready(ready(1, Some(f0), "move 160,100")),
        Inbound::Ready(s2),
    ]);
    let f1 = frame_id(&hub);
    let mut s4 = ready(4, Some(f1), "click");
    s4.expect = expect(r#"[{"ocr":{"text":"Sent","region":[100,195,400,225]}},{"ax":{"element":{"role":"AXStaticText","title":"Sent"}}}]"#);
    eng.feed(vec![Inbound::Ready(ready(3, Some(f1), "move 600,415")), Inbound::Ready(s4)]);
    let v = take(&outs);
    let rs = results(&v);
    let all_ok = rs.len() == 4 && rs.iter().all(|r| r.status == Status::Succeeded);
    let click = rs.iter().find(|r| r.step == 2);
    let barrier = click.map(|r| format!("{} after {:.0} ms, {} frames", r.metrics.barrier_end, r.metrics.barrier_wait_ms, r.metrics.barrier_frames)).unwrap_or_default();
    ok(&mut rep, "1 happy path", all_ok && click.map(|r| r.metrics.barrier_end != "timeout" && r.metrics.barrier_wait_ms >= 80.0).unwrap_or(false),
        format!("steps {}; barrier on the click: {}", rs.iter().map(|r| format!("{}={}", r.step, status_of(&rs, r.step))).collect::<Vec<_>>().join(", "), barrier));
    // every command is timed; the click on the test desktop takes microseconds, a move takes the curve's time
    let timings = rs.len() == 4
        && rs.iter().all(|r| r.metrics.capture_to_ready_ms >= 0.0 && r.metrics.ready_to_start_ms >= 0.0 && r.ended_us.is_some())
        && rs.iter().filter(|r| r.command.starts_with("move")).all(|r| r.metrics.execution_ms > 50.0)
        && rs.iter().filter(|r| r.command == "click").all(|r| r.metrics.barrier_wait_ms > 0.0 && r.metrics.barrier_end != "none");
    let t = rs
        .iter()
        .map(|r| format!("#{} {} c→r {:.1} r→s {:.1} exec {:.1} barrier {:.1} expect {:.1}", r.step, r.command, r.metrics.capture_to_ready_ms, r.metrics.ready_to_start_ms, r.metrics.execution_ms, r.metrics.barrier_wait_ms, r.metrics.expect_ms))
        .collect::<Vec<_>>()
        .join(" | ");
    ok(&mut rep, "2 timings on every command", timings, t);

    // 2. Our own typing and a blinking caret / ticking clock do not make a command stale.
    w.lock().unwrap().reset();
    eng.feed(vec![
        Inbound::Start { scenario: "s2-masks".into(), ignore: vec![] },
        Inbound::Ready(ready(1, None, "move 300,175")),
        Inbound::Ready(ready(2, None, "click")),
    ]);
    let fa = frame_id(&hub);
    for _ in 0..30 {
        std::thread::sleep(Duration::from_millis(100));
        let _ = hub.grab_now();
    }
    let noise = hub.noise.lock().unwrap().count(hub.clock().now_us());
    let mut s3 = ready(3, Some(fa), "x");
    s3.cmd = None;
    let mut s4 = ready(4, Some(fa), "key backspace");
    s4.expect = expect(r#"[{"ax":{"focused_role":"AXTextField","focused_title":"hell"}}]"#);
    eng.feed(vec![
        Inbound::Begin { step: 3, kind: Some("text".into()) },
        Inbound::Delta { step: 3, append: "hel".into() },
        Inbound::Delta { step: 3, append: "lo".into() },
        Inbound::Ready(s3),
        Inbound::Ready(s4),
    ]);
    let v = take(&outs);
    let rs = results(&v);
    let masks: Vec<String> = v
        .iter()
        .filter_map(|o| if let Outbound::Fresh { step, masked, changed, .. } = o { Some(format!("#{} changed {} masked cursor {} caret {} menu {} own {}", step, changed, masked.cursor, masked.caret_noise, masked.menu_bar, masked.own)) } else { None })
        .collect();
    let typed = w.lock().unwrap().text.clone();
    ok(&mut rep, "3 streamed text + own changes + caret/clock masks", rs.iter().all(|r| r.status == Status::Succeeded) && typed == "hell",
        format!("text «{}», noisy tiles learned {}; {}", typed, noise, masks.join(" | ")));

    // 3. An outside change near the target: stale, rest skipped, holds released, escalation, session goes on.
    w.lock().unwrap().reset();
    let fb = frame_id(&hub);
    eng.feed(vec![
        Inbound::Start { scenario: "s3-outside".into(), ignore: vec![] },
        Inbound::Ready(ready(1, Some(fb), "hold shift")),
        Inbound::Ready(ready(2, Some(fb), "move 160,100")),
    ]);
    w.lock().unwrap().popups.push((Rect::new(120.0, 124.0, 300.0, 150.0), "Advert".into()));
    eng.feed(vec![
        Inbound::Ready(ready(3, Some(fb), "click")),
        Inbound::Ready(ready(4, Some(fb), "text hello")),
        Inbound::Ready(ready(5, Some(fb), "key return")),
    ]);
    let v = take(&outs);
    let rs = results(&v);
    let stale = v.iter().find_map(|o| if let Outbound::Stale { hit, .. } = o { Some(hit.clone()) } else { None });
    let esc = v.iter().find_map(|o| if let Outbound::Escalate { released, skipped, frame_png, frame_id, .. } = o { Some((released.clone(), skipped.clone(), frame_png.clone(), *frame_id)) } else { None });
    let held_after = w.lock().unwrap().held.clone();
    let pass = status_of(&rs, 3) == "Skipped/stale_context"
        && status_of(&rs, 4) == "Skipped/after_failure"
        && status_of(&rs, 5) == "Skipped/after_failure"
        && held_after.is_empty()
        && esc.as_ref().map(|e| e.0.contains(&"shift".to_string()) && e.3 > 0).unwrap_or(false);
    ok(&mut rep, "4 outside change near target → stale", pass, format!(
        "3={} 4={} 5={}; region {:?} px, reason {}; released {:?}; skipped {:?}; fresh frame {} {}",
        status_of(&rs, 3), status_of(&rs, 4), status_of(&rs, 5),
        stale.as_ref().map(|h| h.region_px), stale.as_ref().map(|h| h.reason.clone()).unwrap_or_default(),
        esc.as_ref().map(|e| e.0.clone()).unwrap_or_default(), esc.as_ref().map(|e| e.1.clone()).unwrap_or_default(),
        esc.as_ref().map(|e| e.3).unwrap_or(0), esc.as_ref().and_then(|e| e.2.clone()).unwrap_or_default()));
    eng.feed(vec![Inbound::Start { scenario: "s4-after".into(), ignore: vec![] }, Inbound::Ready(ready(1, None, "move 300,300"))]);
    let rs = results(&take(&outs));
    ok(&mut rep, "5 session continues after a failure", status_of(&rs, 1) == "Succeeded", format!("next scenario step 1 = {}", status_of(&rs, 1)));

    // 4. A declared zone hides the same outside change.
    w.lock().unwrap().reset();
    let fz = frame_id(&hub);
    eng.feed(vec![Inbound::Start { scenario: "s5-zone".into(), ignore: vec![[110.0, 120.0, 320.0, 160.0]] }, Inbound::Ready(ready(1, Some(fz), "move 160,100"))]);
    w.lock().unwrap().popups.push((Rect::new(120.0, 124.0, 300.0, 150.0), "Advert".into()));
    eng.feed(vec![Inbound::Ready(ready(2, Some(fz), "click"))]);
    let v = take(&outs);
    let rs = results(&v);
    let zones = v.iter().find_map(|o| if let Outbound::Fresh { step: 2, masked, .. } = o { Some(masked.zones) } else { None }).unwrap_or(0);
    ok(&mut rep, "6 declared ignore zone", status_of(&rs, 2) == "Succeeded" && zones > 0, format!("2={}, tiles hidden by the zone: {}", status_of(&rs, 2), zones));

    // 5. The person moves the pointer.
    w.lock().unwrap().reset();
    let fc = frame_id(&hub);
    eng.feed(vec![Inbound::Start { scenario: "s6-user".into(), ignore: vec![] }]);
    w.lock().unwrap().cursor.0 += 60.0;
    let _ = hub.grab_now();
    eng.feed(vec![Inbound::Ready(ready(1, Some(fc), "click"))]);
    let v = take(&outs);
    let rs = results(&v);
    let reason = rs.first().and_then(|r| r.reason.clone()).unwrap_or_default();
    ok(&mut rep, "7 pointer moved by the person → stale", status_of(&rs, 1) == "Skipped/stale_context" && reason == "user_input", format!("1={} ({})", status_of(&rs, 1), reason));

    // 5b. The same, but the step has a point of its own.
    w.lock().unwrap().reset();
    let fc = frame_id(&hub);
    eng.feed(vec![Inbound::Start { scenario: "s6-user-at".into(), ignore: vec![] }]);
    w.lock().unwrap().cursor.0 += 60.0;
    let _ = hub.grab_now();
    eng.feed(vec![Inbound::Ready(ready(1, Some(fc), "click 300,175"))]);
    let rs = results(&take(&outs));
    ok(&mut rep, "7b a click at a point does not mind the person's mouse", status_of(&rs, 1) == "Succeeded", format!("1={}", status_of(&rs, 1)));

    // 6. Our barrier action changed the target area after the decision.
    w.lock().unwrap().reset();
    let fd = frame_id(&hub);
    let mut s3 = ready(3, Some(fd), "move 610,415");
    s3.target = Some([590.0, 405.0, 630.0, 425.0]);
    // the click opens a dialog, so it declares it (otherwise the dialog stops the scenario, test 15)
    let mut s2 = ready(2, Some(fd), "click");
    s2.expect = expect(r#"[{"ax":{"window_title":"Dialog"}}]"#);
    eng.feed(vec![
        Inbound::Start { scenario: "s7-barrier".into(), ignore: vec![] },
        Inbound::Ready(ready(1, Some(fd), "move 160,100")),
        Inbound::Ready(s2),
        Inbound::Ready(s3),
    ]);
    let v = take(&outs);
    let rs = results(&v);
    let reason = rs.iter().find(|r| r.step == 3).and_then(|r| r.reason.clone()).unwrap_or_default();
    ok(&mut rep, "8 decided before our barrier, target changed → stale", status_of(&rs, 3) == "Skipped/stale_context" && reason == "barrier_changed_target", format!("3={} ({})", status_of(&rs, 3), reason));

    // 7. Stream: cancelled, late ready ignored, order kept; then a gap in numbering.
    w.lock().unwrap().reset();
    eng.feed(vec![
        Inbound::Start { scenario: "s8-stream".into(), ignore: vec![] },
        Inbound::Begin { step: 1, kind: Some("move".into()) },
        Inbound::Begin { step: 2, kind: Some("click".into()) },
        Inbound::Cancelled { step: 2 },
        Inbound::Ready(ready(1, None, "move 50,60")),
        Inbound::Ready(ready(2, None, "click")),
        Inbound::Ready(ready(3, None, "move 70,80")),
        Inbound::Ready(ready(4, None, "move 90,80")),
        Inbound::Cancelled { step: 4 },
    ]);
    let rs = results(&take(&outs));
    ok(&mut rep, "9 begin/ready/cancelled", status_of(&rs, 1) == "Succeeded" && status_of(&rs, 2) == "Skipped/cancelled" && status_of(&rs, 3) == "Succeeded" && status_of(&rs, 4) == "Skipped/cancelled" && rs.len() == 4,
        format!("1={} 2={} 3={} 4={}", status_of(&rs, 1), status_of(&rs, 2), status_of(&rs, 3), status_of(&rs, 4)));
    eng.feed(vec![Inbound::Start { scenario: "s9-gap".into(), ignore: vec![] }, Inbound::Ready(ready(2, None, "move 5,5")), Inbound::Ready(ready(3, None, "move 6,6"))]);
    let v = take(&outs);
    let rs = results(&v);
    let perr = v.iter().any(|o| matches!(o, Outbound::ProtocolError { .. }));
    let esc = v.iter().any(|o| matches!(o, Outbound::Escalate { code, .. } if code == "protocol_error"));
    ok(&mut rep, "10 numbering gap → protocol error, escalation", perr && esc && status_of(&rs, 3) == "Skipped/after_failure", format!("2={} 3={}", status_of(&rs, 2), status_of(&rs, 3)));

    // 8. expect that never comes true.
    w.lock().unwrap().reset();
    let mut s1 = ready(1, None, "move 50,50");
    s1.expect = expect(r#"[{"ocr":{"text":"Nonexistent"}}]"#);
    s1.timeout_ms = Some(300);
    eng.feed(vec![Inbound::Start { scenario: "s10-expect".into(), ignore: vec![] }, Inbound::Ready(s1), Inbound::Ready(ready(2, None, "click"))]);
    let rs = results(&take(&outs));
    let msg = rs.first().map(|r| r.message.clone()).unwrap_or_default();
    ok(&mut rep, "11 expect fails → failed/expect_failed, rest skipped", status_of(&rs, 1) == "Failed/expect_failed" && status_of(&rs, 2) == "Skipped/after_failure", format!("1={} 2={}; {}", status_of(&rs, 1), status_of(&rs, 2), msg));

    let checks_of = |rs: &[super::protocol::StepResult], step: u64| {
        rs.iter()
            .find(|r| r.step == step)
            .map(|r| r.checks.iter().map(|c| format!("{}:{:?}", c.kind, c.verdict)).collect::<Vec<_>>().join(","))
            .unwrap_or_default()
    };

    // 9. A click on empty space changes nothing: failed/no_effect, rest skipped.
    w.lock().unwrap().reset();
    let empty_click = |name: &str| {
        vec![
            Inbound::Start { scenario: name.into(), ignore: vec![] },
            Inbound::Ready(ready(1, None, "move 60,330")),
            Inbound::Ready(ready(2, None, "click")),
            Inbound::Ready(ready(3, None, "move 70,330")),
        ]
    };
    eng.feed(empty_click("s11-noeffect"));
    let rs = results(&take(&outs));
    let wait = rs.iter().find(|r| r.step == 2).map(|r| r.metrics.effect_wait_ms).unwrap_or(0.0);
    ok(&mut rep, "12 click changes nothing → failed/no_effect", status_of(&rs, 2) == "Failed/no_effect" && status_of(&rs, 3) == "Skipped/after_failure",
        format!("2={} 3={}; checks {}; waited {:.0} ms for a late change", status_of(&rs, 2), status_of(&rs, 3), checks_of(&rs, 2), wait));

    // 10. The same empty click again: second no_effect, third refused without acting.
    eng.feed(empty_click("s12-again"));
    let rs2 = results(&take(&outs));
    eng.feed(empty_click("s13-third"));
    let rs3 = results(&take(&outs));
    let third = rs3.iter().find(|r| r.step == 2);
    ok(&mut rep, "13 same no_effect step a third time → refused", status_of(&rs2, 2) == "Failed/no_effect" && status_of(&rs3, 2) == "Failed/repeated_no_effect" && third.map(|r| r.started_us.is_none()).unwrap_or(false),
        format!("second {}, third {} (not executed: {})", status_of(&rs2, 2), status_of(&rs3, 2), third.map(|r| r.started_us.is_none()).unwrap_or(false)));
    // a click that does change something clears the record
    eng.feed(vec![Inbound::Start { scenario: "s14-clear".into(), ignore: vec![] }, Inbound::Ready(ready(1, None, "move 300,175")), Inbound::Ready(ready(2, None, "click"))]);
    let _ = take(&outs);
    w.lock().unwrap().reset(); // unfocus the field without a click, so the next empty click changes nothing
    eng.feed(empty_click("s15-after-clear"));
    let rs = results(&take(&outs));
    ok(&mut rep, "14 an effective click resets the repeat guard", status_of(&rs, 2) == "Failed/no_effect", format!("empty click after a good one: {}", status_of(&rs, 2)));

    // 11. Return whose effect comes late (status after 150 ms) passes; typed text is checked by AX value.
    w.lock().unwrap().reset();
    eng.feed(vec![
        Inbound::Start { scenario: "s16-late".into(), ignore: vec![] },
        Inbound::Ready(ready(1, None, "move 300,175")),
        Inbound::Ready(ready(2, None, "click")),
        Inbound::Ready(ready(3, None, "text abc")),
        Inbound::Ready(ready(4, None, "key return")),
    ]);
    let rs = results(&take(&outs));
    let all = rs.iter().all(|r| r.status == Status::Succeeded) && rs.len() == 4;
    ok(&mut rep, "15 Return with a late effect, typed text confirmed", all && checks_of(&rs, 3) == "text_value:Confirmed" && checks_of(&rs, 4) == "screen_change:Confirmed",
        format!("2={} [{}] 3={} [{}] 4={} [{}]", status_of(&rs, 2), checks_of(&rs, 2), status_of(&rs, 3), checks_of(&rs, 3), status_of(&rs, 4), checks_of(&rs, 4)));

    // 11b. An editor that draws its text itself: an empty hidden field is not a failure, lost text is.
    for (deaf, want) in [(false, "Succeeded"), (true, "Failed/no_effect")] {
        w.lock().unwrap().reset();
        w.lock().unwrap().canvas = true;
        w.lock().unwrap().deaf = deaf;
        eng.feed(vec![
            Inbound::Start { scenario: "s16-canvas".into(), ignore: vec![] },
            Inbound::Ready(ready(1, None, "move 300,175")),
            Inbound::Ready(ready(2, None, "click")),
            Inbound::Ready(ready(3, None, "text JavaScript Basics")),
        ]);
        let rs = results(&take(&outs));
        ok(&mut rep, if deaf { "15c text that went nowhere is a failure" } else { "15b text drawn by the editor itself goes on" }, status_of(&rs, 3) == want, format!("3={} [{}]", status_of(&rs, 3), checks_of(&rs, 3)));
    }

    // 11c. A menu that only closed: the item was not chosen, the next steps must not go on.
    w.lock().unwrap().reset();
    eng.feed(vec![
        Inbound::Start { scenario: "s16-menu".into(), ignore: vec![] },
        Inbound::Ready(ready(1, None, "click 30,12")),
        Inbound::Ready(ready(2, None, "click 60,60")),
        Inbound::Ready(ready(3, None, "click 300,175")),
    ]);
    let rs = results(&take(&outs));
    ok(&mut rep, "15d a menu that only closed stops the run", status_of(&rs, 1) == "Succeeded" && status_of(&rs, 2) == "Failed/no_effect" && status_of(&rs, 3) == "Skipped/after_failure",
        format!("1={} 2={} [{}] 3={}", status_of(&rs, 1), status_of(&rs, 2), checks_of(&rs, 2), status_of(&rs, 3)));

    // 12. Typing with no text field focused: the system cannot tell → uncertain, not a failure.
    w.lock().unwrap().reset();
    eng.feed(vec![Inbound::Start { scenario: "s17-unsure".into(), ignore: vec![] }, Inbound::Ready(ready(1, None, "text abc"))]);
    let rs = results(&take(&outs));
    ok(&mut rep, "16 text without a readable field → uncertain", status_of(&rs, 1) == "Succeeded" && checks_of(&rs, 1) == "text_value:Uncertain", format!("1={} [{}]", status_of(&rs, 1), checks_of(&rs, 1)));

    // 13. A click opens a dialog the scenario did not declare: the step succeeds, the rest stops.
    w.lock().unwrap().reset();
    eng.feed(vec![
        Inbound::Start { scenario: "s18-dialog".into(), ignore: vec![] },
        Inbound::Ready(ready(1, None, "move 160,100")),
        Inbound::Ready(ready(2, None, "click")),
        Inbound::Ready(ready(3, None, "move 300,175")),
    ]);
    let v = take(&outs);
    let rs = results(&v);
    let esc = v.iter().find_map(|o| if let Outbound::Escalate { reason, step, .. } = o { Some((reason.clone(), *step)) } else { None });
    ok(&mut rep, "17 undeclared dialog → step ok, rest stopped", status_of(&rs, 2) == "Succeeded" && status_of(&rs, 3) == "Skipped/after_failure" && esc.as_ref().map(|e| e.0 == "dialog_appeared" && e.1 == 2).unwrap_or(false),
        format!("2={} [{}] 3={}; escalation {:?}", status_of(&rs, 2), checks_of(&rs, 2), status_of(&rs, 3), esc));

    // 14. A terminal in front: moving is fine, the click is refused before it is sent.
    w.lock().unwrap().reset();
    w.lock().unwrap().front = ("Terminal".into(), "com.apple.Terminal".into());
    eng.feed(vec![
        Inbound::Start { scenario: "s19-forbidden".into(), ignore: vec![] },
        Inbound::Ready(ready(1, None, "move 160,100")),
        Inbound::Ready(ready(2, None, "click")),
        Inbound::Ready(ready(3, None, "text abc")),
    ]);
    let rs = results(&take(&outs));
    let reason_of = |rs: &[super::protocol::StepResult], step: u64| rs.iter().find(|r| r.step == step).and_then(|r| r.reason.clone()).unwrap_or_default();
    let not_sent = rs.iter().find(|r| r.step == 2).map(|r| r.started_us.is_none()).unwrap_or(false) && w.lock().unwrap().dialog_at.is_none();
    ok(&mut rep, "18 forbidden app in front → input refused, not sent",
        status_of(&rs, 1) == "Succeeded" && status_of(&rs, 2) == "Failed/forbidden_app" && reason_of(&rs, 2) == "forbidden_app" && status_of(&rs, 3) == "Skipped/after_failure" && not_sent,
        format!("1={} 2={} ({}) 3={}; click not sent: {}", status_of(&rs, 1), status_of(&rs, 2), reason_of(&rs, 2), status_of(&rs, 3), not_sent));

    // 15. A password field: clicking into it is allowed, typing is refused.
    w.lock().unwrap().reset();
    w.lock().unwrap().secure = true;
    eng.feed(vec![
        Inbound::Start { scenario: "s20-secure".into(), ignore: vec![] },
        Inbound::Ready(ready(1, None, "move 300,175")),
        Inbound::Ready(ready(2, None, "click")),
        Inbound::Ready(ready(3, None, "text abc")),
    ]);
    let rs = results(&take(&outs));
    let typed = w.lock().unwrap().text.clone();
    ok(&mut rep, "19 password field → typing refused",
        status_of(&rs, 2) == "Succeeded" && status_of(&rs, 3) == "Failed/forbidden_app" && reason_of(&rs, 3) == "secure_field" && typed.is_empty(),
        format!("2={} 3={} ({}); field text «{}»", status_of(&rs, 2), status_of(&rs, 3), reason_of(&rs, 3), typed));

    // 16. The frontmost app cannot be told: input is refused rather than sent blind.
    w.lock().unwrap().reset();
    w.lock().unwrap().front = (String::new(), String::new());
    eng.feed(vec![Inbound::Start { scenario: "s21-unknown".into(), ignore: vec![] }, Inbound::Ready(ready(1, None, "click"))]);
    let rs = results(&take(&outs));
    ok(&mut rep, "20 unknown front app → input refused", status_of(&rs, 1) == "Failed/forbidden_app" && reason_of(&rs, 1) == "front_app_unknown",
        format!("1={} ({})", status_of(&rs, 1), reason_of(&rs, 1)));
    w.lock().unwrap().reset();

    // 17. Observe lists the window's controls with centers in frame pixels; aiming at one works.
    eng.feed(vec![Inbound::Start { scenario: "s22-elements".into(), ignore: vec![] }, Inbound::Observe { text: Default::default() }]);
    let v = take(&outs);
    let found = v.iter().find_map(|o| match o {
        Outbound::Frame { frame_id, elements, .. } => elements.iter().find(|e| e.title == "Open").map(|e| (*frame_id, e.center_px, e.n)),
        _ => None,
    });
    let aimed = if let Some((fid, c, _)) = found {
        eng.feed(vec![Inbound::Ready(ready(1, Some(fid), &format!("move {},{}", c[0], c[1]))), Inbound::Ready(ready(2, Some(fid), "click"))]);
        let rs = results(&take(&outs));
        status_of(&rs, 2) == "Succeeded" && w.lock().unwrap().dialog_at.is_some()
    } else {
        false
    };
    ok(&mut rep, "21 observe lists controls, aiming by element works", found.map(|f| f.1 == [160.0, 100.0]).unwrap_or(false) && aimed,
        format!("«Open» {:?}; click opened the dialog: {}", found, aimed));

    // 17b. The words on the screen, for a model that takes no pictures: only when asked for,
    // each with the point to press.
    let mut words = |text: Words| {
        eng.feed(vec![Inbound::Observe { text }]);
        take(&outs).into_iter().find_map(|o| if let Outbound::Frame { text, .. } = o { text } else { None })
    };
    let (not, bare, asked) = (words(Words::No), words(Words::IfBare), words(Words::Yes));
    ok(&mut rep, "21b observe --text gives the words with their points", not.is_none() && bare.is_some() && asked.as_ref().is_some_and(|t| t.iter().any(|l| l == "160,100 Open")),
        format!("not asked {:?}, few controls {:?}, asked {:?}", not, bare, asked));

    // 14. `click X,Y` on a native button: AXPress, the pointer stays where it was.
    let via = |rs: &[super::protocol::StepResult], step: u64| rs.iter().find(|r| r.step == step).and_then(|r| r.metrics.via.clone()).unwrap_or_default();
    let dialog = r#"[{"ax":{"window_title":"Dialog"}}]"#;
    w.lock().unwrap().reset();
    w.lock().unwrap().cursor = (400.0, 300.0);
    let before = w.lock().unwrap().cursor;
    let mut s1 = ready(1, None, "click 160,100");
    s1.expect = expect(dialog);
    eng.feed(vec![Inbound::Start { scenario: "s19-ax".into(), ignore: vec![] }, Inbound::Ready(s1)]);
    let rs = results(&take(&outs));
    let (after, presses) = { let g = w.lock().unwrap(); (g.cursor, g.presses) };
    ok(&mut rep, "22 click X,Y on a button → AXPress, pointer untouched", status_of(&rs, 1) == "Succeeded" && via(&rs, 1) == "ax" && presses == 1 && after == before,
        format!("1={} via {}; presses {}; pointer {:?} → {:?}", status_of(&rs, 1), via(&rs, 1), presses, before, after));

    // 15. `click X,Y` on a text field: the pointer flies there and clicks.
    w.lock().unwrap().reset();
    eng.feed(vec![Inbound::Start { scenario: "s20-field".into(), ignore: vec![] }, Inbound::Ready(ready(1, None, "click 300,175"))]);
    let rs = results(&take(&outs));
    let (after, focused, presses) = { let g = w.lock().unwrap(); (g.cursor, g.focused, g.presses) };
    ok(&mut rep, "23 click X,Y on a text field → pointer", status_of(&rs, 1) == "Succeeded" && via(&rs, 1) == "pointer" && focused && presses == 0 && after == (300.0, 175.0),
        format!("1={} via {}; focused {}; pointer at {:?}", status_of(&rs, 1), via(&rs, 1), focused, after));

    // 16. `"pointer": true` keeps the pointer even for a button.
    w.lock().unwrap().reset();
    let mut s1 = ready(1, None, "click 160,100");
    s1.expect = expect(dialog);
    s1.pointer = true;
    eng.feed(vec![Inbound::Start { scenario: "s21-forced".into(), ignore: vec![] }, Inbound::Ready(s1)]);
    let rs = results(&take(&outs));
    let presses = w.lock().unwrap().presses;
    ok(&mut rep, "24 pointer:true → pointer click on a button", status_of(&rs, 1) == "Succeeded" && via(&rs, 1) == "pointer" && presses == 0,
        format!("1={} via {}; presses {}", status_of(&rs, 1), via(&rs, 1), presses));

    // 17. The step names another element than the one under the point: nothing is pressed.
    w.lock().unwrap().reset();
    let mut s1 = ready(1, None, "click 160,100");
    s1.element = Some(super::probes::AxQuery { role: Some("AXButton".into()), title: Some("Send".into()), ..Default::default() });
    eng.feed(vec![Inbound::Start { scenario: "s22-target".into(), ignore: vec![] }, Inbound::Ready(s1)]);
    let rs = results(&take(&outs));
    let (presses, opened) = { let g = w.lock().unwrap(); (g.presses, g.dialog_at.is_some()) };
    let reason = rs.iter().find(|r| r.step == 1).and_then(|r| r.reason.clone()).unwrap_or_default();
    ok(&mut rep, "25 another element under the point → stale_target", status_of(&rs, 1) == "Skipped/stale_context" && reason == "stale_target" && presses == 0 && !opened,
        format!("1={} ({}); presses {}, dialog {}", status_of(&rs, 1), reason, presses, opened));

    // 17a. The hit test stops at the page: a control that is in it there is pressed, another is not.
    let mut seen = Vec::new();
    for (name, title) in [("s22-page", "Open"), ("s22-page-other", "Send")] {
        w.lock().unwrap().reset();
        w.lock().unwrap().vague = true;
        let mut s1 = ready(1, None, "click 160,100");
        s1.element = Some(super::probes::AxQuery { role: Some("AXButton".into()), title: Some(title.into()), ..Default::default() });
        eng.feed(vec![Inbound::Start { scenario: name.into(), ignore: vec![] }, Inbound::Ready(s1)]);
        let rs = results(&take(&outs));
        seen.push((status_of(&rs, 1), w.lock().unwrap().dialog_at.is_some()));
    }
    ok(&mut rep, "41 the hit test stops at the page → the named control in it is clicked", seen == [("Succeeded".to_string(), true), ("Skipped/stale_context".to_string(), false)], format!("{:?}", seen));

    // 18. A button that calls itself disabled gets a real click, not a press; a truly disabled one changes nothing.
    w.lock().unwrap().reset();
    w.lock().unwrap().button_disabled = true;
    eng.feed(vec![Inbound::Start { scenario: "s23-disabled".into(), ignore: vec![] }, Inbound::Ready(ready(1, None, "click 160,100"))]);
    let rs = results(&take(&outs));
    let (presses, opened) = { let g = w.lock().unwrap(); (g.presses, g.dialog_at.is_some()) };
    let started = rs.iter().find(|r| r.step == 1).map(|r| r.started_us.is_some()).unwrap_or(true);
    ok(&mut rep, "26 disabled-looking button → clicked, not pressed; nothing changes → failed/no_effect", status_of(&rs, 1) == "Failed/no_effect" && presses == 0 && !opened && started,
        format!("1={}; presses {}, dialog {}, executed {}", status_of(&rs, 1), presses, opened, started));
    w.lock().unwrap().reset();

    // 19. A menu bar item opens its menu: the front app reads as another one meanwhile,
    // which is no surprise after a click that opens a menu.
    w.lock().unwrap().cursor = (400.0, 300.0);
    eng.feed(vec![
        Inbound::Start { scenario: "s24-menu".into(), ignore: vec![] },
        Inbound::Ready(ready(1, None, "click 30,12")),
        Inbound::Ready(ready(2, None, "sleep 200")),
        Inbound::Ready(ready(3, None, "key escape")),
    ]);
    let v = take(&outs);
    let rs = results(&v);
    let escalated = v.iter().any(|o| matches!(o, Outbound::Escalate { .. }));
    let (open, presses) = { let g = w.lock().unwrap(); (g.menu_open, g.presses) };
    ok(&mut rep, "27 menu bar click → menu, not app_changed", rs.len() == 3 && rs.iter().all(|r| r.status == Status::Succeeded) && via(&rs, 1) == "ax" && presses == 1 && !escalated && !open,
        format!("1={} via {} [{}] 2={} 3={}; escalated {}; menu open at the end {}", status_of(&rs, 1), via(&rs, 1), checks_of(&rs, 1), status_of(&rs, 2), status_of(&rs, 3), escalated, open));
    w.lock().unwrap().reset();

    // 19b. A `menu` step reaches the actuator: the synthetic desktop has no menu bar, so it
    // fails there, but as a step that ran, not as a command the engine does not know.
    eng.feed(vec![Inbound::Start { scenario: "s24b-menu-step".into(), ignore: vec![] }, Inbound::Ready(ready(1, None, "menu File > New"))]);
    let rs = results(&take(&outs));
    let said = rs.first().map(|r| r.message.clone()).unwrap_or_default();
    ok(&mut rep, "27b a menu step is run, not refused as unknown", rs.len() == 1 && status_of(&rs, 1) == "Failed/execution_failed" && said.contains("cannot be reached"),
        format!("1={}: {}", status_of(&rs, 1), said));
    w.lock().unwrap().reset();

    // 19c. Cmd+H hides the app on a Mac: refused before it is pressed.
    eng.feed(vec![Inbound::Start { scenario: "s24c-hide".into(), ignore: vec![] }, Inbound::Ready(ready(1, None, "key cmd+h"))]);
    let rs = results(&take(&outs));
    let sent = rs.first().is_some_and(|r| r.started_us.is_some());
    ok(&mut rep, "27c cmd+h is refused before it is pressed", rs.len() == 1 && status_of(&rs, 1) == "Failed/hides_app" && !sent,
        format!("1={}; sent {}", status_of(&rs, 1), sent));
    w.lock().unwrap().reset();

    // 20. A terminal window behind the front app: a click there is refused, not sent.
    w.lock().unwrap().behind = Some((super::Rect::new(600.0, 250.0, 780.0, 380.0), "com.apple.Terminal".into()));
    eng.feed(vec![Inbound::Start { scenario: "s25-behind".into(), ignore: vec![] }, Inbound::Ready(ready(1, None, "click 650,300"))]);
    let rs = results(&take(&outs));
    let started = rs.iter().find(|r| r.step == 1).map(|r| r.started_us.is_some()).unwrap_or(true);
    ok(&mut rep, "28 forbidden app's window under the pointer → refused", status_of(&rs, 1) == "Failed/forbidden_app" && !started,
        format!("1={}; executed {}", status_of(&rs, 1), started));
    w.lock().unwrap().reset();

    // 20b. A click into another app's floating panel leaves the keys in the field: nothing is
    // typed there. After a click into the field itself it is.
    if cfg!(target_os = "macos") {
        {
            let mut w = w.lock().unwrap();
            w.focused = true;
            w.behind = Some((Rect::new(600.0, 250.0, 780.0, 380.0), "com.example.panel".into()));
        }
        let run = |at: &str, input: &str, eng: &mut Engine| {
            let mut click = ready(1, None, at);
            click.allow_no_effect = true;
            eng.feed(vec![Inbound::Start { scenario: "s28b-panel".into(), ignore: vec![] }, Inbound::Ready(click), Inbound::Ready(ready(2, None, input))]);
            let rs = results(&take(&outs));
            (status_of(&rs, 1), status_of(&rs, 2), reason_of(&rs, 2), w.lock().unwrap().text.clone())
        };
        let field = format!("click {},{}", super::world::FIELD.x0 + 20.0, super::world::FIELD.y0 + 10.0);
        let (panel, key, into) = (run("click 650,300", "text hello", &mut eng), run("click 650,300", "key o", &mut eng), run(&field, "text hello", &mut eng));
        ok(&mut rep, "28b keys that did not follow the click → nothing typed",
            panel.0 == "Succeeded" && panel.1 == "Failed/no_effect" && panel.2 == "text_not_entered" && panel.3.is_empty()
                && key.1 == "Failed/no_effect" && key.3.is_empty() && into.1 == "Succeeded" && into.3 == "hello",
            format!("panel {:?}; a key {:?}; the field {:?}", panel, key, into));
        w.lock().unwrap().reset();
    }

    // 21. Keys and named buttons are judged by Accessibility, not pixels: a change
    // near the field (a page loading, a window animating) does not void typing
    // while the same app is in front; another app in front does.
    let observed = |v: &[Outbound]| v.iter().find_map(|o| if let Outbound::Frame { frame_id, .. } = o { Some(*frame_id) } else { None });
    let near_field = Rect::new(super::world::FIELD.x0, super::world::FIELD.y1 + 4.0, super::world::FIELD.x1, super::world::FIELD.y1 + 30.0);
    for (n, other_app) in [(29, false), (30, true)] {
        w.lock().unwrap().reset();
        w.lock().unwrap().focused = true;
        eng.feed(vec![Inbound::Start { scenario: format!("s{}-keys", n), ignore: vec![] }, Inbound::Observe { text: Default::default() }]);
        let fid = observed(&take(&outs)).unwrap_or(0);
        {
            let mut g = w.lock().unwrap();
            g.popups.push((near_field, "Loading".into()));
            if other_app {
                g.front = ("Other".into(), "test.other".into());
            }
        }
        let _ = hub.grab_now();
        eng.feed(vec![Inbound::Ready(ready(1, Some(fid), "text hi"))]);
        let rs = results(&take(&outs));
        let (want, name) = if other_app {
            ("Skipped/stale_context", "30 another app in front → typing stale")
        } else {
            ("Succeeded", "29 change near the field, same app → typing goes on")
        };
        ok(&mut rep, name, fid > 0 && status_of(&rs, 1) == want, format!("frame {}; 1={}", fid, status_of(&rs, 1)));
    }
    // a named button still under the point: the change next to it does not matter
    w.lock().unwrap().reset();
    eng.feed(vec![Inbound::Start { scenario: "s31-named".into(), ignore: vec![] }, Inbound::Observe { text: Default::default() }]);
    let fid = observed(&take(&outs)).unwrap_or(0);
    w.lock().unwrap().popups.push((Rect::new(120.0, 124.0, 300.0, 150.0), "Advert".into()));
    let _ = hub.grab_now();
    let mut s1 = ready(1, Some(fid), "click 160,100");
    s1.element = Some(super::probes::AxQuery { role: Some("AXButton".into()), title: Some("Open".into()), ..Default::default() });
    eng.feed(vec![Inbound::Ready(s1)]);
    let rs = results(&take(&outs));
    ok(&mut rep, "31 change next to a named button → click goes on", fid > 0 && status_of(&rs, 1) == "Succeeded", format!("frame {}; 1={}", fid, status_of(&rs, 1)));
    // our own drag redraws what is under the pointer: it goes on to the end; the same
    // change with no button held still stops a move
    for (n, held) in [(40, true), (41, false)] {
        // what the steps before have changed there is no longer taken for ours
        std::thread::sleep(Duration::from_millis(FreshConfig::default().attribution_ms + 100));
        w.lock().unwrap().reset();
        eng.feed(vec![Inbound::Start { scenario: format!("s{}-drag", n), ignore: vec![] }, Inbound::Observe { text: Default::default() }]);
        let fid = observed(&take(&outs)).unwrap_or(0);
        let first = if held { "down left" } else { "sleep 1" };
        eng.feed(vec![Inbound::Ready(ready(1, Some(fid), "move 60,60")), Inbound::Ready(ready(2, Some(fid), first))]);
        w.lock().unwrap().popups.push((Rect::new(560.0, 310.0, 700.0, 350.0), "Shape".into()));
        let _ = hub.grab_now();
        eng.feed(vec![Inbound::Ready(ready(3, Some(fid), "move 600,330")), Inbound::Ready(ready(4, Some(fid), if held { "up left" } else { "sleep 1" }))]);
        let rs = results(&take(&outs));
        let (want, name) = if held { ("Succeeded", "40 our own drag changes the screen → it goes on") } else { ("Skipped/stale_context", "41 the same change without a drag → move stale") };
        ok(&mut rep, name, fid > 0 && status_of(&rs, 3) == want && (!held || status_of(&rs, 4) == want), format!("3={}, 4={}", status_of(&rs, 3), status_of(&rs, 4)));
    }
    // when it shows what it is doing: the cursor's flight comes before the press, the click and text are shown
    let show = eng.show_ms();
    show.store(120, std::sync::atomic::Ordering::Relaxed);
    w.lock().unwrap().reset();
    eng.feed(vec![Inbound::Start { scenario: "s32-shown".into(), ignore: vec![] }, Inbound::Observe { text: Default::default() }]);
    let fid = observed(&take(&outs)).unwrap_or(0);
    let t0 = std::time::Instant::now();
    eng.feed(vec![Inbound::Ready(ready(1, Some(fid), "click 160,100"))]);
    let took = t0.elapsed();
    let v = take(&outs);
    let shows: Vec<(super::protocol::ShowAct, bool, bool)> =
        v.iter().filter_map(|o| if let Outbound::Show { act, at, frame, .. } = o { Some((*act, at.is_some(), frame.is_some())) } else { None }).collect();
    use super::protocol::ShowAct::{Aim, Press, Type};
    ok(&mut rep, "32 with the cursor: flight, then the press", status_of(&results(&v), 1) == "Succeeded" && shows == [(Aim, true, true), (Press, true, false)] && took >= Duration::from_millis(120),
        format!("{:?} in {:?}; 1={}", shows, took, status_of(&results(&v), 1)));
    // a password field: the text must not appear next to the cursor
    let typed = |secure: bool, eng: &mut Engine| {
        let mut d = w.lock().unwrap();
        d.reset();
        d.focused = true;
        d.secure = secure;
        drop(d);
        eng.feed(vec![Inbound::Start { scenario: "s33-typed".into(), ignore: vec![] }, Inbound::Ready(ready(1, None, "text abc"))]);
        take(&outs).iter().any(|o| matches!(o, Outbound::Show { act: Type, text, .. } if text == "abc"))
    };
    let (plain, secure) = (typed(false, &mut eng), typed(true, &mut eng));
    ok(&mut rep, "33 typed text is shown, but not for a password field", plain && !secure, format!("plain {}; secure {}", plain, secure));
    // the screen changes under the cursor while it flies: no press
    // changes are put down to the earlier checks' own steps for this long
    std::thread::sleep(Duration::from_millis(EngineConfig::default().fresh.attribution_ms + 100));
    w.lock().unwrap().reset();
    show.store(400, std::sync::atomic::Ordering::Relaxed);
    eng.feed(vec![Inbound::Start { scenario: "s34-flight".into(), ignore: vec![] }, Inbound::Observe { text: Default::default() }]);
    let fid = observed(&take(&outs)).unwrap_or(0);
    let late = w.clone();
    let t = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(150));
        late.lock().unwrap().popups.push((Rect::new(120.0, 80.0, 300.0, 150.0), "Advert".into()));
    });
    eng.feed(vec![Inbound::Ready(ready(1, Some(fid), "click 160,100"))]);
    let _ = t.join();
    let rs = results(&take(&outs));
    ok(&mut rep, "34 a change during the flight stops the press", status_of(&rs, 1) == "Skipped/stale_context", format!("1={}", status_of(&rs, 1)));
    show.store(0, std::sync::atomic::Ordering::Relaxed);
    // the person says stop: while a step waits for its result, and before the next one
    let stop = eng.stop_flag();
    let set = |on: bool| stop.store(on, std::sync::atomic::Ordering::Relaxed);
    w.lock().unwrap().reset();
    let mut waits = ready(2, None, "key right");
    waits.expect = expect(r#"[{"ax":{"window_title":"Never"}}]"#);
    waits.timeout_ms = Some(5000);
    let t = {
        let stop = stop.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            stop.store(true, std::sync::atomic::Ordering::Relaxed);
        })
    };
    let t0 = std::time::Instant::now();
    eng.feed(vec![Inbound::Start { scenario: "s35-stop".into(), ignore: vec![] }, Inbound::Ready(ready(1, None, "hold shift")), Inbound::Ready(waits), Inbound::Ready(ready(3, None, "text abc"))]);
    let took = t0.elapsed();
    let _ = t.join();
    let rs = results(&take(&outs));
    let (held, text) = { let d = w.lock().unwrap(); (d.held.clone(), d.text.clone()) };
    ok(&mut rep, "35 stop while waiting: ends at once, keys let go, nothing more is done",
        status_of(&rs, 2) == "Interrupted/stop" && status_of(&rs, 3) == "Skipped/after_failure" && took < Duration::from_millis(1500) && held.is_empty() && text.is_empty(),
        format!("in {:?}; 2={} 3={}; held {:?}", took, status_of(&rs, 2), status_of(&rs, 3), held));
    let presses = w.lock().unwrap().presses;
    eng.feed(vec![Inbound::Start { scenario: "s36-stopped".into(), ignore: vec![] }, Inbound::Ready(ready(1, None, "click 160,100"))]);
    let rs = results(&take(&outs));
    let same = w.lock().unwrap().presses == presses;
    ok(&mut rep, "36 no step starts after a stop", status_of(&rs, 1) == "Interrupted/stop" && same, format!("1={}", status_of(&rs, 1)));
    set(false);
    w.lock().unwrap().reset();

    // 37. A tab in the text is the key, and it never leads the typing into a password field.
    let cells = |secure: bool, eng: &mut Engine| {
        {
            let mut d = w.lock().unwrap();
            d.reset();
            d.tab_to_secure = secure;
        }
        eng.feed(vec![
            Inbound::Start { scenario: "s37-cells".into(), ignore: vec![] },
            Inbound::Ready(ready(1, None, "move 300,175")),
            Inbound::Ready(ready(2, None, "click")),
            Inbound::Ready(ready(3, None, "text ab\tcd")),
        ]);
        let text = w.lock().unwrap().text.clone();
        (status_of(&results(&take(&outs)), 3), text)
    };
    let (plain, secret) = (cells(false, &mut eng), cells(true, &mut eng));
    ok(&mut rep, "37 a tab goes to the next cell, not into a password field",
        plain.1 == "ab|cd" && secret.0 == "Failed/execution_failed" && secret.1 == "ab|", format!("{:?}; password next: {:?}", plain, secret));

    // 39. `set`: Accessibility brings the slider to the value, the pointer stays; nothing of the kind there fails.
    w.lock().unwrap().reset();
    let before = w.lock().unwrap().cursor;
    eng.feed(vec![Inbound::Start { scenario: "s39-set".into(), ignore: vec![] }, Inbound::Ready(ready(1, None, "set 200,510 40")), Inbound::Ready(ready(2, None, "set 300,175 on"))]);
    let rs = results(&take(&outs));
    let (after, slider) = { let g = w.lock().unwrap(); (g.cursor, g.slider) };
    ok(&mut rep, "39 set X,Y 40 on a slider, pointer untouched", status_of(&rs, 1) == "Succeeded" && via(&rs, 1) == "ax" && slider == 40.0 && after == before && status_of(&rs, 2) == "Failed/execution_failed",
        format!("1={} via {}; slider {}; on a text field 2={}", status_of(&rs, 1), via(&rs, 1), slider, status_of(&rs, 2)));

    // 40. `set X,Y to TEXT` where only the hands can: one step, the old text replaced, a password field refused.
    let fill = |secure: bool, eng: &mut Engine| {
        {
            let mut g = w.lock().unwrap();
            g.reset();
            g.text = "old".into();
            g.secure = secure;
        }
        eng.feed(vec![Inbound::Start { scenario: format!("s40-fill-{}", secure), ignore: vec![] }, Inbound::Ready(ready(1, None, "set 300,175 to Anna B, 5"))]);
        let rs = results(&take(&outs));
        let text = w.lock().unwrap().text.clone();
        (status_of(&rs, 1), via(&rs, 1).to_string(), text)
    };
    let (plain, secret) = (fill(false, &mut eng), fill(true, &mut eng));
    ok(&mut rep, "40 set X,Y to TEXT fills a page's field, never a password's",
        plain.0 == "Succeeded" && plain.1 == "pointer" && plain.2 == "Anna B, 5" && secret.0 == "Failed/execution_failed" && secret.2 == "old", format!("{:?}; password: {:?}", plain, secret));

    // 42. On a clean machine a password goes in without its marks, and no result, picture or journal has it.
    crate::forbidden::for_check(Some(true));
    let mut hidden = vec![];
    for (n, line, want) in [
        (1, "text <password>Blue-Whale-41</password>", "Blue-Whale-41"),
        (2, "text Grey-Heron-41", "Grey-Heron-41"),
        (3, "set 300,175 to <password>Red-Otter-41</password>", "Red-Otter-41"),
    ] {
        {
            let mut g = w.lock().unwrap();
            g.reset();
            g.secure = true;
            g.focused = n < 3;
            g.text = if n < 3 { String::new() } else { "old".into() };
        }
        eng.show_ms().store(if n < 3 { 120 } else { 0 }, std::sync::atomic::Ordering::Relaxed);
        eng.feed(vec![Inbound::Start { scenario: format!("s42-password-{}", n), ignore: vec![] }, Inbound::Ready(ready(1, None, line))]);
        let v = take(&outs);
        let told = v.iter().filter(|o| matches!(o, Outbound::Result(_) | Outbound::Show { .. })).any(|o| serde_json::to_string(o).is_ok_and(|t| t.contains(want)));
        let kept = out_dir.as_ref().is_some_and(|d| std::fs::read_to_string(d.join("journal.jsonl")).is_ok_and(|t| t.contains(want)));
        hidden.push((status_of(&results(&v), 1), w.lock().unwrap().text == want, told, kept));
    }
    eng.show_ms().store(0, std::sync::atomic::Ordering::Relaxed);
    crate::forbidden::for_check(Some(false));
    ok(&mut rep, "42 a password is typed without its marks and told to nobody", hidden.iter().all(|(s, typed, told, kept)| s == "Succeeded" && *typed && !told && !kept), format!("(status, typed, told, in the journal): {:?}", hidden));

    // 43. A look that waits for the screen: a moment when it is still, longer while it moves, never past its limit.
    std::thread::sleep(Duration::from_millis(EngineConfig::default().fresh.attribution_ms + 100));
    let settled = |moves_ms: u64, most: u64, look_takes: u64, eng: &mut Engine| {
        {
            let mut w = w.lock().unwrap();
            w.reset();
            w.look_takes = Duration::from_millis(look_takes);
        }
        let moving = w.clone();
        let t = std::thread::spawn(move || {
            let end = std::time::Instant::now() + Duration::from_millis(moves_ms);
            let mut x = 100.0;
            while std::time::Instant::now() < end {
                x += 45.0;
                moving.lock().unwrap().popups = vec![(Rect::new(x, 230.0, x + 60.0, 290.0), "Sliding".into())];
                std::thread::sleep(Duration::from_millis(60));
            }
        });
        eng.feed(vec![Inbound::Settle { ms: most, changed: false }, Inbound::Observe { text: Default::default() }]);
        let _ = t.join();
        take(&outs).iter().find_map(|o| if let Outbound::Frame { settled_ms, .. } = o { *settled_ms } else { None }).unwrap_or(0)
    };
    // It ends with a look at the screen after a pause, so “no longer” is counted in what these take here:
    // on a slow or busy computer a pause of 30 ms lasts 200. With looks longer than the wait itself
    // only two of them can show that nothing moved, not the clock.
    let turn = || (0..3).map(|_| { let t = std::time::Instant::now(); let _ = hub.grab_now(); std::thread::sleep(Duration::from_millis(30)); t.elapsed().as_millis() as u64 }).max().unwrap_or(0);
    let mut waits = Vec::new();
    for look_takes in [0, 300] {
        let (still, moving, endless) = (settled(0, 2000, look_takes, &mut eng), settled(500, 3000, look_takes, &mut eng), settled(900, 500, look_takes, &mut eng));
        let late = 4 * turn();
        waits.push(((200..500 + late).contains(&still) && (550..1500 + late).contains(&moving) && (450..800 + late).contains(&endless), look_takes, still, moving, endless, late));
    }
    w.lock().unwrap().reset();
    ok(&mut rep, "43 a look waits until the screen is still, and no longer", waits.iter().all(|w| w.0),
        waits.iter().map(|(_, l, s, m, e, late)| format!("a look {l} ms longer: still {s} ms, moving for 500 ms {m} ms, moving past the limit of 500 ms {e} ms, allowed late {late} ms")).collect::<Vec<_>>().join("; "));

    // 44. A sleep with `until` ends when the words come, and fails when they do not.
    let until = |words: &str, ms: u64, eng: &mut Engine| {
        w.lock().unwrap().reset();
        let late = w.clone();
        let t = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            late.lock().unwrap().popups.push((Rect::new(300.0, 230.0, 420.0, 290.0), "Export complete".into()));
        });
        let mut s = ready(1, None, &format!("sleep {}", ms));
        s.until = Some(words.into());
        let t0 = std::time::Instant::now();
        eng.feed(vec![Inbound::Start { scenario: "s44-until".into(), ignore: vec![] }, Inbound::Ready(s)]);
        let took = t0.elapsed();
        let _ = t.join();
        (status_of(&results(&take(&outs)), 1), took.as_millis())
    };
    let (comes, never) = (until("Export complete", 5000, &mut eng), until("Upload complete", 700, &mut eng));
    ok(&mut rep, "44 a sleep ends when the words it waits for are there", comes.0 == "Succeeded" && comes.1 < 2500 && never.0 == "Failed/execution_failed" && never.1 >= 700,
        format!("{:?}; words that never come: {:?}", comes, never));

    // 45. A sleep for a page on its way: over once the screen is still, whole while it moves.
    let page = |moves_ms: u64, ms: u64, still: u64, words: Option<&str>, eng: &mut Engine| {
        w.lock().unwrap().reset();
        let moving = w.clone();
        let t = std::thread::spawn(move || {
            let end = std::time::Instant::now() + Duration::from_millis(moves_ms);
            let mut x = 100.0;
            while std::time::Instant::now() < end {
                x += 45.0;
                moving.lock().unwrap().popups = vec![(Rect::new(x, 230.0, x + 60.0, 290.0), "Sliding".into())];
                std::thread::sleep(Duration::from_millis(60));
            }
        });
        let mut s = ready(1, None, &format!("sleep {}", ms));
        (s.still_ms, s.until) = (Some(still), words.map(str::to_string));
        let t0 = std::time::Instant::now();
        eng.feed(vec![Inbound::Start { scenario: "s45-page".into(), ignore: vec![] }, Inbound::Ready(s)]);
        let took = t0.elapsed().as_millis();
        let _ = t.join();
        (status_of(&results(&take(&outs)), 1), took)
    };
    let (loads, calm, busy, missing) = (page(500, 6000, 400, None, &mut eng), page(0, 6000, 400, None, &mut eng), page(1200, 800, 400, None, &mut eng), page(0, 6000, 500, Some("Never there"), &mut eng));
    ok(&mut rep, "45 a sleep for a page ends once the screen is still", loads.0 == "Succeeded" && (850..3000).contains(&loads.1) && calm.0 == "Succeeded" && (800..3000).contains(&calm.1) && busy.0 == "Succeeded" && busy.1 >= 800 && missing.0 == "Failed/execution_failed" && (500..3500).contains(&missing.1),
        format!("moved, then still {:?}; never moved {:?}; moved all along {:?}; its words never came {:?}", loads, calm, busy, missing));

    // 46. A scroll with `until` stops where the words come into view, and fails at the end without them.
    let scroll = |words: &str, eng: &mut Engine| {
        {
            let mut w = w.lock().unwrap();
            w.reset();
            w.below = vec![(360, "Section".into()), (720, "Total".into()), (1080, "Footer".into())];
        }
        let mut s = ready(1, None, "scroll 9000");
        s.until = Some(words.into());
        eng.feed(vec![Inbound::Start { scenario: "s46-scroll".into(), ignore: vec![] }, Inbound::Ready(s)]);
        let at = w.lock().unwrap().scrolled;
        (status_of(&results(&take(&outs)), 1), at)
    };
    let (there, not_there) = (scroll("Total", &mut eng), scroll("Appendix", &mut eng));
    ok(&mut rep, "46 a scroll stops at the words it looks for", there.0 == "Succeeded" && (720..1080).contains(&there.1) && not_there.0 == "Failed/execution_failed" && not_there.1 == 1200,
        format!("{:?}; words that are not on the page: {:?}", there, not_there));

    // 38. A closer look: that part of the frame, drawn bigger; nothing for a place off the screen.
    if out_dir.is_some() {
        eng.feed(vec![Inbound::Zoom { area: [100.0, 80.0, 300.0, 180.0] }, Inbound::Zoom { area: [5000.0, 80.0, 5300.0, 180.0] }]);
        let v = take(&outs);
        let seen = v.iter().find_map(|o| if let Outbound::Zoom { size_px, png, .. } = o { Some((*size_px, std::path::Path::new(png).exists())) } else { None });
        let refused = v.iter().any(|o| matches!(o, Outbound::ProtocolError { message, .. } if message.contains("no such part")));
        ok(&mut rep, "38 a part of the frame, enlarged", seen == Some(([600, 300], true)) && refused, format!("{:?}; off the screen refused: {}", seen, refused));
    }
    w.lock().unwrap().reset();

    crate::forbidden::for_check(None);
    if let Some(d) = &out_dir {
        rep.lines.push(format!("journal: {}", d.join("journal.jsonl").display()));
    }
    rep
}

#[cfg(test)]
mod tests {
    #[test]
    fn engine_slice_rules_hold_on_the_test_desktop() {
        let rep = super::run(None);
        assert_eq!(rep.failed, 0, "{}", rep.lines.join("\n"));
    }
}
