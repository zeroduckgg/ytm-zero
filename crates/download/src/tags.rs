use lofty::config::WriteOptions;
use lofty::picture::{MimeType, Picture, PictureType};
use lofty::prelude::*;
use lofty::tag::{Tag, TagType};
use std::path::Path;
use ytm_core::Track;

/// Menanam judul, artis, dan cover ke berkas MP4/M4A.
/// Hanya mengubah salinan; berkas asli tidak disentuh bila gagal.
pub fn embed(src: &Path, dest: &Path, track: &Track, cover: Option<Vec<u8>>) -> Result<(), String> {
    if !is_mp4(src) {
        return Err("bukan berkas MP4".into());
    }
    std::fs::copy(src, dest).map_err(|e| e.to_string())?;
    let mut tag = Tag::new(TagType::Mp4Ilst);
    tag.set_title(track.title.clone());
    tag.set_artist(track.artist.clone());
    if let Some(bytes) = cover {
        tag.push_picture(Picture::unchecked(bytes).pic_type(PictureType::CoverFront).mime_type(MimeType::Jpeg).build());
    }
    let saved = tag.save_to_path(dest, WriteOptions::default()).map_err(|e| e.to_string());
    if saved.is_err() {
        // Salinan setengah jadi dibuang.
        let _ = std::fs::remove_file(dest);
    }
    saved
}

/// MP4 punya "ftyp" di byte 4..8; WebM (unduhan Android) tidak.
fn is_mp4(path: &Path) -> bool {
    use std::io::Read;
    let mut head = [0u8; 8];
    std::fs::File::open(path).and_then(|mut f| f.read_exact(&mut head)).is_ok() && &head[4..8] == b"ftyp"
}
