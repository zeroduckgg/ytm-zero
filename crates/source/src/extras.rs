//! SponsorBlock (bagian bukan musik) dan pembacaan tautan YouTube.
use sha2::{Digest, Sha256};
use ytm_core::{Error, Result};

fn err(e: impl std::fmt::Display) -> Error {
    Error::Source(e.to_string())
}

/// Bagian yang dilewati: non-musik, sponsor, promosi diri, dan ajakan interaksi.
/// Memakai API berbasis awalan hash, jadi ID video tidak dikirim utuh.
pub fn skip_segments(id: &str) -> Result<Vec<(u32, u32)>> {
    let hash: String = Sha256::digest(id.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
    let url = format!(
        "https://sponsor.ajay.app/api/skipSegments/{}?categories=%5B%22music_offtopic%22%2C%22sponsor%22%2C%22selfpromo%22%2C%22interaction%22%5D&actionTypes=%5B%22skip%22%5D",
        &hash[..4]
    );
    let body = match ureq::get(&url).header("User-Agent", "ytm-zero").call() {
        Ok(mut r) => r.body_mut().read_to_string().map_err(err)?,
        Err(ureq::Error::StatusCode(404)) => return Ok(Vec::new()), // tidak ada data
        Err(e) => return Err(err(e)),
    };
    let json: serde_json::Value = serde_json::from_str(&body).map_err(err)?;
    let mut out = Vec::new();
    for video in json.as_array().into_iter().flatten().filter(|v| v["videoID"] == id) {
        for seg in video["segments"].as_array().into_iter().flatten() {
            let (start, end) = (seg["segment"][0].as_f64(), seg["segment"][1].as_f64());
            if let (Some(s), Some(e)) = (start, end)
                && e - s >= 1.0
            {
                out.push((s as u32, e.ceil() as u32));
            }
        }
    }
    out.sort_unstable();
    Ok(out)
}

/// (id video, id playlist) dari tautan youtube.com, music.youtube.com, atau youtu.be.
pub fn parse_link(url: &str) -> (Option<String>, Option<String>) {
    let param = |name: &str| {
        let key = format!("{name}=");
        url.split(['?', '&']).find_map(|p| p.strip_prefix(&key)).map(|v| v.split('#').next().unwrap_or(v).to_string())
    };
    let path_id = |marker: &str| {
        url.split_once(marker).map(|(_, rest)| rest.split(['?', '&', '/', '#']).next().unwrap_or_default().to_string())
    };
    let video = param("v").or_else(|| path_id("youtu.be/")).or_else(|| path_id("/shorts/"));
    (video.filter(|v| !v.is_empty()), param("list").filter(|v| !v.is_empty()))
}

#[cfg(test)]
mod tests {
    use super::parse_link;
    #[test]
    fn parses_links() {
        let id = |s: &str| (Some("abc123".to_string()), s.strip_prefix("list=").map(str::to_string));
        assert_eq!(parse_link("https://www.youtube.com/watch?v=abc123"), id(""));
        assert_eq!(parse_link("https://youtu.be/abc123?si=x"), id(""));
        assert_eq!(parse_link("https://music.youtube.com/watch?v=abc123&list=PL9"), id("list=PL9"));
        assert_eq!(parse_link("https://www.youtube.com/playlist?list=PL9"), (None, Some("PL9".into())));
    }
}
