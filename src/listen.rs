//! VIP build only: listen to what this PC is playing and ask Shazam what it is. WASAPI loopback records the
//! default output, downmixed to mono 16 kHz; the fingerprint is SongRec's port of Shazam's signature algorithm
//! (https://github.com/marin-m/SongRec, GPL-3.0); the request is the same unofficial endpoint SongRec uses.
//! shortcut: unofficial Shazam API, it may change or rate-limit (429) one day; then only the screen clues remain.
use std::{
    f32::consts::PI,
    sync::{atomic::{AtomicBool, AtomicU32, Ordering}, mpsc::{channel, Receiver}, Arc},
    time::{Duration, Instant},
};
use windows::Win32::{Media::Audio::*, System::Com::*};

pub struct Heard { pub title: String, pub artist: String, pub cover: String }

/// Listening in the background; dropping it stops the recording.
pub struct Ears { pub level: Arc<AtomicU32>, cancel: Arc<AtomicBool>, pub result: Option<Receiver<Option<Heard>>> }
impl Ears {
    pub fn level(&self) -> f32 { f32::from_bits(self.level.load(Ordering::Relaxed)) }
}
impl Drop for Ears { fn drop(&mut self) { self.cancel.store(true, Ordering::Relaxed); } }

pub fn start() -> Ears {
    let (level, cancel) = (Arc::new(AtomicU32::new(0)), Arc::new(AtomicBool::new(false)));
    let (tx, rx) = channel();
    let (l, c) = (level.clone(), cancel.clone());
    std::thread::spawn(move || { let _ = tx.send(listen(&l, &c)); });
    Ears { level, cancel, result: Some(rx) }
}

const RATE: usize = 16000;

// Records up to 12 s, asking Shazam at 4, 8 and 12 s; stops early on a match or when nothing is playing.
fn listen(level: &AtomicU32, cancel: &AtomicBool) -> Option<Heard> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let client: IAudioClient = en.GetDefaultAudioEndpoint(eRender, eConsole).ok()?.Activate(CLSCTX_ALL, None).ok()?;
        let fmt = client.GetMixFormat().ok()?;
        let (tag, channels, rate, bits) = ((*fmt).wFormatTag, (*fmt).nChannels.max(1) as usize, (*fmt).nSamplesPerSec as usize, (*fmt).wBitsPerSample);
        // WAVE_FORMAT_IEEE_FLOAT, or EXTENSIBLE whose SubFormat GUID starts with 3 (KSDATAFORMAT_SUBTYPE_IEEE_FLOAT)
        let float = tag == 3 || tag == 0xFFFE && std::ptr::read_unaligned((fmt as *const u8).add(24) as *const u32) == 3;
        let ok = client.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, 10_000_000, 0, fmt, None).is_ok();
        CoTaskMemFree(Some(fmt as *const _));
        if !ok { return None; }
        let cap: IAudioCaptureClient = client.GetService().ok()?;
        client.Start().ok()?;
        let mut pcm: Vec<f32> = Vec::with_capacity(12 * RATE);
        let (mut acc, mut n, mut pos, mut peak) = (0.0f32, 0u32, 0usize, 0.0f32);
        let mut next_try = 4 * RATE;
        let started = Instant::now();
        let heard = loop {
            if cancel.load(Ordering::Relaxed) { break None; }
            std::thread::sleep(Duration::from_millis(25));
            let mut sq = (0.0f32, 0u32);
            while cap.GetNextPacketSize().unwrap_or(0) > 0 {
                let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0u32, 0u32);
                if cap.GetBuffer(&mut data, &mut frames, &mut flags, None, None).is_err() { break; }
                let silent = flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0;
                for f in 0..frames as usize {
                    let mut m = 0.0;
                    if !silent { for c in 0..channels { m += sample(data, f * channels + c, float, bits); } }
                    m /= channels as f32;
                    sq = (sq.0 + m * m, sq.1 + 1);
                    // box-filter decimation to 16 kHz
                    acc += m; n += 1; pos += RATE;
                    if pos >= rate { pos -= rate; let v = acc / n as f32; peak = peak.max(v.abs()); pcm.push(v); acc = 0.0; n = 0; }
                }
                let _ = cap.ReleaseBuffer(frames);
            }
            if sq.1 > 0 { level.store(((sq.0 / sq.1 as f32).sqrt() * 4.0).min(1.0).to_bits(), Ordering::Relaxed); } else { level.store(0, Ordering::Relaxed); }
            let t = started.elapsed().as_secs_f32();
            if t > 3.0 && peak < 0.003 { break None; } // nothing is playing
            if pcm.len() >= next_try || t > 13.0 && pcm.len() >= 3 * RATE {
                let take = &pcm[pcm.len().saturating_sub(12 * RATE)..];
                if let Some(h) = shazam(&signature(take)) { break Some(h); }
                if next_try >= 12 * RATE || t > 13.0 { break None; }
                next_try += 4 * RATE;
            }
            if t > 15.0 { break None; }
        };
        let _ = client.Stop();
        level.store(0, Ordering::Relaxed);
        heard
    }
}

unsafe fn sample(data: *const u8, i: usize, float: bool, bits: u16) -> f32 {
    match (float, bits) {
        (true, _) => *(data as *const f32).add(i),
        (false, 16) => *(data as *const i16).add(i) as f32 / 32768.0,
        (false, 24) => { let p = data.add(i * 3); ((*p as i32) << 8 | (*p.add(1) as i32) << 16 | (*p.add(2) as i32) << 24) as f32 / 2147483648.0 }
        (false, _) => *(data as *const i32).add(i) as f32 / 2147483648.0,
    }
}

// ---------- the signature (SongRec's algorithm) ----------
pub struct Peak { pass: u32, magnitude: u16, bin: u16 }
pub struct Signature { samples: u32, bands: [Vec<Peak>; 4] }

struct Fft { tw: Vec<(f32, f32)>, rev: Vec<usize> }
impl Fft {
    fn new(n: usize) -> Self {
        let bits = n.trailing_zeros();
        Fft { tw: (0..n / 2).map(|k| { let a = -2.0 * PI * k as f32 / n as f32; (a.cos(), a.sin()) }).collect(), rev: (0..n).map(|i| i.reverse_bits() >> (usize::BITS - bits)).collect() }
    }
    // power spectrum |X[k]|², k = 0..=n/2, of a real input
    fn power(&self, x: &[f32], out: &mut [f32]) {
        let n = x.len();
        let mut re: Vec<f32> = self.rev.iter().map(|&r| x[r]).collect();
        let mut im = vec![0.0f32; n];
        let mut len = 2;
        while len <= n {
            let step = n / len;
            for start in (0..n).step_by(len) {
                for k in 0..len / 2 {
                    let (c, s) = self.tw[k * step];
                    let (a, b) = (start + k, start + k + len / 2);
                    let (tr, ti) = (re[b] * c - im[b] * s, re[b] * s + im[b] * c);
                    re[b] = re[a] - tr; im[b] = im[a] - ti; re[a] += tr; im[a] += ti;
                }
            }
            len *= 2;
        }
        for k in 0..=n / 2 { out[k] = re[k] * re[k] + im[k] * im[k]; }
    }
}

pub fn signature(pcm: &[f32]) -> Signature {
    let window: Vec<f32> = (0..2048).map(|i| 0.5 * (1.0 - (2.0 * PI * (i + 1) as f32 / 2049.0).cos())).collect();
    let fft = Fft::new(2048);
    let mut ring = [0i16; 2048];
    let mut ring_i = 0usize;
    let mut ffts = vec![[0.0f32; 1025]; 256];
    let mut spread = vec![[0.0f32; 1025]; 256];
    let (mut fi, mut si, mut done) = (0u8, 0u8, 0u32);
    let mut sig = Signature { samples: pcm.len() as u32, bands: Default::default() };
    let (mut frame, mut power) = (vec![0.0f32; 2048], [0.0f32; 1025]);
    let s16: Vec<i16> = pcm.iter().map(|v| (v * 32768.0).clamp(-32768.0, 32767.0) as i16).collect();
    for chunk in s16.chunks_exact(128) {
        // FFT of the last 2048 samples, Hann-windowed
        ring[ring_i..ring_i + 128].copy_from_slice(chunk);
        ring_i = (ring_i + 128) & 2047;
        for (i, w) in window.iter().enumerate() { frame[i] = ring[(i + ring_i) & 2047] as f32 * w; }
        fft.power(&frame, &mut power);
        for (o, p) in ffts[fi as usize].iter_mut().zip(power.iter()) { *o = (p / (1 << 17) as f32).max(1e-10); }
        fi = fi.wrapping_add(1);
        // spread peaks over neighbouring bins, then over the previous 1, 3 and 6 FFTs
        let mut cur = ffts[fi.wrapping_sub(1) as usize];
        for p in 0..=1022 { cur[p] = cur[p].max(cur[p + 1]).max(cur[p + 2]); }
        spread[si as usize] = cur;
        for p in 0..=1024 { for back in [1u8, 3, 6] { let f = &mut spread[si.wrapping_sub(back) as usize]; f[p] = f[p].max(cur[p]); } }
        si = si.wrapping_add(1);
        done += 1;
        if done < 46 { continue; }
        // peaks: local maxima in frequency and time, 46 FFTs back
        let f46 = &ffts[fi.wrapping_sub(46) as usize];
        let s49 = &spread[si.wrapping_sub(49) as usize];
        for bin in 10..=1014usize {
            if f46[bin] < 1.0 / 64.0 || f46[bin] < s49[bin - 1] { continue; }
            let mut near = 0.0f32;
            for o in [-10i32, -7, -4, -3, 1, 2, 5, 8] { near = near.max(s49[(bin as i32 + o) as usize]); }
            if f46[bin] <= near { continue; }
            let mut around = near;
            for o in [-53i32, -45, 165, 172, 179, 186, 193, 200, 214, 221, 228, 235, 242, 249] { around = around.max(spread[((si as i32 + o) & 255) as usize][bin - 1]); }
            if f46[bin] <= around { continue; }
            let mag = |v: f32| v.ln().max(1.0 / 64.0) * 1477.3 + 6144.0;
            let (m, before, after) = (mag(f46[bin]), mag(f46[bin - 1]), mag(f46[bin + 1]));
            let v1 = m * 2.0 - before - after;
            let v2 = (after - before) * 32.0 / v1;
            let corrected = ((bin as i32 * 64) + v2 as i32) as u16;
            let hz = corrected as f32 * (16000.0 / 2.0 / 1024.0 / 64.0);
            let band = match hz as i32 { 250..=519 => 0, 520..=1449 => 1, 1450..=3499 => 2, 3500..=5500 => 3, _ => continue };
            sig.bands[band].push(Peak { pass: done - 46, magnitude: m as u16, bin: corrected });
        }
    }
    sig
}

fn crc32(data: &[u8]) -> u32 {
    let mut c = !0u32;
    for &b in data { c ^= b as u32; for _ in 0..8 { c = if c & 1 != 0 { 0xEDB88320 ^ (c >> 1) } else { c >> 1 }; } }
    !c
}
pub(crate) fn base64(data: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(data.len() * 4 / 3 + 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 { s.push(if i <= c.len() { A[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' }); }
    }
    s
}

impl Signature {
    pub fn encode(&self) -> Vec<u8> {
        let mut b: Vec<u8> = Vec::new();
        let u = |b: &mut Vec<u8>, v: u32| b.extend_from_slice(&v.to_le_bytes());
        for v in [0xcafe2580, 0, 0, 0x94119c00, 0, 0, 0, 3 << 27, 0, 0, self.samples + (16000.0 * 0.24) as u32, (15 << 19) + 0x40000, 0x40000000, 0] { u(&mut b, v); }
        for (band, peaks) in self.bands.iter().enumerate() {
            if peaks.is_empty() { continue; }
            let mut p: Vec<u8> = Vec::new();
            let mut last = 0u32;
            for k in peaks {
                if k.pass - last >= 255 { p.push(0xff); p.extend_from_slice(&k.pass.to_le_bytes()); last = k.pass; }
                p.push((k.pass - last) as u8);
                p.extend_from_slice(&k.magnitude.to_le_bytes());
                p.extend_from_slice(&k.bin.to_le_bytes());
                last = k.pass;
            }
            u(&mut b, 0x60030040 + band as u32);
            u(&mut b, p.len() as u32);
            b.extend_from_slice(&p);
            b.resize(b.len().div_ceil(4) * 4, 0);
        }
        let size = (b.len() - 48) as u32;
        b[8..12].copy_from_slice(&size.to_le_bytes());
        b[52..56].copy_from_slice(&size.to_le_bytes());
        let crc = crc32(&b[8..]);
        b[4..8].copy_from_slice(&crc.to_le_bytes());
        b
    }
}

fn uuid(seed: u64) -> String {
    let mut x = seed ^ 0x9E37_79B9_7F4A_7C15;
    let mut hex = String::new();
    for i in 0..32 {
        if [8, 12, 16, 20].contains(&i) { hex.push('-'); }
        x ^= x << 13; x ^= x >> 7; x ^= x << 17;
        hex.push(char::from_digit((x & 15) as u32, 16).unwrap());
    }
    hex
}

fn shazam(sig: &Signature) -> Option<Heard> {
    if sig.bands.iter().all(Vec::is_empty) { return None; }
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_millis() as u64;
    let body = serde_json::json!({
        "geolocation": {"altitude": 300, "latitude": 45, "longitude": 2},
        "signature": {"samplems": sig.samples as u64 * 1000 / 16000, "timestamp": now, "uri": format!("data:audio/vnd.shazam.sig;base64,{}", base64(&sig.encode()))},
        "timestamp": now, "timezone": "Europe/Paris"
    });
    let url = format!("https://amp.shazam.com/discovery/v5/en/US/android/-/tag/{}/{}?sync=true&webv3=true&sampling=true&connected=&shazamapiversion=v3&sharehub=true&video=v3", uuid(now).to_uppercase(), uuid(now.rotate_left(17)));
    let r = ureq::post(&url).timeout(Duration::from_secs(8))
        .set("User-Agent", "Dalvik/2.1.0 (Linux; U; Android 5.0.2; VS980 4G Build/LRX22G)")
        .set("Content-Language", "en_US").set("Content-Type", "application/json")
        .send_string(&body.to_string()).ok()?.into_string().ok()?;
    let v: serde_json::Value = serde_json::from_str(&r).ok()?;
    let t = &v["track"];
    let title = t["title"].as_str()?.to_owned();
    Some(Heard { title, artist: t["subtitle"].as_str().unwrap_or_default().to_owned(), cover: t["images"]["coverart"].as_str().unwrap_or_default().to_owned() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fft_power_matches_a_plain_dft() {
        let x: Vec<f32> = (0..64).map(|i| ((i * 7 % 13) as f32 - 6.0) * 0.3).collect();
        let mut out = [0.0f32; 33];
        Fft::new(64).power(&x, &mut out);
        for k in [0usize, 1, 5, 32] {
            let (mut re, mut im) = (0.0f64, 0.0f64);
            for (n, v) in x.iter().enumerate() { let a = -2.0 * std::f64::consts::PI * (k * n) as f64 / 64.0; re += *v as f64 * a.cos(); im += *v as f64 * a.sin(); }
            assert!(((re * re + im * im) as f32 - out[k]).abs() < 1e-2 * (1.0 + out[k]), "bin {k}");
        }
    }

    #[test]
    fn encoding_has_a_valid_header_and_checksum() {
        assert_eq!(crc32(b"123456789"), 0xCBF43926);
        assert_eq!(base64(b"Man"), "TWFu");
        assert_eq!(base64(b"Ma"), "TWE=");
        // a tone sweep gives peaks in several bands
        let pcm: Vec<f32> = (0..5 * RATE).map(|i| { let t = i as f32 / RATE as f32; 0.4 * (2.0 * PI * (400.0 + 900.0 * (t * 0.7).sin().abs()) * t).sin() + 0.2 * (2.0 * PI * 2200.0 * t).sin() * ((t * 6.0).sin() > 0.0) as u8 as f32 }).collect();
        let sig = signature(&pcm);
        assert!(sig.bands.iter().map(Vec::len).sum::<usize>() > 10);
        let b = sig.encode();
        assert_eq!(u32::from_le_bytes(b[0..4].try_into().unwrap()), 0xcafe2580);
        assert_eq!(u32::from_le_bytes(b[4..8].try_into().unwrap()), crc32(&b[8..]));
        assert_eq!(u32::from_le_bytes(b[8..12].try_into().unwrap()) as usize, b.len() - 48);
        assert_eq!(b.len() % 4, 0);
    }

    // Plays nothing itself: run while a song plays on this PC. cargo test --features vip -- --ignored hears
    #[test]
    #[ignore]
    fn hears_what_this_pc_is_playing() {
        let e = start();
        let h = e.result.as_ref().unwrap().recv().unwrap().expect("no match");
        println!("{} — {} ({})", h.title, h.artist, h.cover);
    }
}
