//! Effects and the laying of layers on the graphics card. The processor's own way, in `effects.rs`, `space.rs`
//! and `lib.rs`, is what counts: this gives the same pictures, give or take a step of colour. Whenever the card
//! cannot be used, or fails, the answer is None and the processor does the work.
use crate::lut::Lut;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use studio_core::space::NEAREST;
use studio_core::{parse_color, Effect};
use tiny_skia::{BlendMode, IntSize, Pixmap};

/// Whether the card is to be used. Off until it was found to be faster, or was asked for.
static WANTED: AtomicBool = AtomicBool::new(false);

pub fn want(yes: bool) {
    WANTED.store(yes, Ordering::Relaxed);
}

/// The card, if it is wanted and works.
pub(crate) fn card() -> Option<&'static Gpu> {
    if !WANTED.load(Ordering::Relaxed) {
        return None;
    }
    found().filter(|g| !g.broken.load(Ordering::Relaxed))
}

fn found() -> Option<&'static Gpu> {
    static FOUND: OnceLock<Option<Gpu>> = OnceLock::new();
    FOUND.get_or_init(Gpu::find).as_ref()
}

/// The name of the card, or None if there is none that can be used.
pub fn name() -> Option<String> {
    found().map(|g| g.name.clone())
}

/// Takes the card away, as a driver that stops does. For tests.
#[doc(hidden)]
pub fn lose() {
    if let Some(g) = found() {
        g.device.destroy();
    }
}

/// What went wrong, if the card failed since the program began.
pub fn trouble() -> Option<String> {
    let g = found().filter(|g| g.broken.load(Ordering::Relaxed))?;
    Some(g.why.lock().map_or_else(|_| String::new(), |w| w.clone()))
}

pub(crate) struct Gpu {
    name: String,
    device: wgpu::Device,
    queue: wgpu::Queue,
    layout: wgpu::BindGroupLayout,
    rows: wgpu::ComputePipeline,
    pixels: wgpu::ComputePipeline,
    lay: wgpu::ComputePipeline,
    /// For steps without a table.
    nothing: wgpu::Buffer,
    /// Kept for the next picture.
    spare: Mutex<Vec<wgpu::Buffer>>,
    broken: Arc<AtomicBool>,
    why: Arc<Mutex<String>>,
    /// Bytes of the largest picture.
    most: u64,
    /// Pictures that it gave back.
    given: AtomicU64,
}

/// How many pictures the card has made since the program began.
pub fn given() -> u64 {
    found().map_or(0, |g| g.given.load(Ordering::Relaxed))
}

/// A picture on the card.
pub(crate) struct Sheet {
    data: wgpu::Buffer,
    size: (u32, u32),
}

/// One picture to lay on the canvas.
pub(crate) struct Laid<'a> {
    pub picture: &'a Rc<Pixmap>,
    pub opacity: f32,
    pub blend: BlendMode,
    /// From the canvas to the picture's own pixels.
    pub back: [[f32; 3]; 3],
    pub way: Way,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Way {
    /// Only moved.
    Moved = 0,
    /// Also turned or scaled.
    Turned = 1,
    /// Seen from a side.
    Slanted = 2,
}

/// The numbers of one step, as the shader has them.
#[derive(Clone, Copy, Default)]
struct Params {
    size: [u32; 4],
    op: [u32; 4],
    f: [[f32; 4]; 4],
}

impl Params {
    fn bytes(&self) -> Vec<u8> {
        let whole = self.size.iter().chain(&self.op).flat_map(|v| v.to_le_bytes());
        whole.chain(self.f.iter().flatten().flat_map(|v| v.to_le_bytes())).collect()
    }
}

/// Whether the card knows this effect.
pub(crate) fn knows(e: &Effect) -> bool {
    !matches!(e, Effect::Grain { .. })
}

impl Gpu {
    fn find() -> Option<Self> {
        let mut wish = wgpu::InstanceDescriptor::new_without_display_handle();
        wish.backends = wgpu::Backends::DX12 | wgpu::Backends::VULKAN | wgpu::Backends::METAL;
        // Windows has DX12 on every card, and its Vulkan drivers are less even.
        if cfg!(windows) {
            wish.backends = wgpu::Backends::DX12;
        }
        let instance = wgpu::Instance::new(wish);
        // A card that is only imitated by the processor is of no use, except to test.
        let any = std::env::var_os("MOTION_STUDIO_ANY_CARD").is_some();
        let kind = |a: &wgpu::Adapter| match a.get_info().device_type {
            wgpu::DeviceType::DiscreteGpu => 3,
            wgpu::DeviceType::IntegratedGpu => 2,
            wgpu::DeviceType::VirtualGpu => 1,
            _ => 0,
        };
        let all = pollster::block_on(instance.enumerate_adapters(wgpu::Backends::all()));
        let adapter = all.into_iter().filter(|a| any || kind(a) > 0).max_by_key(kind)?;
        let limits = adapter.limits();
        let most = limits.max_storage_buffer_binding_size.min(limits.max_buffer_size);
        let wish = wgpu::DeviceDescriptor { required_limits: limits, ..Default::default() };
        let (device, queue) = pollster::block_on(adapter.request_device(&wish)).ok()?;
        let broken = Arc::new(AtomicBool::new(false));
        let why = Arc::new(Mutex::new(String::new()));
        let (flag, text) = (broken.clone(), why.clone());
        // The first reason is the one that counts.
        let fail = Arc::new(move |e: String| {
            if !flag.swap(true, Ordering::Relaxed) {
                if let Ok(mut text) = text.lock() {
                    *text = e;
                }
            }
        });
        let on_loss = fail.clone();
        device.on_uncaptured_error(Arc::new(move |e: wgpu::Error| fail(e.to_string())));
        device.set_device_lost_callback(move |_, e| on_loss(format!("the card was lost: {e}")));

        let source = wgpu::ShaderSource::Wgsl(include_str!("gpu.wgsl").into());
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: None, source });
        let storage = |read_only| wgpu::BufferBindingType::Storage { read_only };
        let kinds = [wgpu::BufferBindingType::Uniform, storage(true), storage(false), storage(true)];
        let entries: Vec<_> = kinds
            .into_iter()
            .enumerate()
            .map(|(i, ty)| wgpu::BindGroupLayoutEntry {
                binding: i as u32,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer { ty, has_dynamic_offset: false, min_binding_size: None },
                count: None,
            })
            .collect();
        let layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: None, entries: &entries });
        let whole = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = |name| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: None,
                layout: Some(&whole),
                module: &module,
                entry_point: Some(name),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        let (rows, pixels, lay) = (pipeline("rows"), pipeline("pixels"), pipeline("lay"));
        let nothing = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: 16,
            usage: wgpu::BufferUsages::STORAGE,
            mapped_at_creation: false,
        });
        let name = adapter.get_info().name;
        let spare = Mutex::default();
        Some(Self {
            name,
            device,
            queue,
            layout,
            rows,
            pixels,
            lay,
            nothing,
            spare,
            broken,
            why,
            most,
            given: AtomicU64::new(0),
        })
    }

    fn sheet(&self, size: (u32, u32)) -> Option<Sheet> {
        let bytes = size.0 as u64 * size.1 as u64 * 4;
        if bytes == 0 || bytes > self.most {
            return None;
        }
        let mut spare = self.spare.lock().ok()?;
        let fits = |b: &wgpu::Buffer| b.size() >= bytes && b.size() <= bytes * 2;
        if let Some(i) = spare.iter().position(fits) {
            return Some(Sheet { data: spare.swap_remove(i), size });
        }
        drop(spare);
        let usage = wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST;
        let data = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: bytes,
            usage,
            mapped_at_creation: false,
        });
        Some(Sheet { data, size })
    }

    /// Gives a picture's place back once nothing uses it.
    fn done(&self, sheet: Sheet) {
        if let Ok(mut spare) = self.spare.lock() {
            spare.push(sheet.data);
            if spare.len() > 8 {
                spare.remove(0);
            }
        }
    }

    pub fn upload(&self, pix: &Pixmap) -> Option<Sheet> {
        let sheet = self.sheet((pix.width(), pix.height()))?;
        self.queue.write_buffer(&sheet.data, 0, pix.data());
        Some(sheet)
    }

    fn step(
        &self,
        work: &mut wgpu::CommandEncoder,
        pipeline: &wgpu::ComputePipeline,
        params: Params,
        (from, to): (&wgpu::Buffer, &Sheet),
        table: &[f32],
        groups: (u32, u32),
    ) {
        let made = |data: &[u8], usage| {
            let size = data.len() as u64;
            let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: None,
                size,
                usage,
                mapped_at_creation: true,
            });
            if let Ok(mut view) = buffer.get_mapped_range_mut(..) {
                view.copy_from_slice(data);
            }
            buffer.unmap();
            buffer
        };
        let params = made(&params.bytes(), wgpu::BufferUsages::UNIFORM);
        let table = (!table.is_empty()).then(|| {
            let bytes: Vec<u8> = table.iter().flat_map(|v| v.to_le_bytes()).collect();
            made(&bytes, wgpu::BufferUsages::STORAGE)
        });
        let all = [&params, from, &to.data, table.as_ref().unwrap_or(&self.nothing)];
        let entries: Vec<_> = all
            .iter()
            .enumerate()
            .map(|(i, b)| wgpu::BindGroupEntry { binding: i as u32, resource: b.as_entire_binding() })
            .collect();
        let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.layout,
            entries: &entries,
        });
        let mut pass = work.begin_compute_pass(&wgpu::ComputePassDescriptor::default());
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.dispatch_workgroups(groups.0, groups.1, 1);
    }

    /// One step over every pixel of `to`.
    fn each(
        &self,
        work: &mut wgpu::CommandEncoder,
        from: &Sheet,
        to: &Sheet,
        op: [u32; 2],
        f: [[f32; 4]; 3],
        table: &[f32],
    ) {
        let size = [from.size.0, from.size.1, to.size.0, to.size.1];
        let params = Params { size, op: [op[0], op[1], 0, 0], f: [f[0], f[1], f[2], [0.0; 4]] };
        let groups = (to.size.0.div_ceil(8), to.size.1.div_ceil(8));
        self.step(work, &self.pixels, params, (&from.data, to), table, groups);
    }

    fn blur(&self, work: &mut wgpu::CommandEncoder, from: Sheet, radius: f32) -> Option<Sheet> {
        let r = (radius / 2.0).round() as u32;
        if r < 1 {
            return Some(from);
        }
        let pad = r * 3;
        let size = (from.size.0 + pad * 2, from.size.1 + pad * 2);
        let (a, b) = (self.sheet(size)?, self.sheet((size.1, size.0))?);
        self.each(work, &from, &a, [1, pad], [[0.0; 4]; 3], &[]);
        for _ in 0..3 {
            for (from, to) in [(&a, &b), (&b, &a)] {
                let size = [from.size.0, from.size.1, 0, 0];
                let params = Params { size, op: [0, r, 0, 0], ..Params::default() };
                self.step(work, &self.rows, params, (&from.data, to), &[], (from.size.1.div_ceil(16), 1));
            }
        }
        // Used again by later steps of the same work, which run in order.
        self.done(from);
        self.done(b);
        Some(a)
    }

    fn effect(
        &self,
        work: &mut wgpu::CommandEncoder,
        from: Sheet,
        e: &Effect,
        lut: Option<&Lut>,
        density: f32,
    ) -> Option<Sheet> {
        let one = |v: f32| [[v, 0.0, 0.0, 0.0], [0.0; 4], [0.0; 4]];
        let aimed = |v: f32, color: &str| {
            let c = parse_color(color).unwrap_or([0; 4]).map(|c| c as f32 / 255.0);
            [[v, 0.0, 0.0, 0.0], c, [0.0; 4]]
        };
        let none = Vec::new();
        let (op, f, table) = match e {
            Effect::Blur { radius } => {
                return self.blur(work, from, radius.clamp(0.0, crate::effects::MAX_BLUR) * density);
            }
            Effect::Glow { radius, amount } => {
                let bright = self.sheet(from.size)?;
                self.each(work, &from, &bright, [2, 0], one(0.0), &[]);
                let light = self.blur(work, bright, radius.clamp(0.0, crate::effects::MAX_BLUR) * density)?;
                let inset = (light.size.0 - from.size.0) / 2;
                self.each(work, &from, &light, [3, inset], one(amount.clamp(0.0, 2.0)), &[]);
                self.done(from);
                return Some(light);
            }
            Effect::Sharpen { amount } => ([4, 0], one(amount.clamp(0.0, 1.0)), none),
            Effect::RgbSplit { amount } => {
                let by = (amount.clamp(-200.0, 200.0) * density).round() as i32;
                ([5, by as u32], one(0.0), none)
            }
            Effect::Pixelate { size } => ([6, (size * density).clamp(1.0, 500.0) as u32], one(0.0), none),
            Effect::Brightness { amount } => ([10, 0], one(*amount), none),
            Effect::Contrast { amount } => ([11, 0], one(*amount), none),
            Effect::Saturation { amount } => ([12, 0], one(*amount), none),
            Effect::Invert => ([13, 0], one(0.0), none),
            Effect::Tint { color, amount } => ([14, 0], aimed(*amount, color), none),
            Effect::ChromaKey { color, tolerance } => ([15, 0], aimed(*tolerance, color), none),
            Effect::Sepia { amount } => ([16, 0], one(*amount), none),
            Effect::Hue { degrees } => {
                let (sin, cos) = degrees.to_radians().sin_cos();
                ([17, 0], [[sin, cos, 0.0, 0.0], [0.0; 4], [0.0; 4]], none)
            }
            Effect::Temperature { amount } => ([18, 0], one(*amount), none),
            Effect::Vignette { amount } => ([19, 0], one(*amount), none),
            Effect::Levels { shadows, midtones, highlights } => {
                ([20, 0], [[*shadows, *midtones, *highlights, 0.0], [0.0; 4], [0.0; 4]], none)
            }
            Effect::Curves { all, red, green, blue } => {
                let tables = [red, green, blue].map(|own| crate::effects::table(all, own));
                ([21, 0], one(0.0), tables.concat())
            }
            Effect::Lut { amount, .. } => {
                let Some(lut) = lut else { return Some(from) };
                let four = |v: [f32; 3]| [v[0], v[1], v[2], 0.0];
                let wide = std::array::from_fn(|i| lut.high[i] - lut.low[i]);
                let f = [[*amount, 0.0, 0.0, 0.0], four(lut.low), four(wide)];
                ([22, lut.size as u32], f, lut.table.concat())
            }
            Effect::Grain { .. } => return None,
        };
        let to = self.sheet(from.size)?;
        self.each(work, &from, &to, op, f, &table);
        self.done(from);
        Some(to)
    }

    fn begin(&self) -> wgpu::CommandEncoder {
        self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default())
    }

    /// Runs the work and brings a picture back.
    fn finish(&self, mut work: wgpu::CommandEncoder, sheet: &Sheet) -> Option<Pixmap> {
        let bytes = sheet.size.0 as u64 * sheet.size.1 as u64 * 4;
        let out = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: bytes,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        work.copy_buffer_to_buffer(&sheet.data, 0, &out, 0, bytes);
        let number = self.queue.submit([work.finish()]);
        let (send, mapped) = std::sync::mpsc::channel();
        out.map_async(wgpu::MapMode::Read, .., move |r| {
            let _ = send.send(r.is_ok());
        });
        // A card that hangs is left alone from then on.
        let wait = wgpu::PollType::Wait { submission_index: Some(number), timeout: Some(Duration::from_secs(10)) };
        let fine = self.device.poll(wait).is_ok() && mapped.recv_timeout(Duration::from_secs(1)) == Ok(true);
        if !fine || self.broken.load(Ordering::Relaxed) {
            self.broken.store(true, Ordering::Relaxed);
            return None;
        }
        self.given.fetch_add(1, Ordering::Relaxed);
        let data = out.get_mapped_range(..).ok()?.to_vec();
        Pixmap::from_vec(data, IntSize::from_wh(sheet.size.0, sheet.size.1)?)
    }

    /// The picture after these effects, all of which the card must know.
    pub fn effects(
        &self,
        pix: &Pixmap,
        effects: &[Effect],
        luts: &mut dyn Iterator<Item = Rc<Lut>>,
        density: f32,
    ) -> Option<Pixmap> {
        let mut work = self.begin();
        let mut sheet = self.upload(pix)?;
        for e in effects {
            let lut = if matches!(e, Effect::Lut { .. }) { luts.next() } else { None };
            sheet = self.effect(&mut work, sheet, e, lut.as_deref(), density)?;
        }
        let out = self.finish(work, &sheet);
        self.done(sheet);
        out
    }

    /// The canvas, filled with `ground`, with these pictures on it from the lowest to the highest.
    /// `kept` holds the pictures of the frame before, so that those that stay are not sent again.
    pub fn compose(
        &self,
        size: (u32, u32),
        ground: u32,
        all: &[Laid],
        kept: &mut Vec<(Rc<Pixmap>, Sheet)>,
    ) -> Option<Pixmap> {
        let mut now: Vec<(Rc<Pixmap>, Sheet)> = Vec::new();
        for l in all.iter().filter(|l| l.opacity > 0.0) {
            if now.iter().any(|(p, _)| Rc::ptr_eq(p, l.picture)) {
                continue;
            }
            let sheet = match kept.iter().position(|(p, _)| Rc::ptr_eq(p, l.picture)) {
                Some(i) => kept.swap_remove(i).1,
                None => self.upload(l.picture)?,
            };
            now.push((l.picture.clone(), sheet));
        }
        std::mem::swap(kept, &mut now);
        now.into_iter().for_each(|(_, s)| self.done(s));

        let canvas = self.sheet(size)?;
        let mut work = self.begin();
        let params = Params { size: [0, 0, size.0, size.1], op: [0, ground, 0, 0], ..Params::default() };
        let groups = (size.0.div_ceil(8), size.1.div_ceil(8));
        self.step(&mut work, &self.pixels, params, (&self.nothing, &canvas), &[], groups);
        for l in all {
            let Some((_, sheet)) = kept.iter().find(|(p, _)| Rc::ptr_eq(p, l.picture)) else { continue };
            let Some((corner, part)) = reach(l, sheet.size, size) else { continue };
            let blend = match l.blend {
                BlendMode::Multiply => 1,
                BlendMode::Screen => 2,
                BlendMode::Overlay => 3,
                BlendMode::Plus => 4,
                BlendMode::Darken => 5,
                BlendMode::Lighten => 6,
                BlendMode::ColorDodge => 7,
                BlendMode::ColorBurn => 8,
                BlendMode::HardLight => 9,
                BlendMode::SoftLight => 10,
                BlendMode::Difference => 11,
                BlendMode::Exclusion => 12,
                BlendMode::Hue => 13,
                BlendMode::Saturation => 14,
                BlendMode::Color => 15,
                BlendMode::Luminosity => 16,
                _ => 0,
            };
            let row = |r: usize| [l.back[r][0], l.back[r][1], l.back[r][2], 0.0];
            let params = Params {
                size: [sheet.size.0, sheet.size.1, size.0, size.1],
                op: [blend, l.way as u32, corner.0, corner.1],
                f: [row(0), row(1), row(2), [l.opacity.min(1.0), NEAREST as f32, 0.0, 0.0]],
            };
            let groups = (part.0.div_ceil(8), part.1.div_ceil(8));
            self.step(&mut work, &self.lay, params, (&sheet.data, &canvas), &[], groups);
        }
        let out = self.finish(work, &canvas);
        self.done(canvas);
        out
    }
}

/// The part of the canvas that a picture can touch: its first corner and its size.
fn reach(l: &Laid, own: (u32, u32), canvas: (u32, u32)) -> Option<((u32, u32), (u32, u32))> {
    if l.way == Way::Slanted {
        return Some(((0, 0), canvas));
    }
    let [[a, b, x], [c, d, y], _] = l.back;
    let whole = a * d - b * c;
    let ends = |f: &dyn Fn(f32, f32) -> f32, most: u32| {
        let (w, h) = (own.0 as f32, own.1 as f32);
        let all = [(0.0, 0.0), (w, 0.0), (0.0, h), (w, h)].map(|(u, v)| f(u - x, v - y) / whole);
        let low = all.iter().copied().fold(f32::MAX, f32::min).floor() - 1.0;
        let high = all.iter().copied().fold(f32::MIN, f32::max).ceil() + 1.0;
        (low.clamp(0.0, most as f32) as u32, high.clamp(0.0, most as f32) as u32)
    };
    let (left, right) = ends(&|u, v| d * u - b * v, canvas.0);
    let (top, bottom) = ends(&|u, v| a * v - c * u, canvas.1);
    (left < right && top < bottom).then(|| ((left, top), (right - left, bottom - top)))
}
