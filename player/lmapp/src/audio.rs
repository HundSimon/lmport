// SPDX-License-Identifier: GPL-3.0-or-later
//! Software mixer: OGG Vorbis channels named after LiveMaker components.

use lewton::inside_ogg::OggStreamReader;
use sdl2::audio::AudioCallback;
use std::collections::HashMap;
use std::io::Cursor;
use std::sync::{Arc, Mutex};

#[derive(Clone)]
pub struct Bytes(pub Arc<Vec<u8>>);
impl AsRef<[u8]> for Bytes {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

pub struct Channel {
    reader: OggStreamReader<Cursor<Bytes>>,
    data: Arc<Vec<u8>>,
    src_rate: u32,
    src_ch: usize,
    /// Decoded interleaved stereo samples at the source rate.
    buf: Vec<f32>,
    /// Fractional read position into buf (in frames).
    pos: f64,
    /// Frames consumed from the start of the stream.
    played: f64,
    total: u64,
    volume: f32,
    pan: f32,
    repeat: bool,
    repeat_pos: u64,
    paused: bool,
    fade: Option<(f32, f32)>, // (gain, per-frame step)
    ended: bool,
}

fn last_granule(d: &[u8]) -> u64 {
    // Granule position of the last Ogg page = total samples.
    let mut i = d.len().saturating_sub(27);
    loop {
        if &d[i..i + 4] == b"OggS" {
            let g = u64::from_le_bytes(d[i + 6..i + 14].try_into().unwrap());
            if g != u64::MAX {
                return g;
            }
        }
        if i == 0 {
            return 0;
        }
        i -= 1;
    }
}

impl Channel {
    fn open(data: Arc<Vec<u8>>) -> Option<Channel> {
        let reader = OggStreamReader::new(Cursor::new(Bytes(data.clone()))).ok()?;
        let src_rate = reader.ident_hdr.audio_sample_rate;
        let src_ch = reader.ident_hdr.audio_channels as usize;
        let total = last_granule(&data);
        Some(Channel {
            reader,
            data,
            src_rate,
            src_ch,
            buf: Vec::new(),
            pos: 0.0,
            played: 0.0,
            total,
            volume: 1.0,
            pan: 0.0,
            repeat: false,
            repeat_pos: 0,
            paused: false,
            fade: None,
            ended: false,
        })
    }

    fn refill(&mut self) -> bool {
        loop {
            match self.reader.read_dec_packet_itl() {
                Ok(Some(p)) => {
                    if p.is_empty() {
                        continue;
                    }
                    let frames = p.len() / self.src_ch.max(1);
                    for f in 0..frames {
                        let l = p[f * self.src_ch] as f32 / 32768.0;
                        let r = if self.src_ch > 1 { p[f * self.src_ch + 1] as f32 / 32768.0 } else { l };
                        self.buf.push(l);
                        self.buf.push(r);
                    }
                    return true;
                }
                Ok(None) | Err(_) => {
                    if self.repeat {
                        let Ok(r) = OggStreamReader::new(Cursor::new(Bytes(self.data.clone()))) else { return false };
                        self.reader = r;
                        if self.repeat_pos > 0 {
                            let _ = self.reader.seek_absgp_pg(self.repeat_pos * self.src_rate as u64 / 1000);
                        }
                        self.played = (self.repeat_pos * self.src_rate as u64 / 1000) as f64;
                        continue;
                    }
                    return false;
                }
            }
        }
    }

    fn mix(&mut self, out: &mut [f32], out_rate: u32, master: f32) {
        if self.paused || self.ended {
            return;
        }
        let step = self.src_rate as f64 / out_rate as f64;
        let (gl, gr) = {
            let p = self.pan.clamp(-1.0, 1.0);
            ((1.0 - p).min(1.0), (1.0 + p).min(1.0))
        };
        for frame in out.chunks_mut(2) {
            while (self.pos as usize + 1) * 2 >= self.buf.len() {
                if !self.refill() {
                    self.ended = true;
                    return;
                }
            }
            let i = self.pos as usize;
            let t = (self.pos - i as f64) as f32;
            let l = self.buf[i * 2] * (1.0 - t) + self.buf[i * 2 + 2] * t;
            let r = self.buf[i * 2 + 1] * (1.0 - t) + self.buf[i * 2 + 3] * t;
            let mut g = self.volume * master;
            if let Some((fg, fs)) = self.fade.as_mut() {
                *fg -= *fs;
                if *fg <= 0.0 {
                    self.ended = true;
                    return;
                }
                g *= *fg;
            }
            frame[0] += l * g * gl;
            frame[1] += r * g * gr;
            self.pos += step;
            self.played += step;
            // Drop consumed samples now and then.
            if self.pos > 8192.0 {
                let n = self.pos as usize;
                self.buf.drain(..n * 2);
                self.pos -= n as f64;
            }
        }
    }
}

#[derive(Default)]
pub struct MixerState {
    pub channels: HashMap<String, Channel>,
    pub out_rate: u32,
    pub master: f32,
    pub muted: bool,
}

pub type Shared = Arc<Mutex<MixerState>>;

pub struct Mixer {
    pub state: Shared,
}

impl AudioCallback for Mixer {
    type Channel = f32;
    fn callback(&mut self, out: &mut [f32]) {
        for s in out.iter_mut() {
            *s = 0.0;
        }
        let Ok(mut st) = self.state.lock() else { return };
        let rate = st.out_rate;
        let master = if st.muted { 0.0 } else { st.master };
        for ch in st.channels.values_mut() {
            ch.mix(out, rate, master);
        }
        for s in out.iter_mut() {
            *s = s.clamp(-1.0, 1.0);
        }
    }
}

pub fn play(st: &Shared, name: &str, data: Arc<Vec<u8>>, volume: f32, pan: f32, repeat: bool, repeat_pos: i64) {
    let Some(mut ch) = Channel::open(data) else { return };
    ch.volume = volume;
    ch.pan = pan;
    ch.repeat = repeat;
    ch.repeat_pos = repeat_pos.max(0) as u64;
    if let Ok(mut s) = st.lock() {
        s.channels.insert(name.to_string(), ch);
    }
}

pub fn stop(st: &Shared, name: &str, fade_ms: i64) {
    if let Ok(mut s) = st.lock() {
        if name.is_empty() {
            s.channels.clear();
            return;
        }
        let rate = s.out_rate as f32;
        if fade_ms > 0 {
            if let Some(c) = s.channels.get_mut(name) {
                let frames = (fade_ms as f32 / 1000.0 * rate).max(1.0);
                c.fade = Some((1.0, 1.0 / frames));
            }
        } else {
            s.channels.remove(name);
        }
    }
}

pub fn set_volume(st: &Shared, name: &str, v: f32) {
    if let Ok(mut s) = st.lock() {
        if let Some(c) = s.channels.get_mut(name) {
            c.volume = v;
        }
    }
}

pub fn set_paused(st: &Shared, name: &str, p: bool) {
    if let Ok(mut s) = st.lock() {
        if let Some(c) = s.channels.get_mut(name) {
            c.paused = p;
        }
    }
}

/// (playing, position ms, length ms)
pub fn state(st: &Shared, name: &str) -> (bool, i64, i64) {
    let Ok(s) = st.lock() else { return (false, 0, 0) };
    match s.channels.get(name) {
        Some(c) => {
            let rate = c.src_rate.max(1) as f64;
            (!c.ended, (c.played / rate * 1000.0) as i64, (c.total as f64 / rate * 1000.0) as i64)
        }
        None => (false, 0, 0),
    }
}

pub fn gc(st: &Shared) {
    if let Ok(mut s) = st.lock() {
        s.channels.retain(|_, c| !c.ended || c.repeat);
    }
}
