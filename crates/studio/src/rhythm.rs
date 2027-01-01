//! Ends clips on the beats of the music.
use std::collections::HashMap;
use std::path::Path;
use studio_core::*;

/// The music to follow: the longest sound that is heard.
pub fn music(p: &Project) -> Option<&Layer> {
    let sound = |l: &&Layer| matches!(l.content, Content::Audio { .. }) && !l.muted && l.freeze.is_none();
    p.layers.iter().filter(sound).max_by(|a, b| (a.end - a.start).total_cmp(&(b.end - b.start)))
}

/// Beats of a file as project times, for the part that the layer plays.
pub fn in_project(music: &Layer, beats: &[f32]) -> Vec<f32> {
    let mut times: Vec<f32> = beats
        .iter()
        .filter_map(|b| music.place(*b))
        .filter(|t| *t >= music.start - 1e-3 && *t <= music.end + 1e-3)
        .collect();
    times.sort_by(f32::total_cmp);
    times
}

/// Seconds a clip can last from its first picture, or None when it has no limit.
fn longest(l: &Layer, base: &Path) -> Option<f32> {
    let Content::Video { path, offset, .. } = &l.content else { return None };
    if l.freeze.is_some() {
        return None;
    }
    let now = l.end - l.start;
    let more = if l.reverse {
        l.lasts(0.0, *offset)
    } else {
        // A file that cannot be read keeps its length.
        let seconds = crate::facts::read(&base.join(path)).map_or(0.0, |f| f.seconds);
        l.lasts(*offset, seconds) - now
    };
    Some(now + more.max(0.0))
}

/// Puts the clips on the row of layer `id` one after another, each ending `every` beats after it began.
/// Returns the change and how many clips end on a beat.
pub fn cut(p: &Project, base: &Path, id: u64, beats: &[f32], every: usize) -> Result<(Command, usize), String> {
    let row = p.layer(id).ok_or_else(|| format!("no layer {id}"))?.row();
    let mut clips: Vec<&Layer> = p.layers.iter().filter(|l| l.row() == row).collect();
    if clips.iter().any(|l| l.locked) {
        return Err("a clip of this row is locked".into());
    }
    if clips.iter().any(|l| matches!(l.content, Content::Audio { .. })) {
        return Err("choose a row of videos or pictures, not of sound".into());
    }
    clips.sort_by(|a, b| a.start.total_cmp(&b.start));
    if beats.len() < 2 {
        return Err("no clear beat".into());
    }
    let limits: HashMap<u64, Option<f32>> = clips.iter().map(|l| (l.id, longest(l, base))).collect();
    let gap = (beats[beats.len() - 1] - beats[0]) / (beats.len() - 1) as f32;
    let every = every.max(1);
    let (mut at, mut met) = (clips[0].start, 0);
    let mut places = Vec::new();
    for l in clips {
        // Never longer than its file, and not across a part without music.
        let far = at + (every as f32 + 1.5) * gap;
        let limit = limits[&l.id].map_or(far, |m| far.min(at + m + 1e-3));
        let ends = beats.iter().filter(|b| **b > at + gap * 0.5).take(every).take_while(|b| **b <= limit);
        let end = ends.last().copied();
        met += usize::from(end.is_some());
        let end = end.unwrap_or(at + l.end - l.start);
        places.push(Place { id: l.id, start: at, end });
        at = end;
    }
    if met == 0 {
        return Err("no clip here can end on a beat".into());
    }
    Ok((Command::Arrange { places }, met))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clips_end_on_beats_and_never_outlast_their_file() {
        let mut p = Project { duration: 30.0, ..Project::default() };
        let mut add = |content, start, end, track| {
            let layer = LayerSpec { content, start: Some(start), end: Some(end), track, ..LayerSpec::default() };
            apply(&mut p, Command::AddLayer { layer }).unwrap().unwrap()
        };
        let image = || Content::Image { path: "a.png".into() };
        // The file of this one is missing, so it can only get shorter.
        let video = Content::Video { path: "none.mp4".into(), offset: 1.0, volume: 1.0 };
        let a = add(image(), 0.0, 4.0, None);
        let b = add(video, 4.0, 5.7, Some(a));
        let c = add(image(), 6.5, 7.0, Some(a));
        let song = Content::Audio { path: "s.mp3".into(), offset: 2.0, volume: 1.0 };
        let m = add(song, 0.0, 12.0, None);
        let file: Vec<f32> = (0..40).map(|i| 0.1 + i as f32 * 0.5).collect();
        assert_eq!(music(&p).unwrap().id, m);
        let beats = in_project(p.layer(m).unwrap(), &file);
        assert!((beats[0] - 0.1).abs() < 1e-3 && beats.len() == 24, "{beats:?}");
        let (change, met) = cut(&p, Path::new("."), a, &beats, 4).unwrap();
        assert_eq!(met, 3);
        apply(&mut p, change).unwrap();
        let span = |id| (p.layer(id).unwrap().start, p.layer(id).unwrap().end);
        let near = |x: (f32, f32), y: (f32, f32)| (x.0 - y.0).abs() < 1e-2 && (x.1 - y.1).abs() < 1e-2;
        assert!(near(span(a), (0.0, 2.1)), "{:?}", span(a));
        // Four beats are 2 s, and the file has 1.7.
        assert!(near(span(b), (2.1, 3.6)), "{:?}", span(b));
        assert!(near(span(c), (3.6, 5.6)), "{:?}", span(c));
        assert!((p.layer(b).unwrap().source_time(2.1).unwrap() - 1.0).abs() < 1e-3);
        assert!(cut(&p, Path::new("."), m, &beats, 4).is_err());
        assert!(cut(&p, Path::new("."), a, &[], 4).is_err());
        // Far from the music nothing changes.
        assert!(cut(&p, Path::new("."), a, &[20.0, 20.5, 21.0], 1).is_err());
    }
}
