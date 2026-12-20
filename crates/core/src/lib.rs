use async_trait::async_trait;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("sumber data: {0}")]
    Source(String),
    #[error("database: {0}")]
    Database(String),
    #[error("pemutar: {0}")]
    Player(String),
    #[error("belum didukung")]
    Unsupported,
}
pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Track {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub duration_secs: Option<u32>,
}

/// Ganti implementasi trait ini bila API sumber berubah.
#[async_trait]
pub trait MusicSource: Send + Sync {
    async fn search_tracks(&self, query: &str) -> Result<Vec<Track>>;
    /// Video musik, cover, dan penampilan langsung (tidak ada di pencarian "lagu").
    async fn search_videos(&self, query: &str) -> Result<Vec<Track>>;
    async fn suggestions(&self, query: &str) -> Result<Vec<String>>;
    async fn search_collections(&self, kind: Kind, query: &str) -> Result<Vec<Collection>>;
    async fn collection_tracks(&self, collection: &Collection) -> Result<Vec<Track>>;
    /// Memperbarui alat bantu pengambil stream (yt-dlp di Windows). Mengembalikan keluarannya.
    async fn refresh_tools(&self) -> Result<String> {
        Ok(String::new())
    }
    /// Bagian lagu/video yang sebaiknya dilewati, dalam detik (mulai, akhir).
    async fn skip_segments(&self, _track_id: &str) -> Result<Vec<(u32, u32)>> {
        Ok(Vec::new())
    }
    /// Membaca tautan YouTube (video atau playlist) menjadi daftar lagu.
    async fn resolve_link(&self, _url: &str) -> Result<Vec<Track>> {
        Err(Error::Unsupported)
    }
    /// Lagu serupa dengan `track_id`, untuk "Mulai radio".
    async fn radio(&self, track_id: &str) -> Result<Vec<Track>>;
    async fn artist(&self, id: &str) -> Result<ArtistPage>;
    /// Tangga lagu dan album baru untuk halaman Jelajahi.
    /// `country`: kode dua huruf (mis. "ID"); kosong berarti global.
    async fn charts(&self, country: Option<&str>) -> Result<Vec<Track>>;
    async fn new_albums(&self) -> Result<Vec<Collection>>;
    async fn lyrics(&self, track: &Track) -> Result<Vec<LyricLine>>;
    async fn stream(&self, track_id: &str, high: bool) -> Result<StreamInfo>;
}

/// Windows: decoder Rust. Android: Media3 lewat JNI.
pub trait AudioPlayer: Send {
    fn load(&mut self, stream: &StreamInfo) -> Result<()>;
    fn play(&mut self) -> Result<()>;
    fn pause(&mut self) -> Result<()>;
    fn seek(&mut self, secs: u32) -> Result<()>;
    /// 0 datar, 1 bass, 2 vokal, 3 treble.
    /// Memperbarui antrean tanpa menghentikan lagu yang sedang berjalan.
    fn sync_queue(
        &mut self,
        _tracks: &[Track],
        _at: usize,
        _repeat: Repeat,
        _local: &dyn Fn(&Track) -> Option<String>,
    ) -> Result<()> {
        Ok(())
    }
    fn set_equalizer(&mut self, preset: u8) -> Result<()>;
    fn set_speed(&mut self, speed: f32) -> Result<()>;
    /// Berhenti (jeda) saat lagu yang sedang diputar selesai.
    fn set_stop_after(&mut self, _on: bool) -> Result<()> {
        Ok(())
    }
    /// `true` bila pemutar mengelola antrean sendiri (Android).
    fn load_queue(
        &mut self,
        _tracks: &[Track],
        _start: usize,
        _repeat: Repeat,
        _local: &dyn Fn(&Track) -> Option<String>,
    ) -> Result<bool> {
        Ok(false)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Song,
    Album,
    Artist,
    Playlist,
}

impl Kind {
    pub fn from_index(i: i32) -> Self {
        match i {
            1 => Self::Album,
            2 => Self::Artist,
            3 => Self::Playlist,
            _ => Self::Song,
        }
    }
}

/// Isi halaman artis: lagu populer dan album.
#[derive(Debug, Clone)]
pub struct ArtistPage {
    pub name: String,
    pub tracks: Vec<Track>,
    pub albums: Vec<Collection>,
}

/// Album, artis, atau playlist hasil pencarian.
#[derive(Debug, Clone)]
pub struct Collection {
    pub kind: Kind,
    pub id: String,
    pub title: String,
    pub subtitle: String,
}

/// `time` kosong berarti lirik tidak tersinkron.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LyricLine {
    pub time: Option<u32>,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct StreamInfo {
    pub url: String,
    pub user_agent: String,
}

#[derive(Debug, Clone)]
pub enum PlayerEvent {
    Playing,
    Paused,
    Position(u32),
    Ended,
    /// Pemutar berpindah lagu sendiri.
    Track(String),
    Error(String),
}

mod queue;
pub use queue::{Queue, Repeat};
