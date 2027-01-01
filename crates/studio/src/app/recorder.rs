//! Records the microphone into a .wav file.
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Instant;

type File = Arc<Mutex<Option<(BufWriter<std::fs::File>, u32)>>>;

pub struct Recorder {
    pub path: PathBuf,
    /// Project time at which the recording began.
    pub at: f32,
    pub since: Instant,
    /// Loudest recent sample, 0 to 1.
    pub level: Arc<Mutex<f32>>,
    file: File,
    stream: cpal::Stream,
}

fn header(rate: u32, bytes: u32) -> Vec<u8> {
    let mut h = Vec::with_capacity(44);
    h.extend(b"RIFF");
    h.extend((36 + bytes).to_le_bytes());
    h.extend(b"WAVEfmt ");
    h.extend(16u32.to_le_bytes());
    // Uncompressed, one channel, 16 bits.
    h.extend(1u16.to_le_bytes());
    h.extend(1u16.to_le_bytes());
    h.extend(rate.to_le_bytes());
    h.extend((rate * 2).to_le_bytes());
    h.extend(2u16.to_le_bytes());
    h.extend(16u16.to_le_bytes());
    h.extend(b"data");
    h.extend(bytes.to_le_bytes());
    h
}

impl Recorder {
    pub fn start(folder: &Path, at: f32) -> Result<Self, String> {
        let text = |e: &dyn std::fmt::Display| format!("no microphone: {e}");
        let device = cpal::default_host().default_input_device().ok_or("no microphone")?;
        let config = device.default_input_config().map_err(|e| text(&e))?;
        let rate = config.sample_rate();
        std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
        let path = (1..).map(|n| folder.join(format!("recording-{n}.wav"))).find(|p| !p.exists()).ok_or("no name")?;
        let mut out = BufWriter::new(std::fs::File::create(&path).map_err(|e| e.to_string())?);
        out.write_all(&header(rate, 0)).map_err(|e| e.to_string())?;
        let file: File = Arc::new(Mutex::new(Some((out, 0))));
        let level = Arc::new(Mutex::new(0.0));
        let (format, config) = (config.sample_format(), config.config());
        let stream = match format {
            cpal::SampleFormat::F32 => input::<f32>(&device, config, file.clone(), level.clone()),
            cpal::SampleFormat::I16 => input::<i16>(&device, config, file.clone(), level.clone()),
            cpal::SampleFormat::I32 => input::<i32>(&device, config, file.clone(), level.clone()),
            cpal::SampleFormat::U16 => input::<u16>(&device, config, file.clone(), level.clone()),
            other => Err(format!("no microphone: unsupported format {other}")),
        };
        let stream = stream.and_then(|s| s.play().map(|_| s).map_err(|e| text(&e)));
        match stream {
            Ok(stream) => Ok(Self { path, at, since: Instant::now(), level, file, stream }),
            Err(e) => {
                let _ = std::fs::remove_file(&path);
                Err(e)
            }
        }
    }

    /// Finishes the file and returns its path.
    pub fn stop(self) -> Result<PathBuf, String> {
        let _ = self.stream.pause();
        let taken = self.file.lock().unwrap_or_else(|e| e.into_inner()).take();
        let (mut out, bytes) = taken.ok_or("the recording is closed")?;
        // The sizes in the header are only known now.
        let mut patch = |at: u64, value: u32| {
            out.seek(SeekFrom::Start(at)).and_then(|_| out.write_all(&value.to_le_bytes())).map_err(|e| e.to_string())
        };
        patch(4, 36 + bytes)?;
        patch(40, bytes)?;
        out.flush().map_err(|e| e.to_string())?;
        if bytes == 0 {
            let _ = std::fs::remove_file(&self.path);
            return Err("no microphone: nothing was heard".into());
        }
        Ok(self.path)
    }
}

fn input<T: cpal::SizedSample>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    file: File,
    level: Arc<Mutex<f32>>,
) -> Result<cpal::Stream, String>
where
    i16: cpal::FromSample<T>,
{
    use cpal::Sample;
    let channels = config.channels.max(1) as usize;
    device
        .build_input_stream(
            config,
            move |data: &[T], _: &cpal::InputCallbackInfo| {
                let mut file = file.lock().unwrap_or_else(|e| e.into_inner());
                let Some((out, bytes)) = file.as_mut() else { return };
                let mut peak = 0u16;
                for frame in data.chunks(channels) {
                    let sum: i32 = frame.iter().map(|s| i16::from_sample(*s) as i32).sum();
                    let sample = (sum / channels as i32) as i16;
                    peak = peak.max(sample.unsigned_abs());
                    if out.write_all(&sample.to_le_bytes()).is_ok() {
                        *bytes += 2;
                    }
                }
                *level.lock().unwrap_or_else(|e| e.into_inner()) = peak as f32 / 32768.0;
            },
            |e| eprintln!("microphone: {e}"),
            None,
        )
        .map_err(|e| format!("no microphone: {e}"))
}
