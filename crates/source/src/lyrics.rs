//! Lirik dari LRCLIB (https://lrclib.net).
use ytm_core::{Error, LyricLine, Result, Track};

pub fn fetch(track: &Track) -> Result<Vec<LyricLine>> {
    let artist = track.artist.split(", ").next().unwrap_or_default();
    let mut request = ureq::get("https://lrclib.net/api/get")
        .header("User-Agent", "ytm-zero/0.1")
        .query("artist_name", artist)
        .query("track_name", &track.title);
    if let Some(d) = track.duration_secs {
        request = request.query("duration", d.to_string());
    }
    let body = match request.call() {
        Ok(mut r) => r.body_mut().read_to_string(),
        Err(ureq::Error::StatusCode(404)) => return Ok(Vec::new()),
        Err(e) => Err(e),
    }
    .map_err(|e| Error::Source(format!("lirik: {e}")))?;
    let json: serde_json::Value = serde_json::from_str(&body).map_err(|e| Error::Source(e.to_string()))?;
    let synced: Vec<_> = json["syncedLyrics"].as_str().unwrap_or_default().lines().filter_map(parse).collect();
    if !synced.is_empty() {
        return Ok(synced);
    }
    let plain = json["plainLyrics"].as_str().unwrap_or_default();
    Ok(plain.lines().map(|l| LyricLine { time: None, text: l.into() }).collect())
}

/// Baris LRC: `[mm:ss.xx] teks`.
fn parse(line: &str) -> Option<LyricLine> {
    let (stamp, text) = line.strip_prefix('[')?.split_once(']')?;
    let (min, sec) = stamp.split_once(':')?;
    let time = min.parse::<u32>().ok()? * 60 + sec.split('.').next()?.parse::<u32>().ok()?;
    Some(LyricLine { time: Some(time), text: text.trim().into() })
}

#[cfg(test)]
mod tests {
    #[test]
    fn parses_lrc_and_skips_tags() {
        let line = super::parse("[01:05.30] contoh");
        assert_eq!(line.map(|l| (l.time, l.text)), Some((Some(65), "contoh".into())));
        assert_eq!(super::parse("[ar: Seseorang]"), None);
    }
}
