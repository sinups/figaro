//! Dictation sounds: short chimes. There are no files; the sound is computed here.
use lang::trf;
use std::collections::HashMap;
use std::f64::consts::TAU;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const RATE: u32 = 48_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tone {
    Start,
    Stop,
    Done,
    Cancel,
    Error,
}

impl Tone {
    pub const ALL: [Tone; 5] = [Tone::Start, Tone::Stop, Tone::Done, Tone::Cancel, Tone::Error];

    /// The notes: (frequency, start in seconds, loudness, decay constant) and the length of the whole signal.
    fn notes(self) -> (&'static [(f64, f64, f64, f64)], f64) {
        match self {
            Tone::Start => (&[(587.33, 0.0, 0.75, 0.014), (987.77, 0.04, 1.0, 0.020)], 0.116),
            Tone::Done => (&[(880.0, 0.0, 0.8, 0.050), (1174.66, 0.06, 1.0, 0.075)], 0.230),
            Tone::Stop => (&[(987.77, 0.0, 0.7, 0.014), (587.33, 0.055, 0.6, 0.030)], 0.160),
            Tone::Cancel => (&[(466.16, 0.0, 1.0, 0.025), (293.66, 0.055, 0.8, 0.045)], 0.225),
            Tone::Error => (&[(466.16, 0.0, 1.0, 0.045), (466.16, 0.09, 0.7, 0.045)], 0.280),
        }
    }

    pub fn samples(self) -> Vec<f32> {
        let (notes, length) = self.notes();
        let count = (length * RATE as f64) as usize;
        let mut out = vec![0.0f64; count];
        for &(freq, at, gain, decay) in notes {
            let first = (at * RATE as f64) as usize;
            for (i, sample) in out.iter_mut().enumerate().skip(first) {
                let t = (i - first) as f64 / RATE as f64;
                // An attack of 1.5 ms without a click.
                let attack = if t < 0.0015 { 0.5 - 0.5 * (std::f64::consts::PI * t / 0.0015).cos() } else { 1.0 };
                let body = (TAU * freq * t).sin() * (-t / (decay * 2.2)).exp();
                // An overtone two octaves higher fades faster: that is where the "metal" comes from.
                let bright = 0.22 * (TAU * freq * 4.0 * t).sin() * (-t / decay).exp();
                *sample += gain * attack * (body + bright);
            }
        }
        // The tail goes to zero, the peak is brought to one level.
        let fade = (0.012 * RATE as f64) as usize;
        for i in 0..fade.min(count) {
            out[count - 1 - i] *= i as f64 / fade as f64;
        }
        let peak = out.iter().fold(0.0f64, |m, s| m.max(s.abs())).max(1e-12);
        out.iter().map(|s| (s / peak * 0.35) as f32).collect()
    }
}

pub fn wav_bytes(samples: &[f32], rate: u32) -> Vec<u8> {
    let len = samples.len() as u32 * 2;
    let mut b = Vec::with_capacity(44 + len as usize);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + len).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&rate.to_le_bytes());
    b.extend_from_slice(&(rate * 2).to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&len.to_le_bytes());
    for s in samples {
        b.extend_from_slice(&((s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16).to_le_bytes());
    }
    b
}

/// Where to report that a signal was not played. Called from the playing thread.
pub type OnFailure = Arc<dyn Fn(String) + Send + Sync>;

/// The ready signal files and playing them with the system's `afplay`.
pub struct Player {
    files: HashMap<Tone, PathBuf>,
    failed: OnFailure,
}

/// Puts a signal's file in place. Another player may be playing it right now, so it is not rewritten in
/// place: the same file is left alone, a different one is replaced as a whole.
fn publish(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if std::fs::read(path).is_ok_and(|old| old == bytes) {
        return Ok(());
    }
    crate::files::write_atomically(path, bytes)
}

fn restore(path: &Path, tone: Tone) -> std::io::Result<()> {
    if path.exists() {
        return Ok(());
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    publish(path, &wav_bytes(&tone.samples(), RATE))
}

impl Player {
    /// Prepares the signal files in `dir`. `failed` learns why a signal did not sound later.
    pub fn new(dir: PathBuf, failed: OnFailure) -> Result<Player, String> {
        let why = |path: &Path, e: std::io::Error| trf!("There will be no sounds: cannot write {}: {e}", path.display(), e = e);
        std::fs::create_dir_all(&dir).map_err(|e| why(&dir, e))?;
        let mut files = HashMap::new();
        for tone in Tone::ALL {
            let path = dir.join(format!("{tone:?}.wav").to_lowercase());
            publish(&path, &wav_bytes(&tone.samples(), RATE)).map_err(|e| why(&path, e))?;
            files.insert(tone, path);
        }
        Ok(Player { files, failed })
    }

    pub fn play(&self, tone: Tone, volume: f32) {
        let Some(path) = self.files.get(&tone) else { return };
        // the system clears its temporary folder of files nobody opened for some days
        if let Err(e) = restore(path, tone) {
            return (self.failed)(trf!("There will be no sounds: cannot write {}: {e}", path.display(), e = e));
        }
        let child = std::process::Command::new("/usr/bin/afplay")
            .arg("-v")
            .arg(format!("{:.2}", volume.clamp(0.0, 1.0) * 1.6))
            .arg(path)
            .spawn();
        let failed = self.failed.clone();
        match child {
            Ok(mut child) => {
                std::thread::spawn(move || match child.wait() {
                    Ok(status) if status.success() => {}
                    Ok(status) => failed(trf!("The sound was not played: afplay ended with an error ({status})", status = status)),
                    Err(e) => failed(trf!("The sound was not played: {e}", e = e)),
                });
            }
            Err(e) => failed(trf!("The sound was not played: cannot start afplay: {e}", e = e)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sound_the_system_cleared_away_is_written_again() {
        let dir = std::env::temp_dir().join(format!("figaro-tones-test-{}", std::process::id()));
        let player = Player::new(dir.clone(), Arc::new(|_| {})).unwrap();
        let path = player.files[&Tone::Done].clone();
        let whole = std::fs::read(&path).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        restore(&path, Tone::Done).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), whole);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
