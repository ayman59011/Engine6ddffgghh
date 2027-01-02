//! Photoshop files: every layer as a picture in its place.
use flate2::read::ZlibDecoder;
use image::RgbaImage;
use std::io::Read;
use std::path::Path;
use studio_core::Blend;

pub const KIND: &str = "psd";
/// Most pixels of one layer and of all together, to keep within the memory of a small computer.
const MOST_ONE: u64 = 100_000_000;
const MOST_ALL: u64 = 400_000_000;
const MOST_BYTES: u64 = 2_000_000_000;
pub const MOST_LAYERS: usize = 200;
const DAMAGED: &str = "the PSD file is damaged";

pub struct Part {
    pub name: String,
    /// Of its left top corner, from that of the canvas.
    pub at: (i32, i32),
    pub picture: RgbaImage,
    pub opacity: f32,
    pub blend: Blend,
    pub visible: bool,
    /// Number of the outermost folder that it is in, from 1. 0 if it is in none.
    pub folder: usize,
}

/// What could not be taken over as it was.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Lost {
    /// Texts that are pictures now.
    pub texts: usize,
    /// Layers with shadows, glows and the like.
    pub styles: usize,
    /// Layers that only change the colours below them.
    pub changes: usize,
    /// Layers with a way of mixing that is not known here.
    pub blends: usize,
}

pub struct Layered {
    pub size: (u32, u32),
    /// From the lowest.
    pub parts: Vec<Part>,
    pub lost: Lost,
    /// The layers could not be used, and this is the finished picture.
    pub flat: bool,
}

/// Reads numbers and never past the end.
#[derive(Clone)]
struct Bytes<'a>(&'a [u8]);

impl<'a> Bytes<'a> {
    fn take(&mut self, n: u64) -> Result<&'a [u8], String> {
        let n = usize::try_from(n).map_err(|_| DAMAGED)?;
        let (a, b) = self.0.split_at_checked(n).ok_or(DAMAGED)?;
        self.0 = b;
        Ok(a)
    }
    fn part(&mut self, n: u64) -> Result<Bytes<'a>, String> {
        self.take(n).map(Bytes)
    }
    fn array<const N: usize>(&mut self) -> Result<[u8; N], String> {
        self.take(N as u64)?.try_into().map_err(|_| DAMAGED.into())
    }
    fn u8(&mut self) -> Result<u8, String> {
        self.array::<1>().map(|a| a[0])
    }
    fn u16(&mut self) -> Result<u16, String> {
        self.array().map(u16::from_be_bytes)
    }
    fn i16(&mut self) -> Result<i16, String> {
        self.array().map(i16::from_be_bytes)
    }
    fn u32(&mut self) -> Result<u32, String> {
        self.array().map(u32::from_be_bytes)
    }
    fn i32(&mut self) -> Result<i32, String> {
        self.array().map(i32::from_be_bytes)
    }
    /// A length, which takes twice the room in files for large pictures.
    fn long(&mut self, large: bool) -> Result<u64, String> {
        if large {
            self.array().map(u64::from_be_bytes)
        } else {
            self.u32().map(u64::from)
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Grey,
    Rgb,
    Cmyk,
}

struct Head {
    large: bool,
    channels: usize,
    size: (u32, u32),
    deep: bool,
    mode: Mode,
}

#[derive(Clone, Copy, Default)]
struct Box_ {
    top: i32,
    left: i32,
    bottom: i32,
    right: i32,
}

impl Box_ {
    fn read(b: &mut Bytes) -> Result<Self, String> {
        Ok(Self { top: b.i32()?, left: b.i32()?, bottom: b.i32()?, right: b.i32()? })
    }
    fn size(self) -> Result<(u32, u32), String> {
        let side = |a: i32, b: i32| u32::try_from((b as i64 - a as i64).max(0)).map_err(|_| DAMAGED.to_string());
        let (w, h) = (side(self.left, self.right)?, side(self.top, self.bottom)?);
        if w as u64 * h as u64 > MOST_ONE || w > 300_000 || h > 300_000 {
            return Err("a layer of the PSD file is too large".into());
        }
        Ok((w, h))
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Fold {
    No,
    /// The folder itself, which lies above what is in it.
    Head,
    /// The mark below all that is in the folder.
    End,
}

struct Record {
    place: Box_,
    channels: Vec<(i16, u64)>,
    blend: [u8; 4],
    opacity: f32,
    clipped: bool,
    visible: bool,
    mask: Option<(Box_, u8)>,
    name: String,
    fold: Fold,
    text: bool,
    styled: bool,
    changes: bool,
}

/// None for a way of mixing that is not known here.
fn blend(key: [u8; 4]) -> Option<Blend> {
    Some(match &key {
        b"norm" | b"pass" => Blend::Normal,
        b"mul " => Blend::Multiply,
        b"scrn" => Blend::Screen,
        b"over" => Blend::Overlay,
        b"lddg" => Blend::Add,
        b"dark" => Blend::Darken,
        b"lite" => Blend::Lighten,
        b"div " => Blend::ColorDodge,
        b"idiv" => Blend::ColorBurn,
        b"hLit" => Blend::HardLight,
        b"sLit" => Blend::SoftLight,
        b"diff" => Blend::Difference,
        b"smud" => Blend::Exclusion,
        b"hue " => Blend::Hue,
        b"sat " => Blend::Saturation,
        b"colr" => Blend::Color,
        b"lum " => Blend::Luminosity,
        _ => return None,
    })
}

fn head(b: &mut Bytes) -> Result<Head, String> {
    if b.array::<4>()? != *b"8BPS" {
        return Err("this is not a PSD file".into());
    }
    let large = match b.u16()? {
        1 => false,
        2 => true,
        _ => return Err("this is not a PSD file".into()),
    };
    b.take(6)?;
    let channels = b.u16()? as usize;
    let (h, w) = (b.u32()?, b.u32()?);
    let depth = b.u16()?;
    let mode = match b.u16()? {
        1 | 8 => Mode::Grey,
        3 => Mode::Rgb,
        4 => Mode::Cmyk,
        _ => return Err("only PSD files in RGB, CMYK or grey can be read: save it as RGB".into()),
    };
    if !matches!(depth, 8 | 16) {
        return Err("only PSD files of 8 or 16 bits can be read: save it with 8 bits".into());
    }
    if w == 0 || h == 0 || !(1..=56).contains(&channels) {
        return Err(DAMAGED.into());
    }
    Box_ { top: 0, left: 0, bottom: h.min(1 << 30) as i32, right: w.min(1 << 30) as i32 }.size()?;
    Ok(Head { large, channels, size: (w, h), deep: depth == 16, mode })
}

/// A row that is packed in runs.
fn unpack(mut from: &[u8], to: &mut [u8]) {
    let mut at = 0;
    while let [n, rest @ ..] = from {
        let n = *n as i8;
        if n >= 0 {
            let count = (n as usize + 1).min(rest.len()).min(to.len() - at);
            to[at..at + count].copy_from_slice(&rest[..count]);
            at += count;
            from = &rest[(n as usize + 1).min(rest.len())..];
        } else if n == -128 {
            from = rest;
        } else {
            let [v, rest @ ..] = rest else { return };
            let count = (1 - n as isize) as usize;
            let end = (at + count).min(to.len());
            to[at..end].fill(*v);
            at = end;
            from = rest;
        }
        if at == to.len() {
            return;
        }
    }
}

/// The values of planes of this size that are packed together, one byte each.
fn planes(b: &mut Bytes, (w, h): (u32, u32), count: usize, head: &Head) -> Result<Vec<Vec<u8>>, String> {
    let way = b.u16()?;
    let wide = w as usize * if head.deep { 2 } else { 1 };
    let rows = h as usize * count;
    let whole = wide * rows;
    let mut all = vec![0; whole];
    match way {
        0 => all.copy_from_slice(b.take(whole as u64)?),
        1 => {
            let lengths: Vec<u64> = (0..rows)
                .map(|_| if head.large { b.u32().map(u64::from) } else { b.u16().map(u64::from) })
                .collect::<Result<_, _>>()?;
            if wide > 0 {
                for (row, long) in all.chunks_exact_mut(wide).zip(lengths) {
                    unpack(b.take(long)?, row);
                }
            }
        }
        2 | 3 => {
            ZlibDecoder::new(b.0).read_exact(&mut all).map_err(|_| DAMAGED)?;
            if way == 3 && wide > 0 {
                // Each value is how much it differs from the one before.
                for row in all.chunks_exact_mut(wide) {
                    if head.deep {
                        let mut last = 0u16;
                        for v in row.as_chunks_mut::<2>().0 {
                            last = last.wrapping_add(u16::from_be_bytes(*v));
                            *v = last.to_be_bytes();
                        }
                    } else {
                        let mut last = 0u8;
                        for v in row {
                            last = last.wrapping_add(*v);
                            *v = last;
                        }
                    }
                }
            }
        }
        _ => return Err(DAMAGED.into()),
    }
    if head.deep {
        all = all.as_chunks::<2>().0.iter().map(|v| v[0]).collect();
    }
    let one = (w as usize * h as usize).max(1);
    let mut out: Vec<Vec<u8>> = all.chunks(one).map(<[u8]>::to_vec).collect();
    out.resize(count, Vec::new());
    Ok(out)
}

fn record(b: &mut Bytes, head: &Head) -> Result<Record, String> {
    let place = Box_::read(b)?;
    let channels = (0..b.u16()?).map(|_| Ok((b.i16()?, b.long(head.large)?))).collect::<Result<Vec<_>, String>>()?;
    b.take(4)?;
    let blend = b.array()?;
    let opacity = b.u8()? as f32 / 255.0;
    let clipped = b.u8()? != 0;
    let visible = b.u8()? & 2 == 0;
    b.u8()?;
    let long = b.u32()?;
    let mut more = b.part(long.into())?;

    let long = more.u32()?;
    let mut m = more.part(long.into())?;
    let mask = if long >= 18 {
        let place = Box_::read(&mut m)?;
        let (outside, flags) = (m.u8()?, m.u8()?);
        (flags & 2 == 0).then_some((place, outside))
    } else {
        None
    };
    let long = more.u32()?;
    more.take(long.into())?;
    let long = more.u8()? as u64;
    let name = String::from_utf8_lossy(more.take(long)?).into_owned();
    more.take((4 - (long + 1) % 4) % 4)?;

    let mut out = Record {
        place,
        channels,
        blend,
        opacity,
        clipped,
        visible,
        mask,
        name,
        fold: Fold::No,
        text: false,
        styled: false,
        changes: false,
    };
    while more.0.len() >= 12 {
        // What follows only adds to the above, so a strange end is no reason to give up.
        let Ok((key, mut data)) = tagged(&mut more, head.large) else { break };
        match &key {
            b"luni" => {
                let count = data.u32()? as u64;
                let units: Vec<u16> =
                    data.take(count * 2)?.as_chunks::<2>().0.iter().map(|c| u16::from_be_bytes(*c)).collect();
                out.name = String::from_utf16_lossy(&units);
            }
            b"lsct" | b"lsdk" => {
                out.fold = match data.u32()? {
                    1 | 2 => Fold::Head,
                    3 => Fold::End,
                    _ => Fold::No,
                };
                if data.0.len() >= 8 {
                    data.take(4)?;
                    out.blend = data.array()?;
                }
            }
            b"iOpa" => out.opacity *= data.u8()? as f32 / 255.0,
            b"TySh" | b"tySh" => out.text = true,
            b"lfx2" | b"lrFX" | b"lmfx" => out.styled = true,
            b"levl" | b"curv" | b"hue2" | b"hue " | b"brit" | b"blnc" | b"blwh" | b"phfl" | b"mixr" | b"clrL"
            | b"nvrt" | b"post" | b"thrs" | b"grdm" | b"selc" | b"expA" | b"vibA" | b"CgEd" => out.changes = true,
            _ => {}
        }
    }
    out.name = out.name.trim_matches(['\0', ' ']).chars().take(80).collect();
    Ok(out)
}

/// The next block that is named by four letters.
fn tagged<'a>(b: &mut Bytes<'a>, large: bool) -> Result<([u8; 4], Bytes<'a>), String> {
    let sign: [u8; 4] = b.array()?;
    if sign != *b"8BIM" && sign != *b"8B64" {
        return Err(DAMAGED.into());
    }
    let key: [u8; 4] = b.array()?;
    let wide = [
        b"LMsk", b"Lr16", b"Lr32", b"Layr", b"Mt16", b"Mt32", b"Mtrn", b"Alph", b"FMsk", b"lnk2", b"FEid", b"FXid",
        b"PxSD",
    ];
    let long = b.long(large && wide.contains(&&key))?;
    let data = b.part(long)?;
    // Some programs fill up to an even length, some to a multiple of four, and some do not.
    let fill = b.0.iter().take(3).take_while(|v| **v == 0).count();
    b.take(fill as u64)?;
    Ok((key, data))
}

/// Puts the planes together. The first are the colours.
fn colours(planes: &[&[u8]], alpha: Option<&[u8]>, (w, h): (u32, u32), mode: Mode) -> Result<RgbaImage, String> {
    let count = w as usize * h as usize;
    let at = |k: usize, i: usize| planes.get(k).and_then(|p| p.get(i)).copied().unwrap_or(0);
    let mut out = Vec::with_capacity(count * 4);
    for i in 0..count {
        let rgb = match mode {
            Mode::Grey => [at(0, i); 3],
            Mode::Rgb => [at(0, i), at(1, i), at(2, i)],
            Mode::Cmyk => [0, 1, 2].map(|k| (at(k, i) as u32 * at(3, i) as u32 / 255) as u8),
        };
        out.extend(rgb);
        out.push(alpha.map_or(255, |a| a.get(i).copied().unwrap_or(0)));
    }
    RgbaImage::from_raw(w, h, out).ok_or_else(|| DAMAGED.into())
}

/// Keeps of a picture at `at` what this shape at `place` lets through. `outside` is for all around it.
fn through(picture: &mut RgbaImage, at: (i32, i32), (place, shape, outside): (Box_, &[u8], u8)) {
    let wide = (place.right - place.left).max(0) as i64;
    for (x, y, p) in picture.enumerate_pixels_mut() {
        let (x, y) = (x as i64 + at.0 as i64 - place.left as i64, y as i64 + at.1 as i64 - place.top as i64);
        let k = if x >= 0 && y >= 0 && x < wide && y < place.bottom as i64 - place.top as i64 {
            shape.get((y * wide + x) as usize).copied().unwrap_or(outside)
        } else {
            outside
        };
        p.0[3] = ((p.0[3] as u32 * k as u32 + 127) / 255) as u8;
    }
}

type Mask = (Box_, Vec<u8>, u8);

/// A folder that is open while its layers are gone through.
struct Open {
    visible: bool,
    opacity: f32,
    mask: Option<Mask>,
    number: usize,
}

fn layers(mut info: Bytes, head: &Head) -> Result<(Vec<Part>, Lost), String> {
    let count = info.i16()?.unsigned_abs() as usize;
    let records = (0..count).map(|_| record(&mut info, head)).collect::<Result<Vec<_>, _>>()?;
    let real = |r: &&Record| r.fold == Fold::No;
    if records.iter().filter(real).count() > MOST_LAYERS {
        return Err("the PSD file has too many layers".into());
    }
    let mut lost = Lost::default();
    let (mut all, mut made) = (0, Vec::new());
    let needed = match head.mode {
        Mode::Grey => 1,
        Mode::Rgb => 3,
        Mode::Cmyk => 4,
    };
    for r in &records {
        let size = r.place.size()?;
        all += size.0 as u64 * size.1 as u64;
        if all > MOST_ALL {
            return Err("the PSD file is too large".into());
        }
        let (mut color, mut alpha, mut mask) = (vec![Vec::new(); needed], None, None);
        for (kind, long) in &r.channels {
            let mut data = info.part(*long)?;
            if *long < 2 {
                continue;
            }
            match *kind {
                k @ 0.. if (k as usize) < needed => color[k as usize] = planes(&mut data, size, 1, head)?.remove(0),
                -1 => alpha = Some(planes(&mut data, size, 1, head)?.remove(0)),
                -2 => {
                    if let Some((place, outside)) = r.mask {
                        mask = Some((place, planes(&mut data, place.size()?, 1, head)?.remove(0), outside));
                    }
                }
                _ => {}
            }
        }
        let planes: Vec<&[u8]> = color.iter().map(Vec::as_slice).collect();
        let whole = size.0 > 0 && size.1 > 0 && !planes[0].is_empty() && r.fold == Fold::No;
        let picture = if whole { Some(colours(&planes, alpha.as_deref(), size, head.mode)?) } else { None };
        made.push((picture, mask));
    }

    // From the top, as folders begin there.
    let mut open: Vec<Open> = Vec::new();
    let mut folders = 0;
    let mut out: Vec<Part> = Vec::new();
    for i in (0..records.len()).rev() {
        let r = &records[i];
        match r.fold {
            Fold::Head => {
                folders += usize::from(open.is_empty());
                let (visible, opacity) = open.last().map_or((true, 1.0), |o| (o.visible, o.opacity));
                lost.styles += r.styled as usize;
                open.push(Open {
                    visible: visible && r.visible,
                    opacity: opacity * r.opacity,
                    mask: made[i].1.take(),
                    number: folders,
                });
                continue;
            }
            Fold::End => {
                open.pop();
                continue;
            }
            Fold::No => {}
        }
        let (picture, mask) = std::mem::take(&mut made[i]);
        let Some(mut picture) = picture else {
            lost.changes += r.changes as usize;
            continue;
        };
        let at = (r.place.left, r.place.top);
        for (place, shape, outside) in mask.iter().chain(open.iter().filter_map(|o| o.mask.as_ref())) {
            through(&mut picture, at, (*place, shape, *outside));
        }
        let folder = open.last();
        let mut visible = r.visible && folder.is_none_or(|f| f.visible);
        if r.clipped {
            // It is seen only where the one that carries it is.
            let below = (0..i).rev().take_while(|k| records[*k].fold == Fold::No).find(|k| !records[*k].clipped);
            if let Some(k) = below {
                visible &= records[k].visible;
                if let Some(base) = &made[k].0 {
                    let mut shape: Vec<u8> = base.pixels().map(|p| p.0[3]).collect();
                    if let Some((place, mask, outside)) = &made[k].1 {
                        let b = records[k].place;
                        let (w, h) = (base.width(), base.height());
                        let mut alone = colours(&[], Some(&shape), (w, h), Mode::Grey)?;
                        through(&mut alone, (b.left, b.top), (*place, mask, *outside));
                        shape = alone.pixels().map(|p| p.0[3]).collect();
                    }
                    through(&mut picture, at, (records[k].place, &shape, 0));
                }
            }
        }
        lost.texts += r.text as usize;
        lost.styles += r.styled as usize;
        let mix = blend(r.blend);
        lost.blends += mix.is_none() as usize;
        out.push(Part {
            name: r.name.clone(),
            at,
            picture,
            opacity: (r.opacity * folder.map_or(1.0, |f| f.opacity)).clamp(0.0, 1.0),
            blend: mix.unwrap_or_default(),
            visible,
            folder: folder.map_or(0, |f| f.number),
        });
    }
    out.reverse();
    Ok((out, lost))
}

/// Opens the file: its layers, or the finished picture when `whole` is set or there are none.
pub fn read(path: &Path, whole: bool) -> Result<Layered, String> {
    let long = std::fs::metadata(path).map_err(|_| format!("file not found: {}", path.display()))?.len();
    if long > MOST_BYTES {
        return Err("the PSD file is too large".into());
    }
    let data = std::fs::read(path).map_err(|e| e.to_string())?;
    from(&data, whole)
}

fn all_layers(section: &mut Bytes, head: &Head) -> Result<(Vec<Part>, Lost), String> {
    let long = section.long(head.large)?;
    let mut info = section.part(long)?;
    if long == 0 && section.0.len() >= 4 {
        // Files of 16 bits have the layers further on.
        let long = section.u32()?;
        section.take(long.into())?;
        while section.0.len() >= 12 {
            let (key, data) = tagged(section, head.large)?;
            if matches!(&key, b"Lr16" | b"Layr") {
                info = data;
                break;
            }
        }
    }
    if info.0.len() < 2 {
        return Ok(Default::default());
    }
    layers(info, head)
}

fn from(data: &[u8], whole: bool) -> Result<Layered, String> {
    let mut b = Bytes(data);
    let head = head(&mut b)?;
    for _ in 0..2 {
        // Tables of colours, then settings.
        let long = b.u32()?;
        b.take(long.into())?;
    }
    let long = b.long(head.large)?;
    let mut section = b.part(long)?;
    if !whole && long > 0 {
        if let Ok((parts, lost)) = all_layers(&mut section, &head) {
            if !parts.is_empty() {
                return Ok(Layered { size: head.size, parts, lost, flat: false });
            }
        }
    }
    let all = planes(&mut b, head.size, head.channels, &head)?;
    let colors = match head.mode {
        Mode::Grey => 1,
        Mode::Rgb => 3,
        Mode::Cmyk => 4,
    };
    if all.len() < colors {
        return Err(DAMAGED.into());
    }
    let seen: Vec<&[u8]> = all[..colors].iter().map(Vec::as_slice).collect();
    let picture = colours(&seen, None, head.size, head.mode)?;
    let part =
        Part { name: String::new(), at: (0, 0), picture, opacity: 1.0, blend: Blend::Normal, visible: true, folder: 0 };
    Ok(Layered { size: head.size, parts: vec![part], lost: Lost::default(), flat: true })
}
