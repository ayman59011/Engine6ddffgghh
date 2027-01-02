//! Charts, tables and QR codes.
use studio_core::*;
use studio_render::Renderer;
use tiny_skia::Pixmap;

fn frame(content: Content, (w, h): (u32, u32), t: f32) -> Pixmap {
    let mut p = Project { width: w, height: h, background: "#1c1e26".into(), ..Project::default() };
    apply(&mut p, Command::AddLayer { layer: LayerSpec { content, ..Default::default() } }).unwrap();
    Renderer::new(".").frame(&p, t, 1.0).unwrap()
}

/// How many pixels have nearly this colour in each column and row of the picture.
fn seen(pix: &Pixmap, color: &str) -> (Vec<u32>, Vec<u32>) {
    let [r, g, b, _] = parse_color(color).unwrap();
    let (w, h) = (pix.width() as usize, pix.height() as usize);
    let (mut across, mut down) = (vec![0; w], vec![0; h]);
    for (i, c) in pix.pixels().iter().enumerate() {
        if c.red().abs_diff(r) < 6 && c.green().abs_diff(g) < 6 && c.blue().abs_diff(b) < 6 {
            across[i % w] += 1;
            down[i / w] += 1;
        }
    }
    (across, down)
}

fn chart(kind: ChartKind, values: &[f64]) -> Chart {
    let names = (0..values.len()).map(|i| format!("n{i}")).collect();
    let series = vec![Series { name: String::new(), values: values.to_vec() }];
    Chart { kind, names, series, colors: vec!["#ff0000".into()], ..Chart::default() }
}

/// Tallest count in each run of columns that have some.
fn runs(counts: &[u32]) -> Vec<u32> {
    let mut out = Vec::new();
    for part in counts.split(|c| *c == 0).filter(|p| p.len() > 4) {
        out.push(*part.iter().max().unwrap());
    }
    out
}

#[test]
fn columns_and_bars_are_as_long_as_their_numbers() {
    for (kind, rtl) in
        [(ChartKind::Columns, false), (ChartKind::Columns, true), (ChartKind::Bars, false), (ChartKind::Bars, true)]
    {
        for values in [true, false] {
            let c = Chart { right_to_left: rtl, values, ..chart(kind, &[10.0, 40.0, 20.0, 30.0]) };
            let pix = frame(Content::Chart(c), (900, 600), 4.0);
            let (across, down) = seen(&pix, "#ff0000");
            let mut found = runs(if kind == ChartKind::Columns { &across } else { &down });
            if rtl && kind == ChartKind::Columns {
                found.reverse();
            }
            let most = found[1] as f32;
            let parts: Vec<f32> = found.iter().map(|f| *f as f32 / most).collect();
            assert!(most > 200.0, "{found:?}");
            for (a, b) in parts.iter().zip([0.25, 1.0, 0.5, 0.75]) {
                assert!((a - b).abs() < 0.015, "{kind:?} {rtl} {values}: {found:?}");
            }
        }
    }
}

#[test]
fn a_pie_shares_its_circle() {
    for kind in [ChartKind::Pie, ChartKind::Ring] {
        let colors = vec!["#ff0000".into(), "#00ff00".into(), "#0000ff".into()];
        let c = Chart { colors, ..chart(kind, &[50.0, 30.0, 20.0]) };
        let pix = frame(Content::Chart(c), (900, 600), 4.0);
        let count = |c: &str| seen(&pix, c).0[..500].iter().sum::<u32>() as f32;
        let all = ["#ff0000", "#00ff00", "#0000ff"].map(count);
        let whole: f32 = all.iter().sum();
        for (a, b) in all.iter().zip([0.5, 0.3, 0.2]) {
            assert!((a / whole - b).abs() < 0.01, "{all:?}");
        }
    }
}

#[test]
fn a_chart_grows_and_then_stays() {
    for kind in ChartKind::ALL {
        let content = Content::Chart(Chart { grow: 1.0, ..chart(kind, &[10.0, 40.0, 20.0]) });
        let red = |t: f32| seen(&frame(content.clone(), (900, 600), t), "#ff0000").0.iter().sum::<u32>();
        let (none, some, whole) = (red(0.0), red(0.3), red(1.0));
        assert!(none < some && some < whole && whole == red(3.0), "{kind:?} {none} {some} {whole}");
    }
}

#[test]
fn hard_numbers_do_not_break_a_chart() {
    let many: Vec<f64> = (0..200).map(|i| (i as f64).sin() * 1e12).collect();
    let hard: [&[f64]; 7] =
        [&[0.0], &[0.0, 0.0], &[-5.0, -1.0], &[-3.0, 0.0, 7.5], &[1e-9, 2e-9], &[9e14, -9e14], &many];
    for values in hard {
        for kind in ChartKind::ALL {
            for (w, h, size) in [(800.0, 500.0, 26.0), (40.0, 30.0, 26.0), (300.0, 900.0, 100.0), (1.0, 1.0, 4.0)] {
                let c = Chart { width: w, height: h, size, right_to_left: size > 50.0, ..chart(kind, values) };
                frame(Content::Chart(c), (900, 900), 0.5);
            }
        }
    }
    let mut p = Project::default();
    let mut bad = chart(ChartKind::Pie, &[1.0, 2.0]);
    bad.names.pop();
    let layer = LayerSpec { content: Content::Chart(bad), ..Default::default() };
    assert!(apply(&mut p, Command::AddLayer { layer }).is_err());
}

#[test]
fn a_table_has_a_row_for_each_and_fits_its_width() {
    let long = "كلمات كثيرة جدًا لا يتسع لها عمود واحد في هذا الجدول الصغير مهما حاولنا".to_string();
    let rows = vec![vec!["الاسم".into(), "العدد".into()], vec![long, "12".into()], vec!["ب".into()]];
    let table = Table { width: 500.0, rows, color: "#ff0000".into(), right_to_left: true, ..Table::default() };
    let pix = frame(Content::Table(table.clone()), (700, 400), 4.0);
    let (across, down) = seen(&pix, "#ff0000");
    assert_eq!(runs(&across).len(), 1);
    let head = down.iter().filter(|c| **c > 250).count() as f32;
    assert!((head - table.size * 2.1).abs() < 3.0, "{head}");
    let empty = Table { rows: vec![vec![String::new()]], ..Table::default() };
    frame(Content::Table(empty), (700, 400), 0.0);
}

#[test]
fn a_qr_code_is_read_by_another_reader() {
    for words in ["https://example.com/a?b=c&d=1", "مرحبا بكم في المتجر", &"long ".repeat(200)] {
        let content = Content::Qr(Qr { text: words.into(), size: 777.0, ..Qr::default() });
        let pix = frame(content, (900, 900), 0.0);
        let at = |x: usize, y: usize| pix.pixel(x as u32, y as u32).unwrap().green();
        let mut picture = rqrr::PreparedImage::prepare_from_greyscale(900, 900, at);
        let found = picture.detect_grids();
        assert_eq!(found.len(), 1, "{words}");
        assert_eq!(found[0].decode().unwrap().1, words);
    }
    let pale = Qr { text: "a".into(), color: "#ffffff".into(), back: "#000000".into(), ..Qr::default() };
    let layer = LayerSpec { content: Content::Qr(pale), ..Default::default() };
    assert!(apply(&mut Project::default(), Command::AddLayer { layer }).is_err());
}

/// Draws some into the folder named by LOOK, to be looked at.
#[test]
fn samples() {
    let Some(folder) = std::env::var_os("LOOK") else { return };
    let arabic = |kind| Chart {
        kind,
        names: ["يناير", "فبراير", "مارس", "أبريل", "مايو"].map(String::from).to_vec(),
        series: vec![
            Series { name: "المبيعات".into(), values: vec![1200.0, 1850.5, 900.0, 2400.0, 2100.0] },
            Series { name: "المصروفات".into(), values: vec![800.0, 950.0, 1100.0, 1300.0, 1250.0] },
        ],
        right_to_left: true,
        arabic_digits: true,
        ..Chart::default()
    };
    let mut all = Vec::new();
    for kind in ChartKind::ALL {
        all.push(Content::Chart(arabic(kind)));
        let mut one = arabic(kind);
        one.series.pop();
        one.unit = "ر.س".into();
        one.board = "#ffffff".into();
        one.ink = "#191919".into();
        all.push(Content::Chart(one));
        let english = Chart {
            names: ["Riyadh", "Jeddah", "Al Khobar region", "Abha"].map(String::from).to_vec(),
            series: vec![Series { name: "x".into(), values: vec![42000.0, -12500.0, 31000.0, 8000.0] }],
            unit: "$".into(),
            kind,
            ..Chart::default()
        };
        all.push(Content::Chart(english));
    }
    let rows = [["المنتج", "السعر", "الكمية"], ["قهوة عربية", "25", "140"], ["شاي", "12.5", "90"]];
    let rows: Vec<Vec<String>> = rows.iter().map(|r| r.map(String::from).to_vec()).collect();
    all.push(Content::Table(Table {
        rows: rows.clone(),
        right_to_left: true,
        arabic_digits: true,
        ..Table::default()
    }));
    let white = ("#ffffff".to_string(), "#191919".to_string());
    all.push(Content::Table(Table { rows, board: white.0, ink: white.1, ..Table::default() }));
    all.push(Content::Qr(Qr { text: "https://example.com".into(), ..Qr::default() }));
    for (i, content) in all.into_iter().enumerate() {
        let pix = frame(content, (860, 540), 4.0);
        pix.save_png(std::path::Path::new(&folder).join(format!("f{i:02}.png"))).unwrap();
    }
}
