//! Equalizer tiga pita (biquad peaking, rumus RBJ).
use rodio::source::SeekError;
use rodio::{ChannelCount, SampleRate, Source};
use std::f32::consts::TAU;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::Duration;

const FREQ: [f32; 3] = [100.0, 1000.0, 8000.0];
const GAIN: [[f32; 3]; 4] = [[0.0, 0.0, 0.0], [6.0, 0.0, 0.0], [-2.0, 4.0, 1.0], [0.0, 0.0, 5.0]];

pub struct Equalized<S> {
    input: S,
    preset: Arc<AtomicU8>,
    active: u8,
    coef: [[f32; 5]; 3],
    state: Vec<[[f32; 2]; 3]>,
    channel: usize,
}

impl<S: Source> Equalized<S> {
    pub fn new(input: S, preset: Arc<AtomicU8>) -> Self {
        Self { input, preset, active: 0, coef: [[0.0; 5]; 3], state: Vec::new(), channel: 0 }
    }

    fn design(&mut self, preset: u8) {
        self.active = preset;
        let rate = self.input.sample_rate() as f32;
        let gains = GAIN[usize::from(preset.min(3))];
        for ((c, f), db) in self.coef.iter_mut().zip(FREQ).zip(gains) {
            let a = 10f32.powf(db / 40.0);
            let w = TAU * (f / rate).min(0.45);
            let (alpha, cos) = (w.sin() / 2.0, w.cos());
            let a0 = 1.0 + alpha / a;
            *c = [(1.0 + alpha * a) / a0, -2.0 * cos / a0, (1.0 - alpha * a) / a0, -2.0 * cos / a0, (1.0 - alpha / a) / a0];
        }
    }
}

impl<S: Source> Iterator for Equalized<S> {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        let mut x = self.input.next()?;
        let preset = self.preset.load(Ordering::Relaxed);
        if preset != self.active {
            self.design(preset);
        }
        let channels = usize::from(self.input.channels()).max(1);
        self.state.resize(channels, [[0.0; 2]; 3]);
        let channel = self.channel % channels;
        self.channel = (channel + 1) % channels;
        if self.active == 0 {
            return Some(x);
        }
        for (c, s) in self.coef.iter().zip(&mut self.state[channel]) {
            let y = c[0] * x + s[0];
            s[0] = c[1] * x - c[3] * y + s[1];
            s[1] = c[2] * x - c[4] * y;
            x = y;
        }
        // Redam sedikit agar penguatan tidak pecah.
        Some((x * 0.6).clamp(-1.0, 1.0))
    }
}

impl<S: Source> Source for Equalized<S> {
    fn current_span_len(&self) -> Option<usize> {
        self.input.current_span_len()
    }
    fn channels(&self) -> ChannelCount {
        self.input.channels()
    }
    fn sample_rate(&self) -> SampleRate {
        self.input.sample_rate()
    }
    fn total_duration(&self) -> Option<Duration> {
        self.input.total_duration()
    }
    fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
        self.input.try_seek(pos)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn flat_preset_keeps_signal() {
        let data = vec![0.25, -0.5, 0.75, 0.0];
        let input = rodio::buffer::SamplesBuffer::new(2, 44100, data.clone());
        let out: Vec<f32> = Equalized::new(input, Arc::default()).collect();
        assert_eq!(out, data);
    }
}
