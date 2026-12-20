use crate::eq::Equalized;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use rodio::{Decoder, OutputStreamBuilder, Sink};
use crate::range::RangeReader;
use std::io::{Read, Seek};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;
use ytm_core::{AudioPlayer, Error, PlayerEvent, Result, StreamInfo};

fn err(e: impl std::fmt::Display) -> Error {
    Error::Player(e.to_string())
}

trait Media: Read + Seek + Send + Sync {}
impl<T: Read + Seek + Send + Sync> Media for T {}

/// URL http di-stream; selain itu dianggap berkas lokal.
fn media(info: StreamInfo) -> Result<(Box<dyn Media>, u64)> {
    if info.url.starts_with("http") {
        let r = RangeReader::open(info)?;
        let len = r.len;
        Ok((Box::new(r), len))
    } else {
        let f = std::fs::File::open(&info.url).map_err(err)?;
        let len = f.metadata().map_err(err)?.len();
        Ok((Box::new(f), len))
    }
}

enum Cmd {
    Load(StreamInfo),
    Play,
    Pause,
    Seek(u32),
    Speed(f32),
    Equalizer(u8),
}

pub struct PlayerHandle(mpsc::Sender<Cmd>);

impl PlayerHandle {
    pub fn spawn(emit: impl Fn(PlayerEvent) + Send + 'static) -> Self {
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let output = match OutputStreamBuilder::open_default_stream() {
                Ok(o) => o,
                Err(e) => return emit(PlayerEvent::Error(e.to_string())),
            };
            let mut sink: Option<Sink> = None;
            let preset = Arc::new(AtomicU8::new(0));
            // Posisi lagu = base + (posisi sink - mark) * speed.
            let (mut speed, mut base, mut mark) = (1.0_f32, 0.0_f32, 0.0_f32);
            loop {
                match rx.recv_timeout(Duration::from_millis(500)) {
                    Ok(Cmd::Load(info)) => {
                        sink = None;
                        (base, mark) = (0.0, 0.0);
                        let loaded = media(info).and_then(|(r, len)| {
                            Decoder::builder()
                                .with_data(r)
                                .with_byte_len(len)
                                .with_seekable(true)
                                .with_hint("m4a")
                                .build()
                                .map_err(err)
                        });
                        match loaded {
                            Ok(source) => {
                                let s = Sink::connect_new(output.mixer());
                                s.set_speed(speed);
                                s.append(Equalized::new(source, preset.clone()));
                                sink = Some(s);
                                emit(PlayerEvent::Playing);
                            }
                            Err(e) => emit(PlayerEvent::Error(e.to_string())),
                        }
                    }
                    Ok(Cmd::Play) => {
                        if let Some(s) = &sink {
                            s.play();
                            emit(PlayerEvent::Playing);
                        }
                    }
                    Ok(Cmd::Pause) => {
                        if let Some(s) = &sink {
                            s.pause();
                            emit(PlayerEvent::Paused);
                        }
                    }
                    Ok(Cmd::Seek(secs)) => {
                        if let Some(s) = &sink {
                            let target = secs as f32 / speed;
                            match s.try_seek(Duration::from_secs_f32(target)) {
                                Ok(()) => (base, mark) = (secs as f32, target),
                                Err(e) => emit(PlayerEvent::Error(e.to_string())),
                            }
                        }
                    }
                    Ok(Cmd::Speed(new)) => {
                        if let Some(s) = &sink {
                            let now = s.get_pos().as_secs_f32();
                            base += (now - mark) * speed;
                            mark = now;
                            s.set_speed(new);
                        }
                        speed = new;
                    }
                    Ok(Cmd::Equalizer(p)) => preset.store(p, Ordering::Relaxed),
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => break,
                }
                if let Some(s) = &sink {
                    if s.empty() {
                        sink = None;
                        emit(PlayerEvent::Ended);
                    } else if !s.is_paused() {
                        let now = base + (s.get_pos().as_secs_f32() - mark) * speed;
                        emit(PlayerEvent::Position(now.max(0.0) as u32));
                    }
                }
            }
        });
        Self(tx)
    }

    fn send(&self, cmd: Cmd) -> Result<()> {
        self.0.send(cmd).map_err(|_| err("perangkat audio tidak tersedia"))
    }
}

impl AudioPlayer for PlayerHandle {
    fn load(&mut self, stream: &StreamInfo) -> Result<()> {
        self.send(Cmd::Load(stream.clone()))
    }
    fn play(&mut self) -> Result<()> {
        self.send(Cmd::Play)
    }
    fn pause(&mut self) -> Result<()> {
        self.send(Cmd::Pause)
    }
    fn seek(&mut self, secs: u32) -> Result<()> {
        self.send(Cmd::Seek(secs))
    }
    fn set_equalizer(&mut self, preset: u8) -> Result<()> {
        self.send(Cmd::Equalizer(preset))
    }
    fn set_speed(&mut self, speed: f32) -> Result<()> {
        self.send(Cmd::Speed(speed))
    }
}
