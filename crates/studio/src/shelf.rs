//! Ready things to put in a project: stickers, sounds made by the app, and music to download.
use crate::{current, fetch::fetch, files};
use std::collections::HashMap;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use studio_core::{Command, Content, LayerSpec, Project};
use studio_render::compose::{self, Wish};

/// Pictures of Microsoft's Fluent Emoji, and `list.txt` with their groups and Arabic words.
static STICKERS: &[u8] = include_bytes!("../../../assets/stickers.zip");

pub struct Group {
    pub arabic: String,
    pub english: String,
    pub stickers: Vec<Sticker>,
}

pub struct Sticker {
    /// Its file name, in English words with '-' between.
    pub name: String,
    pub words: String,
}

struct Box {
    groups: Vec<Group>,
    pictures: HashMap<String, Vec<u8>>,
}

fn opened() -> &'static Box {
    static BOX: OnceLock<Box> = OnceLock::new();
    BOX.get_or_init(|| {
        let mut all = Box { groups: Vec::new(), pictures: HashMap::new() };
        let Ok(mut zip) = zip::ZipArchive::new(Cursor::new(STICKERS)) else { return all };
        for i in 0..zip.len() {
            let Ok(mut file) = zip.by_index(i) else { continue };
            let Ok(name) = file.name().map(|n| n.into_owned()) else { continue };
            let mut data = Vec::new();
            if file.read_to_end(&mut data).is_ok() {
                all.pictures.insert(name.trim_end_matches(".webp").into(), data);
            }
        }
        let list = all.pictures.remove("list.txt").unwrap_or_default();
        for line in String::from_utf8_lossy(&list).lines() {
            let Some((a, b)) = line.trim_start_matches("# ").split_once('|') else { continue };
            if line.starts_with('#') {
                all.groups.push(Group { arabic: a.into(), english: b.into(), stickers: Vec::new() });
            } else if let Some(g) = all.groups.last_mut() {
                g.stickers.push(Sticker { name: a.into(), words: b.into() });
            }
        }
        all
    })
}

pub fn stickers() -> &'static [Group] {
    &opened().groups
}

/// The WEBP file of a sticker.
pub fn picture(name: &str) -> Option<&'static [u8]> {
    opened().pictures.get(name).map(Vec::as_slice)
}

/// Letters that are written in several ways count as one.
fn plain(s: &str) -> String {
    let same = |c| match c {
        'أ' | 'إ' | 'آ' => 'ا',
        'ة' => 'ه',
        'ى' => 'ي',
        '-' => ' ',
        c => c,
    };
    s.to_lowercase().chars().map(same).collect()
}

/// Stickers with every one of these words in their Arabic or English names.
pub fn search(words: &str) -> Vec<&'static Sticker> {
    let words = plain(words);
    let fits = |s: &&Sticker| {
        let name = plain(&format!("{} {}", s.name, s.words));
        words.split_whitespace().all(|w| name.contains(w))
    };
    stickers().iter().flat_map(|g| &g.stickers).filter(fits).collect()
}

/// Width and height of a sticker's picture.
pub const SIDE: f32 = 512.0;

/// Puts a sticker's file beside the project. The command adds it over a third of the canvas's shorter side.
pub fn sticker(p: &Project, base: &Path, name: &str, (start, end): (f32, f32)) -> Result<Command, String> {
    let data = picture(name).ok_or_else(|| format!("no sticker {name}"))?;
    let path = base.join("stickers").join(format!("{name}.webp"));
    if !path.is_file() {
        std::fs::create_dir_all(base.join("stickers")).map_err(|e| e.to_string())?;
        std::fs::write(&path, data).map_err(|e| e.to_string())?;
    }
    let layer = LayerSpec {
        content: Content::Image { path: format!("stickers/{name}.webp") },
        name: Some(name.replace('-', " ")),
        start: Some(start),
        end: Some(end),
        scale: Some(p.width.min(p.height) as f32 / 3.0 / SIDE),
        ..LayerSpec::default()
    };
    Ok(Command::AddLayer { layer })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Feel {
    Calm,
    Happy,
    Beat,
    Cinema,
    Sad,
}

pub struct Song {
    /// Its number on the Free Music Archive.
    pub id: u32,
    pub title: &'static str,
    pub artist: &'static str,
    pub feel: Feel,
    pub seconds: u32,
    bytes: u64,
    sha256: &'static str,
    /// Makes all of them about equally loud.
    volume: f32,
}

const FROM: &str = "https://huggingface.co/datasets/Lucasgitguy-co/FMA-CC0-Text-to-Music/resolve/c0db247d55ca7fe6c07dfbd7890c95569210aefc/audio";

/// Listed as CC0, which asks for nothing. `assets/music.md` says where each is from.
pub const SONGS: [Song; 22] = [
    Song {
        id: 152296,
        title: "Sincere Love",
        artist: "Monplaisir",
        feel: Feel::Calm,
        seconds: 101,
        bytes: 4409290,
        sha256: "9b921121876c0d8786a3ca0b3a4b59b525687c9ee845d115de7e06bbc714bcc1",
        volume: 1.07,
    },
    Song {
        id: 152298,
        title: "First",
        artist: "Monplaisir",
        feel: Feel::Calm,
        seconds: 110,
        bytes: 4758286,
        sha256: "e9b74117128c6e4381e0299aedb686da82ef47328120401ca680ebca7d035f69",
        volume: 1.00,
    },
    Song {
        id: 140392,
        title: "Barque sur le lac",
        artist: "Komiku",
        feel: Feel::Calm,
        seconds: 206,
        bytes: 8397749,
        sha256: "b6e80f2dffba95a83ad25205d7600a029e747d18bad2d9e1d1557a6c45eeff85",
        volume: 0.91,
    },
    Song {
        id: 145621,
        title: "Chill Out Theme",
        artist: "Komiku",
        feel: Feel::Calm,
        seconds: 188,
        bytes: 7664273,
        sha256: "1ad35c314ff0034bb31332cba7e1926bb028610fa213d2af2e3ed333a07812b1",
        volume: 1.00,
    },
    Song {
        id: 145627,
        title: "Dreaming of you",
        artist: "Komiku",
        feel: Feel::Calm,
        seconds: 171,
        bytes: 7008077,
        sha256: "df92fa8d3699d11f353f0d519a568be2290412ccfdf409882fd7b1e6bbb61d24",
        volume: 0.71,
    },
    Song {
        id: 134445,
        title: "Above the Earth",
        artist: "TRG Banks",
        feel: Feel::Calm,
        seconds: 254,
        bytes: 10173114,
        sha256: "d4e4fc7af3256bfb7a800903d441c3f6a3c47af8bb83be18bce755da84a98983",
        volume: 0.56,
    },
    Song {
        id: 65651,
        title: "Goldberg Variations: Aria",
        artist: "Kimiko Ishizaka",
        feel: Feel::Calm,
        seconds: 170,
        bytes: 4445927,
        sha256: "126d0041a2ae74153174c314ee37c7fb9fded2fe2f5a4c30fd33371ca56bdbc6",
        volume: 2.00,
    },
    Song {
        id: 155168,
        title: "Mascot's theme",
        artist: "Komiku",
        feel: Feel::Happy,
        seconds: 117,
        bytes: 4870508,
        sha256: "611b2ca5655e16ffb3e6309cad5bc7b5ccee33030b15187ec79832b9a11f61e7",
        volume: 0.79,
    },
    Song {
        id: 140391,
        title: "Champ de tournesol",
        artist: "Komiku",
        feel: Feel::Happy,
        seconds: 118,
        bytes: 4878533,
        sha256: "1cd0a1029eadfa6d1bb0b200019e8c4ad761582b78176a2c7750afa5ed5c694e",
        volume: 0.83,
    },
    Song {
        id: 155165,
        title: "Store's theme",
        artist: "Komiku",
        feel: Feel::Happy,
        seconds: 141,
        bytes: 5848532,
        sha256: "17fd649804bddc8e83faf12e94c5b53d2023c015a9a3c3e8d8a126ca57e62c8f",
        volume: 0.92,
    },
    Song {
        id: 88930,
        title: "Skipping Through the Orchestra Pit",
        artist: "Peter Gresser",
        feel: Feel::Happy,
        seconds: 58,
        bytes: 1018523,
        sha256: "b852d90225d90776172f6260978c11fca90425186f66511f38517e6c3c9105ac",
        volume: 0.91,
    },
    Song {
        id: 88931,
        title: "Skipping in the No Standing Zone",
        artist: "Peter Gresser",
        feel: Feel::Happy,
        seconds: 64,
        bytes: 1120921,
        sha256: "d10612b48aead3c102c614ef67a7ffca3b54bc9b68a3f368d520675e71cbb3bd",
        volume: 1.00,
    },
    Song {
        id: 153143,
        title: "A good bass for gambling",
        artist: "Komiku",
        feel: Feel::Beat,
        seconds: 156,
        bytes: 6494133,
        sha256: "6a33e236329ece60e38f11347a678fbcb0b85c2ec6dac189a8a9784ace64bce6",
        volume: 0.90,
    },
    Song {
        id: 145632,
        title: "Fight, run, breath deeply",
        artist: "Komiku",
        feel: Feel::Beat,
        seconds: 188,
        bytes: 7669497,
        sha256: "83b1c47e084c14eecc95729d337df6a88553f4e417acbf72b9de369f69c6fffe",
        volume: 0.53,
    },
    Song {
        id: 113850,
        title: "127 bass with bug and perc",
        artist: "Bauchamp",
        feel: Feel::Beat,
        seconds: 79,
        bytes: 4933874,
        sha256: "d00442022247728e9515f33d6154f027f6cc1459f0d9487d6665584ff6343853",
        volume: 1.72,
    },
    Song {
        id: 155162,
        title: "Opening",
        artist: "Komiku",
        feel: Feel::Cinema,
        seconds: 121,
        bytes: 5054410,
        sha256: "0263321dd3535a5d1902603c2d265b32fa1a72ea947c85340032d284be33e436",
        volume: 0.70,
    },
    Song {
        id: 140403,
        title: "L'orage et l'aventure",
        artist: "Komiku",
        feel: Feel::Cinema,
        seconds: 189,
        bytes: 7739463,
        sha256: "f7bb8e50e49032b914597c423dd832dea8f213cb019f7033f039b7f85eaccd9d",
        volume: 0.75,
    },
    Song {
        id: 155163,
        title: "Every myths are true stories",
        artist: "Komiku",
        feel: Feel::Cinema,
        seconds: 214,
        bytes: 8742900,
        sha256: "aa8e1e6b190ab354f8228041142da7821d2507b2e6e37a0bf86ae9b8603c334e",
        volume: 1.30,
    },
    Song {
        id: 155175,
        title: "The Ultimate Threat",
        artist: "Komiku",
        feel: Feel::Cinema,
        seconds: 289,
        bytes: 11756386,
        sha256: "00483d30181aee9975357550ee1a6570ac38cbcd5ca3852134b8fdb50ebcfa73",
        volume: 1.00,
    },
    Song {
        id: 145623,
        title: "Time",
        artist: "Komiku",
        feel: Feel::Cinema,
        seconds: 183,
        bytes: 7465742,
        sha256: "637bf25f669b026f88ff0f3297cb4f8f11e05693694e7fa39474ed76cfec42a8",
        volume: 0.90,
    },
    Song {
        id: 145633,
        title: "Sad walk with sad melodica",
        artist: "Komiku",
        feel: Feel::Sad,
        seconds: 191,
        bytes: 7810558,
        sha256: "961aa3137cc2fa081f894679e2e9b568d5b526f4d5d1015eac146c7846f6bd78",
        volume: 0.72,
    },
    Song {
        id: 155167,
        title: "Lonely character's theme",
        artist: "Komiku",
        feel: Feel::Sad,
        seconds: 169,
        bytes: 6948810,
        sha256: "5b9daf4b9b067a66f669ce8abc4b91419e0c1016236832ea5e6fa8b35bebc45d",
        volume: 0.90,
    },
];

/// A sound that can be had.
#[derive(Clone, Copy, Debug)]
pub enum Sound {
    /// One of `compose::EFFECTS`.
    Effect(&'static str),
    Made(Wish),
    /// The number of one of `SONGS`.
    Song(u32),
}

impl Sound {
    /// The same for the same sound.
    pub fn key(&self) -> String {
        match self {
            Sound::Effect(name) => (*name).into(),
            Sound::Made(w) => format!("{} {} {:.0} {:.0}s", w.mood.name(), w.number, w.tempo, w.seconds),
            Sound::Song(id) => id.to_string(),
        }
    }
}

pub struct Ready {
    pub path: PathBuf,
    pub name: String,
    pub volume: f32,
}

fn song(id: u32) -> Option<&'static Song> {
    SONGS.iter().find(|s| s.id == id)
}

fn kept(id: u32) -> PathBuf {
    current::home().join("music").join(format!("{id}.mp3"))
}

/// Whether a song was downloaded before.
pub fn here(id: u32) -> bool {
    song(id).is_some_and(|s| std::fs::metadata(kept(id)).is_ok_and(|m| m.len() == s.bytes))
}

/// The file of a sound, made or downloaded if it is not there yet.
/// `tell` gets the part done, 0 to 1, and stops a download by returning false.
pub fn ready(sound: &Sound, tell: &mut dyn FnMut(f32) -> bool) -> Result<Ready, String> {
    let made = |name: String| (current::home().join("music").join(format!("{name}.wav")), name);
    match sound {
        Sound::Effect(effect) => {
            let (path, name) = made(sound.key());
            compose::effect(effect, &path)?;
            Ok(Ready { path, name, volume: 1.0 })
        }
        Sound::Made(wish) => {
            let (path, name) = made(sound.key());
            if !path.is_file() {
                // Under its own name only once it is whole.
                let part = path.with_extension("part");
                compose::music(wish, &part)?;
                std::fs::rename(&part, &path).map_err(|e| e.to_string())?;
            }
            Ok(Ready { path, name, volume: 1.0 })
        }
        Sound::Song(id) => {
            let s = song(*id).ok_or_else(|| format!("no song {id}"))?;
            if !here(*id) {
                fetch(&format!("{FROM}/{id}.mp3"), &kept(*id), (s.bytes, s.sha256), tell)?;
            }
            Ok(Ready { path: kept(*id), name: format!("{} - {}", s.title, s.artist), volume: s.volume })
        }
    }
}

impl Ready {
    /// Copies it beside the project, and adds it at `start` seconds.
    pub fn commands(&self, p: &Project, base: &Path, start: f32) -> Result<Vec<Command>, String> {
        let file: String = self.name.chars().map(|c| if r#"\/:*?"<>|"#.contains(c) { '_' } else { c }).collect();
        let kind = self.path.extension().unwrap_or_default().to_string_lossy();
        let path = format!("sounds/{file}.{kind}");
        if !base.join(&path).is_file() {
            std::fs::create_dir_all(base.join("sounds")).map_err(|e| e.to_string())?;
            std::fs::copy(&self.path, base.join(&path)).map_err(|e| e.to_string())?;
        }
        let content = Content::Audio { path: path.clone(), offset: 0.0, volume: self.volume };
        let layer = LayerSpec { content, name: Some(self.name.clone()), start: Some(start), ..LayerSpec::default() };
        let mut out = vec![Command::AddMedia { paths: vec![path] }];
        // Music does not make a project longer that already has something in it.
        let empty = !p.layers.iter().any(|l| l.end > start);
        let seconds = crate::facts::read(&self.path)?.seconds;
        let end = if empty { start + seconds } else { (start + seconds).min(p.duration.max(start + 0.1)) };
        let end = end.min(studio_core::MAX_SECONDS);
        if end > p.duration {
            out.push(files::duration(end));
        }
        out.push(Command::AddLayer { layer: LayerSpec { end: Some(end), ..layer } });
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_sticker_has_a_picture_and_is_found_by_its_words() {
        let all: Vec<&Sticker> = stickers().iter().flat_map(|g| &g.stickers).collect();
        assert!(all.len() > 150 && all.len() == opened().pictures.len());
        for s in &all {
            let size = image::load_from_memory(picture(&s.name).unwrap()).unwrap();
            assert_eq!((size.width(), size.height()), (SIDE as u32, SIDE as u32), "{}", s.name);
            assert!(!s.words.is_empty());
        }
        let first = |words| search(words).first().map(|s| s.name.as_str());
        assert_eq!(first("قلب احمر"), Some("red-heart"));
        assert_eq!(first("Red Heart"), Some("red-heart"));
        assert_eq!(first("لا يوجد"), None);
        assert_eq!(search("").len(), all.len());
    }

    #[test]
    fn songs_are_told_apart_and_named_with_their_source() {
        let sources = include_str!("../../../assets/music.md");
        for (i, s) in SONGS.iter().enumerate() {
            assert!(SONGS[..i].iter().all(|o| o.id != s.id && o.sha256 != s.sha256));
            assert!(s.sha256.len() == 64 && s.volume > 0.3 && s.volume <= 2.0, "{}", s.title);
            assert!(sources.contains(s.artist), "{}", s.artist);
        }
        assert_eq!(sources.matches("| http").count(), SONGS.len());
    }
}
