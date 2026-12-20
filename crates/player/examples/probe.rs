//! Uji stream nyata: cargo run -p ytm-player --example probe
use std::io::{Read, Seek, SeekFrom};
use ytm_core::MusicSource;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let source = ytm_source::RustyPipeSource::new(&std::env::temp_dir())?;
    let tracks = source.search_tracks("never gonna give you up").await?;
    let track = tracks.first().ok_or("pencarian kosong")?;
    println!("Ketemu: {} - {}", track.title, track.artist);
    let info = source.stream(&track.id, true).await?;
    tokio::task::spawn_blocking(move || -> Result<(), String> {
        let mut r = ytm_player::RangeReader::open(info).map_err(|e| e.to_string())?;
        // Cek juga bagian akhir: di sana pembatasan biasanya muncul.
        r.seek(SeekFrom::End(-1024)).map_err(|e| e.to_string())?;
        r.read_exact(&mut [0; 1024]).map_err(|e| e.to_string())?;
        println!("OK: stream {} byte bisa dibaca", r.len);
        Ok(())
    })
    .await??;
    Ok(())
}
