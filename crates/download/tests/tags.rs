use std::path::PathBuf;
use ytm_core::Track;

#[test]
fn embeds_title_artist_and_cover() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests");
    let out = std::env::temp_dir().join("ytm-tag-test.m4a");
    let track = Track { id: "x".into(), title: "Judul Uji".into(), artist: "Artis Uji".into(), duration_secs: None };
    let cover = std::fs::read(dir.join("cover.jpg")).ok();
    ytm_download::tags::embed(&dir.join("frag.m4a"), &out, &track, cover).expect("embed");
    let tagged = lofty::read_from_path(&out).expect("baca");
    let tag = tagged.primary_tag().expect("ada tag");
    use lofty::prelude::*;
    assert_eq!(tag.title().as_deref(), Some("Judul Uji"));
    assert_eq!(tag.artist().as_deref(), Some("Artis Uji"));
    assert_eq!(tag.picture_count(), 1);
}
