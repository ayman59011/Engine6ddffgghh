//! Drives the real program as an AI app would.
use rmcp::model::CallToolRequestParams;
use rmcp::transport::TokioChildProcess;
use rmcp::ServiceExt;
use serde_json::{json, Value};

#[tokio::test]
async fn an_ai_app_can_build_preview_and_export_a_video() {
    let home = std::env::temp_dir().join(format!("studio-mcp-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    let mut command = tokio::process::Command::new(env!("CARGO_BIN_EXE_motion-studio"));
    command.arg("mcp").env("MOTION_STUDIO_HOME", &home);
    let client = ().serve(TokioChildProcess::new(command).unwrap()).await.unwrap();

    let tools = client.list_all_tools().await.unwrap();
    let mut names: Vec<_> = tools.iter().map(|t| t.name.to_string()).collect();
    names.sort();
    assert_eq!(
        names,
        [
            "add_my_template",
            "add_psd",
            "add_sound",
            "add_sticker",
            "caption_speech",
            "collage",
            "cut_out_people",
            "cut_to_beat",
            "edit",
            "enlarge",
            "export",
            "get_project",
            "new_project",
            "preview",
            "redo",
            "remove_object",
            "remove_silences",
            "retouch_skin",
            "speak",
            "steady",
            "track",
            "undo"
        ]
    );

    let call = |name: &'static str, args: Value| {
        let params = CallToolRequestParams::new(name).with_arguments(args.as_object().cloned().unwrap());
        let peer = client.peer().clone();
        async move {
            let result = peer.call_tool(params).await.unwrap();
            (result.is_error == Some(true), serde_json::to_value(&result.content).unwrap())
        }
    };

    assert!(!call("new_project", json!({ "name": "فيديو" })).await.0);
    let edit = json!({ "commands": [
        { "op": "set_canvas", "width": 320, "height": 180, "fps": 10, "duration": 1.0 },
        { "op": "template", "name": "intro", "title": "مرحبا بالعالم" },
        { "op": "add_layer", "layer": { "content": { "type": "ellipse", "width": 40, "height": 40, "color": "#00ff00" } } },
    ] });
    let (failed, answer) = call("edit", edit).await;
    assert!(!failed, "{answer}");

    for (tool, all) in [("add_sound", "whoosh"), ("add_sticker", "red-heart")] {
        let (failed, answer) = call(tool, json!({})).await;
        assert!(!failed && answer.to_string().contains(all), "{answer}");
        assert!(call(tool, json!({ "name": "nothing like it" })).await.0);
        let (failed, answer) = call(tool, json!({ "name": all, "start": 0.2 })).await;
        assert!(!failed && answer.to_string().contains("id"), "{answer}");
        assert!(!call("undo", json!({})).await.0);
    }

    let (failed, answer) = call("preview", json!({ "t": 0.9 })).await;
    assert!(!failed && answer[0]["type"] == "image", "{answer}");

    let (failed, answer) = call("export", json!({ "filename": "out.mp4" })).await;
    assert!(!failed, "{answer}");
    assert!(home.join("exports/out.mp4").metadata().unwrap().len() > 1000);

    let sizes = json!({ "filename": "out.png", "sizes": [[90, 160], [100, 100]] });
    let (failed, answer) = call("export", sizes).await;
    assert!(!failed, "{answer}");
    assert!(home.join("exports/out 90x160.png").exists() && home.join("exports/out 100x100.png").exists());

    // A second page, which is then seen and exported from the first.
    let edit = json!({ "commands": [
        { "op": "add_page", "name": "two" },
        { "op": "resize", "width": 1240, "height": 1754 },
        { "op": "add_layer", "layer": { "content": { "type": "ellipse", "width": 400, "height": 400, "color": "#ff0000" } } },
        { "op": "open_page", "id": 0 },
    ] });
    let (failed, answer) = call("edit", edit).await;
    assert!(!failed, "{answer}");
    let made: Value = serde_json::from_str(answer[0]["text"].as_str().unwrap()).unwrap();
    let page = &made["created_ids"][0];
    assert!(!call("preview", json!({ "t": 0.0, "page": page })).await.0);
    assert!(call("preview", json!({ "t": 0.0, "page": 999 })).await.0);
    let (failed, answer) = call("export", json!({ "filename": "slides.pdf" })).await;
    assert!(!failed, "{answer}");
    assert!(!call("export", json!({ "filename": "one.pdf", "page": page })).await.0);
    let count = |name: &str| {
        let data = std::fs::read(home.join("exports").join(name)).unwrap();
        data.windows(9).filter(|w| *w == b"/MediaBox").count()
    };
    assert_eq!((count("slides.pdf"), count("one.pdf")), (2, 1));

    // A picture gets more pixels and keeps its size on the canvas.
    let edit = json!({ "commands": [{ "op": "add_layer", "layer": {
        "content": { "type": "image", "path": "exports/out 100x100.png" }, "scale": 2.0 } }] });
    let (failed, answer) = call("edit", edit).await;
    assert!(!failed, "{answer}");
    let made: Value = serde_json::from_str(answer[0]["text"].as_str().unwrap()).unwrap();
    let id = &made["created_ids"][0];
    let (failed, answer) = call("enlarge", json!({ "id": id })).await;
    assert!(!failed, "{answer}");
    let (_, answer) = call("get_project", json!({})).await;
    let now: Value = serde_json::from_str(answer[0]["text"].as_str().unwrap()).unwrap();
    let text = now.to_string();
    assert!(text.contains("out 100x100 larger 1.png"), "{text}");
    assert!(call("enlarge", json!({ "id": id, "times": 3 })).await.0);

    // Mistakes come back as errors the model can read, and nothing escapes the folder.
    assert!(call("edit", json!({ "commands": [{ "op": "remove_layer", "id": 999 }] })).await.0);
    assert!(call("export", json!({ "filename": "../x.mp4" })).await.0);
    assert!(call("new_project", json!({ "name": "../x" })).await.0);
    client.cancel().await.unwrap();
}
