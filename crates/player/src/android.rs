use std::sync::mpsc;
use std::time::Duration;
use ytm_core::{AudioPlayer, Error, PlayerEvent, Repeat, Result, StreamInfo, Track};

fn call(method: &str, args: &[&str]) -> Result<()> {
    ytm_bridge::call(method, args).map(drop).map_err(Error::Player)
}

pub struct PlayerHandle(mpsc::Sender<()>);

impl PlayerHandle {
    pub fn spawn(emit: impl Fn(PlayerEvent) + Send + 'static) -> Self {
        let (tx, rx) = mpsc::channel::<()>();
        std::thread::spawn(move || {
            let mut last = String::new();
            let mut last_id = String::new();
            // Berhenti saat PlayerHandle dibuang.
            while let Err(mpsc::RecvTimeoutError::Timeout) = rx.recv_timeout(Duration::from_millis(500)) {
                let Ok(snapshot) = ytm_bridge::call("poll", &[]) else { continue };
                let mut parts = snapshot.split('|');
                let [state, value, id] = [(); 3].map(|_| parts.next().unwrap_or(""));
                if state == "loading" {
                    last_id.clear();
                } else if !id.is_empty() && id != last_id {
                    last_id = id.to_string();
                    emit(PlayerEvent::Track(last_id.clone()));
                }
                let changed = state != last;
                match state {
                    "playing" => {
                        if changed {
                            emit(PlayerEvent::Playing);
                        }
                        emit(PlayerEvent::Position(value.parse().unwrap_or(0)));
                    }
                    "paused" if changed => emit(PlayerEvent::Paused),
                    "ended" if changed => emit(PlayerEvent::Ended),
                    "error" if changed => emit(PlayerEvent::Error(value.to_string())),
                    _ => {}
                }
                last = state.to_string();
            }
        });
        Self(tx)
    }
}

fn spec(tracks: &[Track], local: &dyn Fn(&Track) -> Option<String>) -> String {
    let clean = |s: &str| s.replace(['\t', '\n', '|'], " ");
    let lines: Vec<String> = tracks
        .iter()
        .map(|t| format!("{}\t{}\t{}\t{}", t.id, clean(&t.title), clean(&t.artist), local(t).map(|p| clean(&p)).unwrap_or_default()))
        .collect();
    lines.join("\n")
}

fn mode(repeat: Repeat) -> &'static str {
    match repeat {
        Repeat::Off => "off",
        Repeat::One => "one",
        Repeat::All => "all",
    }
}

impl AudioPlayer for PlayerHandle {
    fn load(&mut self, stream: &StreamInfo) -> Result<()> {
        call("load", &[&stream.url])
    }
    fn sync_queue(
        &mut self,
        tracks: &[Track],
        at: usize,
        repeat: Repeat,
        local: &dyn Fn(&Track) -> Option<String>,
    ) -> Result<()> {
        call("requeue", &[&spec(tracks, local), &at.to_string(), mode(repeat)])
    }
    fn load_queue(
        &mut self,
        tracks: &[Track],
        start: usize,
        repeat: Repeat,
        local: &dyn Fn(&Track) -> Option<String>,
    ) -> Result<bool> {
        call("queue", &[&spec(tracks, local), &start.to_string(), mode(repeat)])?;
        Ok(true)
    }
    fn play(&mut self) -> Result<()> {
        call("play", &[])
    }
    fn pause(&mut self) -> Result<()> {
        call("pause", &[])
    }
    fn seek(&mut self, secs: u32) -> Result<()> {
        call("seek", &[&secs.to_string()])
    }
    fn set_stop_after(&mut self, on: bool) -> Result<()> {
        call("stopafter", &[if on { "1" } else { "0" }])
    }
    fn set_equalizer(&mut self, preset: u8) -> Result<()> {
        call("equalizer", &[&preset.to_string()])
    }
    fn set_speed(&mut self, speed: f32) -> Result<()> {
        call("speed", &[&speed.to_string()])
    }
}
