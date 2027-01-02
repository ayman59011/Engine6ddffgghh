//! Downloads of the models that are too large for the installer.
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::Path;
use std::time::Duration;

/// Fetches a file, going on from where an earlier try stopped. `tell` gets the part done, 0 to 1, and stops
/// the download by returning false. The file is used only if it has this many bytes and this sum.
pub fn fetch(
    url: &str,
    path: &Path,
    (bytes, sha256): (u64, &str),
    tell: &mut dyn FnMut(f32) -> bool,
) -> Result<(), String> {
    let offline = |e: reqwest::Error| format!("download failed: {e}");
    let part = path.with_extension("part");
    std::fs::create_dir_all(path.parent().ok_or("no folder")?).map_err(|e| e.to_string())?;
    let mut file = std::fs::OpenOptions::new().create(true).append(true).open(&part).map_err(|e| e.to_string())?;
    let mut have = file.metadata().map_err(|e| e.to_string())?.len();
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?;
    if have < bytes {
        runtime.block_on(async {
            let client = reqwest::Client::builder()
                .connect_timeout(Duration::from_secs(20))
                .read_timeout(Duration::from_secs(60))
                .build()
                .map_err(offline)?;
            let request = client.get(url).header("Range", format!("bytes={have}-"));
            let mut reply = request.send().await.and_then(|r| r.error_for_status()).map_err(offline)?;
            if reply.status() != reqwest::StatusCode::PARTIAL_CONTENT && have > 0 {
                file.set_len(0).map_err(|e| e.to_string())?;
                have = 0;
            }
            while let Some(piece) = reply.chunk().await.map_err(offline)? {
                file.write_all(&piece).map_err(|e| e.to_string())?;
                have += piece.len() as u64;
                if have > bytes || !tell(have as f32 / bytes as f32) {
                    break;
                }
            }
            Ok::<(), String>(())
        })?;
    }
    drop(file);
    if have < bytes {
        return Err("cancelled".into());
    }
    // Checked as a whole, so that a damaged or exchanged file is never used.
    let mut sum = Sha256::new();
    let mut file = std::fs::File::open(&part).map_err(|e| e.to_string())?;
    let mut piece = vec![0; 1 << 20];
    loop {
        match file.read(&mut piece).map_err(|e| e.to_string())? {
            0 => break,
            n => sum.update(&piece[..n]),
        }
    }
    drop(file);
    let sum: String = sum.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if sum != sha256 {
        let _ = std::fs::remove_file(&part);
        return Err("the download arrived damaged".into());
    }
    std::fs::rename(&part, path).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_download_goes_on_where_it_stopped_and_is_checked() {
        let data: Vec<u8> = (0..3_000_000u32).map(|i| (i * 7 % 251) as u8).collect();
        let sum: String = Sha256::digest(&data).iter().map(|b| format!("{b:02x}")).collect();
        let model = (data.len() as u64, sum.as_str());
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let url = format!("http://{}/model", server.server_addr().to_ip().unwrap());
        let sent = data.clone();
        std::thread::spawn(move || {
            for request in server.incoming_requests() {
                let range = request.headers().iter().find(|h| h.field.equiv("Range")).unwrap().value.to_string();
                let from: usize = range.trim_start_matches("bytes=").trim_end_matches('-').parse().unwrap();
                let status = if from > 0 { 206 } else { 200 };
                let _ = request.respond(tiny_http::Response::from_data(&sent[from..]).with_status_code(status));
            }
        });
        let dir = std::env::temp_dir().join(format!("studio-model-{}", std::process::id()));
        let path = dir.join("model.bin");
        assert_eq!(fetch(&url, &path, model, &mut |_| false).unwrap_err(), "cancelled");
        let have = std::fs::metadata(path.with_extension("part")).unwrap().len();
        assert!(have > 0 && have < model.0 && !path.exists());
        let mut first = None;
        fetch(&url, &path, model, &mut |p| {
            first.get_or_insert(p);
            true
        })
        .unwrap();
        assert!(first.unwrap() > have as f32 / model.0 as f32, "it started again");
        assert_eq!(std::fs::read(&path).unwrap(), data);

        let path = dir.join("other.bin");
        assert!(fetch(&url, &path, (model.0, "0"), &mut |_| true).unwrap_err().contains("damaged"));
        assert!(!path.exists() && !path.with_extension("part").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
