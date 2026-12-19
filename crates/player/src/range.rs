use std::io::{self, Read, Seek, SeekFrom};
use ytm_core::{Error, Result, StreamInfo};

fn err(e: impl std::fmt::Display) -> Error {
    Error::Player(e.to_string())
}

const CHUNK: u64 = 512 * 1024;

/// Membaca stream per potongan, jadi memori hanya memuat satu potongan.
pub struct RangeReader {
    info: StreamInfo,
    pos: u64,
    start: u64,
    buf: Vec<u8>,
    pub len: u64,
}

impl RangeReader {
    pub fn open(info: StreamInfo) -> Result<Self> {
        let mut r = Self { info, pos: 0, start: 0, buf: Vec::new(), len: 0 };
        r.fetch().map_err(err)?;
        Ok(r)
    }

    fn fetch(&mut self) -> io::Result<()> {
        let range = format!("bytes={}-{}", self.pos, self.pos + CHUNK - 1);
        let mut res = ureq::get(&self.info.url)
            .header("User-Agent", &self.info.user_agent)
            .header("Range", &range)
            .call()
            .map_err(io::Error::other)?;
        if res.status() != 206 {
            return Err(io::Error::other(format!("server menolak range: {}", res.status())));
        }
        self.len = res
            .headers()
            .get("Content-Range")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.rsplit('/').next())
            .and_then(|v| v.parse().ok())
            .ok_or_else(|| io::Error::other("ukuran stream tidak diketahui"))?;
        self.buf = res.body_mut().read_to_vec().map_err(io::Error::other)?;
        self.start = self.pos;
        Ok(())
    }
}

impl Read for RangeReader {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if self.pos >= self.len {
            return Ok(0);
        }
        if self.pos < self.start || self.pos >= self.start + self.buf.len() as u64 {
            self.fetch()?;
        }
        let mut chunk = self.buf.get((self.pos - self.start) as usize..).unwrap_or_default();
        let n = chunk.read(out)?;
        self.pos += n as u64;
        Ok(n)
    }
}

impl Seek for RangeReader {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let pos = match to {
            SeekFrom::Start(p) => Some(p),
            SeekFrom::End(d) => self.len.checked_add_signed(d),
            SeekFrom::Current(d) => self.pos.checked_add_signed(d),
        };
        self.pos = pos.ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
        Ok(self.pos)
    }
}

