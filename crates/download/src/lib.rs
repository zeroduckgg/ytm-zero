use std::fs::{self, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
pub mod tags;
use ytm_core::{Error, MusicSource, Result, Track};

pub fn file(dir: &Path, id: &str) -> PathBuf {
    dir.join(format!("{id}.m4a"))
}
pub fn cover(dir: &Path, id: &str) -> PathBuf {
    dir.join(format!("{id}.jpg"))
}
pub fn remove(dir: &Path, id: &str) {
    // Berkas yang memang belum ada bukan masalah.
    for name in [format!("{id}.m4a"), format!("{id}.jpg"), format!("{id}.hi.part"), format!("{id}.lo.part")] {
        let _ = fs::remove_file(dir.join(name));
    }
}

fn err(e: impl std::fmt::Display) -> Error {
    Error::Source(format!("unduhan: {e}"))
}

/// `Ok(false)` berarti dijeda; berkas .part dipakai untuk melanjutkan.
pub async fn download(
    source: Arc<dyn MusicSource>,
    dir: &Path,
    track: Track,
    high: bool,
    stop: Arc<AtomicBool>,
    progress: impl Fn(i32) + Send + 'static,
) -> Result<bool> {
    fs::create_dir_all(dir).map_err(err)?;
    let info = source.stream(&track.id, high).await?;
    let (dir, id) = (dir.to_path_buf(), track.id.clone());
    let task = tokio::task::spawn_blocking(move || {
        let part = dir.join(format!("{id}.{}.part", if high { "hi" } else { "lo" }));
        let mut input = ytm_player::RangeReader::open(info)?;
        let mut out = OpenOptions::new().create(true).append(true).open(&part).map_err(err)?;
        let mut done = out.metadata().map_err(err)?.len();
        if done > input.len {
            out.set_len(0).map_err(err)?;
            done = 0;
        }
        input.seek(SeekFrom::Start(done)).map_err(err)?;
        let mut buf = vec![0; 64 * 1024];
        let mut last = -1;
        while done < input.len {
            if stop.load(Ordering::SeqCst) {
                return Ok(false);
            }
            let n = input.read(&mut buf).map_err(err)?;
            if n == 0 {
                return Err(err("stream terputus"));
            }
            out.write_all(&buf[..n]).map_err(err)?;
            done += n as u64;
            let percent = (done * 100 / input.len) as i32;
            if percent / 5 != last / 5 {
                last = percent;
                progress(percent);
            }
        }
        drop(out);
        // Cover dan tag bersifat opsional: kegagalan tidak membatalkan unduhan.
        let url = format!("https://i.ytimg.com/vi/{id}/mqdefault.jpg");
        let cover_bytes = ureq::get(url).call().and_then(|mut r| r.body_mut().read_to_vec()).ok();
        if let Some(bytes) = &cover_bytes {
            let _ = fs::write(cover(&dir, &id), bytes);
        }
        let tagged = dir.join(format!("{id}.tagged"));
        if tags::embed(&part, &tagged, &track, cover_bytes).is_ok() {
            fs::rename(&tagged, file(&dir, &id)).map_err(err)?;
            let _ = fs::remove_file(&part);
        } else {
            fs::rename(&part, file(&dir, &id)).map_err(err)?;
        }
        Ok(true)
    });
    task.await.map_err(err)?
}

