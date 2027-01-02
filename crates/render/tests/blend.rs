//! Every way of mixing gives what the W3C's compositing text says, here written for plain colours.
use studio_core::*;
use studio_render::{gpu, Renderer};

type C = [f32; 3];

fn lum(c: C) -> f32 {
    0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2]
}
fn sat(c: C) -> f32 {
    c.into_iter().fold(0.0, f32::max) - c.into_iter().fold(1.0, f32::min)
}
fn clip(c: C) -> C {
    let (l, n, x) = (lum(c), c.into_iter().fold(f32::MAX, f32::min), c.into_iter().fold(f32::MIN, f32::max));
    let c = if n < 0.0 { c.map(|v| l + (v - l) * l / (l - n)) } else { c };
    if x > 1.0 {
        c.map(|v| l + (v - l) * (1.0 - l) / (x - l))
    } else {
        c
    }
}
fn set_lum(c: C, l: f32) -> C {
    clip(c.map(|v| v + l - lum(c)))
}
fn set_sat(c: C, s: f32) -> C {
    let (n, all) = (c.into_iter().fold(1.0, f32::min), sat(c));
    c.map(|v| if all > 0.0 { (v - n) * s / all } else { 0.0 })
}

/// `s` over `b`.
fn known(mode: Blend, b: C, s: C) -> C {
    let each = |f: &dyn Fn(f32, f32) -> f32| [0, 1, 2].map(|i| f(b[i], s[i]));
    let hard = |b: f32, s: f32| if s <= 0.5 { b * 2.0 * s } else { b + (2.0 * s - 1.0) - b * (2.0 * s - 1.0) };
    match mode {
        Blend::Normal => s,
        Blend::Multiply => each(&|b, s| b * s),
        Blend::Screen => each(&|b, s| b + s - b * s),
        Blend::Overlay => each(&|b, s| hard(s, b)),
        Blend::Add => each(&|b, s| (b + s).min(1.0)),
        Blend::Darken => each(&f32::min),
        Blend::Lighten => each(&f32::max),
        Blend::ColorDodge => each(&|b, s| match () {
            _ if b == 0.0 => 0.0,
            _ if s >= 1.0 => 1.0,
            _ => (b / (1.0 - s)).min(1.0),
        }),
        Blend::ColorBurn => each(&|b, s| match () {
            _ if b >= 1.0 => 1.0,
            _ if s <= 0.0 => 0.0,
            _ => 1.0 - ((1.0 - b) / s).min(1.0),
        }),
        Blend::HardLight => each(&hard),
        Blend::SoftLight => each(&|b, s| {
            let d = if b <= 0.25 { ((16.0 * b - 12.0) * b + 4.0) * b } else { b.sqrt() };
            if s <= 0.5 {
                b - (1.0 - 2.0 * s) * b * (1.0 - b)
            } else {
                b + (2.0 * s - 1.0) * (d - b)
            }
        }),
        Blend::Difference => each(&|b, s| (b - s).abs()),
        Blend::Exclusion => each(&|b, s| b + s - 2.0 * b * s),
        Blend::Hue => set_lum(set_sat(s, sat(b)), lum(b)),
        Blend::Saturation => set_lum(set_sat(b, sat(s)), lum(b)),
        Blend::Color => set_lum(s, lum(b)),
        Blend::Luminosity => set_lum(b, lum(s)),
    }
}

const ALL: [&str; 17] = [
    "normal",
    "multiply",
    "screen",
    "overlay",
    "add",
    "darken",
    "lighten",
    "color_dodge",
    "color_burn",
    "hard_light",
    "soft_light",
    "difference",
    "exclusion",
    "hue",
    "saturation",
    "color",
    "luminosity",
];

#[test]
fn every_way_of_mixing_follows_its_formula() {
    gpu::want(false);
    let colours = ["#000000", "#ffffff", "#c81e1e", "#203040", "#40c8f0", "#808080", "#f0e010"];
    let mut r = Renderer::new(std::env::temp_dir());
    for name in ALL {
        let mode: Blend = serde_json::from_value(name.into()).unwrap();
        for under in colours {
            for over in colours {
                for share in [1.0, 0.6] {
                    let mut p =
                        Project { width: 8, height: 8, duration: 1.0, background: under.into(), ..Project::default() };
                    let content = Content::Rect { width: 20.0, height: 20.0, color: over.into(), radius: 0.0 };
                    let layer = LayerSpec { content, ..LayerSpec::default() };
                    let id = apply(&mut p, Command::AddLayer { layer }).unwrap().unwrap();
                    apply(&mut p, Command::Set { id, prop: Prop::Opacity, value: share }).unwrap();
                    p.layers[0].blend = mode;
                    let got = r.frame(&p, 0.5, 1.0).unwrap().pixel(4, 4).unwrap();
                    let plain = |c: &str| {
                        let c = parse_color(c).unwrap();
                        [c[0], c[1], c[2]].map(|v| v as f32 / 255.0)
                    };
                    let (b, s) = (plain(under), plain(over));
                    let mixed = known(mode, b, s);
                    let want = [0, 1, 2].map(|i| (b[i] + (mixed[i] - b[i]) * share) * 255.0);
                    let want = if mode == Blend::Add {
                        // Light is added, not mixed in.
                        [0, 1, 2].map(|i| (b[i] + s[i] * share).min(1.0) * 255.0)
                    } else {
                        want
                    };
                    let got = [got.red(), got.green(), got.blue()].map(f32::from);
                    let far = (0..3).any(|i| (got[i] - want[i]).abs() > 2.5);
                    assert!(!far, "{name}: {over} at {share} over {under} gave {got:?} and not {want:?}");
                }
            }
        }
    }
}
