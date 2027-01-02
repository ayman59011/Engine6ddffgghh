//! A local stand-in for Claude, since tests must not need a key or a network.
use super::*;
use serde_json::json;
use std::sync::Mutex;

type Seen = Arc<Mutex<Vec<Value>>>;

fn stream(stop: &str, blocks: &[Value]) -> String {
    let ev = |j: Value| format!("event: {}\ndata: {j}\n\n", j["type"].as_str().unwrap());
    let usage = json!({ "input_tokens": 1, "output_tokens": 1 });
    let message = json!({ "id": "m", "type": "message", "role": "assistant", "model": MODELS[0], "content": [],
        "stop_reason": null, "stop_sequence": null, "usage": usage });
    let mut out = ev(json!({ "type": "message_start", "message": message }));
    for (i, b) in blocks.iter().enumerate() {
        let (mut start, mut delta) = (b.clone(), None);
        if b["type"] == "text" {
            delta = Some(json!({ "type": "text_delta", "text": b["text"] }));
            start["text"] = "".into();
        } else if b["type"] == "tool_use" {
            delta = Some(json!({ "type": "input_json_delta", "partial_json": b["input"].to_string() }));
            start["input"] = json!({});
        }
        out += &ev(json!({ "type": "content_block_start", "index": i, "content_block": start }));
        if let Some(d) = delta {
            out += &ev(json!({ "type": "content_block_delta", "index": i, "delta": d }));
        }
        out += &ev(json!({ "type": "content_block_stop", "index": i }));
    }
    out += &ev(json!({ "type": "message_delta", "delta": { "stop_reason": stop, "stop_sequence": null },
        "usage": { "output_tokens": 9 } }));
    out + &ev(json!({ "type": "message_stop" }))
}

fn serve(replies: Vec<(u16, String)>) -> (String, Seen) {
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let url = format!("http://{}", server.server_addr());
    let seen = Seen::default();
    let log = seen.clone();
    std::thread::spawn(move || {
        for (status, body) in replies {
            let mut r = server.recv().unwrap();
            log.lock().unwrap().push(serde_json::from_reader(r.as_reader()).unwrap());
            let kind = if status == 200 { "text/event-stream" } else { "application/json" };
            let header = tiny_http::Header::from_bytes("content-type", kind).unwrap();
            let _ = r.respond(tiny_http::Response::from_string(body).with_status_code(status).with_header(header));
        }
    });
    (url, seen)
}

fn store(name: &str) -> Store {
    let dir = std::env::temp_dir().join(format!("studio-chat-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    Store::open(dir.join("p.json")).unwrap()
}

/// Sends one message. Returns what was told, in short words, and how it ended.
fn ask(url: &str, store: &Store, talk: &mut Talk, stop: &AtomicBool) -> (Vec<String>, Result<(), Problem>) {
    let (mut told, mut end) = (Vec::new(), None);
    let tell = &mut |e: Event| match e {
        Event::Text(t) => told.push(t),
        Event::Step { name, .. } => told.push(name),
        Event::Done { ok, picture } => told.push(format!("{ok} {}", picture.is_some())),
        Event::End(r) => end = Some(r.map_err(|e| e.0)),
    };
    send_to(("k", MODELS[0]), talk, "اكتب مرحبا".into(), store, stop, tell, Some(url.into()));
    (told, end.unwrap())
}

fn use_tool(id: &str, name: &str, input: Value) -> Value {
    json!({ "type": "tool_use", "id": id, "name": name, "input": input })
}

#[test]
fn claude_builds_looks_and_corrects_itself() {
    let text = json!({ "type": "text", "text": "مرحبا", "size": 90.0, "color": "#ffffff", "font": "Cairo" });
    let add = json!({ "commands": [{ "op": "add_layer", "layer": { "content": text } }] });
    let wrong = json!({ "commands": [{ "op": "remove_layer", "id": 99 }] });
    let (url, seen) = serve(vec![
        (200, stream("tool_use", &[use_tool("a", "edit", add), use_tool("b", "preview", json!({ "t": 1.0 }))])),
        (200, stream("tool_use", &[use_tool("c", "edit", wrong)])),
        (200, stream("end_turn", &[json!({ "type": "text", "text": "تم" })])),
        (200, stream("end_turn", &[json!({ "type": "text", "text": "عفوا" })])),
    ]);
    let (store, mut talk) = (store("build"), Talk::default());
    let before = store.load().unwrap();
    let stop = AtomicBool::new(false);
    let (told, end) = ask(&url, &store, &mut talk, &stop);
    assert_eq!(told, ["edit", "true false", "preview", "true true", "edit", "false false", "تم"]);
    assert_eq!(end, Ok(()));
    assert_eq!(store.load().unwrap().layers.len(), 1);

    // The whole request can be taken back in one step, and that can be undone too.
    store.restore(&before).unwrap();
    assert_eq!(store.load().unwrap(), before);
    assert_eq!(store.undo().unwrap().layers.len(), 1);

    assert_eq!(ask(&url, &store, &mut talk, &stop).1, Ok(()));
    let seen = seen.lock().unwrap();
    assert_eq!(seen[0]["fallbacks"], "default");
    assert!(seen[0]["tools"].as_array().unwrap().iter().all(|t| t["name"] != "new_project"));
    let results = &seen[1]["messages"][2]["content"];
    assert_eq!(results.as_array().unwrap().len(), 2);
    assert_eq!(results[1]["content"][0]["type"], "image");
    assert_eq!(seen[2]["messages"][4]["content"][0]["is_error"], true);
    // Later requests only add to the earlier ones.
    assert_eq!(seen[3]["messages"].as_array().unwrap().len(), 7);
    assert_eq!(seen[3]["messages"][1]["content"], seen[1]["messages"][1]["content"]);
}

#[test]
fn stopping_leaves_a_conversation_that_can_go_on() {
    let calls = [use_tool("a", "get_project", json!({})), use_tool("b", "undo", json!({}))];
    let done = stream("end_turn", &[json!({ "type": "text", "text": "x" })]);
    let (url, seen) = serve(vec![(200, stream("tool_use", &calls)), (200, done)]);
    let (store, mut talk) = (store("stop"), Talk::default());
    let stop = AtomicBool::new(false);
    let mut end = None;
    let tell = &mut |e: Event| match e {
        Event::Step { .. } => stop.store(true, Ordering::Relaxed),
        Event::End(r) => end = Some(r.map_err(|e| e.0)),
        _ => {}
    };
    send_to(("k", MODELS[0]), &mut talk, "x".into(), &store, &stop, tell, Some(url.clone()));
    assert_eq!(end, Some(Err(Problem::Stopped)));
    assert_eq!(talk.messages.len(), 3);

    stop.store(false, Ordering::Relaxed);
    assert_eq!(ask(&url, &store, &mut talk, &stop).1, Ok(()));
    let results = seen.lock().unwrap()[1]["messages"][2]["content"].clone();
    assert_eq!((&results[0]["is_error"], &results[1]["is_error"]), (&Value::Null, &json!(true)));
}

#[test]
fn problems_are_told_apart_and_leave_no_trace() {
    let error =
        |kind: &str, text: &str| json!({ "type": "error", "error": { "type": kind, "message": text } }).to_string();
    let cases = [
        (401, error("authentication_error", "invalid x-api-key"), Problem::Key),
        (400, error("invalid_request_error", "Your credit balance is too low"), Problem::Credit),
        (404, error("not_found_error", "model"), Problem::Model),
        (200, stream("refusal", &[]), Problem::Refused),
        (200, stream("max_tokens", &[json!({ "type": "text", "text": "x" })]), Problem::Long),
    ];
    let store = store("problems");
    for (status, body, problem) in cases {
        let (url, _) = serve(vec![(status, body)]);
        let mut talk = Talk::default();
        assert_eq!(ask(&url, &store, &mut talk, &AtomicBool::new(false)).1, Err(problem));
        assert!(talk.messages.is_empty());
    }
    let mut talk = Talk::default();
    assert_eq!(ask("http://127.0.0.1:1", &store, &mut talk, &AtomicBool::new(false)).1, Err(Problem::Offline));
}

#[test]
fn work_of_a_model_that_was_replaced_is_left_out() {
    let blocks = json!([
        { "type": "text", "text": "a" },
        { "type": "tool_use", "id": "1", "name": "undo", "input": {} },
        { "type": "fallback", "from": { "model": "x" }, "to": { "model": "y" },
            "trigger": { "type": "refusal", "category": "cyber" } },
        { "type": "tool_use", "id": "2", "name": "redo", "input": {} },
        { "type": "text", "text": "" },
    ]);
    let mut content: Vec<BetaContentBlock> =
        blocks.as_array().unwrap().iter().map(|b| serde_json::from_value(b.clone()).unwrap()).collect();
    tidy(&mut content);
    let kinds: Vec<_> = content.iter().map(|b| b.kind().to_string()).collect();
    assert_eq!(kinds, ["text", "fallback", "tool_use"]);
}

#[test]
fn keys_are_kept_and_removed() {
    key::set(" dummy-key ").unwrap();
    assert_eq!(key::get().as_deref(), Some("dummy-key"));
    assert!(key::set("two words").is_err());
    key::set("").unwrap();
    assert_eq!(key::get(), None);
}
