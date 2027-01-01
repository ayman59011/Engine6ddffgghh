use studio_render::fonts;

#[test]
fn an_added_font_is_kept_and_reaches_open_renderers() {
    use studio_core::*;
    let dir = std::env::temp_dir().join(format!("studio-fonts-{}", std::process::id()));
    fonts::keep_in(dir.join("kept"));
    std::fs::create_dir_all(&dir).unwrap();

    // A built-in font under a name of the same length, so that only the added file has it.
    let data = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/Lalezar-Regular.ttf")).unwrap();
    let wide = |s: &str| s.encode_utf16().flat_map(u16::to_be_bytes).collect::<Vec<u8>>();
    let swap = |mut d: Vec<u8>, from: &[u8], to: &[u8]| {
        for i in 0..d.len() - from.len() {
            if d[i..i + from.len()] == *from {
                d[i..i + from.len()].copy_from_slice(to);
            }
        }
        d
    };
    let data = swap(swap(data, &wide("Lalezar"), &wide("Myfontx")), b"Lalezar", b"Myfontx");
    let file = dir.join("mine.ttf");
    std::fs::write(&file, data).unwrap();

    let mut p = Project::default();
    let content =
        Content::Text { text: "مرحبا".into(), size: 90.0, color: "#ffffff".into(), font: "Myfontx".into() };
    apply(&mut p, Command::AddLayer { layer: LayerSpec { content, ..Default::default() } }).unwrap();
    let mut open = studio_render::Renderer::new(".");
    let before = open.frame(&p, 0.0, 1.0).unwrap();
    assert_eq!(fonts::add(&file).unwrap(), "Myfontx");
    assert_eq!(fonts::added(), ["Myfontx"]);
    // The same look is kept, so ask for another moment of changed text.
    if let Content::Text { size, .. } = &mut p.layers[0].content {
        *size = 91.0;
    }
    let after = open.frame(&p, 0.0, 1.0).unwrap();
    if let Content::Text { font, .. } = &mut p.layers[0].content {
        *font = "Lalezar".into();
    }
    assert_eq!(after.data(), open.frame(&p, 0.0, 1.0).unwrap().data());
    assert_ne!(after.data(), before.data());

    assert_eq!(fonts::files_of(&["Myfontx", "Cairo"]), [dir.join("kept/mine.ttf")]);

    // Another font with the same file name does not take its place, and a newer version of it does.
    std::fs::create_dir_all(dir.join("other")).unwrap();
    let other = dir.join("other/mine.ttf");
    std::fs::copy(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/Amiri-Regular.ttf"), &other).unwrap();
    for _ in 0..2 {
        fonts::add(&other).unwrap();
        fonts::add(&file).unwrap();
        assert_eq!(fonts::added(), ["Amiri", "Myfontx"]);
        assert_eq!(std::fs::read_dir(dir.join("kept")).unwrap().count(), 2);
    }

    std::fs::write(dir.join("bad.ttf"), "no font").unwrap();
    assert!(fonts::add(&dir.join("bad.ttf")).is_err());
    std::fs::remove_dir_all(dir).unwrap();
}
