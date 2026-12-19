use crate::Track;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Repeat {
    #[default]
    Off,
    All,
    One,
}

#[derive(Default)]
pub struct Queue {
    items: Vec<Track>,
    order: Vec<usize>,
    cursor: Option<usize>,
    pub shuffle: bool,
    pub repeat: Repeat,
}

impl Queue {
    pub fn items(&self) -> &[Track] {
        &self.items
    }
    pub fn current(&self) -> Option<&Track> {
        self.items.get(*self.order.get(self.cursor?)?)
    }
    /// Lagu menurut urutan putar, beserta posisi lagu aktif.
    pub fn ordered(&self) -> (Vec<Track>, usize) {
        let tracks = self.order.iter().filter_map(|&i| self.items.get(i).cloned()).collect();
        (tracks, self.cursor.unwrap_or(0))
    }
    /// Lagu-lagu berikutnya menurut urutan putar (untuk dimuat lebih awal).
    pub fn upcoming(&self, n: usize) -> Vec<Track> {
        let from = self.cursor.map_or(0, |c| c + 1);
        self.order.iter().skip(from).take(n).filter_map(|&i| self.items.get(i).cloned()).collect()
    }
    /// Memulihkan antrean yang tersimpan; `tracks` sudah dalam urutan putar.
    pub fn restore(&mut self, tracks: Vec<Track>, cursor: usize, shuffle: bool, repeat: Repeat) {
        self.order = (0..tracks.len()).collect();
        self.cursor = (cursor < tracks.len()).then_some(cursor);
        self.items = tracks;
        self.shuffle = shuffle;
        self.repeat = repeat;
    }
    pub fn set(&mut self, items: Vec<Track>, start: usize) {
        self.order = (0..items.len()).collect();
        self.items = items;
        self.cursor = (start < self.items.len()).then_some(start);
        if self.shuffle {
            self.set_shuffle(true);
        }
    }
    /// Pindah ke lagu ke-`k` menurut urutan putar.
    pub fn jump_order(&mut self, k: usize) -> Option<&Track> {
        if k >= self.order.len() {
            return None;
        }
        self.cursor = Some(k);
        self.current()
    }
    /// Hapus lagu ke-`k` menurut urutan putar.
    pub fn remove_order(&mut self, k: usize) {
        if let Some(&index) = self.order.get(k) {
            self.remove(index);
        }
    }
    pub fn push(&mut self, track: Track) {
        self.order.push(self.items.len());
        self.items.push(track);
    }
    pub fn jump(&mut self, index: usize) -> Option<&Track> {
        self.cursor = Some(self.order.iter().position(|&i| i == index)?);
        self.current()
    }
    pub fn remove(&mut self, index: usize) {
        let Some(k) = self.order.iter().position(|&i| i == index) else { return };
        self.items.remove(index);
        self.order.remove(k);
        self.order.iter_mut().filter(|i| **i > index).for_each(|i| *i -= 1);
        if let Some(c) = self.cursor
            && k <= c
        {
            self.cursor = c.checked_sub(1);
        }
    }
    /// `auto` = lagu habis sendiri, sehingga repeat-one berlaku.
    pub fn next(&mut self, auto: bool) -> Option<&Track> {
        if !(auto && self.repeat == Repeat::One) {
            let mut n = self.cursor.map_or(0, |c| c + 1);
            if n >= self.order.len() {
                if self.repeat == Repeat::Off {
                    return None;
                }
                n = 0;
            }
            self.cursor = Some(n);
        }
        self.current()
    }
    pub fn prev(&mut self) -> Option<&Track> {
        let last = self.order.len().checked_sub(1)?;
        self.cursor = Some(match self.cursor {
            Some(c) if c > 0 => c - 1,
            _ if self.repeat == Repeat::All => last,
            _ => 0,
        });
        self.current()
    }
    pub fn set_shuffle(&mut self, on: bool) {
        let now = self.cursor.and_then(|c| self.order.get(c).copied());
        self.shuffle = on;
        self.order = (0..self.items.len()).collect();
        if !on {
            self.cursor = now;
            return;
        }
        let mut seed = SystemTime::now().duration_since(UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64) | 1;
        for i in (1..self.order.len()).rev() {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            self.order.swap(i, (seed % (i as u64 + 1)) as usize);
        }
        if let Some(k) = now.and_then(|n| self.order.iter().position(|&i| i == n)) {
            self.order.swap(0, k);
            self.cursor = Some(0);
        }
    }
    pub fn cycle_repeat(&mut self) {
        self.repeat = match self.repeat {
            Repeat::Off => Repeat::All,
            Repeat::All => Repeat::One,
            Repeat::One => Repeat::Off,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn queue() -> Queue {
        let mut q = Queue::default();
        let t = |i: u8| Track { id: i.to_string(), title: String::new(), artist: String::new(), duration_secs: None };
        q.set((0..3).map(t).collect(), 0);
        q
    }
    fn id(t: Option<&Track>) -> Option<&str> {
        t.map(|t| t.id.as_str())
    }
    #[test]
    fn repeat_modes() {
        let mut q = queue();
        q.jump(2);
        assert_eq!(id(q.next(true)), None);
        q.repeat = Repeat::One;
        assert_eq!(id(q.next(true)), Some("2"));
        assert_eq!(id(q.next(false)), Some("0"));
    }
    #[test]
    fn remove_current_then_shuffle() {
        let mut q = queue();
        q.jump(1);
        q.remove(1);
        assert_eq!(id(q.next(false)), Some("2"));
        q.set_shuffle(true);
        assert_eq!(id(q.current()), Some("2"));
    }
}
