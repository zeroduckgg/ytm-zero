use rusqlite::{Connection, Params, params};
use std::path::Path;
use ytm_core::{Error, Result, Track};

fn err(e: rusqlite::Error) -> Error {
    Error::Database(e.to_string())
}

pub struct Library(Connection);

pub fn open(path: &Path) -> Result<Library> {
    Library::new(Connection::open(path).map_err(err)?)
}

impl Library {
    fn new(db: Connection) -> Result<Self> {
        db.execute_batch(
            "PRAGMA foreign_keys = ON;
             CREATE TABLE IF NOT EXISTS tracks(id TEXT PRIMARY KEY, title TEXT NOT NULL,
               artist TEXT NOT NULL, duration_secs INTEGER);
             CREATE TABLE IF NOT EXISTS favorites(track_id TEXT PRIMARY KEY REFERENCES tracks);
             CREATE TABLE IF NOT EXISTS history(n INTEGER PRIMARY KEY, track_id TEXT NOT NULL REFERENCES tracks);
             CREATE TABLE IF NOT EXISTS playlists(id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE);
             CREATE TABLE IF NOT EXISTS playlist_tracks(
               playlist_id INTEGER NOT NULL REFERENCES playlists ON DELETE CASCADE,
               track_id TEXT NOT NULL REFERENCES tracks, UNIQUE(playlist_id, track_id));
             CREATE TABLE IF NOT EXISTS queue_state(pos INTEGER PRIMARY KEY, track_id TEXT NOT NULL REFERENCES tracks);
             CREATE TABLE IF NOT EXISTS searches(id INTEGER PRIMARY KEY, term TEXT NOT NULL UNIQUE);
             CREATE TABLE IF NOT EXISTS kv(key TEXT PRIMARY KEY, value TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS downloads(track_id TEXT PRIMARY KEY REFERENCES tracks,
               high INTEGER NOT NULL, state TEXT NOT NULL);",
        )
        .map_err(err)?;
        Ok(Self(db))
    }

    fn run(&self, sql: &str, p: impl Params) -> Result<usize> {
        self.0.execute(sql, p).map_err(err)
    }

    fn save(&self, t: &Track) -> Result<()> {
        self.run(
            "INSERT OR IGNORE INTO tracks VALUES(?1,?2,?3,?4)",
            params![t.id, t.title, t.artist, t.duration_secs],
        )?;
        Ok(())
    }

    fn tracks(&self, tail: &str, p: impl Params) -> Result<Vec<Track>> {
        let sql = format!("SELECT t.id, t.title, t.artist, t.duration_secs FROM tracks t {tail}");
        let mut stmt = self.0.prepare(&sql).map_err(err)?;
        let rows = stmt
            .query_map(p, |r| {
                Ok(Track { id: r.get(0)?, title: r.get(1)?, artist: r.get(2)?, duration_secs: r.get(3)? })
            })
            .map_err(err)?;
        rows.collect::<rusqlite::Result<_>>().map_err(err)
    }

    pub fn toggle_favorite(&self, t: &Track) -> Result<()> {
        if self.run("DELETE FROM favorites WHERE track_id=?1", [&t.id])? == 0 {
            self.save(t)?;
            self.run("INSERT INTO favorites VALUES(?1)", [&t.id])?;
        }
        Ok(())
    }
    pub fn favorites(&self) -> Result<Vec<Track>> {
        self.tracks("JOIN favorites f ON f.track_id=t.id ORDER BY f.rowid DESC", [])
    }
    pub fn add_history(&self, t: &Track) -> Result<()> {
        self.save(t)?;
        self.run("INSERT INTO history(track_id) VALUES(?1)", [&t.id])?;
        Ok(())
    }
    pub fn history(&self) -> Result<Vec<Track>> {
        self.tracks("JOIN history h ON h.track_id=t.id GROUP BY t.id ORDER BY max(h.n) DESC LIMIT 200", [])
    }
    pub fn create_playlist(&self, name: &str) -> Result<()> {
        self.run("INSERT OR IGNORE INTO playlists(name) VALUES(?1)", [name])?;
        Ok(())
    }
    pub fn playlists(&self) -> Result<Vec<(i64, String)>> {
        let mut stmt = self.0.prepare("SELECT id, name FROM playlists ORDER BY name").map_err(err)?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).map_err(err)?;
        rows.collect::<rusqlite::Result<_>>().map_err(err)
    }
    pub fn delete_playlist(&self, id: i64) -> Result<()> {
        self.run("DELETE FROM playlists WHERE id=?1", [id])?;
        Ok(())
    }
    pub fn add_to_playlist(&self, id: i64, t: &Track) -> Result<()> {
        self.save(t)?;
        self.run("INSERT OR IGNORE INTO playlist_tracks VALUES(?1,?2)", params![id, t.id])?;
        Ok(())
    }
    pub fn playlist_tracks(&self, id: i64) -> Result<Vec<Track>> {
        self.tracks("JOIN playlist_tracks p ON p.track_id=t.id WHERE p.playlist_id=?1 ORDER BY p.rowid", [id])
    }
    pub fn remove_from_playlist(&self, id: i64, track: &str) -> Result<()> {
        self.run("DELETE FROM playlist_tracks WHERE playlist_id=?1 AND track_id=?2", params![id, track])?;
        Ok(())
    }
}

impl Library {
    /// Menyimpan antrean (urutan putar), lagu aktif, dan mode acak/ulang.
    pub fn save_queue(&self, tracks: &[Track], cursor: usize, shuffle: bool, repeat: u8) -> Result<()> {
        for t in tracks {
            self.save(t)?;
        }
        let tx = self.0.unchecked_transaction().map_err(err)?;
        tx.execute("DELETE FROM queue_state", []).map_err(err)?;
        for (i, t) in tracks.iter().enumerate() {
            tx.execute("INSERT INTO queue_state VALUES(?1,?2)", params![i as i64, t.id]).map_err(err)?;
        }
        let values = [("cursor", cursor.to_string()), ("shuffle", u8::from(shuffle).to_string()), ("repeat", repeat.to_string())];
        for (k, v) in values {
            tx.execute("INSERT OR REPLACE INTO kv VALUES(?1,?2)", params![k, v]).map_err(err)?;
        }
        tx.commit().map_err(err)
    }

    pub fn load_queue(&self) -> Result<(Vec<Track>, usize, bool, u8)> {
        let tracks = self.tracks("JOIN queue_state q ON q.track_id=t.id ORDER BY q.pos", [])?;
        let value = |key: &str| -> Option<u8> {
            self.0.query_row("SELECT value FROM kv WHERE key=?1", [key], |r| r.get::<_, String>(0)).ok()?.parse().ok()
        };
        Ok((tracks, usize::from(value("cursor").unwrap_or(0)), value("shuffle") == Some(1), value("repeat").unwrap_or(0)))
    }
}

impl Library {
    pub fn setting(&self, key: &str) -> Option<String> {
        self.0.query_row("SELECT value FROM kv WHERE key=?1", [key], |r| r.get(0)).ok()
    }
    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.run("INSERT OR REPLACE INTO kv VALUES(?1,?2)", [key, value])?;
        Ok(())
    }
    /// Pencarian yang diulang naik ke paling atas.
    pub fn add_search(&self, term: &str) -> Result<()> {
        self.run("DELETE FROM searches WHERE term=?1", [term])?;
        self.run("INSERT INTO searches(term) VALUES(?1)", [term])?;
        self.run("DELETE FROM searches WHERE id <= (SELECT max(id) FROM searches) - 50", [])?;
        Ok(())
    }
    pub fn recent_searches(&self, limit: usize) -> Result<Vec<String>> {
        let mut stmt = self.0.prepare("SELECT term FROM searches ORDER BY id DESC LIMIT ?1").map_err(err)?;
        let rows = stmt.query_map([limit as i64], |r| r.get(0)).map_err(err)?;
        rows.collect::<rusqlite::Result<_>>().map_err(err)
    }
    pub fn forget_search(&self, term: &str) -> Result<()> {
        self.run("DELETE FROM searches WHERE term=?1", [term])?;
        Ok(())
    }
    pub fn clear_searches(&self) -> Result<()> {
        self.run("DELETE FROM searches", [])?;
        Ok(())
    }
}

pub struct Download {
    pub track: Track,
    pub high: bool,
    /// queued | paused | done | error
    pub state: String,
}

impl Library {
    pub fn queue_download(&self, t: &Track, high: bool) -> Result<()> {
        self.save(t)?;
        self.run("INSERT OR IGNORE INTO downloads VALUES(?1,?2,'queued')", params![t.id, high])?;
        Ok(())
    }
    pub fn set_download_state(&self, id: &str, state: &str) -> Result<()> {
        self.run("UPDATE downloads SET state=?2 WHERE track_id=?1", [id, state])?;
        Ok(())
    }
    pub fn remove_download(&self, id: &str) -> Result<()> {
        self.run("DELETE FROM downloads WHERE track_id=?1", [id])?;
        Ok(())
    }
    pub fn downloads(&self) -> Result<Vec<Download>> {
        let tracks = self.tracks("JOIN downloads d ON d.track_id=t.id ORDER BY d.rowid", [])?;
        tracks
            .into_iter()
            .map(|track| {
                let (high, state) = self
                    .0
                    .query_row("SELECT high, state FROM downloads WHERE track_id=?1", [&track.id], |r| {
                        Ok((r.get(0)?, r.get(1)?))
                    })
                    .map_err(err)?;
                Ok(Download { track, high, state })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn favorites_history_playlists() -> Result<()> {
        let lib = Library::new(Connection::open_in_memory().map_err(err)?)?;
        let t = Track { id: "a".into(), title: "A".into(), artist: "B".into(), duration_secs: Some(1) };
        lib.toggle_favorite(&t)?;
        assert_eq!(lib.favorites()?.len(), 1);
        lib.toggle_favorite(&t)?;
        assert!(lib.favorites()?.is_empty());
        lib.add_history(&t)?;
        lib.add_history(&t)?;
        assert_eq!(lib.history()?, vec![t.clone()]);
        lib.create_playlist("x")?;
        lib.add_to_playlist(1, &t)?;
        assert_eq!(lib.playlist_tracks(1)?.len(), 1);
        lib.save_queue(&[t.clone()], 0, true, 2)?;
        assert_eq!(lib.load_queue()?, (vec![t], 0, true, 2));
        lib.add_search("a")?;
        lib.add_search("b")?;
        lib.add_search("a")?;
        assert_eq!(lib.recent_searches(5)?, vec!["a", "b"]);
        lib.forget_search("a")?;
        assert_eq!(lib.recent_searches(5)?, vec!["b"]);
        lib.set_setting("k", "v")?;
        assert_eq!(lib.setting("k").as_deref(), Some("v"));
        lib.delete_playlist(1)
    }
}
