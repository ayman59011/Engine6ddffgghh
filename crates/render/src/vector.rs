//! SVG pictures, drawn anew for each size so that they stay sharp.
use resvg::usvg::{self, fontdb, FontdbResolver, ImageHrefResolver, Options, Resolvers, Tree};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use std::sync::OnceLock;
use tiny_skia::{Pixmap, Transform};

pub const KINDS: [&str; 2] = ["svg", "svgz"];
const MOST_BYTES: u64 = 20_000_000;
/// The longer side of every drawing, in pixels, before any scale.
const SIDE: f32 = 1000.0;
const DAMAGED: &str = "the SVG file is damaged or uses something unknown";

pub fn is_one(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| KINDS.iter().any(|k| e.eq_ignore_ascii_case(k)))
}

fn fonts() -> &'static FontdbResolver {
    static ALL: OnceLock<FontdbResolver> = OnceLock::new();
    let all = || {
        let mut db = fontdb::Database::new();
        db.load_system_fonts();
        for font in crate::text::BUILT_IN {
            db.load_font_data(font.to_vec());
        }
        for file in crate::fonts::files() {
            let _ = db.load_font_file(file);
        }
        db.set_sans_serif_family("Cairo");
        db.set_serif_family("Amiri");
        db
    };
    ALL.get_or_init(|| FontdbResolver::new(all))
}

fn open(path: &Path) -> Result<Tree, String> {
    let long = std::fs::metadata(path).map_err(|_| format!("file not found: {}", path.display()))?.len();
    if long > MOST_BYTES {
        return Err("the SVG file is too large".into());
    }
    let data = std::fs::read(path).map_err(|e| e.to_string())?;
    let options = Options { font_family: "Cairo".into(), ..Options::default() };
    let resolvers = Resolvers {
        // Pictures inside the file are fine. It may not open other files of this computer.
        image_href: ImageHrefResolver {
            resolve_data: ImageHrefResolver::default_data_resolver(),
            resolve_string: Box::new(|_, _, _| None),
        },
        font: fonts(),
    };
    // A strange file must not end the app.
    match catch_unwind(AssertUnwindSafe(|| Tree::from_data(&data, &options, &resolvers))) {
        Ok(Ok(tree)) => Ok(tree),
        Ok(Err(usvg::Error::InvalidSize)) => Err("the SVG file has no size".into()),
        _ => Err(DAMAGED.into()),
    }
}

fn natural(tree: &Tree) -> (f32, f32) {
    let (w, h) = (tree.size().width(), tree.size().height());
    let k = SIDE / w.max(h);
    ((w * k).max(1.0), (h * k).max(1.0))
}

/// Width and height before any scale.
pub fn size(path: &Path) -> Result<(u32, u32), String> {
    let (w, h) = natural(&open(path)?);
    Ok((w.round() as u32, h.round() as u32))
}

/// The drawing at `density` times its size.
pub fn draw(path: &Path, density: f32) -> Result<Pixmap, String> {
    let tree = open(path)?;
    let (w, h) = natural(&tree);
    let side = |v: f32| ((v.round() * density).round() as u32).max(1);
    let mut pix = Pixmap::new(side(w), side(h)).ok_or(DAMAGED)?;
    let place =
        Transform::from_scale(pix.width() as f32 / tree.size().width(), pix.height() as f32 / tree.size().height());
    catch_unwind(AssertUnwindSafe(|| resvg::render(&tree, place, &mut pix.as_mut()))).map_err(|_| DAMAGED)?;
    Ok(pix)
}
