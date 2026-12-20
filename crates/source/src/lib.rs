use async_trait::async_trait;
use rustypipe::client::RustyPipe;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::process::Command;
mod extras;
mod lyrics;
use ytm_core::{ArtistPage, Collection, Kind, LyricLine, Error, MusicSource, Result, StreamInfo, Track};

fn err(e: impl std::fmt::Display) -> Error {
    Error::Source(e.to_string())
}

pub struct RustyPipeSource {
    client: RustyPipe,
}

impl RustyPipeSource {
    pub fn new(data_dir: &Path) -> Result<Self> {
        let client = RustyPipe::builder().storage_dir(data_dir).build().map_err(err)?;
        Ok(Self { client })
    }
}

#[async_trait]
impl MusicSource for RustyPipeSource {
    async fn search_collections(&self, kind: Kind, query: &str) -> Result<Vec<Collection>> {
        let q = self.client.query();
        let make = |kind, id: String, title: String, subtitle: String| Collection { kind, id, title, subtitle };
        let names = |a: Vec<rustypipe::model::ArtistId>| a.into_iter().map(|a| a.name).collect::<Vec<_>>().join(", ");
        Ok(match kind {
            Kind::Album => q.music_search_albums(query).await.map_err(err)?.items.items.into_iter()
                .map(|a| make(kind, a.id, a.name, format!("{} · {}", names(a.artists), a.year.map_or_else(String::new, |y| y.to_string()))))
                .collect(),
            Kind::Artist => q.music_search_artists(query).await.map_err(err)?.items.items.into_iter()
                .map(|a| make(kind, a.id, a.name, "Artis".into()))
                .collect(),
            Kind::Playlist => q.music_search_playlists(query, false).await.map_err(err)?.items.items.into_iter()
                .map(|p| make(kind, p.id, p.name, p.channel.map_or_else(String::new, |c| c.name)))
                .collect(),
            Kind::Song => Vec::new(),
        })
    }

    async fn collection_tracks(&self, c: &Collection) -> Result<Vec<Track>> {
        let q = self.client.query();
        let (items, fallback) = match c.kind {
            Kind::Album => {
                let album = q.music_album(&c.id).await.map_err(err)?;
                (album.tracks, album.artists.into_iter().map(|a| a.name).collect::<Vec<_>>().join(", "))
            }
            Kind::Artist => (q.music_artist(&c.id, false).await.map_err(err)?.tracks, c.title.clone()),
            Kind::Playlist => (q.music_playlist(&c.id).await.map_err(err)?.tracks.items, String::new()),
            Kind::Song => return Ok(Vec::new()),
        };
        Ok(items
            .into_iter()
            .map(|t| {
                let artist = t.artists.into_iter().map(|a| a.name).collect::<Vec<_>>().join(", ");
                Track {
                    id: t.id,
                    title: t.name,
                    artist: if artist.is_empty() { fallback.clone() } else { artist },
                    duration_secs: t.duration,
                }
            })
            .collect())
    }

    async fn skip_segments(&self, track_id: &str) -> Result<Vec<(u32, u32)>> {
        let id = track_id.to_string();
        tokio::task::spawn_blocking(move || extras::skip_segments(&id)).await.map_err(err)?
    }

    async fn resolve_link(&self, url: &str) -> Result<Vec<Track>> {
        let (video, list) = extras::parse_link(url);
        let q = self.client.query();
        if let Some(id) = video {
            let d = q.video_details(&id).await.map_err(err)?;
            return Ok(vec![Track { id: d.id, title: d.name, artist: d.channel.name, duration_secs: None }]);
        }
        let Some(list) = list else { return Err(err("tautan tidak dikenali")) };
        let mut pl = q.playlist(&list).await.map_err(err)?;
        // Halaman tambahan bersifat opsional.
        let _ = pl.videos.extend_limit(&q, 100).await;
        Ok(pl
            .videos
            .items
            .into_iter()
            .map(|v| Track { id: v.id, title: v.name, artist: v.channel.map_or_else(String::new, |c| c.name), duration_secs: None })
            .collect())
    }

    async fn radio(&self, track_id: &str) -> Result<Vec<Track>> {
        let radio = self.client.query().music_radio_track(track_id).await.map_err(err)?;
        Ok(radio
            .items
            .into_iter()
            .map(|t| Track {
                id: t.id,
                title: t.name,
                artist: t.artists.into_iter().map(|a| a.name).collect::<Vec<_>>().join(", "),
                duration_secs: t.duration,
            })
            .collect())
    }

    async fn artist(&self, id: &str) -> Result<ArtistPage> {
        let a = self.client.query().music_artist(id, false).await.map_err(err)?;
        let tracks = a
            .tracks
            .into_iter()
            .map(|t| {
                let artist = t.artists.into_iter().map(|x| x.name).collect::<Vec<_>>().join(", ");
                Track {
                    id: t.id,
                    title: t.name,
                    artist: if artist.is_empty() { a.name.clone() } else { artist },
                    duration_secs: t.duration,
                }
            })
            .collect();
        let albums = a
            .albums
            .into_iter()
            .map(|x| Collection {
                kind: Kind::Album,
                id: x.id,
                title: x.name,
                subtitle: x.year.map_or_else(String::new, |y| y.to_string()),
            })
            .collect();
        Ok(ArtistPage { name: a.name, tracks, albums })
    }

    async fn charts(&self, country: Option<&str>) -> Result<Vec<Track>> {
        use rustypipe::param::Country;
        let country = match country {
            Some("ID") => Some(Country::Id),
            Some("US") => Some(Country::Us),
            Some("JP") => Some(Country::Jp),
            Some("KR") => Some(Country::Kr),
            Some("GB") => Some(Country::Gb),
            Some("IN") => Some(Country::In),
            _ => None,
        };
        let charts = self.client.query().music_charts(country).await.map_err(err)?;
        Ok(charts
            .top_tracks
            .into_iter()
            .map(|t| Track {
                id: t.id,
                title: t.name,
                artist: t.artists.into_iter().map(|a| a.name).collect::<Vec<_>>().join(", "),
                duration_secs: t.duration,
            })
            .collect())
    }

    async fn new_albums(&self) -> Result<Vec<Collection>> {
        let albums = self.client.query().music_new_albums().await.map_err(err)?;
        Ok(albums
            .into_iter()
            .map(|a| Collection {
                kind: Kind::Album,
                id: a.id,
                title: a.name,
                subtitle: a.artists.into_iter().map(|x| x.name).collect::<Vec<_>>().join(", "),
            })
            .collect())
    }

    async fn lyrics(&self, track: &Track) -> Result<Vec<LyricLine>> {
        let track = track.clone();
        tokio::task::spawn_blocking(move || lyrics::fetch(&track)).await.map_err(err)?
    }

    async fn search_tracks(&self, query: &str) -> Result<Vec<Track>> {
        let q = self.client.query();
        let mut found = q.music_search_tracks(query).await.map_err(err)?;
        // Halaman pertama hanya sekitar 20 lagu; ambil halaman berikutnya sampai 60.
        let _ = found.items.extend_limit(&q, 60).await;
        Ok(found
            .items
            .items
            .into_iter()
            .map(|t| Track {
                id: t.id,
                title: t.name,
                artist: t.artists.into_iter().map(|a| a.name).collect::<Vec<_>>().join(", "),
                duration_secs: t.duration,
            })
            .collect())
    }

    async fn search_videos(&self, query: &str) -> Result<Vec<Track>> {
        let q = self.client.query();
        let mut found = q.music_search_videos(query).await.map_err(err)?;
        // Halaman tambahan bersifat opsional; halaman pertama tetap dipakai bila gagal.
        let _ = found.items.extend_limit(&q, 60).await;
        Ok(found
            .items
            .items
            .into_iter()
            .map(|t| Track {
                id: t.id,
                title: t.name,
                artist: t.artists.into_iter().map(|a| a.name).collect::<Vec<_>>().join(", "),
                duration_secs: t.duration,
            })
            .collect())
    }

    async fn suggestions(&self, query: &str) -> Result<Vec<String>> {
        let found = self.client.query().music_search_suggestion(query).await.map_err(err)?;
        Ok(found.terms)
    }

    #[cfg(target_os = "android")]
    async fn stream(&self, id: &str, high: bool) -> Result<StreamInfo> {
        let id = id.to_string();
        let out = tokio::task::spawn_blocking(move || ytm_bridge::call("resolveq", &[&id, &high.to_string()]))
            .await
            .map_err(err)?
            .map_err(err)?;
        let (url, user_agent) = out.split_once('\n').unwrap_or((out.as_str(), ""));
        Ok(StreamInfo { url: url.into(), user_agent: user_agent.into() })
    }

    #[cfg(not(target_os = "android"))]
    // URL audio diambil lewat yt-dlp karena klien rustypipe kena 403.
    async fn stream(&self, id: &str, high: bool) -> Result<StreamInfo> {
        match ytdlp_stream(id, high).await {
            Ok(info) => Ok(info),
            Err(first) => {
                // Biasanya YouTube berubah: perbarui yt-dlp sekali per sesi, lalu coba lagi.
                if UPDATED.swap(true, Ordering::SeqCst) {
                    return Err(first);
                }
                match update_ytdlp().await {
                    Ok(_) => ytdlp_stream(id, high).await,
                    Err(_) => Err(first),
                }
            }
        }
    }

    #[cfg(not(target_os = "android"))]
    async fn refresh_tools(&self) -> Result<String> {
        UPDATED.store(true, Ordering::SeqCst);
        update_ytdlp().await
    }
}

static UPDATED: AtomicBool = AtomicBool::new(false);

#[cfg(not(target_os = "android"))]
async fn ytdlp_stream(id: &str, high: bool) -> Result<StreamInfo> {
    let mut cmd = Command::new(tool("yt-dlp.exe").unwrap_or_else(|| "yt-dlp".into()));
    cmd.args(["--ignore-config", "--no-playlist", "--no-warnings"]);
    if let Some(deno) = tool("deno.exe") {
        cmd.arg("--js-runtimes").arg(format!("deno:{}", deno.display()));
    }
    let format = if high { "140/bestaudio[ext=m4a]" } else { "139/worstaudio[ext=m4a]/140" };
    cmd.args(["-f", format])
        .args(["--print", "urls", "--print", "%(http_headers.User-Agent)s"])
        .args(["--print", "%(available_at|0)s"])
        .arg(format!("https://music.youtube.com/watch?v={id}"))
        .kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000); // tanpa jendela konsol
    let out = tokio::time::timeout(Duration::from_secs(45), cmd.output())
        .await
        .map_err(|_| err("yt-dlp terlalu lama"))?
        .map_err(|e| err(format!("yt-dlp tidak bisa dijalankan: {e}")))?;
    if !out.status.success() {
        return Err(err(String::from_utf8_lossy(&out.stderr).trim()));
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut lines = text.lines();
    match (lines.next(), lines.next()) {
        (Some(url), Some(ua)) => {
            // Sebagian URL baru berlaku beberapa detik kemudian; lebih awal = 403.
            wait_until(lines.next().and_then(|v| v.parse().ok()).unwrap_or(0)).await;
            Ok(StreamInfo { url: url.into(), user_agent: ua.into() })
        }
        _ => Err(err("keluaran yt-dlp tidak dikenali")),
    }
}

/// `yt-dlp -U` mengunduh versi terbaru dari rilis GitHub dan mengganti dirinya sendiri.
#[cfg(not(target_os = "android"))]
async fn update_ytdlp() -> Result<String> {
    let exe = tool("yt-dlp.exe").ok_or_else(|| err("yt-dlp.exe tidak ada di folder tools"))?;
    let mut cmd = Command::new(exe);
    cmd.args(["--ignore-config", "-U"]).kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);
    let out = tokio::time::timeout(Duration::from_secs(120), cmd.output())
        .await
        .map_err(|_| err("pembaruan yt-dlp terlalu lama"))?
        .map_err(|e| err(format!("yt-dlp tidak bisa dijalankan: {e}")))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        Err(err(String::from_utf8_lossy(&out.stderr).trim()))
    }
}

async fn wait_until(unix_secs: u64) {
    let target = UNIX_EPOCH + Duration::from_secs(unix_secs);
    if let Ok(wait) = target.duration_since(SystemTime::now()) {
        // +1 detik untuk pembulatan; dibatasi agar tidak menggantung.
        tokio::time::sleep((wait + Duration::from_secs(1)).min(Duration::from_secs(30))).await;
    }
}

/// Cari di folder `tools`, di direktori kerja atau di sebelah exe.
fn tool(name: &str) -> Option<PathBuf> {
    let beside = std::env::current_exe().ok().and_then(|p| Some(p.parent()?.to_path_buf()));
    std::env::current_dir()
        .ok()
        .into_iter()
        .chain(beside)
        .map(|dir| dir.join("tools").join(name))
        .find(|p| p.is_file())
}
