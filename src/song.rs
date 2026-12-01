//! VIP build only: "what song is this?". The screen dims like a snipping tool, you pick the area that names the
//! song (a title, a thumbnail caption, a player), an analysis animation sweeps the screen while Windows OCR reads
//! the area, and the free iTunes catalogue finds the track: the Japanese/original store gives the match and
//! artwork, the US store gives the official romanized title, MyMemory gives an English meaning. With no text it
//! falls back to what is playing on this PC (Windows media session). No keys, no paid services.
use crate::{over, text, Language, SongCard, Txt};
use std::{
    sync::mpsc::{channel, Receiver, Sender},
    time::{Duration, Instant},
};
use windows::{
    Graphics::Imaging::*,
    Media::Control::GlobalSystemMediaTransportControlsSessionManager,
    Media::Ocr::OcrEngine,
    Storage::Streams::{DataReader, DataWriter, InMemoryRandomAccessStream},
    Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Dwm::DwmFlush, Gdi::*},
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

const ACCENT: [f32; 3] = [0.45, 0.86, 0.9];

// ---------- the lookup (runs on its own thread) ----------
enum Progress {
    Lines(Vec<[f32; 4]>), // OCR word boxes in region pixels
    Step(usize),          // 0 listen, 1 read, 2 catalogue, 3 romanize, 4 artwork: step done
    Done(Option<SongCard>),
}

fn enc(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}
fn get(url: &str) -> Option<String> {
    ureq::get(url).timeout(Duration::from_secs(7)).call().ok()?.into_string().ok()
}
fn get_bytes(url: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    std::io::Read::read_to_end(&mut ureq::get(url).timeout(Duration::from_secs(7)).call().ok()?.into_reader(), &mut out).ok()?;
    Some(out)
}
fn script(s: &str) -> &'static str {
    let has = |a: u32, b: u32| s.chars().any(|c| (a..=b).contains(&(c as u32)));
    if has(0x3040, 0x30ff) { "ja" } else if has(0xac00, 0xd7af) || has(0x1100, 0x11ff) { "ko" } else if has(0x4e00, 0x9fff) { "zh" } else if has(0x0400, 0x04ff) { "ru" } else { "" }
}

// Every installed OCR language reads the area; the reading with the most real characters wins
// (a Japanese engine finds kana and kanji where a Latin one sees noise).
fn ocr(px: &[u8], w: u32, h: u32) -> (String, Vec<[f32; 4]>) {
    let run = || -> windows::core::Result<(String, Vec<[f32; 4]>)> {
        let writer = DataWriter::new()?;
        writer.WriteBytes(px)?;
        let bitmap = SoftwareBitmap::CreateCopyFromBuffer(&writer.DetachBuffer()?, BitmapPixelFormat::Bgra8, w as i32, h as i32)?;
        let languages = OcrEngine::AvailableRecognizerLanguages()?;
        let mut best = (0usize, String::new(), Vec::new());
        for i in 0..languages.Size()? {
            let Ok(engine) = OcrEngine::TryCreateFromLanguage(&languages.GetAt(i)?) else { continue };
            let Ok(result) = engine.RecognizeAsync(&bitmap)?.get() else { continue };
            let (mut lines, mut boxes) = (Vec::new(), Vec::new());
            let all = result.Lines()?;
            for l in 0..all.Size()? {
                let line = all.GetAt(l)?;
                lines.push(line.Text()?.to_string());
                let words = line.Words()?;
                for k in 0..words.Size()? {
                    let r = words.GetAt(k)?.BoundingRect()?;
                    boxes.push([r.X, r.Y, r.Width, r.Height]);
                }
            }
            // Japanese/Chinese OCR separates every character with a space: join them back (Latin words keep theirs)
        let cjk = |c: char| (c as u32) >= 0x2e80;
        let joined = lines.join(" ");
        let chars: Vec<char> = joined.chars().collect();
        let text: String = chars.iter().enumerate().filter(|&(i, &c)| !(c == ' ' && i > 0 && i + 1 < chars.len() && (cjk(chars[i - 1]) || cjk(chars[i + 1])))).map(|(_, &c)| c).collect();
            let score: usize = text.chars().map(|c| if (c as u32) > 0x2e80 { 3 } else if c.is_alphanumeric() { 1 } else { 0 }).sum();
            if score > best.0 { best = (score, text, boxes); }
        }
        Ok((best.1, best.2))
    };
    run().unwrap_or_default()
}

fn now_playing() -> Option<String> {
    let session = GlobalSystemMediaTransportControlsSessionManager::RequestAsync().ok()?.get().ok()?.GetCurrentSession().ok()?;
    let props = session.TryGetMediaPropertiesAsync().ok()?.get().ok()?;
    let (title, artist) = (props.Title().ok()?.to_string(), props.Artist().ok()?.to_string());
    (!title.is_empty()).then(|| format!("{artist} {title}"))
}

fn artwork(url: &str) -> Option<(u32, u32, Vec<u8>)> {
    let jpg = get_bytes(&url.replace("100x100bb", "300x300bb"))?;
    let decode = || -> windows::core::Result<Vec<u8>> {
        let stream = InMemoryRandomAccessStream::new()?;
        let writer = DataWriter::CreateDataWriter(&stream)?;
        writer.WriteBytes(&jpg)?;
        writer.StoreAsync()?.get()?;
        writer.FlushAsync()?.get()?;
        writer.DetachStream()?;
        stream.Seek(0)?;
        let decoder = BitmapDecoder::CreateAsync(&stream)?.get()?;
        let transform = BitmapTransform::new()?;
        transform.SetScaledWidth(160)?;
        transform.SetScaledHeight(160)?;
        transform.SetInterpolationMode(BitmapInterpolationMode::Fant)?;
        let data = decoder.GetPixelDataTransformedAsync(BitmapPixelFormat::Bgra8, BitmapAlphaMode::Premultiplied, &transform, ExifOrientationMode::IgnoreExifOrientation, ColorManagementMode::DoNotColorManage)?.get()?;
        Ok(data.DetachPixelData()?.to_vec())
    };
    decode().ok().filter(|p| p.len() == 160 * 160 * 4).map(|p| (160, 160, p))
}

// letters and digits only, lowercased: for "is this title inside that clue" checks
fn norm(s: &str) -> String { s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect() }
fn base(t: &str) -> String { t.split(['(', '[', '（']).next().unwrap_or(t).trim().to_owned() }

// A video or tab title made searchable: the part in 「」 or quotes is the song, the rest is noise
fn clean_title(t: &str) -> String {
    for (a, b) in [('「', '」'), ('『', '』'), ('"', '"'), ('“', '”')] {
        if let (Some(i), Some(j)) = (t.find(a), t.rfind(b)) {
            if j > i + a.len_utf8() {
                let song = &t[i + a.len_utf8()..j];
                let artist = t[..i].trim().trim_end_matches(['-', '–', '|', '/']).trim();
                return format!("{artist} {song}").trim().to_owned();
            }
        }
    }
    let mut t = t.to_owned();
    for noise in [" - YouTube", " - Spotify", " - Google Chrome", " - Microsoft Edge", " - Opera", " - Brave", " — Mozilla Firefox", "Official Music Video", "Official Video", "Music Video", "Official Audio", "Lyric Video", "Lyrics", "(MV)", "[MV]", "MV", "歌詞"] {
        t = t.replace(noise, " ");
    }
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    t.replace("( )", "").replace("()", "").replace("[ ]", "").replace("[]", "").split_whitespace().collect::<Vec<_>>().join(" ")
}

// Titles of visible windows that look like media (YouTube/Spotify tabs, players)
fn window_titles() -> Vec<String> {
    unsafe extern "system" fn visit(h: HWND, data: LPARAM) -> BOOL {
        let out = &mut *(data as *mut Vec<String>);
        if IsWindowVisible(h) == 0 { return 1; }
        let mut buf = [0u16; 512];
        let n = GetWindowTextW(h, buf.as_mut_ptr(), 512).max(0) as usize;
        let t = String::from_utf16_lossy(&buf[..n]);
        if ["YouTube", "Spotify", "SoundCloud", "Apple Music", "Deezer", "TIDAL", "VLC", "foobar2000", "Winamp"].iter().any(|k| t.contains(k)) { out.push(clean_title(&t)); }
        1
    }
    let mut out: Vec<String> = Vec::new();
    unsafe { EnumWindows(Some(visit), &mut out as *mut Vec<String> as LPARAM); }
    out.into_iter().filter(|t| t.chars().count() >= 3).take(4).collect()
}

fn search(query: &str) -> Option<serde_json::Value> {
    let query: String = query.chars().take(90).collect();
    let lang = script(&query);
    let store = match lang { "ja" => "JP", "ko" => "KR", "zh" => "TW", "ru" => "RU", _ => "US" };
    let search = |country: &str| -> Option<serde_json::Value> {
        let body = get(&format!("https://itunes.apple.com/search?term={}&entity=song&limit=5&country={country}", enc(&query)))?;
        // prefer the studio track: live, remix, instrumental or bracketed versions rank lower, then shorter names
        let results=serde_json::from_str::<serde_json::Value>(&body).ok()?["results"].as_array()?.clone();
        results.into_iter().min_by_key(|r| {
            let name=r["trackName"].as_str().unwrap_or_default().to_lowercase();
            let penalty=["live","remix","instrumental","ver.","version","acoustic","karaoke","(","["].iter().filter(|w| name.contains(*w)).count();
            penalty*1000+name.chars().count()
        })
    };
    search(store).or_else(|| search("US"))
}

// The clue confirms the match when the track's own title is inside it (not just the artist's name).
fn confirmed(clue: &str, hit: &serde_json::Value) -> bool {
    let title = norm(&base(hit["trackName"].as_str().unwrap_or_default()));
    title.chars().count() >= 2 && norm(clue).contains(&title)
}

fn card(hit: &serde_json::Value, tx: &Sender<Progress>) -> SongCard {
    let _ = tx.send(Progress::Step(2));
    let s = |k: &str| hit[k].as_str().unwrap_or_default().to_owned();
    let (original, artist, apple, art_url) = (s("trackName"), s("artistName"), s("trackViewUrl"), s("artworkUrl100"));
    // the US store lists Japanese/Korean/... tracks under their official romanized names
    let romaji = hit["trackId"].as_u64()
        .and_then(|id| get(&format!("https://itunes.apple.com/lookup?id={id}&country=US")))
        .and_then(|b| serde_json::from_str::<serde_json::Value>(&b).ok())
        .and_then(|v| v["results"][0]["trackName"].as_str().map(str::to_owned))
        .unwrap_or_else(|| original.clone());
    let src = script(&original);
    let english = if src.is_empty() { String::new() } else {
        get(&format!("https://api.mymemory.translated.net/get?q={}&langpair={src}|en", enc(&original)))
            .and_then(|b| serde_json::from_str::<serde_json::Value>(&b).ok())
            .and_then(|v| v["responseData"]["translatedText"].as_str().map(str::to_owned))
            .filter(|t| !t.eq_ignore_ascii_case(&romaji))
            .unwrap_or_default()
    };
    let _ = tx.send(Progress::Step(3));
    let art = artwork(&art_url);
    let _ = tx.send(Progress::Step(4));
    let q = format!("{artist} {}", base(&romaji));
    SongCard {
        romaji, english, original, artist, art,
        links: [format!("https://www.youtube.com/results?search_query={}", enc(&q)), format!("https://open.spotify.com/search/{}", enc(&q)), apple],
    }
}

// Clues in order: the text read on screen, what is playing on this PC, the titles of media windows. The first
// clue whose match is confirmed (its title appears in the clue) wins; otherwise the best guess, preferring what
// is playing over a bare artist name read on screen.
// What the audio fingerprint heard, as a catalogue entry: the iTunes match when its title agrees (romanized title,
// artwork, Apple link), otherwise Shazam's own title and cover.
fn heard_card(h: &crate::listen::Heard, tx: &Sender<Progress>) -> SongCard {
    let clue = format!("{} {}", h.artist, h.title);
    let hit = search(&clue).filter(|hit| confirmed(&clue, hit)).unwrap_or_else(|| serde_json::json!({
        "trackName": h.title, "artistName": h.artist, "artworkUrl100": h.cover,
        "trackViewUrl": format!("https://music.apple.com/search?term={}", enc(&clue)),
    }));
    card(&hit, tx)
}

fn lookup_clues(ocr: &str, tx: &Sender<Progress>) -> Option<SongCard> {
    // (priority for a best guess: 0 what is playing, 1 a media window, 2 text read on screen; clue)
    let mut clues: Vec<(u8, String)> = Vec::new();
    if ocr.trim().chars().count() >= 2 { clues.push((2, ocr.trim().to_owned())); }
    if let Some(p) = now_playing() { clues.push((0, clean_title(&p))); }
    clues.extend(window_titles().into_iter().map(|t| (1, t)));
    let mut guess: Option<(u8, serde_json::Value)> = None;
    for (rank, clue) in &clues {
        let Some(hit) = search(clue) else { continue };
        if confirmed(clue, &hit) { return Some(card(&hit, tx)); }
        if guess.as_ref().is_none_or(|(r, _)| rank < r) { guess = Some((*rank, hit)); }
    }
    guess.map(|(_, hit)| card(&hit, tx))
}

#[allow(dead_code)]
fn lookup(query: &str, tx: &Sender<Progress>) -> Option<SongCard> {
    search(query).map(|hit| card(&hit, tx))
}

fn start(px: Vec<u8>, w: u32, h: u32, heard: Option<Receiver<Option<crate::listen::Heard>>>) -> Receiver<Progress> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        unsafe { let _ = RoInitialize(RO_INIT_MULTITHREADED); }
        let shot = px.clone();
        // small captions read better a little larger
        let (px, w, h, k) = if w * h < 300 * 120 { (upscale(&px, w, h), w * 2, h * 2, 2.0) } else { (px.clone(), w, h, 1.0) };
        let (sw, sh) = if k > 1.0 { (w / 2, h / 2) } else { (w, h) };
        let (text, boxes) = ocr(&px, w, h);
        let _ = tx.send(Progress::Lines(boxes.into_iter().map(|b| [b[0] / k, b[1] / k, b[2] / k, b[3] / k]).collect()));
        let _ = tx.send(Progress::Step(1));
        // the audio fingerprint is the strongest clue; the screen and the media session are the fallback
        let heard = heard.and_then(|r| r.recv_timeout(Duration::from_secs(20)).ok().flatten());
        let _ = tx.send(Progress::Step(0));
        let card = match &heard { Some(h) => Some(heard_card(h, &tx)), None => lookup_clues(&text, &tx) };
        // neither the sound nor the text found it: let Google Lens look at the picture (an artist, a cover…)
        if card.is_none() { lens(&shot, sw, sh); }
        let _ = tx.send(Progress::Done(card));
    });
    rx
}
fn jpeg(px: &[u8], w: u32, h: u32) -> Option<Vec<u8>> {
    let encode = || -> windows::core::Result<Vec<u8>> {
        let stream = InMemoryRandomAccessStream::new()?;
        let encoder = BitmapEncoder::CreateAsync(BitmapEncoder::JpegEncoderId()?, &stream)?.get()?;
        encoder.SetPixelData(BitmapPixelFormat::Bgra8, BitmapAlphaMode::Ignore, w, h, 96.0, 96.0, px)?;
        encoder.FlushAsync()?.get()?;
        let size = stream.Size()? as u32;
        let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0)?)?;
        reader.LoadAsync(size)?.get()?;
        let mut out = vec![0u8; size as usize];
        reader.ReadBytes(&mut out)?;
        Ok(out)
    };
    encode().ok()
}

// Opens Google Lens on the scanned area in the default browser: a local page that posts the picture to Lens's
// upload form (the same one its "search by image" box uses), then is deleted.
// shortcut: relies on Lens's web upload form, if Google changes it the page just shows Lens's home.
fn lens(px: &[u8], w: u32, h: u32) {
    let Some(jpg) = jpeg(px, w, h) else { return };
    let page = std::env::temp_dir().join("gota-lens.html");
    let html = format!(r#"<!doctype html><meta charset="utf-8"><title>Google Lens</title><body style="background:#111;color:#ddd;font:16px system-ui;display:grid;place-items:center;height:90vh">Google Lens…
<form id="f" method="POST" enctype="multipart/form-data" action="https://lens.google.com/v3/upload?ep=ccm&st={}"><input type="file" name="encoded_image" id="i" hidden></form>
<script>const b=atob("{}"),u=new Uint8Array(b.length);for(let k=0;k<b.length;k++)u[k]=b.charCodeAt(k);const d=new DataTransfer();d.items.add(new File([u],"gota.jpg",{{type:"image/jpeg"}}));i.files=d.files;f.submit();</script>"#,
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis()), crate::listen::base64(&jpg));
    if std::fs::write(&page, html).is_err() { return; }
    if crate::files::open_url(&page.to_string_lossy()) {
        // the browser has read it by then; the screenshot does not linger in %TEMP%
        std::thread::spawn(move || { std::thread::sleep(Duration::from_secs(20)); let _ = std::fs::remove_file(page); });
    }
}

fn upscale(px: &[u8], w: u32, h: u32) -> Vec<u8> {
    let mut out = vec![0u8; (w * h * 16) as usize];
    for y in 0..h * 2 { for x in 0..w * 2 {
        let s = (((y / 2) * w + x / 2) * 4) as usize;let d = ((y * w * 2 + x) * 4) as usize;
        out[d..d + 4].copy_from_slice(&px[s..s + 4]);
    }}
    out
}

// ---------- the overlay: pick an area, then watch it being analysed ----------
#[derive(Default)]
struct Pick { start: Option<(i32, i32)>, now: (i32, i32), done: bool, cancel: bool }
thread_local! { static PICK: std::cell::RefCell<Pick> = std::cell::RefCell::new(Pick::default()); }

unsafe extern "system" fn overlay_proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let xy = || ((lp & 0xffff) as i16 as i32, ((lp >> 16) & 0xffff) as i16 as i32);
    match m {
        WM_LBUTTONDOWN => { PICK.with(|p| { let mut p = p.borrow_mut(); p.start = Some(xy()); p.now = xy(); }); SetCapture(h); 0 }
        WM_MOUSEMOVE => { PICK.with(|p| p.borrow_mut().now = xy()); 0 }
        WM_LBUTTONUP => { ReleaseCapture(); PICK.with(|p| { let mut p = p.borrow_mut(); p.now = xy(); p.done = true; }); 0 }
        WM_RBUTTONUP => { PICK.with(|p| p.borrow_mut().cancel = true); 0 }
        WM_KEYDOWN if wp as u16 == VK_ESCAPE => { PICK.with(|p| p.borrow_mut().cancel = true); 0 }
        WM_SETCURSOR => { SetCursor(LoadCursorW(std::ptr::null_mut(), IDC_CROSS)); 1 }
        _ => DefWindowProcW(h, m, wp, lp),
    }
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] { [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t] }
fn rgb(p: u32) -> [f32; 3] { [((p >> 16) & 255) as f32 / 255.0, ((p >> 8) & 255) as f32 / 255.0, (p & 255) as f32 / 255.0] }
fn pack(c: [f32; 3]) -> u32 { let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0) as u32; 0xff00_0000 | q(c[0]) << 16 | q(c[1]) << 8 | q(c[2]) }

struct Frame { px: Vec<u32>, w: i32, h: i32 }
impl Frame {
    fn rect(&mut self, r: [i32; 4], c: [f32; 3], a: f32) {
        for y in r[1].max(0)..r[3].min(self.h) { for x in r[0].max(0)..r[2].min(self.w) { over(&mut self.px[(y * self.w + x) as usize], c, a); } }
    }
    fn text(&mut self, t: &Txt, x: i32, y: i32, c: [f32; 3], a: f32) {
        for ty in 0..t.h { for tx in 0..t.w {
            let (px, py) = (x + tx, y + ty);
            if px < 0 || py < 0 || px >= self.w || py >= self.h { continue; }
            let m = t.a[(ty * t.w + tx) as usize];
            if m > 0 { over(&mut self.px[(py * self.w + px) as usize], c, a * m as f32 / 255.0); }
        }}
    }
    // a row of rounded bars following the live sound level, newest in the middle, mirrored outwards
    fn wave(&mut self, hist: &mut [f32; 48], level: f32, cx: i32, cy: i32, s: f32, a: f32) {
        hist.copy_within(0..47, 1);
        hist[0] = level;
        let (bw, gap) = ((3.0 * s).max(2.0) as i32, (4.0 * s).max(3.0) as i32);
        for i in 0..24 {
            let v = (hist[i] * 0.75 + hist[(i + 1).min(47)] * 0.25) * (1.0 - i as f32 / 30.0);
            let hh = ((2.0 + 26.0 * v.sqrt()) * s) as i32;
            for side in [-1, 1] {
                let x = cx + side * (i as i32 * (bw + gap) + gap / 2) - if side < 0 { bw } else { 0 };
                self.rect([x, cy - hh, x + bw, cy + hh], ACCENT, a * (0.9 - i as f32 / 40.0));
            }
        }
    }
    // corner brackets around a box, drawn in as `grow` goes 0 -> 1
    fn brackets(&mut self, b: [i32; 4], grow: f32, c: [f32; 3], a: f32, s: i32) {
        let l = (((b[2] - b[0]).min(b[3] - b[1]) / 3).max(6) as f32 * grow) as i32;
        for (x, y, dx, dy) in [(b[0], b[1], 1, 1), (b[2], b[1], -1, 1), (b[0], b[3], 1, -1), (b[2], b[3], -1, -1)] {
            let (x0, x1) = if dx > 0 { (x, x + l) } else { (x - l, x) };
            let (y0, y1) = if dy > 0 { (y, y + l) } else { (y - l, y) };
            self.rect([x0, if dy > 0 { y } else { y - s }, x1, if dy > 0 { y + s } else { y }], c, a);
            self.rect([if dx > 0 { x } else { x - s }, y0, if dx > 0 { x + s } else { x }, y1], c, a);
        }
    }
}

unsafe fn present(h: HWND, f: &Frame) {
    let dc = GetDC(h);
    let mut bi: BITMAPINFO = std::mem::zeroed();
    bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    bi.bmiHeader.biWidth = f.w; bi.bmiHeader.biHeight = -f.h; bi.bmiHeader.biPlanes = 1; bi.bmiHeader.biBitCount = 32;
    SetDIBitsToDevice(dc, 0, 0, f.w as u32, f.h as u32, 0, 0, 0, f.h as u32, f.px.as_ptr() as *const _, &bi, DIB_RGB_COLORS);
    ReleaseDC(h, dc);
}

unsafe fn capture(r: RECT) -> Vec<u32> {
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    let screen = GetDC(std::ptr::null_mut());
    let dc = CreateCompatibleDC(screen);
    let (bmp, bits) = crate::dib(dc, w, h);
    let old = SelectObject(dc, bmp);
    BitBlt(dc, 0, 0, w, h, screen, r.left, r.top, SRCCOPY | CAPTUREBLT);
    GdiFlush();
    let px = std::slice::from_raw_parts(bits as *const u32, (w * h) as usize).iter().map(|p| p | 0xff00_0000).collect();
    SelectObject(dc, old); DeleteObject(bmp); DeleteDC(dc); ReleaseDC(std::ptr::null_mut(), screen);
    px
}

/// Runs the whole capture: returns the card to show (None when cancelled; a card with empty fields when nothing
/// was found, so the result card can say so).
pub fn find(mon: RECT, language: Language, scale: f32) -> Option<Option<SongCard>> {
    unsafe {
        let (w, h) = (mon.right - mon.left, mon.bottom - mon.top);
        let shot = capture(mon);
        let mut ears = crate::listen::start();
        let dim: Vec<u32> = shot.iter().map(|&p| pack(mix(rgb(p), [0.02, 0.03, 0.05], 0.68))).collect();
        let cls: Vec<u16> = "GotaSong\0".encode_utf16().collect();
        let hi = windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(std::ptr::null());
        let wc = WNDCLASSW { lpfnWndProc: Some(overlay_proc), hInstance: hi, lpszClassName: cls.as_ptr(), ..std::mem::zeroed() };
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW, cls.as_ptr(), cls.as_ptr(), WS_POPUP | WS_VISIBLE, mon.left, mon.top, w, h, std::ptr::null_mut(), std::ptr::null_mut(), hi, std::ptr::null());
        if hwnd.is_null() { return None; }
        SetForegroundWindow(hwnd);
        PICK.with(|p| *p.borrow_mut() = Pick::default());
        let s = scale.max(1.0);
        let hint = text(language.tr("Escuchando… · si ves el nombre, selecciónalo · clic para seguir · Esc para salir"), 15.0 * s, 600);
        let steps: Vec<Txt> = ["Escuchando el audio", "Leyendo la pantalla", "Buscando en el catálogo", "Romanizando el título", "Portada y enlaces"].iter().map(|t| text(language.tr(t), 13.0 * s, 600)).collect();
        let mut f = Frame { px: dim.clone(), w, h };
        let mut wave = [0.0f32; 48];
        let started = Instant::now();
        let mut msg: MSG = std::mem::zeroed();
        // ---- 1. pick
        let area = loop {
            while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 { TranslateMessage(&msg); DispatchMessageW(&msg); }
            let p = PICK.with(|p| (p.borrow().start, p.borrow().now, p.borrow().done, p.borrow().cancel));
            if p.3 { DestroyWindow(hwnd); return None; }
            f.px.copy_from_slice(&dim);
            let t = started.elapsed().as_secs_f32();
            f.text(&hint, (w - hint.w) / 2, (40.0 * s) as i32, [1.0; 3], (t * 4.0).min(1.0) * 0.92);
            f.wave(&mut wave, ears.level(), w / 2, (40.0 * s) as i32 + hint.h + (34.0 * s) as i32, s, (t * 4.0).min(1.0));
            if let Some(a) = p.0 {
                let r = [a.0.min(p.1 .0), a.1.min(p.1 .1), a.0.max(p.1 .0), a.1.max(p.1 .1)];
                for y in r[1].max(0)..r[3].min(h) { let i = (y * w) as usize; f.px[i + r[0].max(0) as usize..i + r[2].min(w) as usize].copy_from_slice(&shot[i + r[0].max(0) as usize..i + r[2].min(w) as usize]); }
                f.brackets(r, 1.0, ACCENT, 0.95, (2.0 * s) as i32);
                if p.2 { break if r[2] - r[0] < 12 || r[3] - r[1] < 8 { [0, 0, w, h] } else { r }; }
            } else if p.2 { break [0, 0, w, h]; }
            present(hwnd, &f);
            DwmFlush();
        };
        // ---- 2. analyse
        let (aw, ah) = ((area[2] - area[0]).max(1), (area[3] - area[1]).max(1));
        let mut crop = Vec::with_capacity((aw * ah * 4) as usize);
        for y in area[1]..area[3] { for x in area[0]..area[2] { crop.extend_from_slice(&shot[(y * w + x) as usize].to_le_bytes()); } }
        let rx = start(crop, aw as u32, ah as u32, ears.result.take());
        let t0 = Instant::now();
        let (mut boxes, mut steps_done, mut found, mut done_at): (Vec<[f32; 4]>, [Option<f32>; 5], Option<Option<SongCard>>, Option<f32>) = (Vec::new(), [None; 5], None, None);
        let mut lines_at = 0.0;
        loop {
            while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 { TranslateMessage(&msg); DispatchMessageW(&msg); }
            if PICK.with(|p| p.borrow().cancel) { DestroyWindow(hwnd); return None; }
            let t = t0.elapsed().as_secs_f32();
            while let Ok(p) = rx.try_recv() {
                match p {
                    Progress::Lines(b) => { boxes = b; lines_at = t; }
                    Progress::Step(i) => { steps_done[i] = Some(t); }
                    Progress::Done(card) => { found = Some(card); for d in steps_done.iter_mut() { d.get_or_insert(t); } }
                }
            }
            if found.is_some() && done_at.is_none() && t > 2.2 { done_at = Some(t); }
            let outro = done_at.map_or(0.0, |d| ((t - d) / 0.45).min(1.0));
            if outro >= 1.0 { break; }
            // the screen comes back to normal, and one clean line of light reads it top to bottom (then keeps
            // passing, fainter, until the lookup answers); a faint grid trails right behind the line
            let undim = (t / 0.3).min(1.0);
            for (o, (&a, &b)) in f.px.iter_mut().zip(dim.iter().zip(shot.iter())) { *o = if undim >= 1.0 { b } else { pack(mix(rgb(a), rgb(b), undim)) }; }
            let pass = t / 1.3;let k = pass.fract();let strength = if pass < 1.0 { 1.0 } else { 0.45 };
            let line = (k * k * (3.0 - 2.0 * k)) * (h as f32 + 60.0 * s) - 30.0 * s;
            let trail = 70.0 * s;let grid = (18.0 * s).max(8.0) as i32;
            for y in ((line - trail) as i32).max(0)..(line as i32 + 2).min(h) {
                let d = line - y as f32;
                let fade = if d < 0.0 { 1.0 + d / 2.0 } else { (1.0 - d / trail).max(0.0).powi(2) };
                let row = (y * w) as usize;let on_row = y % grid == 0;
                for x in 0..w {
                    let i = row + x as usize;
                    let mut a = 0.10 * fade;
                    if on_row || x % grid == 0 { a += 0.10 * fade; }
                    if d.abs() < 1.2 * s { a = 0.85; }
                    if a > 0.004 { over(&mut f.px[i], ACCENT, a * strength * (1.0 - outro)); }
                }
            }
            // the chosen area: a fine frame and corner marks, nothing over its pixels
            let edge = [area[0] - 4, area[1] - 4, area[2] + 4, area[3] + 4];
            for (r, a) in [([edge[0], edge[1], edge[2], edge[1] + 1], 0.5), ([edge[0], edge[3] - 1, edge[2], edge[3]], 0.5), ([edge[0], edge[1], edge[0] + 1, edge[3]], 0.5), ([edge[2] - 1, edge[1], edge[2], edge[3]], 0.5)] {
                f.rect(r, ACCENT, a * (1.0 - outro));
            }
            f.brackets(edge, 1.0, ACCENT, 0.95 * (1.0 - outro), (2.0 * s) as i32);
            // the words it found, framed one after another
            for (i, b) in boxes.iter().enumerate() {
                let grow = ((t - lines_at - i as f32 * 0.04) / 0.25).clamp(0.0, 1.0);
                if grow <= 0.0 { continue; }
                let r = [area[0] + b[0] as i32 - 2, area[1] + b[1] as i32 - 2, area[0] + (b[0] + b[2]) as i32 + 2, area[1] + (b[1] + b[3]) as i32 + 2];
                f.brackets(r, grow, [1.0, 0.95, 0.6], 0.95 * (1.0 - outro), (1.5 * s).max(1.0) as i32);
            }
            // the steps, each ticking off as the lookup advances
            let (sx, mut sy) = (((w as f32) * 0.5 - 120.0 * s) as i32, (115.0 * s) as i32);
            for (i, label) in steps.iter().enumerate() {
                let appear = ((t - 0.25 - i as f32 * 0.35) / 0.3).clamp(0.0, 1.0) * (1.0 - outro);
                if appear <= 0.0 { sy += (26.0 * s) as i32; continue; }
                let ok = steps_done[i].map_or(0.0, |d| ((t - d) / 0.25).clamp(0.0, 1.0));
                let dot = (6.0 * s) as i32;let cy = sy + label.h / 2;
                let pulse = 0.5 + 0.5 * (t * 8.0 + i as f32).sin();
                f.rect([sx, cy - dot / 2, sx + dot, cy + dot / 2], mix(ACCENT, [0.45, 0.95, 0.55], ok), appear * if ok > 0.0 { 1.0 } else { 0.4 + 0.6 * pulse });
                f.text(label, sx + (16.0 * s) as i32, sy, [1.0; 3], appear * (0.55 + 0.45 * ok));
                sy += (26.0 * s) as i32;
            }
            // near the top, clear of the taskbar: the live sound while it listens, then the steps
            let listening = 1.0 - steps_done[0].map_or(0.0, |d| ((t - d) / 0.4).min(1.0));
            if listening > 0.0 { f.wave(&mut wave, ears.level(), w / 2, (70.0 * s) as i32, s, listening * (1.0 - outro)); }
            if outro > 0.0 { f.rect([area[0], area[1], area[2], area[3]], [1.0; 3], 0.5 * (1.0 - outro) * (1.0 - outro)); }
            present(hwnd, &f);
            DwmFlush();
        }
        DestroyWindow(hwnd);
        found
    }
}

#[cfg(test)]
mod tests {
    #[test]
    #[ignore = "needs the Japanese OCR pack and the network"]
    fn japanese_title_on_screen_is_read_and_found() {
        unsafe { let _ = super::RoInitialize(super::RO_INIT_MULTITHREADED); }
        let t = crate::text("あの夢をなぞって YOASOBI", 36.0, 700);
        let (w, h) = (t.w as u32 + 40, t.h as u32 + 40);
        let mut px = vec![0u8; (w * h * 4) as usize];
        for y in 0..t.h { for x in 0..t.w { let m = t.a[(y * t.w + x) as usize]; let i = (((y as u32 + 20) * w + x as u32 + 20) * 4) as usize; px[i..i + 4].copy_from_slice(&[m, m, m, 255]); } }
        for i in (3..px.len()).step_by(4) { px[i] = 255; }
        let (text, _) = super::ocr(&px, w, h);
        eprintln!("OCR: {text:?}");
        let (tx, _rx) = std::sync::mpsc::channel();
        let card = super::lookup_clues(&text, &tx).expect("found");
        eprintln!("{} | {} | {}", card.romaji, card.original, card.artist);
        assert!(card.original.contains("あの夢をなぞって"));
    }
    #[test]
    fn the_scanned_area_becomes_a_jpeg_for_lens() {
        unsafe { let _ = super::RoInitialize(super::RO_INIT_MULTITHREADED); }
        let px: Vec<u8> = (0..64 * 48).flat_map(|i| [(i % 64 * 4) as u8, (i / 64 * 5) as u8, 90, 255]).collect();
        let jpg = super::jpeg(&px, 64, 48).expect("encoded");
        assert_eq!(&jpg[..2], &[0xFF, 0xD8]);
        std::fs::write(std::env::temp_dir().join("gota-lens-test.jpg"), &jpg).unwrap();
    }

    #[test]
    fn video_titles_become_searchable_clues() {
        assert_eq!(super::clean_title("YOASOBI「あの夢をなぞって」Official Music Video - YouTube"), "YOASOBI あの夢をなぞって");
        assert_eq!(super::clean_title("Idol - YOASOBI (Official Music Video) - YouTube"), "Idol - YOASOBI");
    }
    #[test]
    #[ignore = "uses the network"]
    fn a_bare_artist_is_only_a_guess_but_the_video_title_confirms() {
        let artist_only = super::search("YOASOBI").expect("found");
        assert!(!super::confirmed("YOASOBI", &artist_only));
        let clue = super::clean_title("YOASOBI「あの夢をなぞって」Official Music Video - YouTube");
        let hit = super::search(&clue).expect("found");
        assert!(super::confirmed(&clue, &hit), "{:?}", hit["trackName"]);
    }
    #[test]
    fn windows_ocr_reads_text_drawn_on_screen() {
        unsafe { let _ = super::RoInitialize(super::RO_INIT_MULTITHREADED); }
        let t = crate::text("YOASOBI Idol", 40.0, 700);
        let (w, h) = (t.w as u32 + 40, t.h as u32 + 40);
        let mut px = vec![0u8; (w * h * 4) as usize];
        for y in 0..t.h { for x in 0..t.w {
            let m = t.a[(y * t.w + x) as usize];
            let i = (((y as u32 + 20) * w + x as u32 + 20) * 4) as usize;
            px[i..i + 4].copy_from_slice(&[m, m, m, 255]);
        }}
        for i in (3..px.len()).step_by(4) { px[i] = 255; }
        let (text, boxes) = super::ocr(&px, w, h);
        eprintln!("OCR: {text:?} boxes={}", boxes.len());
        assert!(text.to_uppercase().contains("YOASOBI") && !boxes.is_empty());
    }
    // network: run with `cargo test --features vip -- --ignored song_lookup`
    #[test]
    #[ignore = "uses the network"]
    fn song_lookup_finds_romanized_title_and_artwork() {
        let (tx, _rx) = std::sync::mpsc::channel();
        let card = super::lookup("あの夢をなぞって YOASOBI", &tx).expect("found");
        eprintln!("{} | {} | {} | {} | art={} | {}", card.romaji, card.english, card.original, card.artist, card.art.is_some(), card.links[0]);
        assert_eq!(card.artist, "YOASOBI");
        assert!(card.romaji.to_lowercase().contains("ano yume"));
        assert!(card.art.is_some() && card.links[0].contains("youtube.com"));
    }
}
