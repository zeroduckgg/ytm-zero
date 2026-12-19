//! Pembaruan aplikasi dari GitHub Releases.
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::Path;
use ytm_core::{Error, Result};

pub const REPO: &str = "zeroduckgg/ytm-zero";

#[derive(Debug, Clone)]
pub struct Release {
    pub version: String,
    pub url: String,
    pub sha256: Option<String>,
}

fn err(e: impl std::fmt::Display) -> Error {
    Error::Source(format!("pembaruan: {e}"))
}

/// Mencari rilis terbaru yang lebih baru dari `current`. `suffix`: ".exe" atau ".apk".
pub fn check(current: &str, suffix: &str) -> Result<Option<Release>> {
    let url = format!("https://api.github.com/repos/{REPO}/releases/latest");
    let request = ureq::get(&url).header("User-Agent", "ytm-zero").header("Accept", "application/vnd.github+json");
    let body = match request.call() {
        Ok(mut r) => r.body_mut().read_to_string().map_err(err)?,
        Err(ureq::Error::StatusCode(404)) => return Ok(None), // belum ada rilis
        Err(e) => return Err(err(e)),
    };
    let json: serde_json::Value = serde_json::from_str(&body).map_err(err)?;
    let version = json["tag_name"].as_str().unwrap_or_default().trim_start_matches('v').to_string();
    if !newer(&version, current) {
        return Ok(None);
    }
    let asset = json["assets"]
        .as_array()
        .and_then(|a| a.iter().find(|x| x["name"].as_str().is_some_and(|n| n.ends_with(suffix))))
        .ok_or_else(|| err(format!("rilis {version} tidak punya berkas {suffix}")))?;
    Ok(Some(Release {
        version,
        url: asset["browser_download_url"].as_str().unwrap_or_default().to_string(),
        sha256: asset["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).map(str::to_string),
    }))
}

fn parts(v: &str) -> Vec<u64> {
    v.split('.').map(|p| p.chars().take_while(char::is_ascii_digit).collect::<String>().parse().unwrap_or(0)).collect()
}

fn newer(candidate: &str, current: &str) -> bool {
    let (a, b) = (parts(candidate), parts(current));
    let n = a.len().max(b.len());
    (0..n).map(|i| (a.get(i).copied().unwrap_or(0), b.get(i).copied().unwrap_or(0))).find(|(x, y)| x != y).is_some_and(|(x, y)| x > y)
}

/// Mengunduh berkas rilis dan memeriksa SHA-256 bila GitHub menyediakannya.
pub fn download(release: &Release, dest: &Path) -> Result<()> {
    let mut response = ureq::get(&release.url).header("User-Agent", "ytm-zero").call().map_err(err)?;
    let mut reader = response.body_mut().as_reader();
    let mut file = std::fs::File::create(dest).map_err(err)?;
    let (mut hasher, mut buf) = (Sha256::new(), vec![0u8; 64 * 1024]);
    loop {
        let n = reader.read(&mut buf).map_err(err)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        file.write_all(&buf[..n]).map_err(err)?;
    }
    drop(file);
    let got: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
    match &release.sha256 {
        Some(want) if !want.eq_ignore_ascii_case(&got) => {
            let _ = std::fs::remove_file(dest);
            Err(err("checksum tidak cocok; unduhan dibatalkan"))
        }
        _ => Ok(()),
    }
}

/// Windows: exe yang sedang jalan tidak bisa ditimpa, tetapi bisa diganti namanya.
pub fn apply_windows(release: &Release) -> Result<()> {
    let exe = std::env::current_exe().map_err(err)?;
    let (new, old) = (exe.with_extension("new"), exe.with_extension("old"));
    download(release, &new)?;
    let _ = std::fs::remove_file(&old);
    std::fs::rename(&exe, &old).map_err(err)?;
    if let Err(e) = std::fs::rename(&new, &exe) {
        // Kembalikan versi lama supaya aplikasi tidak hilang.
        let _ = std::fs::rename(&old, &exe);
        return Err(err(e));
    }
    Ok(())
}

/// Dipanggil saat aplikasi mulai: menghapus sisa versi lama.
pub fn cleanup() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::fs::remove_file(exe.with_extension("old"));
    }
}

#[cfg(test)]
mod tests {
    use super::newer;
    #[test]
    fn compares_versions() {
        assert!(newer("0.2.1", "0.2.0"));
        assert!(newer("1.0", "0.9.9"));
        assert!(!newer("0.2.0", "0.2.0"));
        assert!(!newer("0.1.9", "0.2.0"));
    }
}
