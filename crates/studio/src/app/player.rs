//! Sound while previewing. ffmpeg mixes it and cpal plays it; the playhead follows what was heard.
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::io::Read;
use std::path::Path;
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, TryRecvError};
use std::sync::Arc;
use studio_core::Project;

pub struct Player {
    from: f32,
    rate: u32,
    /// Stereo frames sent to the speakers.
    played: Arc<AtomicU64>,
    _stream: cpal::Stream,
    child: Child,
}

impl Drop for Player {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Player {
    /// None if nothing is heard from `from` onwards.
    pub fn start(project: &Project, base: &Path, from: f32) -> Result<Option<Self>, String> {
        let text = |e: &dyn std::fmt::Display| format!("no sound: {e}");
        let device = cpal::default_host().default_output_device().ok_or("no sound: no output device")?;
        let config = device.default_output_config().map_err(|e| text(&e))?;
        let rate = config.sample_rate();
        let Some(mut command) = studio_render::audio::playback(project, base, from, rate)? else { return Ok(None) };
        let mut child = command.stdout(Stdio::piped()).spawn().map_err(|e| text(&e))?;
        let mut out = child.stdout.take().ok_or("no sound: no mixer output")?;

        let (send, receive) = sync_channel::<Vec<i16>>(8);
        std::thread::spawn(move || loop {
            let mut bytes = vec![0; 4096];
            if out.read_exact(&mut bytes).is_err() {
                break;
            }
            let samples = bytes.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
            if send.send(samples).is_err() {
                break;
            }
        });

        let played = Arc::new(AtomicU64::new(0));
        let (format, config) = (config.sample_format(), config.config());
        let stream = match format {
            cpal::SampleFormat::F32 => output::<f32>(&device, config, receive, played.clone()),
            cpal::SampleFormat::I16 => output::<i16>(&device, config, receive, played.clone()),
            cpal::SampleFormat::I32 => output::<i32>(&device, config, receive, played.clone()),
            cpal::SampleFormat::U16 => output::<u16>(&device, config, receive, played.clone()),
            other => Err(format!("no sound: unsupported format {other}")),
        };
        let stream = stream.and_then(|s| s.play().map(|_| s).map_err(|e| text(&e)));
        match stream {
            Ok(stream) => Ok(Some(Self { from, rate, played, _stream: stream, child })),
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                Err(e)
            }
        }
    }

    /// Project time of the sound now playing.
    pub fn time(&self) -> f32 {
        self.from + self.played.load(Ordering::Relaxed) as f32 / self.rate as f32
    }
}

fn output<T: cpal::SizedSample + cpal::FromSample<i16>>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    receive: Receiver<Vec<i16>>,
    played: Arc<AtomicU64>,
) -> Result<cpal::Stream, String> {
    let channels = config.channels.max(1) as usize;
    let mut buffer = Vec::new();
    let mut at = 0;
    let mut started = false;
    device
        .build_output_stream(
            config,
            move |data: &mut [T], _: &cpal::OutputCallbackInfo| {
                for frame in data.chunks_mut(channels) {
                    let mut ended = false;
                    if at + 1 >= buffer.len() {
                        match receive.try_recv() {
                            Ok(next) => (buffer, at, started) = (next, 0, true),
                            Err(TryRecvError::Disconnected) => ended = true,
                            Err(TryRecvError::Empty) => {}
                        }
                    }
                    let ready = at + 1 < buffer.len();
                    let (left, right) = if ready { (buffer[at], buffer[at + 1]) } else { (0, 0) };
                    for (i, sample) in frame.iter_mut().enumerate() {
                        let value = match (channels, i) {
                            (1, _) => ((left as i32 + right as i32) / 2) as i16,
                            (_, 0) => left,
                            (_, 1) => right,
                            _ => 0,
                        };
                        *sample = T::from_sample(value);
                    }
                    at += if ready { 2 } else { 0 };
                    // The clock waits for the first sound, and runs on after the last.
                    if ready || (ended && started) {
                        played.fetch_add(1, Ordering::Relaxed);
                    }
                }
            },
            |e| eprintln!("sound: {e}"),
            None,
        )
        .map_err(|e| format!("no sound: {e}"))
}
