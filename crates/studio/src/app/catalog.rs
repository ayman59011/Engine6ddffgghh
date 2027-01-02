//! Everything the library offers, with names in both languages.
use super::lang::t;
use studio_core::*;

pub fn effects() -> Vec<(Effect, &'static str)> {
    vec![
        (Effect::Brightness { amount: 0.15 }, t("إضاءة", "Brightness")),
        (Effect::Contrast { amount: 0.25 }, t("تباين", "Contrast")),
        (Effect::Saturation { amount: 0.4 }, t("تشبّع", "Saturation")),
        (Effect::Levels { shadows: 0.2, midtones: 0.1, highlights: 0.0 }, t("مستويات", "Levels")),
        (
            Effect::Curves {
                all: vec![[0.0, 0.0], [0.25, 0.18], [0.75, 0.84], [1.0, 1.0]],
                red: Vec::new(),
                green: Vec::new(),
                blue: Vec::new(),
            },
            t("منحنيات الألوان", "Colour curves"),
        ),
        (Effect::Temperature { amount: 0.5 }, t("حرارة اللون", "Temperature")),
        (Effect::Hue { degrees: 90.0 }, t("تدوير الألوان", "Hue")),
        (Effect::Tint { color: "#ff4d6d".into(), amount: 0.5 }, t("صبغة", "Tint")),
        (Effect::Sepia { amount: 1.0 }, t("بنّي قديم", "Sepia")),
        (Effect::Invert, t("عكس الألوان", "Invert")),
        (Effect::Sharpen { amount: 0.5 }, t("حدّة", "Sharpen")),
        (Effect::Blur { radius: 12.0 }, t("ضبابية", "Blur")),
        (Effect::Glow { radius: 30.0, amount: 1.0 }, t("توهّج", "Glow")),
        (Effect::Vignette { amount: 0.7 }, t("تعتيم الأطراف", "Vignette")),
        (Effect::Grain { amount: 0.5 }, t("حبيبات فيلم", "Film grain")),
        (Effect::RgbSplit { amount: 8.0 }, t("انفصال الألوان", "RGB split")),
        (Effect::Pixelate { size: 16.0 }, t("بكسلات", "Pixelate")),
        (Effect::ChromaKey { color: "#00ff00".into(), tolerance: 0.35 }, t("إزالة الخلفية الخضراء", "Green screen")),
    ]
}

pub fn effect_name(e: &Effect) -> &'static str {
    if matches!(e, Effect::Lut { .. }) {
        return t("ألوان من ملف LUT", "LUT colours");
    }
    let same = |o: &Effect| std::mem::discriminant(o) == std::mem::discriminant(e);
    effects().into_iter().find(|(o, _)| same(o)).map_or("", |(_, name)| name)
}

/// A number of an effect: name, value, smallest, largest, usual.
type Knob<'a> = (&'static str, &'a mut f32, f32, f32, f32);

pub fn knobs(e: &mut Effect) -> Vec<Knob<'_>> {
    let amount = t("المقدار", "Amount");
    match e {
        Effect::Brightness { amount: a }
        | Effect::Contrast { amount: a }
        | Effect::Saturation { amount: a }
        | Effect::Temperature { amount: a } => vec![(amount, a, -1.0, 1.0, 0.0)],
        Effect::Sepia { amount: a }
        | Effect::Vignette { amount: a }
        | Effect::Sharpen { amount: a }
        | Effect::Grain { amount: a }
        | Effect::Tint { amount: a, .. } => vec![(amount, a, 0.0, 1.0, 0.5)],
        Effect::Lut { amount: a, .. } => vec![(amount, a, 0.0, 1.0, 1.0)],
        // Curves have a graph of their own.
        Effect::Invert | Effect::Curves { .. } => vec![],
        Effect::Blur { radius } => vec![(t("القوة", "Radius"), radius, 0.0, 200.0, 12.0)],
        Effect::ChromaKey { tolerance, .. } => vec![(t("التسامح", "Tolerance"), tolerance, 0.0, 1.0, 0.35)],
        Effect::Hue { degrees } => vec![(t("الزاوية", "Angle"), degrees, -180.0, 180.0, 0.0)],
        Effect::Pixelate { size } => vec![(t("حجم المربع", "Block size"), size, 1.0, 100.0, 16.0)],
        Effect::Glow { radius, amount: a } => {
            vec![(amount, a, 0.0, 2.0, 1.0), (t("الانتشار", "Spread"), radius, 0.0, 200.0, 30.0)]
        }
        Effect::RgbSplit { amount: a } => vec![(t("المسافة", "Distance"), a, -60.0, 60.0, 8.0)],
        Effect::Levels { shadows, midtones, highlights } => vec![
            (t("الظلال", "Shadows"), shadows, -1.0, 1.0, 0.0),
            (t("الوسط", "Midtones"), midtones, -1.0, 1.0, 0.0),
            (t("الإضاءات", "Highlights"), highlights, -1.0, 1.0, 0.0),
        ],
    }
}

/// Ready mixes of effects.
pub fn looks() -> Vec<(Vec<Effect>, &'static str)> {
    use Effect::*;
    vec![
        (
            vec![Contrast { amount: 0.2 }, Temperature { amount: -0.25 }, Vignette { amount: 0.5 }],
            t("سينمائي", "Cinema"),
        ),
        (vec![Saturation { amount: 0.5 }, Contrast { amount: 0.15 }], t("حيوي", "Vivid")),
        (vec![Temperature { amount: 0.5 }, Brightness { amount: 0.05 }], t("غروب دافئ", "Warm sunset")),
        (
            vec![Sepia { amount: 0.6 }, Contrast { amount: -0.1 }, Grain { amount: 0.4 }, Vignette { amount: 0.5 }],
            t("كلاسيكي", "Vintage"),
        ),
        (vec![Saturation { amount: -1.0 }, Contrast { amount: 0.3 }], t("أبيض وأسود", "Black and white")),
        (vec![Glow { radius: 40.0, amount: 0.9 }, Saturation { amount: 0.2 }], t("حالم", "Dreamy")),
        (vec![RgbSplit { amount: 10.0 }, Grain { amount: 0.5 }, Contrast { amount: 0.2 }], t("تشويش رقمي", "Glitch")),
        (
            vec![Levels { shadows: 0.5, midtones: 0.0, highlights: -0.3 }, Saturation { amount: -0.25 }],
            t("باهت ناعم", "Faded"),
        ),
        (
            vec![
                Temperature { amount: 0.35 },
                Tint { color: "#ffb45a".into(), amount: 0.12 },
                Glow { radius: 50.0, amount: 0.35 },
            ],
            t("الساعة الذهبية", "Golden hour"),
        ),
        (
            vec![
                Levels { shadows: -0.15, midtones: -0.35, highlights: -0.2 },
                Tint { color: "#1d4f9e".into(), amount: 0.35 },
            ],
            t("ليل مقمر", "Moonlight"),
        ),
        (
            vec![
                Tint { color: "#0f8f8c".into(), amount: 0.16 },
                Contrast { amount: 0.3 },
                Temperature { amount: 0.25 },
                Saturation { amount: 0.25 },
            ],
            t("فيروزي وبرتقالي", "Teal and orange"),
        ),
        (
            vec![
                Contrast { amount: -0.25 },
                Brightness { amount: 0.12 },
                Tint { color: "#ffd6e7".into(), amount: 0.18 },
            ],
            t("باستيل", "Pastel"),
        ),
        (
            vec![
                Saturation { amount: -1.0 },
                Contrast { amount: 0.75 },
                Vignette { amount: 0.9 },
                Grain { amount: 0.45 },
            ],
            t("فيلم أسود", "Film noir"),
        ),
        (
            vec![
                Tint { color: "#ff6f91".into(), amount: 0.2 },
                Brightness { amount: 0.06 },
                Glow { radius: 30.0, amount: 0.3 },
            ],
            t("وردي", "Rose"),
        ),
        (
            vec![
                Saturation { amount: 0.9 },
                Contrast { amount: 0.35 },
                Hue { degrees: -18.0 },
                Glow { radius: 35.0, amount: 0.8 },
            ],
            t("نيون", "Neon"),
        ),
        (
            vec![Temperature { amount: 0.6 }, Saturation { amount: -0.35 }, Contrast { amount: 0.2 }],
            t("صحراء", "Desert"),
        ),
        (
            vec![
                Tint { color: "#2f6b3a".into(), amount: 0.22 },
                Saturation { amount: 0.15 },
                Levels { shadows: -0.1, midtones: 0.1, highlights: 0.0 },
            ],
            t("غابة", "Forest"),
        ),
        (
            vec![
                Levels { shadows: 0.35, midtones: 0.1, highlights: -0.15 },
                Temperature { amount: 0.2 },
                Saturation { amount: -0.15 },
                Vignette { amount: 0.35 },
            ],
            t("صورة فورية", "Instant photo"),
        ),
        (
            vec![Levels { shadows: 0.3, midtones: 0.45, highlights: 0.1 }, Saturation { amount: 0.15 }],
            t("مشرق ونقي", "Bright and clean"),
        ),
        (
            vec![
                Saturation { amount: -0.45 },
                Contrast { amount: 0.45 },
                Temperature { amount: -0.15 },
                Sharpen { amount: 0.5 },
            ],
            t("درامي", "Dramatic"),
        ),
    ]
}

pub fn transition(k: TransitionKind) -> &'static str {
    match k {
        TransitionKind::Fade => t("تلاشٍ", "Fade"),
        TransitionKind::SlideLeft => t("انزلاق لليسار", "Slide left"),
        TransitionKind::SlideRight => t("انزلاق لليمين", "Slide right"),
        TransitionKind::SlideUp => t("انزلاق للأعلى", "Slide up"),
        TransitionKind::SlideDown => t("انزلاق للأسفل", "Slide down"),
        TransitionKind::Zoom => t("تكبير", "Zoom"),
        TransitionKind::Wipe => t("مسح من اليسار", "Wipe from left"),
        TransitionKind::Circle => t("دائرة", "Circle"),
        TransitionKind::Bounce => t("ارتداد", "Bounce"),
        TransitionKind::Spin => t("دوران", "Spin"),
        TransitionKind::Blur => t("ضبابية", "Blur"),
        TransitionKind::WipeLeft => t("مسح من اليمين", "Wipe from right"),
        TransitionKind::WipeUp => t("مسح من الأسفل", "Wipe from bottom"),
        TransitionKind::WipeDown => t("مسح من الأعلى", "Wipe from top"),
        TransitionKind::Strips => t("شرائح", "Strips"),
        TransitionKind::Squares => t("مربعات", "Squares"),
        TransitionKind::Open => t("فتح من الوسط", "Open"),
        TransitionKind::Flash => t("وميض", "Flash"),
        TransitionKind::Glitch => t("اهتزاز رقمي", "Glitch"),
    }
}

pub fn motion(k: MotionKind) -> &'static str {
    match k {
        MotionKind::Shake => t("اهتزاز", "Shake"),
        MotionKind::Pulse => t("نبض", "Pulse"),
        MotionKind::Float => t("طفو", "Float"),
        MotionKind::Swing => t("تأرجح", "Swing"),
        MotionKind::Spin => t("دوران مستمر", "Spin"),
    }
}

pub fn shape(k: ShapeKind) -> &'static str {
    match k {
        ShapeKind::Triangle => t("مثلث", "Triangle"),
        ShapeKind::Diamond => t("معيّن", "Diamond"),
        ShapeKind::Hexagon => t("سداسي", "Hexagon"),
        ShapeKind::Star => t("نجمة", "Star"),
        ShapeKind::Heart => t("قلب", "Heart"),
        ShapeKind::Arrow => t("سهم", "Arrow"),
        ShapeKind::Bubble => t("فقاعة كلام", "Bubble"),
        ShapeKind::Line => t("خط", "Line"),
    }
}

/// Shapes sized for a canvas whose shorter side is `side`.
pub fn shapes(side: f32, color: &str) -> Vec<(Content, &'static str)> {
    let s = side * 0.35;
    let c = || color.to_string();
    let mut all = vec![
        (Content::Rect { width: s * 1.4, height: s, color: c(), radius: 0.0 }, t("مستطيل", "Rectangle")),
        (Content::Rect { width: s * 1.4, height: s, color: c(), radius: s * 0.2 }, t("مستطيل مستدير", "Rounded")),
        (Content::Ellipse { width: s, height: s, color: c() }, t("دائرة", "Circle")),
    ];
    for kind in ShapeKind::ALL {
        let (width, height) = match kind {
            ShapeKind::Arrow => (s * 1.5, s * 0.8),
            ShapeKind::Bubble => (s * 1.4, s),
            ShapeKind::Line => (s * 2.0, (s * 0.05).max(2.0)),
            _ => (s, s),
        };
        all.push((Content::Shape { kind, width, height, color: c() }, shape(kind)));
    }
    all
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Shot {
    In,
    Out,
    Side,
    Orbit,
}

/// Ready movements of the camera.
pub fn shots() -> [(Shot, &'static str); 4] {
    [
        (Shot::In, t("تقريب", "Push in")),
        (Shot::Out, t("إبعاد", "Pull out")),
        (Shot::Side, t("مرور جانبي", "Side pass")),
        (Shot::Orbit, t("دوران خفيف", "Light orbit")),
    ]
}

/// One of them, from start to end of a project. None shows the edge of a video that fills the canvas.
pub fn camera(shot: Shot, p: &Project) -> Camera {
    let move_ = |from: f32, to: f32| {
        let mut track = Track::fixed(from);
        track.set_key(Key { t: 0.0, v: from, ease: Ease::EaseInOut });
        track.set_key(Key { t: p.duration, v: to, ease: Ease::EaseInOut });
        track
    };
    let mut c = Camera::default();
    match shot {
        Shot::In => c.zoom = move_(1.0, 1.35),
        Shot::Out => c.zoom = move_(1.35, 1.0),
        Shot::Side => {
            let far = p.width as f32 * 0.06;
            (c.x, c.zoom) = (move_(-far, far), Track::fixed(1.15));
        }
        Shot::Orbit => (c.turn, c.zoom) = (move_(-9.0, 9.0), Track::fixed(1.14)),
    }
    c
}

/// A small scene with depth, to show what a movement does.
pub fn scene(shot: Shot) -> Project {
    let mut p = Project { width: 320, height: 200, background: "#1b2740".into(), duration: 3.0, ..Project::default() };
    let far = studio_core::space::distance(320, 200);
    let shape = |shape, width: f32, height: f32, color: &str| Content::Shape {
        kind: shape,
        width,
        height,
        color: color.into(),
    };
    let parts = [
        (Content::Ellipse { width: 150.0, height: 150.0, color: "#ffb259".into() }, 215.0, 75.0, 0.9),
        (shape(ShapeKind::Triangle, 420.0, 230.0, "#3d5a8c"), 90.0, 130.0, 0.5),
        (shape(ShapeKind::Triangle, 260.0, 150.0, "#5d86c4"), 250.0, 150.0, 0.0),
        (Content::Ellipse { width: 60.0, height: 60.0, color: "#ff6b4a".into() }, 130.0, 140.0, -0.35),
    ];
    for (content, x, y, z) in parts {
        let layer = LayerSpec { content, x: Some(x), y: Some(y), ..LayerSpec::default() };
        if let Ok(Some(id)) = apply(&mut p, Command::AddLayer { layer }) {
            let _ = apply(&mut p, Command::Set { id, prop: Prop::Z, value: z * far });
        }
    }
    p.camera = Some(camera(shot, &p));
    p
}

pub fn particle(k: ParticleKind) -> &'static str {
    match k {
        ParticleKind::Snow => t("ثلج", "Snow"),
        ParticleKind::Rain => t("مطر", "Rain"),
        ParticleKind::Sparks => t("شرر", "Sparks"),
        ParticleKind::Confetti => t("قصاصات ملونة", "Confetti"),
        ParticleKind::Dust => t("غبار مضيء", "Glimmer"),
        ParticleKind::Bubbles => t("فقاعات", "Bubbles"),
        ParticleKind::Smoke => t("دخان", "Smoke"),
    }
}

/// Each kind as it is added to a canvas of this size.
pub fn particles(width: f32, height: f32) -> [Particles; 7] {
    ParticleKind::ALL.map(|kind| {
        let (color, amount, wind) = match kind {
            ParticleKind::Snow => ("#ffffff", 0.4, 0.1),
            ParticleKind::Rain => ("#cfe3ff", 0.45, 0.12),
            ParticleKind::Sparks => ("#ff9a3c", 0.4, 0.1),
            ParticleKind::Confetti => ("#ffffff", 0.35, 0.0),
            ParticleKind::Dust => ("#ffe9b0", 0.4, 0.15),
            ParticleKind::Bubbles => ("#ffffff", 0.35, 0.0),
            ParticleKind::Smoke => ("#d8dbe2", 0.5, 0.15),
        };
        Particles { kind, width, height, color: color.into(), amount, wind, ..Particles::default() }
    })
}

/// Ready changes of speed: part of the clip (0 to 1) and the speed there.
pub fn paces() -> [(&'static str, &'static [(f32, f32)]); 5] {
    [
        (
            t("بطيء في الوسط", "Slow in the middle"),
            &[(0.0, 1.0), (0.3, 1.0), (0.42, 0.35), (0.58, 0.35), (0.7, 1.0), (1.0, 1.0)],
        ),
        (
            t("سريع في الوسط", "Fast in the middle"),
            &[(0.0, 1.0), (0.25, 1.0), (0.4, 3.0), (0.6, 3.0), (0.75, 1.0), (1.0, 1.0)],
        ),
        (t("لقطة البطل", "Hero moment"), &[(0.0, 2.5), (0.32, 2.5), (0.42, 0.4), (0.58, 0.4), (0.68, 2.5), (1.0, 2.5)]),
        (t("يتسارع", "Speeds up"), &[(0.0, 0.5), (1.0, 2.5)]),
        (t("يتباطأ", "Slows down"), &[(0.0, 2.5), (1.0, 0.5)]),
    ]
}

pub fn ease(e: Ease) -> &'static str {
    match e {
        Ease::Linear => t("ثابتة", "Linear"),
        Ease::EaseIn => t("تبدأ ببطء", "Ease in"),
        Ease::EaseOut => t("تنتهي ببطء", "Ease out"),
        Ease::EaseInOut => t("ناعمة", "Smooth"),
        Ease::Back => t("تتجاوز وترجع", "Overshoot"),
        Ease::Hold => t("قفزة", "Hold"),
        Ease::Curve(_) => t("منحنى خاص", "My own curve"),
    }
}

pub const EASES: [Ease; 6] = [Ease::EaseInOut, Ease::EaseOut, Ease::EaseIn, Ease::Linear, Ease::Back, Ease::Hold];

pub fn path(s: PathShape) -> &'static str {
    match s {
        PathShape::Arc => t("قوس", "Arc"),
        PathShape::Circle => t("دائرة", "Circle"),
        PathShape::Wave => t("موجة", "Wave"),
        PathShape::Drawn => t("أرسمه بيدي", "Drawn by hand"),
    }
}

/// What a shape can turn into. The last one is drawn by hand.
pub fn forms() -> Vec<(Form, String)> {
    let mut all = vec![
        (Form::Rect { radius: 0.0 }, t("مستطيل", "Rectangle").to_string()),
        (Form::Ellipse, t("دائرة", "Circle").to_string()),
    ];
    all.extend(ShapeKind::ALL.map(|kind| (Form::Shape { kind }, shape(kind).to_string())));
    all.push((Form::Drawn { points: Vec::new() }, t("أرسمه بيدي", "Drawn by hand").to_string()));
    all
}

pub fn part(p: Part) -> &'static str {
    match p {
        Part::Whole => t("الصوت كله", "All of it"),
        Part::Bass => t("الطبل والجهير", "Drums and bass"),
        Part::Treble => t("الأصوات الحادة", "High sounds"),
    }
}

pub fn wave(k: WaveKind) -> &'static str {
    match k {
        WaveKind::Bars => t("أعمدة", "Bars"),
        WaveKind::Mirror => t("متناظرة", "Mirrored"),
        WaveKind::Line => t("خط", "Line"),
        WaveKind::Circle => t("دائرة", "Circle"),
    }
}

/// A picture of a wave as it is in the middle of a song.
pub fn wave_sample(kind: WaveKind) -> Content {
    const LOUD: [f32; 12] = [0.55, 0.9, 0.7, 1.0, 0.6, 0.75, 0.45, 0.6, 0.35, 0.5, 0.25, 0.3];
    let line = |points: Vec<[f32; 2]>, width| Stroke { color: "#8fd3ff".into(), width, points };
    let bar = |(i, v): (usize, &f32)| {
        let x = 38.0 + i as f32 * 22.0;
        match kind {
            WaveKind::Mirror => line(vec![[x, 130.0 - v * 75.0], [x, 130.0 + v * 75.0]], 12.0),
            WaveKind::Circle => {
                let (sin, cos) = (i as f32 * 30f32).to_radians().sin_cos();
                let at = |r: f32| [160.0 + cos * r, 130.0 + sin * r];
                line(vec![at(52.0), at(60.0 + v * 42.0)], 13.0)
            }
            _ => line(vec![[x, 210.0 - v * 150.0], [x, 210.0]], 12.0),
        }
    };
    let strokes = if kind == WaveKind::Line {
        let place = |i: i32| {
            let k = i as f32 / 60.0;
            [30.0 + k * 260.0, 130.0 - (k * 19.0).sin() * (k * std::f32::consts::PI).sin() * 80.0]
        };
        vec![line((0..=60).map(place).collect(), 9.0)]
    } else {
        LOUD.iter().enumerate().map(bar).collect()
    };
    Content::Drawing { width: 320.0, height: 260.0, strokes }
}

/// A sound wave of each kind for a canvas whose smaller side is `side`.
pub fn waves(side: f32, color: &str) -> [Wave; 4] {
    WaveKind::ALL.map(|kind| {
        let (width, height) = match kind {
            WaveKind::Circle => (side * 0.6, side * 0.6),
            WaveKind::Line => (side * 0.9, side * 0.25),
            _ => (side * 0.9, side * 0.3),
        };
        let count = if kind == WaveKind::Circle { 64 } else { 32 };
        Wave { kind, width, height, color: color.to_string(), count, ..Wave::default() }
    })
}

pub fn blend(b: Blend) -> &'static str {
    match b {
        Blend::Normal => t("عادي", "Normal"),
        Blend::Multiply => t("تعتيم (ضرب)", "Multiply"),
        Blend::Screen => t("تفتيح (شاشة)", "Screen"),
        Blend::Overlay => t("تراكب", "Overlay"),
        Blend::Add => t("جمع الضوء", "Add"),
        Blend::Darken => t("الأغمق", "Darken"),
        Blend::Lighten => t("الأفتح", "Lighten"),
        Blend::ColorDodge => t("إحراق مضيء", "Color dodge"),
        Blend::ColorBurn => t("إحراق داكن", "Color burn"),
        Blend::HardLight => t("ضوء قوي", "Hard light"),
        Blend::SoftLight => t("ضوء ناعم", "Soft light"),
        Blend::Difference => t("الفرق", "Difference"),
        Blend::Exclusion => t("استبعاد", "Exclusion"),
        Blend::Hue => t("درجة اللون", "Hue"),
        Blend::Saturation => t("التشبع", "Saturation"),
        Blend::Color => t("اللون", "Color"),
        Blend::Luminosity => t("الإضاءة", "Luminosity"),
    }
}

/// Those that darken, those that lighten, those that do both, and those that take a part of the colour.
pub const BLENDS: [Blend; 17] = [
    Blend::Normal,
    Blend::Darken,
    Blend::Multiply,
    Blend::ColorBurn,
    Blend::Lighten,
    Blend::Screen,
    Blend::ColorDodge,
    Blend::Add,
    Blend::Overlay,
    Blend::SoftLight,
    Blend::HardLight,
    Blend::Difference,
    Blend::Exclusion,
    Blend::Hue,
    Blend::Saturation,
    Blend::Color,
    Blend::Luminosity,
];

/// A design's name, what it is for, and the words it starts with.
pub fn template(name: &str) -> (&'static str, &'static str) {
    match name {
        "intro" => (t("مقدمة", "Intro"), t("اسم قناتك", "Your channel")),
        "lower_third" => (t("شريط اسم", "Lower third"), t("الاسم هنا", "Name here")),
        "post" => (t("منشور", "Post"), t("عنوان المنشور", "Post title")),
        "quote" => (t("اقتباس", "Quote"), t("اكتب الاقتباس هنا", "Write a quote")),
        "countdown" => (t("عد تنازلي", "Countdown"), t("نبدأ الآن", "Here we go")),
        "end_screen" => (t("خاتمة", "End screen"), t("شكرًا للمشاهدة", "Thanks for watching")),
        "hook" => (t("عنوان خاطف", "Hook"), t("لن تصدق هذا!", "You won't believe this!")),
        "news" => (t("شريط أخبار", "News bar"), t("اكتب الخبر هنا", "Write the news here")),
        "chapter" => (t("فصل", "Chapter"), t("عنوان الفصل", "Chapter title")),
        "follow" => (t("بطاقة متابعة", "Follow card"), t("اسم الحساب", "Account name")),
        "sale" => (t("تخفيض", "Sale"), t("تخفيضات الموسم", "Season sale")),
        "product" => (t("منتج جديد", "New product"), t("اسم المنتج", "Product name")),
        "event" => (t("دعوة لمناسبة", "Event"), t("اسم المناسبة", "Event name")),
        "hiring" => (t("وظيفة", "Job offer"), t("مصمم جرافيك", "Graphic designer")),
        "tip" => (t("نصيحة", "Tip"), t("اكتب نصيحتك هنا", "Write your tip here")),
        "congrats" => (t("تهنئة", "Congratulations"), t("اسم الشخص", "Their name")),
        "greeting" => (t("عيد مبارك", "Greeting"), t("عيد مبارك", "Happy feast")),
        "slide_title" => (t("غلاف", "Cover"), t("عنوان العرض", "Presentation title")),
        "slide_points" => (t("نقاط", "Points"), t("أهم النقاط", "Main points")),
        "slide_compare" => (t("مقارنة", "Comparison"), t("قبل وبعد", "Before and after")),
        "slide_number" => (t("رقم كبير", "Large number"), t("من عملائنا يعودون إلينا", "of our customers return")),
        "slide_end" => (t("ختام", "Closing"), t("شكرًا لكم", "Thank you")),
        _ => ("", ""),
    }
}

/// The ready designs by what they are for. The last group are slides, each a page of its own.
pub fn template_groups() -> [(&'static str, &'static [&'static str]); 4] {
    [
        (
            t("فيديو", "Video"),
            &["intro", "hook", "lower_third", "news", "chapter", "follow", "countdown", "end_screen"],
        ),
        (t("إعلان", "Ads"), &["sale", "product", "event", "hiring"]),
        (t("منشور", "Posts"), &["post", "quote", "tip", "congrats", "greeting"]),
        (t("شرائح", "Slides"), &["slide_title", "slide_points", "slide_compare", "slide_number", "slide_end"]),
    ]
}

/// Canvas sizes by where the video will be shown.
pub fn sizes() -> [(u32, u32, &'static str, &'static str); 5] {
    [
        (1920, 1080, t("يوتيوب", "YouTube"), t("أفقي 16:9", "Wide 16:9")),
        (1080, 1920, t("تيك توك وريلز", "TikTok, Reels"), t("عمودي 9:16", "Tall 9:16")),
        (1080, 1080, t("منشور مربع", "Square post"), t("مربع 1:1", "Square 1:1")),
        (1080, 1350, t("منشور إنستغرام", "Instagram post"), t("عمودي 4:5", "Tall 4:5")),
        (1280, 720, t("خفيف", "Light"), t("للأجهزة الضعيفة", "For slower PCs")),
    ]
}

/// Canvas sizes for designs. Those on paper are known to `studio_core::pages`, which prints them at their size.
pub fn designs() -> [(u32, u32, &'static str, &'static str); 6] {
    [
        (1920, 1080, t("عرض تقديمي", "Presentation"), t("شرائح 16:9", "Slides 16:9")),
        (1240, 1754, t("صفحة A4", "A4 page"), t("21×29.7 سم", "21×29.7 cm")),
        (1754, 1240, t("صفحة A4 عرضية", "A4 landscape"), t("29.7×21 سم", "29.7×21 cm")),
        (1754, 2480, t("ملصق A3", "A3 poster"), t("29.7×42 سم", "29.7×42 cm")),
        (1004, 650, t("بطاقة عمل", "Business card"), t("8.5×5.5 سم", "8.5×5.5 cm")),
        (1280, 720, t("غلاف فيديو", "Video cover"), t("صورة مصغرة 16:9", "Thumbnail 16:9")),
    ]
}

/// Ready settings for the tone of a sound.
pub fn tones() -> Vec<(&'static str, Tone)> {
    let none = Tone::default();
    vec![
        (t("بلا تغيير", "As recorded"), none),
        (t("كلام واضح", "Clear speech"), Tone { bass: -4.0, middle: 2.0, treble: 3.0, even: 0.5, ..none }),
        (t("إذاعة", "Radio host"), Tone { bass: 5.0, middle: -1.0, treble: 2.5, even: 0.8, ..none }),
        (t("جهير أقوى", "More bass"), Tone { bass: 8.0, ..none }),
        (t("صوت عميق", "Deep voice"), Tone { pitch: -4.0, bass: 2.0, ..none }),
        (t("صوت رفيع", "High voice"), Tone { pitch: 6.0, ..none }),
        (t("هاتف", "Telephone"), Tone { voice: Voice::Phone, even: 0.4, ..none }),
        (t("روبوت", "Robot"), Tone { voice: Voice::Robot, even: 0.4, ..none }),
        (t("غرفة صغيرة", "Small room"), Tone { room: 0.25, ..none }),
        (t("قاعة كبيرة", "Large hall"), Tone { room: 0.85, treble: -2.0, ..none }),
        (t("صدى الجبال", "Mountain echo"), Tone { echo: 0.75, echo_every: 0.55, treble: -3.0, ..none }),
    ]
}

/// A ready look for text.
#[derive(Clone)]
pub struct TextLook {
    pub name: &'static str,
    /// Relative to the canvas's shorter side.
    pub size: f32,
    pub font: &'static str,
    pub color: &'static str,
    pub text: TextStyle,
    pub style: Style,
    pub gradient: Option<Gradient>,
    pub motion: Option<Motion>,
    pub enter: Option<Transition>,
}

pub fn text_looks() -> Vec<TextLook> {
    let plain = TextLook {
        name: t("نص عادي", "Plain"),
        size: 0.09,
        font: "Cairo",
        color: "#ffffff",
        text: TextStyle::default(),
        style: Style::default(),
        gradient: None,
        motion: None,
        enter: None,
    };
    let bold = || TextStyle { bold: true, ..TextStyle::default() };
    let gradient = |from: &str, to: &str| Some(Gradient { from: from.into(), to: to.into(), angle: 90.0 });
    let outline = |w: f32, c: &str| Style { outline: w, outline_color: c.into(), ..Style::default() };
    let enter = |kind, seconds| Some(Transition { kind, seconds });
    vec![
        TextLook { name: t("عنوان كبير", "Big title"), size: 0.15, text: bold(), ..plain.clone() },
        plain.clone(),
        TextLook {
            name: t("محدد", "Outlined"),
            size: 0.12,
            font: "Lalezar",
            style: outline(6.0, "#000000"),
            ..plain.clone()
        },
        TextLook {
            name: t("ذهبي", "Gold"),
            size: 0.13,
            font: "Amiri",
            text: bold(),
            gradient: gradient("#ffe9a8", "#c98a1b"),
            style: Style { shadow_y: 4.0, shadow_blur: 8.0, ..Style::default() },
            ..plain.clone()
        },
        TextLook {
            name: t("ملصق", "Label"),
            text: TextStyle { background: "#ff6a4d".into(), line_height: 1.5, ..bold() },
            color: "#1b0f0c",
            ..plain.clone()
        },
        TextLook {
            name: t("نيون", "Neon"),
            size: 0.12,
            font: "Tajawal",
            color: "#eafcff",
            style: Style { shadow_blur: 22.0, shadow_color: "#19c8ff".into(), ..outline(1.5, "#19c8ff") },
            ..plain.clone()
        },
        TextLook {
            name: t("كتابة حرفًا حرفًا", "Typewriter"),
            text: TextStyle { reveal: Reveal::Letters, reveal_seconds: 1.5, ..TextStyle::default() },
            ..plain.clone()
        },
        TextLook {
            name: t("كلمة كلمة", "Word by word"),
            size: 0.11,
            text: TextStyle { reveal: Reveal::Words, reveal_seconds: 1.2, ..bold() },
            ..plain.clone()
        },
        TextLook {
            name: t("ارتداد", "Bounce"),
            size: 0.13,
            font: "Lalezar",
            color: "#ffd25a",
            style: outline(5.0, "#3a1d00"),
            enter: enter(TransitionKind::Bounce, 0.7),
            ..plain.clone()
        },
        TextLook {
            name: t("نابض", "Pulsing"),
            size: 0.12,
            font: "Reem Kufi",
            gradient: gradient("#ff8f6b", "#ff3d77"),
            motion: Some(Motion { kind: MotionKind::Pulse, amount: 0.5, speed: 1.2 }),
            ..plain.clone()
        },
        TextLook {
            name: t("ترجمة", "Subtitle"),
            size: 0.065,
            text: TextStyle { background: "#000000aa".into(), line_height: 1.4, ..bold() },
            ..plain
        },
    ]
}

/// The commands that add a text with a ready look; `id` is the id the layer will get.
pub fn add_text(p: &Project, look: &TextLook, words: &str, start: f32, end: f32) -> Vec<Command> {
    let id = p.next_id;
    let size = (p.width.min(p.height) as f32 * look.size).round();
    // White letters with nothing around them would not be seen on a white page.
    let bare = look.color == "#ffffff"
        && look.style.outline == 0.0
        && look.text.background.is_empty()
        && look.gradient.is_none();
    let color = if bare && super::canvas::is_light(&p.background) { "#1b1c22" } else { look.color };
    let content = Content::Text { text: words.into(), size, color: color.into(), font: look.font.into() };
    let y = (look.size < 0.07).then_some(p.height as f32 * 0.86);
    let layer = LayerSpec { content, start: Some(start), end: Some(end), y, ..LayerSpec::default() };
    let mut out = vec![
        Command::AddLayer { layer },
        Command::SetTextStyle { id, text_style: look.text.clone() },
        // The looks are drawn for a canvas 720 pixels high.
        Command::SetStyle { id, style: look.style.scaled(p.width.min(p.height) as f32 / 720.0) },
    ];
    if look.gradient.is_some() {
        out.push(Command::SetGradient { id, gradient: look.gradient.clone() });
    }
    if look.motion.is_some() {
        out.push(Command::SetMotion { id, motion: look.motion });
    }
    if look.enter.is_some() {
        out.push(Command::SetTransitions { id, enter: look.enter, exit: None });
    }
    out
}

/// A small landscape to show effects and transitions on.
pub fn sample() -> Project {
    let mut p = Project { width: 192, height: 112, duration: 2.0, background: "#15161c".into(), ..Project::default() };
    let mut add = |content, x: f32, y: f32| {
        let layer = LayerSpec { content, x: Some(x), y: Some(y), ..LayerSpec::default() };
        apply(&mut p, Command::AddLayer { layer }).ok().flatten().unwrap_or(0)
    };
    let rect = |w, h, c: &str| Content::Rect { width: w, height: h, color: c.into(), radius: 0.0 };
    let hill = |w, h, c: &str| Content::Ellipse { width: w, height: h, color: c.into() };
    let sky = add(rect(192.0, 112.0, "#ffffff"), 96.0, 56.0);
    add(hill(34.0, 34.0, "#fff1c4"), 132.0, 44.0);
    add(hill(190.0, 90.0, "#3b5d8f"), 40.0, 106.0);
    add(hill(200.0, 80.0, "#274066"), 150.0, 112.0);
    add(hill(260.0, 50.0, "#1c6b57"), 90.0, 122.0);
    let gradient = Some(Gradient { from: "#4a7fd6".into(), to: "#ffb27d".into(), angle: 90.0 });
    let _ = apply(&mut p, Command::SetGradient { id: sky, gradient });
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_template_is_offered_once_with_a_name() {
        let mut offered: Vec<&str> = template_groups().iter().flat_map(|g| g.1).copied().collect();
        offered.sort_unstable();
        let mut all: Vec<&str> = TEMPLATES.iter().map(|t| t.0).collect();
        all.sort_unstable();
        assert_eq!(offered, all);
        assert!(all.iter().all(|name| !template(name).0.is_empty()));
    }
}
