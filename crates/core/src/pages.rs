//! Several designs in one project. The open page lives in the project's own fields, so that everything
//! that works on a project works on the page that is open; the others wait in `Project::pages`.
use crate::*;
use serde::{Deserialize, Serialize};

pub const MAX_PAGES: usize = 100;

/// A page that is not open.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Page {
    pub id: u64,
    #[serde(default)]
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub duration: f32,
    pub background: String,
    pub layers: Vec<Layer>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera: Option<Camera>,
}

/// Canvas sizes that stand for a sheet of paper, with its sides in millimetres.
const PAPERS: [(u32, u32, f32, f32); 4] =
    [(1240, 1754, 210.0, 297.0), (1754, 2480, 297.0, 420.0), (874, 1240, 148.0, 210.0), (1004, 650, 85.0, 55.0)];

/// How many canvas pixels make an inch when the page is printed or kept as a PDF.
pub fn pixels_per_inch(width: u32, height: u32) -> f32 {
    let (short, long) = (width.min(height), width.max(height));
    let paper = PAPERS.iter().find(|p| (p.0.min(p.1), p.0.max(p.1)) == (short, long));
    // Others are about as large as a screen: 1920 pixels are 34 cm wide.
    paper.map_or(144.0, |p| long as f32 / p.2.max(p.3) * 25.4)
}

/// The canvas that stands for a page of a PDF with sides in points, 72 to an inch.
pub fn canvas_for((width, height): (f32, f32)) -> (u32, u32) {
    let near = |a: f32, b: f32| (a / 72.0 * 25.4 - b).abs() < 2.0;
    for (w, h, across, down) in PAPERS {
        if near(width, across) && near(height, down) {
            return (w, h);
        }
        if near(width, down) && near(height, across) {
            return (h, w);
        }
    }
    let k = 2f32.min(MAX_SIDE as f32 / width.max(height));
    let side = |v: f32| ((v * k).round() as u32).clamp(16, MAX_SIDE);
    (side(width), side(height))
}

impl Project {
    fn shut(&mut self) -> Page {
        Page {
            id: self.page,
            name: std::mem::take(&mut self.page_name),
            width: self.width,
            height: self.height,
            duration: self.duration,
            background: self.background.clone(),
            layers: std::mem::take(&mut self.layers),
            camera: self.camera.take(),
        }
    }

    fn show(&mut self, page: Page) {
        let Page { id, name, width, height, duration, background, layers, camera } = page;
        (self.page, self.page_name, self.width, self.height) = (id, name, width, height);
        (self.duration, self.background, self.layers, self.camera) = (duration, background, layers, camera);
    }

    /// All pages in their order.
    pub fn into_pages(mut self) -> Vec<Page> {
        let at = self.page_index();
        let open = self.shut();
        self.pages.insert(at, open);
        self.pages
    }

    /// Runs `f` on all pages in their order, and opens the page that it returns.
    fn arrange(&mut self, f: impl FnOnce(&mut Vec<Page>, usize) -> usize) {
        let at = self.page_index();
        let open = self.shut();
        self.pages.insert(at, open);
        let next = f(&mut self.pages, at).min(self.pages.len() - 1);
        let page = self.pages.remove(next);
        self.pages_before = next;
        self.show(page);
    }

    /// The place of the open page among all, from 0.
    pub fn page_index(&self) -> usize {
        self.pages_before.min(self.pages.len())
    }

    /// Ids of all pages in their order.
    pub fn page_ids(&self) -> Vec<u64> {
        let mut all: Vec<u64> = self.pages.iter().map(|p| p.id).collect();
        all.insert(self.page_index(), self.page);
        all
    }

    /// Returns false if there is no such page.
    pub fn open_page(&mut self, id: u64) -> bool {
        let Some(i) = self.page_ids().iter().position(|p| *p == id) else { return false };
        if id != self.page {
            self.arrange(|_, _| i);
        }
        true
    }

    /// The same project with another page open.
    pub fn with_page(&self, id: u64) -> Option<Self> {
        let mut copy = self.clone();
        copy.open_page(id).then_some(copy)
    }

    /// The page that a layer is on.
    pub fn page_of(&self, layer: u64) -> Option<u64> {
        let other = || self.pages.iter().find(|p| p.layers.iter().any(|l| l.id == layer)).map(|p| p.id);
        self.layer(layer).map(|_| self.page).or_else(other)
    }

    /// Layers of every page.
    pub fn all_layers(&self) -> impl Iterator<Item = &Layer> {
        self.layers.iter().chain(self.pages.iter().flat_map(|p| &p.layers))
    }

    /// The moment that shows a page best as a still picture: as much as possible is there and has finished
    /// appearing.
    pub fn best_moment(&self) -> f32 {
        let whole = |l: &Layer| {
            let seconds = |t: Option<Transition>| t.map_or(0.0, |t| t.seconds);
            let reveal = l.appears();
            let (enter, exit) = (seconds(l.transition_in).max(l.fade_in).max(reveal), seconds(l.transition_out));
            let (a, b) = (l.start + enter, (l.end - exit.max(l.fade_out)).min(self.duration));
            // One that is never still for long is best in its middle.
            if a < b {
                (a, b)
            } else {
                let middle = (l.start + l.end.min(self.duration)) / 2.0;
                (middle - 0.01, middle + 0.01)
            }
        };
        let seen = |l: &&Layer| l.visible && !matches!(l.content, Content::Audio { .. }) && l.start < self.duration;
        let spans: Vec<(f32, f32)> = self.layers.iter().filter(seen).map(whole).collect();
        let mut times: Vec<f32> = spans.iter().flat_map(|s| [s.0, s.1]).collect();
        times.sort_by(f32::total_cmp);
        let middles = times.windows(2).filter(|w| w[1] - w[0] > 1e-3).map(|w| (w[0] + w[1]) / 2.0);
        let count = |t: f32| spans.iter().filter(|s| s.0 < t && t < s.1).count();
        let mut best = (0, 0.0);
        for t in middles {
            if count(t) > best.0 {
                best = (count(t), t);
            }
        }
        best.1.clamp(0.0, self.duration)
    }
}

/// The same commands for the page that `layer` is on, whichever page is open meanwhile. For work that took a
/// while, during which the user went to another page.
pub fn on_page_of(p: &Project, layer: u64, commands: Vec<Command>) -> Vec<Command> {
    match p.page_of(layer).filter(|id| *id != p.page) {
        Some(id) => {
            let (there, back) = (Command::OpenPage { id }, Command::OpenPage { id: p.page });
            std::iter::once(there).chain(commands).chain([back]).collect()
        }
        None => commands,
    }
}

fn index(p: &Project, id: u64) -> Result<usize, String> {
    p.page_ids().iter().position(|i| *i == id).ok_or_else(|| format!("no page with id {id}"))
}

fn room(p: &Project) -> Result<(), String> {
    if p.pages.len() + 1 >= MAX_PAGES {
        return Err(format!("a project has at most {MAX_PAGES} pages"));
    }
    Ok(())
}

pub(crate) fn open(p: &mut Project, id: u64) -> Result<(), String> {
    index(p, id).map(|_| _ = p.open_page(id))
}

pub(crate) fn add(p: &mut Project, name: Option<String>) -> Result<u64, String> {
    room(p)?;
    let id = p.next_id;
    p.next_id += 1;
    let (width, height, duration, background) = (p.width, p.height, p.duration, p.background.clone());
    let name = name.unwrap_or_default();
    let page = Page { id, name, width, height, duration, background, layers: Vec::new(), camera: None };
    p.arrange(|all, open| {
        all.insert(open + 1, page);
        open + 1
    });
    Ok(id)
}

pub(crate) fn duplicate(p: &mut Project, id: u64) -> Result<u64, String> {
    room(p)?;
    let i = index(p, id)?;
    let first = p.next_id;
    p.arrange(|all, _| {
        let mut copy = all[i].clone();
        renumber(&mut copy, first);
        all.insert(i + 1, copy);
        i + 1
    });
    free_number(p, first);
    Ok(first)
}

/// Adds pages from another project after the open one, or in place of an empty project, and opens the first.
pub(crate) fn insert(p: &mut Project, mut pages: Vec<Page>) -> Result<u64, String> {
    let fresh = p.layers.is_empty() && p.pages.is_empty();
    if pages.is_empty() {
        return Err("there are no pages to add".into());
    }
    if p.pages.len() + 1 + pages.len() > MAX_PAGES + fresh as usize {
        return Err(format!("a project has at most {MAX_PAGES} pages"));
    }
    let side = |v: u32| (1..=MAX_SIDE).contains(&v);
    if !pages.iter().all(|q| side(q.width) && side(q.height) && (0.0..=MAX_SECONDS).contains(&q.duration)) {
        return Err("the size or length of a page is out of range".into());
    }
    let first = p.next_id;
    let mut next = first;
    for page in &mut pages {
        next = renumber(page, next);
    }
    p.arrange(|all, open| {
        let at = if fresh { 0 } else { open + 1 };
        if fresh {
            all.clear();
        }
        all.splice(at..at, pages);
        at
    });
    free_number(p, next);
    Ok(first)
}

/// Gives the page this number and everything on it numbers after it. Returns the next free one.
fn renumber(copy: &mut Page, first: u64) -> u64 {
    copy.id = first;
    // Every number that names a layer, a row or a group gets a new one, the same for the same.
    let mut new: Vec<(u64, u64)> = Vec::new();
    let mut renew = |old: &mut u64| {
        if *old != 0 {
            let next = first + 1 + new.len() as u64;
            let known = new.iter().find(|n| n.0 == *old).map(|n| n.1);
            if known.is_none() {
                new.push((*old, next));
            }
            *old = known.unwrap_or(next);
        }
    };
    for l in &mut copy.layers {
        [&mut l.id, &mut l.track, &mut l.group, &mut l.follows].into_iter().for_each(&mut renew);
        l.parent.iter_mut().for_each(|q| renew(&mut q.layer));
        l.react.iter_mut().for_each(|r| renew(&mut r.sound));
        if let Content::Wave(w) = &mut l.content {
            renew(&mut w.sound);
        }
    }
    first + 1 + new.len() as u64
}

fn free_number(p: &mut Project, first: u64) {
    let parent = |l: &Layer| l.parent.as_ref().map_or(0, |q| q.layer);
    let largest = p.layers.iter().flat_map(|l| [l.id, l.track, l.group, l.follows, parent(l)]).max();
    p.next_id = largest.unwrap_or(0).max(first) + 1;
}

pub(crate) fn remove(p: &mut Project, id: u64) -> Result<(), String> {
    let i = index(p, id)?;
    if p.pages.is_empty() {
        return Err("a project has at least one page".into());
    }
    p.arrange(|all, open| {
        all.remove(i);
        if open > i {
            open - 1
        } else {
            open
        }
    });
    Ok(())
}

pub(crate) fn rearrange(p: &mut Project, id: u64, to: usize) -> Result<(), String> {
    let (i, now) = (index(p, id)?, p.page);
    p.arrange(|all, _| {
        let page = all.remove(i);
        all.insert(to.min(all.len()), page);
        all.iter().position(|q| q.id == now).unwrap_or(0)
    });
    Ok(())
}

pub(crate) fn rename(p: &mut Project, id: u64, name: String) -> Result<(), String> {
    index(p, id)?;
    if name.len() > 200 {
        return Err("the page's name is too long".into());
    }
    match p.pages.iter_mut().find(|q| q.id == id) {
        Some(page) => page.name = name,
        None => p.page_name = name,
    }
    Ok(())
}
