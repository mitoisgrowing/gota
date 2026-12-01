// Gota: an ink drop hidden on a screen edge. Bring the cursor close and it swells out of the edge into one
// squishy button; the wheel swaps buttons, a click empties RAM like RAMMap and the button turns into the % freed.
// Hold the ink to pick the drop up and throw it: it flies where you aim and splashes into that edge.
// Everything is drawn on the CPU into one layered window (no GPU context, no browser): a few MB of RAM.
#![windows_subsystem = "windows"]
#![allow(non_snake_case)]

mod disk;
mod display;
mod files;
mod performance;
mod ink_web;
mod attention;
mod language;
#[cfg(feature = "vip")]
mod song;
#[cfg(feature = "vip")]
mod listen;
use language::Language;
static UI_LANGUAGE: AtomicU8 = AtomicU8::new(0);

use std::{
    ffi::c_void,
    mem::{size_of, zeroed},
    os::windows::{process::CommandExt, ffi::OsStrExt},
    ptr::{null, null_mut},
    sync::{
        atomic::{AtomicU8, Ordering},
        Arc,
    },
    time::Instant,
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Dwm::*, Gdi::*},
    Security::*,
    System::{LibraryLoader::*, Memory::*, SystemInformation::*, Threading::*},
    UI::{Accessibility::*, HiDpi::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
};

#[link(name = "ntdll")]
extern "system" {
    fn NtSetSystemInformation(class: i32, info: *const c_void, len: u32) -> i32;
}

// ---------- layout (logical px, scaled by DPI and the size setting). n = out of the edge, a = along it ----------
const PW: f32 = 84.0; // how far the open drop stands out of the edge
const BTN: f32 = 22.0; // half a button
const PITCH: f32 = 70.0; // carousel step along the edge
#[cfg(not(feature = "vip"))]
const NB: usize = 9;
#[cfg(feature = "vip")]
const NB: usize = 10;
const PL: f32 = 104.0; // drop length along the edge: one button plus its page dots
const SW: f32 = 236.0; // settings card, screen width
const SH: f32 = 230.0; // settings card, screen height
const LANG_Y: f32 = 206.0; // centre of the EN/ES switch on the settings card: 14 px above the ink edge
const M: f32 = 56.0; // window margin (bounce, splashes)
const PROXIMITY: f32 = 180.0; // logical px: gentle discovery before touching the edge
const GRAVITY: f32 = 1500.0; // logical px/s²: a thrown drop arcs and falls like a ball
const CORNER_ZONE: f32 = 150.0; // logical px: a landing this close to a top corner nests in the corner
const PEEK: f32 = 12.0; // how far the ink shows when the cursor comes close
const HOLD: f32 = 0.35; // long press on the ink (s) to pick the drop up
const TIP_AFTER: f32 = 0.6; // hover this long (s) and a liquid label says what the button does
const TRAY_MSG: u32 = WM_APP + 1;
static TASKBAR_CREATED: std::sync::OnceLock<u32> = std::sync::OnceLock::new();

// one accent per item, shown only on its page dot: clean all, standby, working sets, settings, quit
#[cfg(not(feature = "vip"))]
const COL: [[f32; 3]; NB] = [[0.45, 0.86, 0.66], [0.98, 0.78, 0.3], [0.47, 0.73, 0.97], [0.72, 0.64, 0.97], [0.3,0.82,0.85], [0.95, 0.42, 0.42], [0.98,0.68,0.4], [0.52,0.72,1.0], [0.8,0.64,0.94]];
#[cfg(feature = "vip")]
const COL: [[f32; 3]; NB] = [[0.45, 0.86, 0.66], [0.98, 0.78, 0.3], [0.47, 0.73, 0.97], [0.72, 0.64, 0.97], [0.3,0.82,0.85], [0.95, 0.42, 0.42], [0.98,0.68,0.4], [0.52,0.72,1.0], [0.8,0.64,0.94], [0.45,0.86,0.9]];
#[cfg(not(feature = "vip"))]
const ICON: [usize; NB] = [0,2,1,3,12,6,13,14,15];
#[cfg(feature = "vip")]
const ICON: [usize; NB] = [0,2,1,3,12,6,13,14,15,16];
const KIND: [usize; 3] = [0, 2, 1]; // purge() kind per cleaning button
#[cfg(not(feature = "vip"))]
const TIPS: [&str; NB] = ["Limpiar toda la RAM", "Vaciar caché en espera", "Aligerar apps abiertas", "Ajustes", "Rendimiento", "Salir de Gota", "Comprimir o extraer", "Pantalla estirada", "Analizar disco"];
#[cfg(feature = "vip")]
const TIPS: [&str; NB] = ["Limpiar toda la RAM", "Vaciar caché en espera", "Aligerar apps abiertas", "Ajustes", "Rendimiento", "Salir de Gota", "Comprimir o extraer", "Pantalla estirada", "Analizar disco", "¿Qué canción es?"];

// What the song finder found (VIP build); empty strings when nothing matched.
struct SongCard {
    romaji: String,
    english: String,
    original: String,
    artist: String,
    art: Option<(u32, u32, Vec<u8>)>, // premultiplied BGRA
    links: [String; 3],               // YouTube search, Spotify search, Apple Music
}
// settings tiles: theme, size, games, start with Windows
const SET_ICON: [usize; 4] = [7, 8, 9, 10];
const SIZES: [(&str, f32); 6] = [("Normal",1.0),("Grande",1.25),("Enorme",1.5),("Titán",1.75),("Gigante",2.0),("Colosal",2.5)];
const GAMES: [&str; 3] = ["Permitir", "Retraso", "Nunca"];
const NSET: usize = 4;
// the big menu (right click): every button in a column, drag to reorder
const OV_W: f32 = 236.0;
const OV_HEAD: f32 = 44.0;
const OV_ROW: f32 = 44.0;
const OV_FOOT: f32 = 58.0;
// "order": the carousel's buttons by position; unknown or repeated ids are dropped, missing ones go last
fn parse_order(nums: &[f32]) -> [usize; NB] {
    let mut order: Vec<usize> = Vec::with_capacity(NB);
    for &v in nums { let i = v as usize; if v >= 0.0 && i < NB && !order.contains(&i) { order.push(i); } }
    for i in 0..NB { if !order.contains(&i) { order.push(i); } }
    order.try_into().unwrap()
}

#[derive(Clone, Copy)]
struct Theme {
    ink: [f32; 3],
    rimk: f32, // hairline light (+) or shade (-) on the ink's edge
    face: [f32; 3],
    lip: [f32; 3],
    glyph: [f32; 3],
    text: [f32; 3],
}
const THEMES: [(&str, Theme); 16] = [
    ("Tinta", Theme { ink: [0.012, 0.012, 0.014], rimk: 0.2, face: [0.96, 0.96, 0.95], lip: [0.62, 0.62, 0.65], glyph: [0.07, 0.07, 0.08], text: [0.96, 0.96, 0.95] }),
    ("Leche", Theme { ink: [0.95, 0.95, 0.94], rimk: -0.12, face: [0.1, 0.1, 0.11], lip: [0.42, 0.42, 0.45], glyph: [0.97, 0.97, 0.96], text: [0.08, 0.08, 0.09] }),
    ("Matcha", Theme { ink: [0.1, 0.15, 0.11], rimk: 0.18, face: [0.93, 0.95, 0.84], lip: [0.56, 0.63, 0.46], glyph: [0.12, 0.2, 0.13], text: [0.93, 0.95, 0.84] }),
    ("Sakura", Theme { ink: [0.98, 0.87, 0.9], rimk: -0.12, face: [0.27, 0.12, 0.17], lip: [0.62, 0.4, 0.47], glyph: [0.99, 0.88, 0.91], text: [0.3, 0.13, 0.19] }),
    ("Azul noche", palette([0.025,0.06,0.16],[0.88,0.94,1.0],[0.35,0.5,0.72],[0.04,0.1,0.23],0.18)),
    ("Lavanda", palette([0.78,0.73,0.94],[0.18,0.12,0.3],[0.48,0.4,0.64],[0.98,0.96,1.0],-0.12)),
    ("Cereza", palette([0.3,0.025,0.08],[1.0,0.89,0.91],[0.68,0.38,0.45],[0.3,0.025,0.08],0.18)),
    ("Coral", palette([0.98,0.46,0.39],[0.2,0.055,0.045],[0.64,0.25,0.2],[1.0,0.95,0.92],-0.12)),
    ("Melocotón", palette([1.0,0.81,0.66],[0.26,0.12,0.07],[0.67,0.43,0.29],[1.0,0.96,0.91],-0.12)),
    ("Miel", palette([0.32,0.19,0.025],[1.0,0.88,0.58],[0.68,0.5,0.2],[0.25,0.14,0.02],0.18)),
    ("Limón", palette([0.94,0.92,0.52],[0.19,0.2,0.055],[0.55,0.55,0.25],[1.0,1.0,0.89],-0.12)),
    ("Menta", palette([0.68,0.93,0.81],[0.045,0.22,0.16],[0.32,0.62,0.49],[0.91,1.0,0.96],-0.12)),
    ("Turquesa", palette([0.025,0.22,0.25],[0.76,0.98,0.96],[0.3,0.6,0.61],[0.025,0.18,0.2],0.18)),
    ("Cielo", palette([0.7,0.86,0.99],[0.06,0.17,0.29],[0.36,0.56,0.73],[0.95,0.98,1.0],-0.12)),
    ("Grafito", palette([0.15,0.17,0.2],[0.9,0.92,0.95],[0.48,0.52,0.58],[0.1,0.12,0.15],0.18)),
    ("Ciruela", palette([0.19,0.055,0.22],[0.98,0.87,1.0],[0.57,0.35,0.62],[0.22,0.06,0.26],0.18)),
];
const fn palette(ink: [f32;3],face: [f32;3],lip: [f32;3],glyph: [f32;3],rimk: f32) -> Theme {
    Theme { ink,face,lip,glyph,text:face,rimk }
}

fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

// ---------- memory purge (same system calls RAMMap uses) ----------
fn privileges() {
    unsafe {
        let mut tok: HANDLE = null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut tok) == 0 {
            return;
        }
        for name in ["SeProfileSingleProcessPrivilege", "SeIncreaseQuotaPrivilege"] {
            let mut tp: TOKEN_PRIVILEGES = zeroed();
            tp.PrivilegeCount = 1;
            tp.Privileges[0].Attributes = SE_PRIVILEGE_ENABLED;
            if LookupPrivilegeValueW(null(), w(name).as_ptr(), &mut tp.Privileges[0].Luid) != 0 {
                AdjustTokenPrivileges(tok, 0, &tp, 0, null_mut(), null_mut());
            }
        }
        CloseHandle(tok);
    }
}

// SystemMemoryListInformation (80): 2 empty working sets, 3 flush modified list, 4 purge standby list
fn memlist(cmd: i32) -> bool {
    unsafe { NtSetSystemInformation(80, &cmd as *const i32 as *const c_void, 4) >= 0 }
}

// kind 0: everything (working sets, system file cache, modified list, standby list); 1 working sets; 2 standby
fn purge(kind: usize) -> bool {
    privileges();
    match kind {
        1 => memlist(2),
        2 => memlist(4),
        _ => {
            let working = memlist(2);
            let cache = unsafe { SetSystemFileCacheSize(usize::MAX, usize::MAX, 0) != 0 };
            let modified = memlist(3);
            let standby = memlist(4);
            working && cache && modified && standby
        }
    }
}

fn mem() -> (f64, f64) {
    unsafe {
        let mut m: MEMORYSTATUSEX = zeroed();
        m.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
        if GlobalMemoryStatusEx(&mut m) == 0 || m.ullTotalPhys == 0 {
            return (0.0, 1.0);
        }
        (m.ullTotalPhys.saturating_sub(m.ullAvailPhys) as f64, m.ullTotalPhys as f64)
    }
}

// ---------- start with Windows: an elevated logon task, so there is no UAC prompt at boot ----------
// System tools are run by absolute path: an elevated process must never pick up a look-alike from its own folder.
fn system_tool(name:&str) -> std::path::PathBuf {
    let mut buf=[0u16;260];
    let n=unsafe {windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW(buf.as_mut_ptr(),buf.len() as u32)} as usize;
    std::path::PathBuf::from(String::from_utf16_lossy(&buf[..n.min(buf.len())])).join(name)
}
fn schtasks(args: &[&str]) -> bool {
    std::process::Command::new(system_tool("schtasks.exe")).args(args).creation_flags(0x0800_0000).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status().is_ok_and(|s| s.success())
}
fn task_enabled(xml:&[u8]) -> bool {
    let xml=String::from_utf8_lossy(xml).replace('\0',"");
    xml.contains("<Task") && !xml.contains("<Enabled>false</Enabled>")
}
fn task_xml() -> Option<String> {
    std::process::Command::new(system_tool("schtasks.exe")).args(["/Query","/TN","GotaRAM","/XML"])
        .creation_flags(0x0800_0000).output().ok()
        .filter(|out| out.status.success())
        .map(|out| String::from_utf8_lossy(&out.stdout).replace('\0',""))
}
fn autostart_get() -> bool {
    task_xml().is_some_and(|xml| task_enabled(xml.as_bytes()))
}
// The elevated task runs a copy in Program Files: only administrators can replace it there.
fn installed_exe() -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var_os("ProgramW6432").or_else(|| std::env::var_os("ProgramFiles")).unwrap_or_else(|| "C:\\Program Files".into())).join("Gota").join("Gota.exe")
}
fn xml_escape(s:&str) -> String {s.replace('&',"&amp;").replace('<',"&lt;").replace('>',"&gt;").replace('"',"&quot;")}
fn autostart_set(on:bool) -> bool {
    // versions before 0.7 kept a copy in the user-writable %LOCALAPPDATA%: never leave it behind
    if let Some(local)=std::env::var_os("LOCALAPPDATA") {let _=std::fs::remove_file(std::path::Path::new(&local).join("Gota").join("Gota.exe"));}
    if !on {return !autostart_get() || schtasks(&["/Delete","/F","/TN","GotaRAM"]);}
    let Ok(exe)=std::env::current_exe() else {return false;};
    let target=installed_exe();
    if exe!=target {
        let Some(folder)=target.parent() else {return false;};
        if std::fs::create_dir_all(folder).and_then(|_| std::fs::copy(&exe,&target)).is_err() {return false;}
    }
    let user=format!("{}\\{}",std::env::var("USERDOMAIN").unwrap_or_default(),std::env::var("USERNAME").unwrap_or_default());
    let xml=format!(r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <Triggers><LogonTrigger><Enabled>true</Enabled><UserId>{user}</UserId></LogonTrigger></Triggers>
  <Principals><Principal id="Author"><UserId>{user}</UserId><LogonType>InteractiveToken</LogonType><RunLevel>HighestAvailable</RunLevel></Principal></Principals>
  <Settings><MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy><DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries><StopIfGoingOnBatteries>false</StopIfGoingOnBatteries><StartWhenAvailable>true</StartWhenAvailable><ExecutionTimeLimit>PT0S</ExecutionTimeLimit><Enabled>true</Enabled></Settings>
  <Actions Context="Author"><Exec><Command>{cmd}</Command><WorkingDirectory>{dir}</WorkingDirectory></Exec></Actions>
</Task>"#,user=xml_escape(&user),cmd=xml_escape(&target.display().to_string()),dir=xml_escape(&target.parent().map(|p|p.display().to_string()).unwrap_or_default()));
    let file=std::env::temp_dir().join(format!("gota-task-{}.xml",std::process::id()));
    let mut bytes=vec![0xFF,0xFE];
    for unit in xml.encode_utf16() {bytes.extend_from_slice(&unit.to_le_bytes());}
    if std::fs::write(&file,bytes).is_err() {return false;}
    let ok=schtasks(&["/Create","/F","/TN","GotaRAM","/XML",&file.display().to_string()]);
    let _=std::fs::remove_file(&file);
    ok
}

// Removes everything Gota leaves on the machine: the logon task, the Program Files copy and the settings.
fn uninstall() {
    let _=autostart_set(false);
    let target=installed_exe();
    let running=std::env::current_exe().is_ok_and(|e| e==target);
    if running {
        let path:Vec<u16>=target.as_os_str().encode_wide().chain(Some(0)).collect();
        unsafe {windows_sys::Win32::Storage::FileSystem::MoveFileExW(path.as_ptr(),null(),windows_sys::Win32::Storage::FileSystem::MOVEFILE_DELAY_UNTIL_REBOOT);}
    } else {
        let _=std::fs::remove_file(&target);
        if let Some(folder)=target.parent() {let _=std::fs::remove_dir(folder);}
    }
    let _=std::fs::remove_dir_all(cfg());
    if let Some(local)=std::env::var_os("LOCALAPPDATA") {let _=std::fs::remove_dir_all(std::path::Path::new(&local).join("Gota"));}
}

fn startup_job(change:Option<bool>) -> std::sync::mpsc::Receiver<Result<bool,()>> {
    let (tx,rx)=std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let result=match change {
            Some(on) => autostart_set(on).then_some(on).ok_or(()),
            None => {
                let on=autostart_get();
                if on && task_xml().is_some_and(|xml| xml.to_ascii_lowercase().contains("\\appdata\\")) {let _=autostart_set(true);}
                Ok(on)
            }
        };
        let _=tx.send(result);
    });
    rx
}

// ---------- game guards ----------
fn screen_rects()->Vec<RECT> {
    unsafe extern "system" fn visit(h:HMONITOR,_:HDC,_:*mut RECT,data:LPARAM)->BOOL {
        (*(data as *mut Vec<RECT>)).push(monitor_rect(h));1
    }
    let mut result=Vec::new();
    unsafe {EnumDisplayMonitors(null_mut(),null(),Some(visit),&mut result as *mut _ as LPARAM);}
    result
}
fn desktop_bounds(screens:&[RECT],fallback:RECT)->RECT {
    screens.iter().copied().reduce(|a,b| RECT {left:a.left.min(b.left),top:a.top.min(b.top),right:a.right.max(b.right),bottom:a.bottom.max(b.bottom)}).unwrap_or(fallback)
}
fn edge_probe(r:RECT,edge:usize,point:POINT)->POINT {
    match edge {0=>POINT {x:r.left-1,y:point.y},1=>POINT {x:r.right,y:point.y},
        2=>POINT {x:point.x,y:r.top-1},_=>POINT {x:point.x,y:r.bottom}}
}
fn edge_distances(r:RECT,x:f32,y:f32,screens:&[RECT])->[f32;4] {
    let point=POINT {x:(x as i32).clamp(r.left,r.right-1),y:(y as i32).clamp(r.top,r.bottom-1)};
    let mut distances=[x-r.left as f32,r.right as f32-x,y-r.top as f32,r.bottom as f32-y];
    for (edge,distance) in distances.iter_mut().enumerate() {
        if screens.iter().any(|&other| on_monitor(other,edge_probe(r,edge,point))) {*distance=f32::INFINITY;}
    }
    distances
}
fn trace_flight(screens:&[RECT],mut monitor:RECT,mut from:(f32,f32),to:(f32,f32))->(RECT,Option<(usize,POINT)>) {
    for _ in 0..=screens.len() {
        let Some((edge,hit))=flight_hit(monitor,from,to) else {return (monitor,None)};
        let probe=edge_probe(monitor,edge,hit);
        if let Some(next)=screens.iter().copied().find(|&r| on_monitor(r,probe)) {
            monitor=next;from=(probe.x as f32,probe.y as f32);
        } else {return (monitor,Some((edge,hit)));}
    }
    (monitor,None)
}

fn work_rect(hm: HMONITOR) -> RECT {
    unsafe {
        let mut mi: MONITORINFO = zeroed(); mi.cbSize = size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(hm,&mut mi); mi.rcWork
    }
}
// Reserve a quiet strip above the taskbar, including auto-hidden taskbars.
fn dock_area(mut work:RECT,dpi:f32)->RECT {
    let gap=(72.0*dpi).min((work.bottom-work.top).max(1) as f32*0.2).round() as i32;
    work.bottom-=gap;work
}
fn dock_work_rect(hm:HMONITOR)->RECT {
    let (mut x,mut y)=(96,96);
    unsafe {GetDpiForMonitor(hm,MDT_EFFECTIVE_DPI,&mut x,&mut y);}
    dock_area(work_rect(hm),x as f32/96.0)
}
fn monitor_name(hm: HMONITOR) -> String {
    unsafe {
        let mut mi: MONITORINFOEXW = zeroed(); mi.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        GetMonitorInfoW(hm,&mut mi as *mut _ as *mut MONITORINFO);
        let count = mi.szDevice.iter().position(|&c| c==0).unwrap_or(mi.szDevice.len());
        String::from_utf16_lossy(&mi.szDevice[..count])
    }
}
fn resolve_monitor(name: &str, anchor: POINT) -> HMONITOR {
    struct Search<'a> { name: &'a str, found: HMONITOR }
    unsafe extern "system" fn visit(hm: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
        let search = &mut *(data as *mut Search<'_>);
        if monitor_name(hm) == search.name { search.found=hm; 0 } else { 1 }
    }
    unsafe {
        let mut search = Search { name,found:null_mut() };
        if !name.is_empty() { EnumDisplayMonitors(null_mut(),null(),Some(visit),&mut search as *mut _ as LPARAM); }
        if search.found.is_null() { MonitorFromPoint(anchor,MONITOR_DEFAULTTONEAREST) } else { search.found }
    }
}
fn visible_scale(dpi: f32, zoom: f32, r: RECT) -> f32 {
    (dpi*zoom).min(((r.right-r.left-24).max(1) as f32)/SW)
        .min(((r.bottom-r.top-24).max(1) as f32)/SH).max(0.1)
}

fn monitor_rect(hm: HMONITOR) -> RECT {
    unsafe {
        let mut mi: MONITORINFO = zeroed();
        mi.cbSize = size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(hm, &mut mi);
        mi.rcMonitor
    }
}

// 0 desktop, 1 a fullscreen-windowed game (or busy/presentation), 2 exclusive D3D fullscreen (never draw over it)
fn fs_state() -> u8 {
    unsafe {
        let mut st: QUERY_USER_NOTIFICATION_STATE = 0;
        if SHQueryUserNotificationState(&mut st) == 0 {
            if st == 3 {
                return 2;
            }
            if st == 2 || st == 4 {
                return 1;
            }
        }
        let fg = GetForegroundWindow();
        if fg.is_null() {
            return 0;
        }
        let mut cls = [0u16; 32];
        let n = GetClassNameW(fg, cls.as_mut_ptr(), 32).max(0) as usize;
        if ["Progman", "WorkerW", "Shell_TrayWnd"].iter().any(|c| c.encode_utf16().eq(cls[..n].iter().copied())) {
            return 0;
        }
        if (GetWindowLongW(fg, GWL_STYLE) as u32 & WS_CAPTION) == WS_CAPTION {
            return 0; // normal (even maximized) windows have a caption
        }
        let mut wr: RECT = zeroed();
        GetWindowRect(fg, &mut wr);
        let r = monitor_rect(MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST));
        (wr.left <= r.left && wr.top <= r.top && wr.right >= r.right && wr.bottom >= r.bottom) as u8
    }
}

// the cursor belongs to something else right now: a drag, or a game steering the camera (it hides or locks it)
fn grabbed() -> bool {
    unsafe {
        if GetAsyncKeyState(VK_LBUTTON as i32) < 0 || GetAsyncKeyState(VK_RBUTTON as i32) < 0 {
            return true;
        }
        let mut ci: CURSORINFO = zeroed();
        ci.cbSize = size_of::<CURSORINFO>() as u32;
        if GetCursorInfo(&mut ci) != 0 && ci.flags & CURSOR_SHOWING == 0 {
            return true;
        }
        let mut clip: RECT = zeroed();
        GetClipCursor(&mut clip);
        clip.right-clip.left <= 4 && clip.bottom-clip.top <= 4
    }
}

// ---------- drawing helpers ----------
#[derive(Clone, Copy)]
struct Sp {
    x: f32,
    v: f32,
    t: f32,
    k: f32,
    c: f32,
}
impl Sp {
    fn new(x: f32, k: f32, c: f32) -> Self {
        Sp { x, v: 0.0, t: x, k, c }
    }
    fn step(&mut self, dt: f32) -> bool {
        let before = (self.x, self.v);
        let n = (dt * 240.0).ceil().max(1.0) as i32;
        let h = dt / n as f32;
        for _ in 0..n {
            let a = self.k * (self.t - self.x) - self.c * self.v;
            self.v += a * h;
            self.x += self.v * h;
        }
        let moving = (self.t - self.x).abs() > 2e-3 || self.v.abs() > 2e-2;
        if !moving {
            self.x = self.t;
            self.v = 0.0;
        }
        before != (self.x, self.v)
    }
}

fn sd_box(px: f32, py: f32, hx: f32, hy: f32, r: f32) -> f32 {
    let qx = px.abs() - hx + r;
    let qy = py.abs() - hy + r;
    let (ax, ay) = (qx.max(0.0), qy.max(0.0));
    (ax * ax + ay * ay).sqrt() + qx.max(qy).min(0.0) - r
}

fn smin(a: f32, b: f32, k: f32) -> f32 {
    let h = (0.5 + 0.5 * (b - a) / k).clamp(0.0, 1.0);
    b + (a - b) * h - k * h * (1.0 - h)
}

fn len(x: f32, y: f32) -> f32 {
    (x * x + y * y).sqrt()
}

fn seg(x: f32, y: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let (px, py, dx, dy) = (x - ax, y - ay, bx - ax, by - ay);
    let h = ((px * dx + py * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
    len(px - dx * h, py - dy * h)
}

fn rim(d: f32, s: f32) -> f32 {
    (-((d / s + 1.2) / 1.1).powi(2)).exp()
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

// One material for the dock and palette droplets: flat ink with a subtle rim.
fn ink_color(d: f32,_nx: f32,_ny: f32,s: f32,theme: &Theme) -> [f32;3] {
    let e=theme.rimk*0.28*rim(d,s);
    [(theme.ink[0]+e).clamp(0.0,1.0),(theme.ink[1]+e).clamp(0.0,1.0),(theme.ink[2]+e).clamp(0.0,1.0)]
}

// ink: the theme's flat colour with one hairline on the edge, so it reads on any wallpaper
fn ink(d: f32, nx: f32, ny: f32, s: f32, th: &Theme) -> u32 {
    if d >= 0.5 {
        return 0;
    }
    let cov = (0.5 - d).min(1.0);
    let color=ink_color(d,nx,ny,s,th);
    let ch=|v:f32| (v*cov*255.0) as u32;
    ((cov*255.0) as u32)<<24 | ch(color[0])<<16 | ch(color[1])<<8 | ch(color[2])
}

fn rot(x: f32, y: f32, an: f32) -> (f32, f32) {
    let (c, s) = (an.cos(), an.sin());
    (x * c + y * s, -x * s + y * c)
}

// line icons on a 24-unit grid centred at 0: distance to the stroke's centre line.
// h is the hover spring (0 rest, 1 hovered, overshoots): every glyph has its own little Japanese-style move.
fn icon(i: usize, x: f32, y: f32, h: f32) -> f32 {
    let ring = |x: f32, y: f32, cx: f32, cy: f32, r: f32| (len(x - cx, y - cy) - r).abs();
    match i {
        // a music note inside scan brackets; the brackets close in on hover
        16 => {
            let note=(len(x+2.5,y-4.0)-2.6).abs().min(seg(x,y,0.1,4.0,0.1,-5.5)).min(seg(x,y,0.1,-5.5,4.0,-3.5));
            let o=9.5+0.9*h;let l=3.2; // the scan marks open outward on hover, never over the note
            let corners=[(-1.0,-1.0),(1.0,-1.0),(-1.0,1.0),(1.0,1.0)].iter().map(|&(sx,sy):&(f32,f32)| seg(x,y,sx*o,sy*o,sx*(o-l),sy*o).min(seg(x,y,sx*o,sy*o,sx*o,sy*(o-l)))).fold(1e9,f32::min);
            note.min(corners)
        }
        // play: a wide rounded frame with a filled triangle that nudges forward on hover
        17 => {
            let px=x-0.8*h;
            let frame=sd_box(x,y,10.0,7.2,3.4).abs();
            // signed distance to the triangle (negative inside); offset by the stroke so it renders filled
            let tri=[((-2.4,-3.8),(4.2,0.0)),((4.2,0.0),(-2.4,3.8)),((-2.4,3.8),(-2.4,-3.8))].iter()
                .map(|&((ax,ay),(bx,by)):&((f32,f32),(f32,f32))| {let (dx,dy)=(bx-ax,by-ay);((px-ax)*dy-(y-ay)*dx)/len(dx,dy)}).fold(f32::MIN,f32::max);
            frame.min(tri+1.7)
        }
        // three stacked sound arcs, widest on top, slightly tilted; they widen on hover
        18 => {
            let (x,y)=rot(x,y,-0.1);
            [(-5.8,8.6),(0.0,7.0),(5.4,5.2)].iter().map(|&(mid,half):&(f32,f32)| {
                let (half,r)=(half+0.6*h,15.0);let cy=mid+r;
                if x.abs()<half && y<cy {(len(x,y-cy)-r).abs()} else {len(x.abs()-half,y-(cy-(r*r-half*half).sqrt()))}
            }).fold(1e9,f32::min)
        }
        // two beamed notes; they bob on hover
        19 => {
            let b=0.8*h;
            let heads=(len(x+4.0,y-5.0-b)-2.3).max(-1.0).min((len(x-4.5,y-3.5)-2.3).max(-1.0));
            let stems=seg(x,y,-1.9,5.0-b,-1.9,-6.0-b).min(seg(x,y,6.6,3.5,6.6,-7.5));
            heads.min(stems).min(seg(x,y,-1.9,-6.0-b,6.6,-7.5))
        }
        15 => {
            let (x,y)=rot(x,y,h*0.15);let ring=(len(x,y)-9.0).abs();
            ring.min(seg(x,y,0.0,0.0,0.0,-9.0)).min(seg(x,y,0.0,0.0,7.5,5.0)).min(seg(x,y,0.0,0.0,-7.5,5.0))
        }
        13 => {
            let (x,y)=rot(x,y,h*0.12);
            let outline=sd_box(x,y,7.5,9.0,2.0).abs();
            outline.min(seg(x,y,0.0,-7.0,0.0,4.0)).min(sd_box(x,y-6.0,2.2,1.5,0.7).abs())
        }
        14 => {
            let (x,y)=(x/(1.0+0.08*h),y/(1.0-0.06*h));
            sd_box(x,y,10.0,7.0,1.7).abs().min(seg(x,y,-4.0,10.0,4.0,10.0)).min(seg(x,y,0.0,7.0,0.0,10.0))
        }
        12 => {
            (0..3).map(|i| {let x0=(i as f32-1.0)*6.0;let top= -3.0-i as f32*3.0-h*1.5;seg(x,y,x0,7.0,x0,top)}).fold(1e9,f32::min)
        }
        // a drop: hops up and stretches tall
        0 => {
            let j = (h * std::f32::consts::PI).sin(); // up while the spring rises, squash as it overshoots and lands
            let (x, y) = (x / (1.0 - 0.1 * j), (y + 2.5 * j - 1.5 * j.min(0.0)) / (1.0 + 0.14 * j));
            let arc = if y > -1.27 { ring(x, y, 0.0, 2.0, 6.0) } else { 1e9 };
            arc.min(seg(x, y, -5.03, -1.27, 0.0, -9.0)).min(seg(x, y, 5.03, -1.27, 0.0, -9.0))
        }
        // processes: the four tiles spread apart and turn a little
        1 => {
            let (x, y) = rot(x, y, 0.35 * h);
            let o = 4.0 + 1.4 * h;
            [(-o, -o), (o, -o), (-o, o), (o, o)]
                .iter()
                .map(|&(cx, cy)| sd_box(x - cx, y - cy, 3.0 - 0.4 * h, 3.0 - 0.4 * h, 1.2).abs())
                .fold(1e9, f32::min)
        }
        // standby: the hands sweep a full turn
        2 => {
            let (hx, hy) = rot(0.0, -4.5, -std::f32::consts::TAU * h);
            let (mx, my) = rot(3.5, 2.0, -std::f32::consts::FRAC_PI_2 * h);
            ring(x, y, 0.0, 0.0, 8.0).min(seg(x, y, 0.0, 0.0, hx, hy)).min(seg(x, y, 0.0, 0.0, mx, my))
        }
        // settings: the cog turns one tooth
        3 => {
            let (x, y) = rot(x, y, std::f32::consts::FRAC_PI_3 * h);
            (0..6)
                .map(|k| {
                    let an = k as f32 * std::f32::consts::FRAC_PI_3;
                    seg(x, y, an.cos() * 6.5, an.sin() * 6.5, an.cos() * 9.0, an.sin() * 9.0)
                })
                .fold(ring(x, y, 0.0, 0.0, 5.0), f32::min)
        }
        // theme: a contrast disc (ring + a dividing curve) that turns half a turn
        7 => {
            let (x, y) = rot(x, y, std::f32::consts::PI * h);
            // an S: right half of the upper small circle, left half of the lower one
            let curve = if x >= 0.0 { (len(x, y + 4.0) - 4.0).abs() } else { (len(x, y - 4.0) - 4.0).abs() };
            ring(x, y, 0.0, 0.0, 8.0).min(curve)
        }
        // size: two corner brackets that push apart
        8 => {
            let o = 7.0 + 1.6 * h;
            let a = 4.5 - 0.5 * h;
            seg(x, y, -o, -o + a, -o, -o).min(seg(x, y, -o, -o, -o + a, -o)).min(seg(x, y, o, o - a, o, o)).min(seg(x, y, o, o, o - a, o))
        }
        // games: a wide pad, a small cross that turns, a filled button that pops
        9 => {
            let (bx, by) = rot(x, y, 0.22 * h);
            let pad = sd_box(bx, by, 10.0, 6.5, 6.5).abs();
            let (cx, cy) = rot(bx + 4.5, by, std::f32::consts::FRAC_PI_2 * h);
            let cross = seg(cx, cy, -2.0, 0.0, 2.0, 0.0).min(seg(cx, cy, 0.0, -2.0, 0.0, 2.0));
            let button = len(bx - 4.5, by) - 0.2 - 0.5 * h; // the stroke's half width makes this a filled dot
            pad.min(cross).min(button)
        }
        // start with Windows: a switch; the knob sits left (off) or right (on) and leans toward the other side on hover
        10 | 11 => {
            let on = if i == 11 { 1.0 } else { -1.0 };
            let pill = sd_box(x, y, 9.5, 5.5, 5.5).abs();
            let kx = 4.0 * on - 1.2 * on * h;
            let knob = len((x - kx) / (1.0 + 0.25 * h), y) - 1.0; // filled: the stroke's half width does the rest
            pill.min(knob)
        }
        // quit: the line dips into the ring and the ring opens wider
        _ => {
            // a real arc with round ends: the gap at the top widens on hover instead of showing a hard cut
            let (r, ga) = (7.0, 0.62 + 0.28 * h);
            let ang = x.atan2(-(y - 1.0));
            let arc = if ang.abs() < ga {
                let (ex, ey) = (r * ga.sin() * x.signum(), 1.0 - r * ga.cos());
                len(x - ex, y - ey)
            } else {
                ring(x, y, 0.0, 1.0, r)
            };
            arc.min(seg(x, y, 0.0, -9.0 + 2.5 * h, 0.0, -1.0 + 2.5 * h))
        }
    }
}

// alpha-over of a straight colour onto a premultiplied BGRA pixel
#[inline]
fn over(d: &mut u32, c: [f32; 3], a: f32) {
    if a <= 0.002 {
        return;
    }
    let a = a.min(1.0);
    let ia = 1.0 - a;
    let ch = |shift: u32, v: f32| (v.clamp(0.0, 1.0) * 255.0 * a + ((*d >> shift) & 255) as f32 * ia).min(255.0) as u32;
    let (b, g, r, al) = (ch(0, c[2]), ch(8, c[1]), ch(16, c[0]), ch(24, 1.0));
    *d = al << 24 | r << 16 | g << 8 | b;
}

struct Cv<'a> {
    px: &'a mut [u32],
    w: i32,
    h: i32,
}
impl Cv<'_> {
    // f(x, y) -> (signed distance, colour, alpha); pixels inside bbox only
    fn fill(&mut self, bb: [f32; 4], f: impl Fn(f32, f32) -> (f32, [f32; 3], f32)) {
        let x0 = bb[0].max(0.0) as i32;
        let y0 = bb[1].max(0.0) as i32;
        let x1 = bb[2].min(self.w as f32).ceil() as i32;
        let y1 = bb[3].min(self.h as f32).ceil() as i32;
        for y in y0..y1 {
            for x in x0..x1 {
                let (d, c, a) = f(x as f32 + 0.5, y as f32 + 0.5);
                over(&mut self.px[(y * self.w + x) as usize], c, a * (0.5 - d).clamp(0.0, 1.0));
            }
        }
    }
    // text whose alpha is also masked per pixel (used to reveal a label only where the ink has reached)
    fn text_m(&mut self, t: &Txt, x: f32, y: f32, c: [f32; 3], a: f32, mask: impl Fn(f32, f32) -> f32) {
        let (xi,yi)=(x.floor() as i32,y.floor() as i32);
        let (fx,fy)=(x-x.floor(),y-y.floor());
        if fx==0.0 && fy==0.0 {
            for ty in (-yi).max(0)..t.h.min(self.h-yi) {
                for tx in (-xi).max(0)..t.w.min(self.w-xi) {
                    let coverage=t.a[(ty*t.w+tx) as usize];if coverage==0 {continue;}
                    let (px,py)=(xi+tx,yi+ty);over(&mut self.px[(py*self.w+px) as usize],c,a*coverage as f32/255.0*mask(px as f32+0.5,py as f32+0.5));
                }
            }return;
        }
        let sample=|x:i32,y:i32| {
            if x>=0 && y>=0 && x<t.w && y<t.h {t.a[(y*t.w+x) as usize] as f32/255.0} else {0.0}
        };
        for ty in 0..=t.h {
            let py=yi+ty;
            if py<0 || py>=self.h {continue;}
            for tx in 0..=t.w {
                let px=xi+tx;
                if px<0 || px>=self.w {continue;}
                let top=sample(tx,ty)*(1.0-fx)+sample(tx-1,ty)*fx;
                let bottom=sample(tx,ty-1)*(1.0-fx)+sample(tx-1,ty-1)*fx;
                let coverage=top*(1.0-fy)+bottom*fy;
                if coverage>0.002 {
                    over(&mut self.px[(py*self.w+px) as usize],c,a*coverage*mask(px as f32+0.5,py as f32+0.5));
                }
            }
        }
    }
    fn localized(&mut self,texts:(&Txt,Option<&Txt>),origin:(f32,f32),color:[f32;3],params:(f32,f32,f32,f32),mask:impl Fn(f32,f32)->f32) {
        let (alpha,mix,align,scale)=params;let (current,old)=texts;
        let mix=if old.is_some() {mix.clamp(0.0,1.0)} else {1.0};
        if mix>0.001 {self.text_m(current,origin.0-current.w as f32*align,origin.1+(1.0-mix)*2.0*scale,color,alpha*mix,&mask);}
        if mix<0.999 {if let Some(old)=old {self.text_m(old,origin.0-old.w as f32*align,origin.1-mix*2.0*scale,color,alpha*(1.0-mix),mask);}}
    }
    fn text(&mut self,t:&Txt,x:f32,y:f32,c:[f32;3],a:f32) {
        self.text_m(t,x,y,c,a,|_,_| 1.0);
    }
}

// ---------- text: GDI renders white on black once, we keep it as an alpha mask ----------
type PixelMask = Box<dyn Fn(f32, f32) -> f32>;

#[derive(Default)]
#[derive(Clone)]
struct Txt {
    w: i32,
    h: i32,
    a: Vec<u8>,
}

// A small snapshot of the monitor's centre 4:3 area, which is what a 4:3 game shows, for the stretched-display
// preview. Taken once when the card opens; 192 x 144 px (~110 KB), dropped when the card closes.
fn capture_43(hm: HMONITOR) -> Option<(i32,i32,Vec<u32>)> {
    let r=monitor_rect(hm);let (mw,mh)=(r.right-r.left,r.bottom-r.top);
    if mw<=0 || mh<=0 {return None;}
    let crop=(mh*4/3).min(mw);let x=r.left+(mw-crop)/2;let (w,h)=(192,144);
    unsafe {
        let screen=GetDC(null_mut());let dc=CreateCompatibleDC(screen);
        let (bmp,bits)=dib(dc,w,h);
        if bmp.is_null() {DeleteDC(dc);ReleaseDC(null_mut(),screen);return None;}
        let old=SelectObject(dc,bmp);SetStretchBltMode(dc,HALFTONE);SetBrushOrgEx(dc,0,0,null_mut());
        let ok=StretchBlt(dc,0,0,w,h,screen,x,r.top,crop,mh,SRCCOPY)!=0;GdiFlush();
        let pixels=if ok {std::slice::from_raw_parts(bits as *const u32,(w*h) as usize).to_vec()} else {Vec::new()};
        SelectObject(dc,old);DeleteObject(bmp);DeleteDC(dc);ReleaseDC(null_mut(),screen);
        ok.then_some((w,h,pixels))
    }
}

unsafe fn dib(dc: HDC, w: i32, h: i32) -> (HBITMAP, *mut c_void) {
    let mut bi: BITMAPINFO = zeroed();
    bi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
    bi.bmiHeader.biWidth = w;
    bi.bmiHeader.biHeight = -h;
    bi.bmiHeader.biPlanes = 1;
    bi.bmiHeader.biBitCount = 32;
    bi.bmiHeader.biCompression = BI_RGB as _;
    let mut bits = null_mut();
    let b = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    (b, bits)
}

fn text(s:&str,px:f32,weight:i32)->Txt {text_face(s,px,weight,"Segoe UI Variable Display")}
fn text_ink(s:&str,px:f32)->Txt {text_face(s,px,600,"Segoe Print")}
fn text_fit(s:&str,px:f32,weight:i32,ink:bool,width:f32)->Txt {
    let make=|s:&str|if ink {text_ink(s,px)}else {text(s,px,weight)};let full=make(s);if full.w as f32<=width {return full;}
    let chars:Vec<_>=s.chars().collect();let mut low=0;let mut high=chars.len();let mut best=make("…");
    while low<high {let n=(low+high)/2;let tail=n/3;let value=format!("{}…{}",chars[..n-tail].iter().collect::<String>(),chars[chars.len()-tail..].iter().collect::<String>());let label=make(&value);
        if label.w as f32<=width {best=label;low=n+1;}else {high=n;}}
    best
}
fn text_wrap(s:&str,px:f32,width:f32)->Txt {
    let mut lines=Vec::new();let mut current=String::new();
    for word in s.split_whitespace() {let next=if current.is_empty() {word.into()}else {format!("{current} {word}")};
        if !current.is_empty() && text(&next,px,500).w as f32>width {lines.push(text_fit(&current,px,500,false,width));current=word.into();}else {current=next;}}
    lines.push(text_fit(&current,px,500,false,width));let w=lines.iter().map(|t|t.w).max().unwrap_or(1);let h=lines.iter().map(|t|t.h).sum();let mut a=vec![0;(w*h) as usize];let mut top=0;
    for line in lines {for row in 0..line.h {a[((top+row)*w) as usize..((top+row)*w+line.w) as usize].copy_from_slice(&line.a[(row*line.w) as usize..((row+1)*line.w) as usize]);}top+=line.h;}
    Txt {w,h,a}
}
fn text_face(s: &str, px: f32, weight: i32,face:&str) -> Txt {
    unsafe {
        let dc = CreateCompatibleDC(null_mut());
        let font = CreateFontW(
            -(px.round() as i32), 0, 0, 0, weight, 0, 0, 0,
            DEFAULT_CHARSET as _, 0, 0, ANTIALIASED_QUALITY as _, 0,
            w(face).as_ptr(),
        );
        let old = SelectObject(dc, font);
        let ws: Vec<u16> = s.encode_utf16().collect();
        let mut sz = SIZE { cx: 0, cy: 0 };
        GetTextExtentPoint32W(dc, ws.as_ptr(), ws.len() as i32, &mut sz);
        let (tw, th) = (sz.cx + 2, sz.cy + 2);
        let (bmp, bits) = dib(dc, tw, th);
        assert!(!dc.is_null() && !font.is_null() && !bmp.is_null() && !bits.is_null(), "Cannot allocate text surface");
        std::ptr::write_bytes(bits, 0, (tw * th * 4) as usize);
        let ob = SelectObject(dc, bmp);
        SetBkMode(dc, TRANSPARENT as _);
        SetTextColor(dc, 0x00FF_FFFF);
        TextOutW(dc, 1, 1, ws.as_ptr(), ws.len() as i32);
        GdiFlush();
        let p = std::slice::from_raw_parts(bits as *const u32, (tw * th) as usize);
        let a = p.iter().map(|v| ((((v>>8)&255) as f32/255.0).powf(0.8)*255.0).round() as u8).collect();
        SelectObject(dc, ob);
        SelectObject(dc, old);
        DeleteObject(bmp);
        DeleteObject(font);
        DeleteDC(dc);
        Txt { w: tw, h: th, a }
    }
}

fn parse_position(contents: &str) -> (usize,f32,POINT,String) {
    let mut lines = contents.lines();
    let values: Option<Vec<f32>> = lines.next().unwrap_or("").split_whitespace().map(|v| v.parse().ok()).collect();
    let name = lines.next().unwrap_or("").to_owned();
    if let Some(v) = values.filter(|v| v.len()==4 && v.iter().all(|n| n.is_finite()) && (0.0..=3.0).contains(&v[0]) && v[0].fract()==0.0) {
        let old = v[0] as usize;
        let edge = if old==3 { if v[1]<0.5 {0} else {1} } else {old};
        let fraction = if old==3 {1.0} else {v[1].clamp(0.0,1.0)};
        (edge,fraction,POINT {x:v[2] as i32,y:v[3] as i32},name)
    } else { (0,0.5,POINT {x:0,y:0},String::new()) }
}
fn position_text(edge: usize,fraction: f32,monitor: RECT,name: &str) -> String {
    format!("{} {} {} {}\n{}",edge,fraction,
        monitor.left+(monitor.right-monitor.left)/2,
        monitor.top+(monitor.bottom-monitor.top)/2,name)
}

fn cfg() -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var("APPDATA").unwrap_or_else(|_| ".".into())).join("Gota")
}

fn load_nums(name: &str) -> Vec<f32> {
    std::fs::read_to_string(cfg().join(name)).unwrap_or_default().split_whitespace().filter_map(|v| v.parse::<f32>().ok()).filter(|v| v.is_finite()).collect()
}

fn atomic_save(path: &std::path::Path, body: &str) -> std::io::Result<()> {
    use std::io::Write;
    use windows_sys::Win32::Storage::FileSystem::*;
    let temp = path.with_extension(format!("{}.tmp",std::process::id()));
    let mut file = std::fs::File::create(&temp)?;
    file.write_all(body.as_bytes())?;
    file.sync_all()?;
    drop(file);
    let src: Vec<u16> = temp.as_os_str().encode_wide().chain(Some(0)).collect();
    let dst: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    if unsafe { MoveFileExW(src.as_ptr(),dst.as_ptr(),MOVEFILE_REPLACE_EXISTING|MOVEFILE_WRITE_THROUGH) } == 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}
// Saves run off the UI thread (fsync can take tens of ms); one lock keeps writes of the same file ordered.
fn save(name: &str, body: String) {
    if cfg!(test) {return;} // tests never touch the person's real settings
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let name = name.to_owned();
    std::thread::spawn(move || {
        let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        if let Err(error) = std::fs::create_dir_all(cfg()).and_then(|_| atomic_save(&cfg().join(&name),&body)) {
            eprintln!("Gota: no se pudo guardar {name}: {error}");
        }
    });
}

// The fill starts at rest on the same spring as the settings ink (k=190,c=16).
// Once covered it stays covered; the card carries the visible rebound.
fn fill_progress(time: f32) -> f32 {
    let phase=time.max(0.0)*0.32;
    let damp=8.0f32;
    let frequency=(190.0f32-damp*damp).sqrt();
    let covered=(std::f32::consts::FRAC_PI_2+(damp/frequency).atan())/frequency;
    if phase>=covered {return 1.0;}
    (1.0-(-damp*phase).exp()*((frequency*phase).cos()+damp/frequency*(frequency*phase).sin())).clamp(0.0,1.0)
}

const WATER_T: f32 = 0.7; // seconds for a theme to fill the drop

// Radial liquid fronts begin inside the pressed colour drop. Each column
// caches its squared reach, so painting avoids per-pixel trig/square roots.
struct Water {
    base: usize,
    themes: Vec<usize>,
    centers_y: Vec<f32>,
    surf: Vec<Vec<f32>>,
}
impl Water {
    fn new(base: usize, fills: &[(usize,f32,f32,f32)], s: f32, width: usize, height: usize) -> Self {
        let reach=len(width as f32,height as f32);
        let surf=fills.iter().map(|&(_,t,cx,_)| {
            let e=fill_progress(t);
            let radius=14.0*s+reach*e;
            let amplitude=3.5*s*(1.0-e);
            (0..width).map(|x| {
                let r=radius+amplitude*(x as f32/s*0.07+t*9.0).sin();
                r*r-(x as f32+0.5-cx).powi(2)
            }).collect()
        }).collect();
        Self {base,themes:fills.iter().map(|f| f.0).collect(),
            centers_y:fills.iter().map(|f| f.3).collect(),surf}
    }
    fn at(&self,x: f32,y: f32) -> Theme {
        for k in (0..self.themes.len()).rev() {
            let column=&self.surf[k];
            let reach=column[(x.max(0.0) as usize).min(column.len()-1)];
            if (y-self.centers_y[k]).powi(2)<=reach { return THEMES[self.themes[k]].1; }
        }
        THEMES[self.base].1
    }
}

fn drop_distance(x:f32,y:f32,r:(f32,f32),dir:(f32,f32),tail:(f32,f32),root:f32)->f32 {
    let (u,v)=(x*dir.0+y*dir.1,-x*dir.1+y*dir.0);
    let head=(len(u/r.0,v/r.1)-1.0)*r.1;
    if root<=0.0 {return head;}
    smin(head,len(x-tail.0,y-tail.1)-root,root*1.25)
}

fn edge_wave(along:f32,time:f32,amplitude:f32,scale:f32)->f32 {
    let distance=along.abs()/scale;
    let envelope=(1.0-(distance/260.0).powi(2)).max(0.0).powi(2);
    let width=(30.0+12.0*time.max(0.0)).min(50.0);
    let q=(distance-145.0*time)/width;
    if q.abs()>5.0 {return 0.0;}
    amplitude*(1.0-q*q)*(-0.5*q*q).exp()*envelope
}
fn bead_opacity(age:f32)->f32 {
    let q=((age-0.20)/0.35).clamp(0.0,1.0);1.0-q*q*(3.0-2.0*q)
}

// ---------- the drop's outline, in edge space (n out of the edge, a along it), window px ----------
#[derive(Clone,Copy)]
struct FlightForm {head:(f32,f32),tail:(f32,f32),r:(f32,f32),dir:(f32,f32),tail_r:f32,wall:f32}
#[derive(Clone,Copy)]
struct Arrival {head:(f32,f32),tail:(f32,f32),r:(f32,f32),dir:(f32,f32),tail_r:f32,wall:f32,mix:f32}
impl Arrival {
    fn distance(&self,n:f32,a:f32)->f32 {
        let (x,y)=(n-self.head.0,a-self.head.1);
        let radius=self.tail_r/0.6;
        let mut d=drop_distance(x,y,self.r,self.dir,(self.tail.0-self.head.0,self.tail.1-self.head.1),self.tail_r);
        if self.wall>0.3 {let wall=n.abs().max(y.abs()-3.0*radius);let k=self.wall*(-(y/(2.2*radius)).powi(2)).exp();if k>0.3 {d=smin(d,wall,k);}}
        d
    }
}
#[derive(Clone)]
struct Shape {
    ext: f32,
    ha: f32,
    rad: f32,
    kf: f32,
    wob: f32,
    t: f32,
    ph: f32,
    s: f32,
    mouse: (f32, f32, f32), // cursor in edge space and how much the ink swells toward it
    ball: (f32, f32, f32, f32), // detaching drop (n, a, radius, neck 0..1)
    pa: f32,       // along-edge offset of the drop: it leans toward the cursor while peeking
    tip: [f32; 4], // (centre n, centre a, half n, half a) of the liquid label bubble
    drops: [(f32, f32, f32); 2],
    bridge: Option<ink_web::Bridge>,
    neck: Option<ink_web::Bridge>,
    surface: Option<Arc<attention::Surface>>,
    surface_rect: [f32;4],
    surface_map: (usize,f32,f32),
    // nested in a top corner: the frame turns by `angle` around the corner and both screen edges are walls
    corner: Option<[f32;6]>,
    // in a corner the label bubble runs level with the screen, not along the diagonal: (x, y, half x, half y)
    // in the corner's unrotated frame (x from the side edge, y from the top)
    tip_u: Option<[f32;4]>,
    surface_blend: f32,
    surface_erosion: f32,
    rip: (f32, f32), // landing ripple (amplitude, time since landing)
    arrival: Option<Arrival>,
}
impl Shape {
    fn ball_distance(&self,n:f32,a:f32)->f32 {
        let (bn,ba,br,_)=self.ball;let mut d=len(n-bn,a-ba)-br;
        if let Some(neck)=self.neck {d=d.min(neck.distance(n,a));}d
    }
    fn d(&self, n: f32, a: f32) -> f32 {
        let s = self.s;
        let r0 = 40.0 * s; // the box runs past the edge, so its inner side is flat against it
        let (hn, cn) = ((self.ext + r0) / 2.0, (self.ext - r0) / 2.0);
        let mut c = sd_box(n - cn, a - self.pa, hn, self.ha, self.rad.min(hn).min(self.ha));
        if self.wob > 0.01 {
            c += self.wob * (a / s * 0.05 + self.t * 10.0 + self.ph).sin();
        }
        if self.mouse.2 > 0.01 {
            let (dn, da) = ((n - self.mouse.0) / (34.0 * s), (a - self.mouse.1) / (34.0 * s));
            let q = dn * dn + da * da;
            if q < 9.0 {
                c -= self.mouse.2 * (-q).exp(); // exp(-9) is nothing: skip it everywhere else
            }
        }
        // the screen edge as a water surface: the drop melts into it, and ripples run along it after a landing;
        // in a corner both edges are water, so the drop sits in the corner with a fillet on each side
        let mut wall = if let Some(f)=self.corner {let (c,sn)=(f[0].cos(),f[0].sin());let (nn,aa)=(n+f[5],a+f[1]);(nn*c-aa*sn).min(nn*sn+aa*c)} else {n};
        if self.rip.0.abs()>0.01 {wall-=edge_wave(a-self.pa,self.rip.1,self.rip.0,s);}
        // a ball being pulled off melts into the drop first, then the whole into the edge: merged straight with
        // the edge it dragged a strip of "sea" along it
        if self.ball.2>0.3 {c=smin(c,self.ball_distance(n,a),18.0*s);}
        let mut d = smin(c, wall, self.kf);
        if let Some(bridge)=self.bridge {d=smin(d,bridge.distance(n,a),4.0*s);}
        if let (Some(t),Some(f))=(self.tip_u,self.corner) {
            let (c,sn)=(f[0].cos(),f[0].sin());let (nn,aa)=(n+f[5],a+f[1]);
            let (ux,uy)=(nn*c-aa*sn,nn*sn+aa*c);
            d=smin(d,sd_box(ux-t[0],uy-t[1],t[2],t[3],t[2].min(t[3])),24.0*s);
        }
        if self.tip[2] > 0.5 && self.tip[3] > 0.5 {
            let r = self.tip[2].min(self.tip[3]);
            d = smin(d, sd_box(n - self.tip[0], a - self.tip[1], self.tip[2], self.tip[3], r), 24.0 * s);
        }
        // pulled off the edge: a ball of ink on a neck that thins and snaps
        if self.ball.2>0.3 {d=d.min(self.ball_distance(n,a));}
        if let Some(surface)=&self.surface {
            let (edge,plane,origin)=self.surface_map;
            let (x,y)=match edge {0=>(plane+n,origin+a),1=>(plane-n,origin+a),2=>(origin+a,plane+n),_=>(origin+a,plane-n)};
            let [cx,cy,hx,hy]=self.surface_rect;let blend=self.surface_blend;
            if x>=cx-hx-blend && x<=cx+hx+blend && y>=cy-hy-blend && y<=cy+hy+blend {
                let facing=if edge==1 {-1.0} else {1.0};
                let (u,v)=(((x-cx)/hx*facing+1.0)*0.5*surface.size as f32,((y-cy)/hy+1.0)*0.5*surface.size as f32);
                let body=surface.sample(u,v)*(2.0*hx.min(hy)/surface.size as f32)+self.surface_erosion;
                d=smin(d,body,blend);
            }
        }
        if let Some(arrival)=self.arrival {d=arrival.distance(n,a)*(1.0-arrival.mix)+d*arrival.mix;}
        // Contact spray starts immediately; only the incoming body needs the landing morph.
        for &(sn,sa,sr) in &self.drops {
            if sr>0.3 {d=smin(d,len(n-sn,a-sa)-sr,12.0*s);}
        }
        d
    }
}

fn dock_center(lo: i32, hi: i32, fraction: f32, half: f32) -> f32 {
    let half = half.min((hi - lo).max(0) as f32 / 2.0);
    (lo as f32 + fraction * (hi - lo) as f32).clamp(lo as f32 + half, hi as f32 - half)
}

fn backing_start(lo: i32, hi: i32, fraction: f32, extent: i32) -> i32 {
    (dock_center(lo,hi,fraction,extent as f32/2.0)-extent as f32/2.0).round() as i32
}


// Persistent raster workers own their scratch buffers; no shared raw pointers.
// Small drops stay on the UI thread. Large HiDPI cards reuse at most four workers.
// Corner frame [angle, along, corner x, corner y, mirror, push]: edge space turned by `angle` around the corner
// point and pushed `push` px along the diagonal so the open drop clears both edges.
fn corner_to_na(f:&[f32;6],x:f32,y:f32)->(f32,f32) {
    let (ux,uy)=(f[4]*(x-f[2]),y-f[3]);let (c,sn)=(f[0].cos(),f[0].sin());
    (ux*c+uy*sn-f[5],-ux*sn+uy*c-f[1])
}
fn corner_to_xy(f:&[f32;6],n:f32,a:f32)->(f32,f32) {
    let (nn,aa)=(n+f[5],a+f[1]);let (c,sn)=(f[0].cos(),f[0].sin());
    (f[2]+f[4]*(nn*c-aa*sn),f[3]+nn*sn+aa*c)
}
#[derive(Clone)]
struct RasterFrame {
    shape: Shape, edge: usize, w: f32, h: f32, origin: f32, water: Arc<Water>, clip:Option<[i32;4]>,
}
impl RasterFrame {
    // window px -> edge space; in a corner the frame is turned around the corner point
    fn map(&self,x:f32,y:f32)->(f32,f32) {
        if let Some(f)=self.shape.corner {return corner_to_na(&f,x,y);}
        let plane=self.shape.surface_map.1;
        match self.edge {0=>(x-plane,y-self.origin),1=>(plane-x,y-self.origin),2=>(y-plane,x-self.origin),_=>(plane-y,x-self.origin)}
    }
    fn shade(&self,x:i32,y:i32) -> (u32,u8) { self.shade_impl(x,y,true) }
    fn shade_impl(&self, x: i32, y: i32, flat_fast_path: bool) -> (u32, u8) {
        let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
        if fx>=self.w || fy>=self.h {return (0,0);}
        let plane=self.shape.surface_map.1;
        if self.clip.is_some_and(|c|x<c[0] || y<c[1] || x>=c[2] || y>=c[3]) {
            if self.shape.ball.2>0.3 {
                let (n,a)=match self.edge {0=>(fx-plane,fy-self.origin),1=>(plane-fx,fy-self.origin),2=>(fy-plane,fx-self.origin),_=>(plane-fy,fx-self.origin)};
                return (ink(self.shape.ball_distance(n,a),0.0,0.0,self.shape.s,&self.water.at(fx,fy)),0);
            }
            if let Some(arrival)=self.shape.arrival {
                let (n,a)=match self.edge {0=>(fx-plane,fy-self.origin),1=>(plane-fx,fy-self.origin),2=>(fy-plane,fx-self.origin),_=>(plane-fy,fx-self.origin)};
                let pixel=ink(arrival.distance(n,a),0.0,0.0,self.shape.s,&self.water.at(fx,fy));
                let fade=1.0-arrival.mix;let c=|shift:u32|((((pixel>>shift)&255u32) as f32*fade).round() as u32)<<shift;
                return (c(24)|c(16)|c(8)|c(0),0);
            }
            return (0,0);
        }
        let sd = |x: f32, y: f32| {
            let (n, a) = self.map(x, y);
            self.shape.d(n, a)
        };
        if flat_fast_path && self.shape.arrival.is_none() && self.shape.corner.is_none() {
            let (n,a)=match self.edge {
                0=>(fx-plane,fy-self.origin),1=>(plane-fx,fy-self.origin),
                2=>(fy-plane,fx-self.origin),_=>(plane-fy,fx-self.origin),
            };
            let shape=&self.shape;
            let r0=40.0*shape.s;
            let (hn,cn)=((shape.ext+r0)/2.0,(shape.ext-r0)/2.0);
            let core=sd_box(n-cn,a-shape.pa,hn,shape.ha,shape.rad.min(hn).min(shape.ha));
            if shape.rip.0.abs()<0.01 && shape.bridge.is_none() && shape.surface.is_none() && shape.ball.2<=0.3 && shape.tip[2]<=0.5 && shape.drops.iter().all(|d|d.2<=0.3) &&
                (core-shape.wob.abs()-shape.mouse.2.max(0.0)).min(n)>shape.kf*0.25+0.5 {return (0,0);}
            if core+shape.wob.abs()< -7.0*shape.s {
                let color=self.water.at(fx,fy).ink;
                let ch=|v:f32| (v*255.0) as u32;
                return (0xff000000|ch(color[0])<<16|ch(color[1])<<8|ch(color[2]),255);
            }
        }
        let d = sd(fx, fy);
        if d >= 0.5 { return (0, 0); }
        let s = self.shape.s;
        (ink(d,0.0,0.0,s,&self.water.at(fx,fy)), (((-d-3.0*s)/(4.0*s)).clamp(0.0,1.0)*255.0).round() as u8)
    }
}
#[derive(Default)]
struct RasterOutput { colors: Vec<u32>, mask: Vec<u8> }
struct RasterTask { frame: RasterFrame, bb: [i32; 4], output: RasterOutput }
struct RasterWorker {
    tx: std::sync::mpsc::Sender<Option<RasterTask>>,
    rx: std::sync::mpsc::Receiver<RasterOutput>,
    output: RasterOutput,
    thread: Option<std::thread::JoinHandle<()>>,
}
struct RasterPool { workers: Vec<RasterWorker> }
impl RasterPool {
    fn new() -> Self {
        let count = std::thread::available_parallelism().map_or(2, |n| n.get().clamp(1, 4));
        let workers = (0..count).map(|index| {
            let (tx, jobs) = std::sync::mpsc::channel::<Option<RasterTask>>();
            let (results, rx) = std::sync::mpsc::channel();
            let thread = std::thread::Builder::new().name(format!("gota-raster-{index}")).stack_size(128 * 1024).spawn(move || {
                while let Ok(Some(mut job)) = jobs.recv() {
                    let [x0,y0,x1,y1] = job.bb;
                    let width = (x1-x0) as usize;
                    let count = width * (y1-y0) as usize;
                    job.output.colors.resize(count, 0);
                    job.output.mask.resize(count, 0);
                    for y in y0..y1 { for x in x0..x1 {
                        let i = (y-y0) as usize * width + (x-x0) as usize;
                        let (color, mask) = job.frame.shade(x,y);
                        job.output.colors[i] = color;
                        job.output.mask[i] = mask;
                    }}
                    if results.send(job.output).is_err() { break; }
                }
            }).expect("Cannot start raster worker");
            RasterWorker { tx, rx, output: RasterOutput::default(), thread: Some(thread) }
        }).collect();
        Self { workers }
    }
    fn draw(&mut self, frame: RasterFrame, bb: [i32;4], stride: usize, pixels: &mut [u32], mask: &mut [u8]) {
        let rows = (bb[3]-bb[1]) as usize;
        let per = rows.div_ceil(self.workers.len());
        let used = rows.div_ceil(per);
        for (i, worker) in self.workers.iter_mut().take(used).enumerate() {
            let tile = [bb[0], bb[1]+(i*per) as i32, bb[2], (bb[1]+((i+1)*per) as i32).min(bb[3])];
            let output = std::mem::take(&mut worker.output);
            worker.tx.send(Some(RasterTask { frame: frame.clone(), bb: tile, output })).expect("Raster worker stopped");
        }
        let width = (bb[2]-bb[0]) as usize;
        for (i, worker) in self.workers.iter_mut().take(used).enumerate() {
            worker.output = worker.rx.recv().expect("Raster worker failed");
            for (row, (colors, alpha)) in worker.output.colors.chunks(width).zip(worker.output.mask.chunks(width)).enumerate() {
                let offset = (bb[1] as usize+i*per+row)*stride+bb[0] as usize;
                pixels[offset..offset+width].copy_from_slice(colors);
                mask[offset..offset+width].copy_from_slice(alpha);
            }
        }
    }
}
impl Drop for RasterPool {
    fn drop(&mut self) {
        for worker in &self.workers { let _ = worker.tx.send(None); }
        for worker in &mut self.workers { if let Some(thread) = worker.thread.take() { let _ = thread.join(); } }
    }
}

// Resolve the first boundary crossed, even if one frame passes two edges.
fn flight_hit(r: RECT, from: (f32,f32), to: (f32,f32)) -> Option<(usize,POINT)> {
    let outside = [r.left as f32-from.0, from.0-r.right as f32,
                   r.top as f32-from.1, from.1-r.bottom as f32];
    let edge = (0..4).max_by(|&a,&b| outside[a].total_cmp(&outside[b])).unwrap();
    if outside[edge] > 0.0 {
        return Some((edge,POINT {
            x: from.0.round().clamp(r.left as f32,(r.right-1) as f32) as i32,
            y: from.1.round().clamp(r.top as f32,(r.bottom-1) as f32) as i32,
        }));
    }
    let (vx,vy) = (to.0-from.0,to.1-from.1);
    let mut hit: Option<(f32,usize)> = None;
    let candidates = [(0,vx,r.left as f32-from.0), (1,vx,r.right as f32-from.0),
                      (2,vy,r.top as f32-from.1), (3,vy,r.bottom as f32-from.1)];
    for (edge,v,d) in candidates {
        let outward = if edge == 0 || edge == 2 { v < 0.0 } else { v > 0.0 };
        if !outward { continue; }
        let t = d/v;
        if (0.0..=1.0).contains(&t) && hit.is_none_or(|(old,_)| t < old) { hit = Some((t,edge)); }
    }
    hit.map(|(t,edge)| (edge, POINT {
        x: (from.0+vx*t).round().clamp(r.left as f32,(r.right-1) as f32) as i32,
        y: (from.1+vy*t).round().clamp(r.top as f32,(r.bottom-1) as f32) as i32,
    }))
}

// Project momentum into the screen edge's normal and tangent, in logical pixels.
fn impact_velocity(edge:usize,v:(f32,f32),scale:f32)->(f32,f32) {
    let (normal,along)=match edge {0=>(-v.0,v.1),1=>(v.0,v.1),2=>(-v.1,v.0),_=>(v.1,v.0)};
    (normal.max(0.0)/scale.max(0.1),along/scale.max(0.1))
}
fn return_progress(time:f32,duration:f32)->f32 {
    let q=((time-0.07)/(duration-0.07).max(0.01)).clamp(0.0,1.0);
    q*q*(3.0-2.0*q)
}
fn impact_force(v:(f32,f32))->f32 {((v.0+v.1.abs()*0.25)/2300.0).clamp(0.15,1.4)}
fn impact_drops(edge:usize,v:(f32,f32),force:f32,t:f32,s:f32,pa:f32)->[(f32,f32,f32);2] {
    let launch=420.0*force.powf(0.7);
    let drift=(v.1*0.28).clamp(-500.0,500.0);
    // Two simple ballistic drops; gravity is screen-down and cohesion returns them to the edge.
    let gn=if edge==2 {760.0} else {0.0};let ga=if edge<2 {760.0} else {0.0};
    let n=6.0+launch*t+0.5*(gn-1700.0)*t*t;
    std::array::from_fn(|j| {
        let side=if j==0 {-1.0} else {1.0};
        let a=side*(30.0+110.0*t)+drift*t+0.5*ga*t*t;
        let radius=5.5*((n+6.0)/12.0).clamp(0.0,1.0);
        (n*s,pa+a*s,radius*s)
    })
}

// HUD and settings use exactly the same entry/release feedback.
fn hover_feedback<const N: usize>(previous: i32, next: i32, face: &mut [Sp;N], glyph: &mut [Sp;N]) {
    if previous == next { return; }
    if previous >= 0 { face[previous as usize].v -= 1.2; }
    if next >= 0 {
        face[next as usize].x = 0.9;
        glyph[next as usize].x = 0.8;
    }
}

// Cheap smooth "paper" noise in [-1.3, 1.3]: a few incommensurate sines, enough to make brush edges irregular.
fn wob(x:f32,y:f32,seed:f32)->f32 {
    (x*0.37+seed).sin()*0.6+(y*0.53-seed*1.3).sin()*0.4+((x+y)*0.21+seed*2.1).sin()*0.3
}

// A sumi-e brush stroke from a to b: swells in the middle, tapers at both ends, with bristle streaks along it.
#[allow(clippy::too_many_arguments)]
fn brush_stroke(cv:&mut Cv,a:(f32,f32),b:(f32,f32),width:f32,color:[f32;3],alpha:f32,seed:f32,s:f32,inner:&impl Fn(f32,f32)->f32) {
    let (dx,dy)=(b.0-a.0,b.1-a.1);let l2=(dx*dx+dy*dy).max(1e-3);let l=l2.sqrt();
    let pad=width+3.0*s;
    let bb=[a.0.min(b.0)-pad,a.1.min(b.1)-pad,a.0.max(b.0)+pad,a.1.max(b.1)+pad];
    cv.fill(bb,|x,y| {
        let t=(((x-a.0)*dx+(y-a.1)*dy)/l2).clamp(0.0,1.0);
        let (px,py)=(a.0+dx*t,a.1+dy*t);
        let perp=((x-a.0)*dy-(y-a.1)*dx)/l;
        // a gentle wave along the stroke, a fat belly and dry, tapered ends
        let wave=1.6*s*(t*std::f32::consts::PI*1.7+seed).sin();
        let r=width*(std::f32::consts::PI*t).sin().max(0.0).powf(0.55)*(1.0+0.12*wob(t*40.0,seed,seed));
        let d=len(x-px,y-py-wave*0.0)-r+(perp-wave).abs().min(0.0);
        let d=d.max((perp-wave).abs()-r);
        let bristle=0.72+0.28*((perp-wave)/r.max(0.5)*9.0+seed+wob(t*60.0,perp,seed)).sin().abs();
        (d,color,alpha*bristle*inner(x,y))
    });
}

// An ink blot (a brushed seal): an ellipse with an irregular, hand-made rim and a couple of small splashes.
#[allow(clippy::too_many_arguments)]
fn ink_blot(cv:&mut Cv,(cx,cy):(f32,f32),(rx,ry):(f32,f32),color:[f32;3],alpha:f32,seed:f32,s:f32,inner:&impl Fn(f32,f32)->f32) {
    let m=rx.min(ry);
    let blot=move |x:f32,y:f32| {
        let (qx,qy)=((x-cx)/rx,(y-cy)/ry);let q=len(qx,qy);
        if q<0.8 {return (q-1.0)*m;} // deep inside: the rim's noise cannot reach
        // the rim noise only matters within ~20% of the rim; further out only the splashes can be closer
        let mut d=if q>1.2 {(q-1.0)*m} else {
            let an=qy.atan2(qx);
            let rim=0.07*((3.0*an+seed).sin()+0.5*(7.0*an+seed*2.0).sin()+0.25*(13.0*an-seed).sin());
            (q-1.0-rim)*m
        };
        for k in 0..2 {
            let a2=seed*1.7+k as f32*2.4;let (sx,sy)=(cx+a2.cos()*(rx+5.0*s),cy+a2.sin()*(ry+4.0*s));
            d=smin(d,len(x-sx,y-sy)-(1.6+0.8*k as f32)*s,2.5*s);
        }
        d
    };
    cv.fill([cx-rx-10.0*s,cy-ry-10.0*s,cx+rx+10.0*s,cy+ry+10.0*s],|x,y| {
        let d=blot(x,y);
        // denser ink at the rim, a little lighter in the middle, like a stamp pressed on paper
        let wash=1.0-0.08*(1.0-(-d/(5.0*s)).clamp(0.0,1.0));
        (d,[color[0]*wash,color[1]*wash,color[2]*wash],alpha*inner(x,y))
    });
}

// One tile for every button in Gota: rounded face (radius 0.59 x half) on a darker lip, squash on press,
// lift on hover, heavy glyph (half stroke 1.7 + 0.2 hover) that pops and stays 1.5 px inside the face.
#[allow(clippy::too_many_arguments)]
fn tile(cv:&mut Cv,(cx,cy):(f32,f32),half:f32,press:f32,hover:f32,(pop,morph):(f32,f32),glyph:usize,theme:&Theme,alpha:f32,s:f32,inner:&impl Fn(f32,f32)->f32) {
    let (qa,qn,lift,face_y)=button_pose(press,hover);
    let (hx,hy)=(half*s*qa,half*s*qn);let rr=0.59*half*s*qa.min(qn);
    let (lift,fy)=(lift*s,cy+face_y*s);
    let bb=[cx-hx-2.0,cy-hy-lift-2.0,cx+hx+2.0,cy+hy+lift+2.0];
    cv.fill(bb,|x,y|(sd_box(x-cx,y-cy-lift,hx,hy,rr),theme.lip,alpha*inner(x,y)));
    cv.fill(bb,|x,y|(sd_box(x-cx,y-fy,hx,hy,rr),theme.face,alpha*inner(x,y)));
    let k=pop.max(0.3)*(half/BTN).min(1.0);let stroke=1.7+0.2*hover;
    cv.fill([cx-hx,fy-hy,cx+hx,fy+hy],|x,y| {
        let face=(0.5-sd_box(x-cx,y-fy,hx,hy,rr)-1.5*s).clamp(0.0,1.0);
        ((icon(glyph,(x-cx)/(s*k*qa),(y-fy)/(s*k*qn),morph)-stroke)*s*k,theme.glyph,alpha*inner(x,y)*face)
    });
}

fn button_pose(pressure: f32, hover: f32) -> (f32,f32,f32,f32) {
    let scale = 1.0+0.06*hover;
    let lift = 3.0+1.5*hover;
    let down = ((1.0-pressure)*14.0).clamp(0.0,lift);
    ((1.0+(1.0-pressure)*0.45)*scale,pressure*scale,lift,-1.5*hover+down)
}

fn on_monitor(r: RECT, pt: POINT) -> bool {
    pt.x >= r.left && pt.x < r.right && pt.y >= r.top && pt.y < r.bottom
}

fn peek_strength(distance: f32) -> f32 {
    (1.0 - distance / PROXIMITY).clamp(0.0, 1.0).powf(1.6)
}

// Use the pointer's intended destination, not the lagging spring's centre.
fn pickup_ready(elapsed:f32,delta:(f32,f32),scale:f32)->bool {
    elapsed>HOLD || len(delta.0,delta.1)>6.0*scale
}
fn latest_throw_velocity(previous:(f32,f32),delta:(f32,f32),elapsed:f32)->(f32,f32) {
    if !(0.004..=0.08).contains(&elapsed) || len(delta.0,delta.1)<0.5 {return previous;}
    (previous.0*0.25+delta.0/elapsed*0.75,previous.1*0.25+delta.1/elapsed*0.75)
}
fn release_target(r: RECT, pt: POINT, scale: f32) -> Option<(usize, POINT)> {
    if !on_monitor(r, pt) { return None; }
    let ds = [(pt.x-r.left) as f32, (r.right-1-pt.x) as f32,
              (pt.y-r.top) as f32, (r.bottom-1-pt.y) as f32];
    let edge = (0..3).min_by(|&a,&b| ds[a].total_cmp(&ds[b])).unwrap();
    if ds[edge] > 70.0*scale { return None; }
    let mut target = pt;
    match edge { 0 => target.x=r.left,1 => target.x=r.right-1,_ => target.y=r.top }

    Some((edge, target))
}

// Presentation may crop the backing bitmap without changing its drawing origin.
fn presentation_rect(wx: i32, wy: i32, width: i32, height: i32, monitor: Option<RECT>) -> RECT {
    let mut r = RECT { left: wx, top: wy, right: wx+width, bottom: wy+height };
    if let Some(mon) = monitor {
        r.left = r.left.max(mon.left); r.top = r.top.max(mon.top);
        r.right = r.right.min(mon.right); r.bottom = r.bottom.min(mon.bottom);
    }
    r
}

// ---------- the app ----------
struct LanguageLabels {tips:Vec<Txt>,settings:Vec<Txt>,back:Txt,choice:Txt,stats:Vec<Txt>}

struct App {
    hwnd: HWND,
    fps_log: bool,
    layout_dirty: bool,
    tray_ready: bool,
    tray_check: Instant,
    last_raise: std::cell::Cell<Instant>,
    sdc: HDC,
    mdc: HDC,
    bmp: HBITMAP,
    stock_bmp: HGDIOBJ,
    font_px: (i32, i32),
    bits: *mut u32,
    bw: i32,
    bh: i32,
    s: f32,
    dpi: f32,
    zs: Sp, // size setting as a spring, so a new size swells or shrinks live with a bounce
    edge: usize,
    frac: f32,
    anchor: POINT,
    monitor_name: String,
    mon: RECT,
    screens: Vec<RECT>,
    carry_scale: Sp,
    carry_monitor: HMONITOR,
    last_card: u8,
    perf_session: Option<performance::Session>,
    stats: performance::Snapshot,
    t_stats: Vec<Txt>,
    wx: i32,
    wy: i32,
    built: (usize, i32),
    theme: usize,
    theme_base: usize,
    fills: Vec<(usize, f32, f32, f32)>,
    size: usize,
    games: usize,
    file_plan: Option<files::Plan>,
    file_receive: f32,
    file_extract: bool,
    t_file: Vec<Txt>,
    disk_job: Option<disk::Scan>,
    disk_snapshot: disk::Snapshot,
    disk_root: std::path::PathBuf,
    disk_selected: usize,
    disk_detail: Sp,
    disk_picker: Sp,
    disk_drives: Vec<std::path::PathBuf>,
    disk_drive_labels: Vec<Txt>,
    disk_mix: [Sp;8],
    disk_focus: Sp,
    disk_reveal: Sp,
    disk_activity: Sp,
    disk_hover: i32,
    t_disk: Vec<Txt>,
    disk_labels: Vec<String>,
    disk_text_scale: f32,
    display: display::Session,
    t_display: Vec<Txt>,
    language: Language,
    language_slide: Sp,
    language_text: Sp,
    language_hover: Sp,
    language_drag: bool,
    t_language: Vec<Txt>,
    attention: attention::Attention,
    mascot: Txt,
    mascot_surface: Option<Arc<attention::Surface>>,
    ram_clock: Instant,
    ram_next: Instant,
    other_labels: Option<LanguageLabels>,
    autostart: Option<bool>,
    startup_job: Option<std::sync::mpsc::Receiver<Result<bool,()>>>,
    startup_error: bool,
    hidden: bool,
    manual_open: bool,
    active: bool, // drop out (or going back in)
    anim: bool,   // drive frames at the display's refresh rate
    last: Instant,
    dwell: f32,
    away: f32,
    time: f32,
    since: f32,
    mode: u8, // 0 button, 1 cleaning, 2 result, 3 settings
    mode_t: f32,
    busy: Option<Arc<AtomicU8>>,
    kb: usize,
    before: f64,
    open: Sp,
    spread: Sp,
    peek: Sp,
    splash: Sp,
    car: Sp,
    big: Sp,
    tip: Sp,
    ov: Sp,
    res: Sp,
    press: [Sp; NB],
    gp: [Sp; NB],
    ih: [Sp; NB],
    rh: [Sp; NSET],
    row_hov: [Sp; NSET],
    picker: Sp,
    choice_hover: [Sp;16],
    choice_x: [Sp;16],
    choice_y: [Sp;16],
    choice_force: [Sp;16],
    choice_presence: [Sp;16],
    choice_press: [Sp;16],
    choice_glyph: [Sp;16],
    choice: i32,
    t_back: Txt,
    t_choice: Txt,
    sgp: [Sp; NSET],
    hov: [Sp; NB],
    rp: [Sp; NSET],
    started: bool,
    hover: i32,
    near_idle: bool,      // cursor close to the resting drop: poll fast
    disk_texts_at: Instant, // last label refresh during a disk scan
    hov_t: f32,
    shover: i32,
    ui_dirty: bool,
    cursor_seen: (i32,i32),
    idx: i32,
    seed: u32,
    ph: f32,
    land_t: f32,
    t_msg: Txt,
    t_tips: Vec<Txt>,
    t_val: Vec<Txt>,
    ink: Vec<u32>,
    inner_mask: Vec<u8>,
    raster: Option<RasterPool>,
    ink_key: [f32; 16],
    bb: [i32; 4],
    down: Option<(Instant, f32, f32)>,
    drag_candidate: bool,
    drag: bool,
    fly: bool,
    landing: Option<(usize, POINT)>,
    fv: (f32, f32),
    fmon: RECT,
    cvel: (f32, f32),
    lpt: POINT,
    jel: Sp,
    pop: Sp,
    lean: Sp,
    sq: Sp,
    land_f: f32,
    land_velocity: (f32,f32),
    burst_from: (f32,f32),
    burst_duration: f32,
    float_beads: [(f32,f32,f32,f32,f32);1],
    bead_cooldown: f32,
    particle_view: bool,
    last_flight: Option<FlightForm>,
    arrival: Option<FlightForm>,
    pull_anchor: (f32,f32),
    pull_normal: (f32,f32),
    pull_last: Option<(f32,f32)>,
    pull_wait: f32,
    pull_age: f32,
    pull_n: Sp,
    pull_a: Sp,
    pull: Sp,
    detach: f32,
    roll: Sp, // corner: 0 = nested diagonally, 1 = turned along its edge (open)
    gentle: bool,
    gone: bool,
    bounces: u8,
    disp_prev: Sp,           // stretched-display preview: 0 native 4:3 between bars, 1 stretched
    disp_sel: Option<usize>, // the applied stretched profile
    song: Option<Option<SongCard>>, // song finder result card: Some(None) = nothing found
    t_song: Vec<Txt>,
    order: [usize; NB],        // carousel: position -> button
    ov_order: [usize; NB],     // the big menu's order while you rearrange it
    ov_y: [Sp; NB],            // per button: its row in the big menu, animated
    ov_drag: Option<(usize, f32, bool)>, // button held, grab offset in rows, moved yet
    ov_scroll: Sp,
    ov_rows: usize,
    ov_hover: i32,
    t_ov: Vec<Txt>,
    was_pressed: bool,         // a mouse button was down last tick (click-outside detection)
    disp_stretched: bool, // the screen is not in its saved Windows mode (something to undo)
    disp_shot: Option<(i32,i32,Vec<u32>)>, // snapshot of the monitor for the preview (only while the card is open)
    dive: Option<(usize,POINT)>, // sinking into the floor, then surfacing at this side point // floor bounces in the current flight
    burst: Vec<(f32, f32, f32, f32, f32)>, // droplets (x, y, vx, vy, r) relative to the burst centre
    burst_t: f32,
    emerge: bool, // next landing rises out of ocean waves // shrinking away before it reappears at an edge
    soft: bool, // the current splash is a gentle sink: waves only, no droplets // this flight is a slow sink into the edge, not a throw
    hold: bool, // just dropped here: do not open until the cursor has left the edge once
    par_n: Sp,
    par_a: Sp,
    mpres: Sp,
    mouse: (f32, f32), // < 0: off; otherwise seconds since the drop started pulling off the edge
    dx: f32,
    dy: f32,
    tail: (f32, f32, f32, f32), // trailing ink (x, y, vx, vy): lags behind on its own spring
    dsx: Sp,
    dsy: Sp,
}

impl App {
    fn new(hwnd: HWND) -> Self {
        // "edge frac x y": the edge, where along it, and a point on its monitor
        let (edge,frac,anchor,monitor_name) = parse_position(&std::fs::read_to_string(cfg().join("pos")).unwrap_or_default());
        // "theme size games"
        let st = load_nums("settings");
        let pick = |i: usize, n: usize, def: usize| st.get(i).map_or(def, |&v| (v as usize).min(n - 1));
        let sdc = unsafe { GetDC(null_mut()) };
        let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(7, |d| d.subsec_nanos()) | 1;
        App {
            hwnd,
            fps_log: std::env::temp_dir().join("gota_fps.txt").exists(),
            layout_dirty: false,
            tray_ready: false,
            tray_check: Instant::now(),
            last_raise: std::cell::Cell::new(Instant::now()),
            sdc,
            mdc: unsafe { CreateCompatibleDC(sdc) },
            bmp: null_mut(),
            stock_bmp: null_mut(),
            font_px: (0, 0),
            bits: null_mut(),
            bw: 0,
            bh: 0,
            s: 0.0,
            dpi: 0.0,
            zs: Sp::new(SIZES[pick(1, SIZES.len(), 1)].1, 220.0, 13.0),
            edge,
            frac,
            anchor,
            monitor_name,
            mon: unsafe { zeroed() },
            screens: screen_rects(),
            carry_scale: Sp::new(1.0,220.0,23.0),
            carry_monitor: null_mut(),
            last_card: 3,
            perf_session: None,
            stats: performance::Snapshot::default(),
            t_stats: Vec::new(),
            wx: 0,
            wy: 0,
            built: (9, 0),
            theme: pick(0, THEMES.len(), 0),
            theme_base: pick(0, THEMES.len(), 0),
            fills: Vec::new(),
            size: pick(1, SIZES.len(), 1),
            games: if st.get(3) == Some(&2.0) { pick(2,GAMES.len(),0) } else {0},
            file_plan: None,
            file_receive: 0.0,
            file_extract: false,
            t_file: Vec::new(),
            disk_job: None,
            disk_snapshot: disk::Snapshot::default(),
            disk_root: std::path::PathBuf::from("C:\\"),
            disk_selected: 0,
            disk_detail: Sp::new(0.0,190.0,25.0),
            disk_picker: Sp::new(0.0,190.0,25.0),
            disk_drives: Vec::new(),
            disk_drive_labels: Vec::new(),
            disk_mix: [Sp::new(0.0,190.0,24.0);8],
            disk_focus: Sp::new(0.0,190.0,24.0),
            disk_reveal: Sp::new(0.0,160.0,27.0),
            disk_activity: Sp::new(0.0,90.0,20.0),
            disk_hover: -1,
            t_disk: Vec::new(),
            disk_labels: Vec::new(),
            disk_text_scale: 0.0,
            display: display::Session::default(),
            t_display: Vec::new(),
            language: Language::from_setting(st.get(4).copied()),
            language_slide: Sp::new(Language::from_setting(st.get(4).copied()) as u8 as f32,240.0,20.0),
            language_text: Sp::new(Language::from_setting(st.get(4).copied()) as u8 as f32,240.0,26.0),
            language_hover: Sp::new(0.0,260.0,24.0),
            language_drag: false,
            t_language: Vec::new(),
            attention: attention::Attention::default(),
            mascot: Txt::default(),
            mascot_surface: None,
            ram_clock: Instant::now(),
            ram_next: Instant::now()+std::time::Duration::from_secs(15),
            other_labels: None,
            autostart: None,
            startup_job: None,
            startup_error: false,
            hidden: false,
            manual_open: false,
            active: false,
            anim: false,
            last: Instant::now(),
            dwell: 0.0,
            away: 0.0,
            time: 0.0,
            since: 0.0,
            mode: 0,
            mode_t: 0.0,
            busy: None,
            kb: 0,
            before: 0.0,
            open: Sp::new(0.0, 240.0, 17.0),
            spread: Sp::new(0.0, 170.0, 15.0),
            peek: Sp::new(0.0, 260.0, 14.0),
            splash: Sp::new(0.0, 90.0, 7.0),
            car: Sp::new(0.0, 260.0, 16.0),
            big: Sp::new(0.0, 190.0, 16.0),
            tip: Sp::new(0.0, 230.0, 14.0),
            ov: Sp::new(0.0, 260.0, 24.0),
            res: Sp::new(0.0, 260.0, 20.0),
            press: [Sp::new(1.0, 520.0, 13.0); NB],
            gp: [Sp::new(1.0, 420.0, 11.0); NB],
            ih: [Sp::new(0.0, 360.0, 22.0); NB],
            rh: [Sp::new(0.0, 360.0, 22.0); NSET],
            row_hov: [Sp::new(0.0, 400.0, 16.0); NSET],
            picker: Sp::new(0.0,230.0,22.0),
            choice_hover: [Sp::new(0.0,400.0,16.0);16],
            choice_x: [Sp::new(0.0,180.0,13.0);16],
            choice_y: [Sp::new(0.0,180.0,13.0);16],
            choice_force: [Sp::new(0.0,180.0,13.0);16],
            choice_presence: [Sp::new(1.0,260.0,32.0);16],
            choice_press: [Sp::new(1.0,520.0,13.0);16],
            choice_glyph: [Sp::new(1.0,420.0,11.0);16],
            choice: -1,
            t_back: Txt::default(),
            t_choice: Txt::default(),
            sgp: [Sp::new(1.0, 420.0, 11.0); NSET],
            hov: [Sp::new(0.0, 400.0, 16.0); NB],
            rp: [Sp::new(1.0, 520.0, 13.0); NSET],
            started: true,
            hover: -1,
            near_idle: false,
            disk_texts_at: Instant::now(),
            hov_t: 0.0,
            shover: -1,
            ui_dirty: false,
            cursor_seen: (i32::MIN,i32::MIN),
            idx: 0,
            seed,
            ph: 0.0,
            land_t: -1.0,
            t_msg: Txt::default(),
            t_tips: Vec::new(),
            t_val: Vec::new(),
            ink: Vec::new(),
            inner_mask: Vec::new(),
            raster: None,
            ink_key: [0.0; 16],
            bb: [0; 4],
            down: None,
            drag_candidate: false,
            drag: false,
            fly: false,
            landing: None,
            fv: (0.0, 0.0),
            fmon: unsafe { zeroed() },
            cvel: (0.0, 0.0),
            lpt: POINT { x: 0, y: 0 },
            jel: Sp::new(0.0, 300.0, 8.0),
            pop: Sp::new(1.0, 260.0, 11.0),
            lean: Sp::new(0.0, 180.0, 13.0),
            sq: Sp::new(0.0, 300.0, 14.0),
            land_f: 1.0,
            land_velocity: (0.0,0.0),
            burst_from: (0.0,0.0),
            burst_duration: 0.7,
            float_beads: [(0.0,0.0,0.0,0.0,-1.0);1],
            bead_cooldown: 0.0,
            particle_view: false,
            last_flight: None,
            arrival: None,
            pull_anchor: (0.0,0.0),
            pull_normal: (1.0,0.0),
            pull_last: None,
            pull_wait: 0.0,
            pull_age: 0.0,
            pull_n: Sp::new(0.0,220.0,18.0),
            pull_a: Sp::new(0.0,220.0,18.0),
            pull: Sp::new(0.0,260.0,25.0),
            detach: -1.0,
            roll: Sp::new(0.0, 170.0, 17.0),
            gentle: false,
            gone: false,
            bounces: 0,
            disp_prev: Sp::new(0.0, 160.0, 15.0),
            disp_sel: None,
            song: None,
            t_song: Vec::new(),
            order: parse_order(&load_nums("order")),
            ov_order: std::array::from_fn(|i| i),
            ov_y: [Sp::new(0.0, 300.0, 26.0); NB],
            ov_drag: None,
            ov_scroll: Sp::new(0.0, 220.0, 26.0),
            ov_rows: NB,
            ov_hover: -1,
            t_ov: Vec::new(),
            was_pressed: false,
            disp_shot: None,
            disp_stretched: false,
            dive: None,
            burst: Vec::new(),
            burst_t: 0.0,
            emerge: false,
            soft: false,
            hold: false,
            par_n: Sp::new(0.0, 220.0, 24.0),
            par_a: Sp::new(0.0, 220.0, 24.0),
            mpres: Sp::new(0.0, 220.0, 24.0),
            mouse: (0.0, 0.0),
            dx: 0.0,
            dy: 0.0,
            tail: (0.0, 0.0, 0.0, 0.0),
            dsx: Sp::new(0.0, 260.0, 15.0),
            dsy: Sp::new(0.0, 260.0, 15.0),
        }
    }

    fn rnd(&mut self) -> f32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        (self.seed % 10000) as f32 / 10000.0
    }

    fn horiz(&self) -> bool {
        self.edge < 2
    }

    fn panel_scale(&self,dpi:f32,zoom:f32,r:RECT)->f32 {
        let scale=visible_scale(dpi,zoom,r);if self.mode==6 {scale.min(2.0).min((r.right-r.left-24).max(1) as f32/372.0).min((r.bottom-r.top-24).max(1) as f32/362.0).max(0.1)} else if self.mode==5 || self.mode==7 {scale.min(2.0)} else {scale}
    }
    fn th(&self) -> Theme {
        THEMES[self.theme].1
    }

    fn save_settings(&self) {
        save("settings", format!("{} {} {} 2 {}", self.theme, self.size, self.games,self.language as u8));
    }

    fn save_position(&self) {
        save("pos",position_text(self.edge,self.frac,self.mon,&self.monitor_name));
    }

    fn place(&mut self) {
        unsafe {
            let hm = resolve_monitor(&self.monitor_name,self.anchor);
            self.mon = dock_work_rect(hm);
            self.monitor_name = monitor_name(hm);
            let (mut dx, mut dy) = (96u32, 96u32);
            GetDpiForMonitor(hm, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
            let dpi = dx as f32 / 96.0;
            let scale=self.panel_scale(dpi,self.zs.x,self.mon);
            if (dpi - self.dpi).abs() > 0.01 || self.bmp.is_null() || self.built.0 != self.edge || (scale-self.s).abs()>0.01 {
                self.dpi = dpi;
                self.s = scale;
                self.build();
            }
        }
        let (w, h, r) = (self.bw, self.bh, self.mon);
        let c = if self.horiz() { backing_start(r.top,r.bottom,self.frac,h) } else { backing_start(r.left,r.right,self.frac,w) };
        (self.wx, self.wy) = match self.edge {
            0 => (r.left, c),
            1 => (r.right - w, c),
            2 => (c, r.top),
            _ => (c, r.bottom - h),
        };
    }

    fn build(&mut self) {
        let s = self.s;
        self.built = (self.edge, 0);
        self.ink=Vec::new(); self.inner_mask=Vec::new();
        self.bb = [0; 4];
        self.ink_key = [0.0; 16];
        let ws = self.panel_scale(self.dpi,self.zs.x.max(self.zs.t),self.mon)*1.25;
        let (cw,ch)=self.card_size();let ch=if self.last_card==6 {310.0}else {ch};let (n, a) = (((cw.max(ch).max(SW) + M) * ws) as i32, ((cw.max(ch).max(SW) + 2.0 * M) * ws) as i32);
        (self.bw, self.bh) = if self.horiz() { (n, a) } else { (a, n) };
        self.resize_surface(self.bw,self.bh);
        let _ = s;
        self.retext();
    }

    fn resize_surface(&mut self,width:i32,height:i32) {
        self.bw=width;self.bh=height;
        self.bb=[0;4];self.ink_key=[0.0;16];self.ink=Vec::new();self.inner_mask=Vec::new();
        unsafe {
            let (bmp, bits) = dib(self.mdc, self.bw, self.bh);
            assert!(!bmp.is_null() && !bits.is_null(), "Cannot allocate drawing surface");
            let old = SelectObject(self.mdc, bmp);
            if !self.bmp.is_null() {
                DeleteObject(old);
            } else {
                self.stock_bmp = old;
            }
            self.bmp = bmp;
            self.bits = bits as *mut u32;
        }
    }
    fn step_carry_scale(&mut self,dt:f32) {
        unsafe {
            let hm=MonitorFromPoint(POINT {x:self.dx as i32,y:self.dy as i32},MONITOR_DEFAULTTONEAREST);
            if hm!=self.carry_monitor {
                self.carry_monitor=hm;let (mut x,mut y)=(96,96);
                GetDpiForMonitor(hm,MDT_EFFECTIVE_DPI,&mut x,&mut y);
                self.carry_scale.t=visible_scale(x as f32/96.0,self.zs.x,work_rect(hm));
            }
        }
        self.carry_scale.step(dt);self.s=self.carry_scale.x;
        let needed=(220.0*self.s).ceil() as i32;
        if needed>self.bw || needed>self.bh {
            self.resize_surface(self.bw.max(needed),self.bh.max(needed));self.built=(9,0);
        }
    }

    fn retext(&mut self) {
        let sizes = ((13.0 * self.s).round() as i32, (12.0 * self.s).round() as i32);
        if self.font_px == sizes { return; }
        self.font_px = sizes;
        let size=(96.0*self.s).ceil() as usize;
        if self.mascot.w!=size as i32 {let mask=attention::body_mask(size);self.mascot_surface=Some(Arc::new(attention::Surface::new(size,&mask)));self.mascot=Txt {w:size as i32,h:size as i32,a:mask};}
        self.t_tips = TIPS.iter().map(|t| text_ink(self.language.tr(t), 13.0 * self.s)).collect();
        self.stexts();
        self.stats_texts();
    }

    fn stexts(&mut self) {
        let s = self.s;
        let on = if self.startup_job.is_some() { "Inicio: …" } else if self.startup_error {"Inicio: error"} else if self.autostart.unwrap_or(false) { "Inicio: sí" } else { "Inicio: no" };
        let vals = [THEMES[self.theme].0, SIZES[self.size].0, GAMES[self.games], on];
        self.t_val = vals.iter().map(|t| text_ink(self.language.tr(t), 12.0 * s)).collect();
        self.t_back = text_ink(self.language.tr("‹ Ajustes"),12.0*s);
        self.t_language=["EN","ES"].iter().map(|t|text(t,9.0*s,600)).collect();
        self.choice_text();
        if self.mode==5 {self.display_texts();}
        if self.mode==6 {self.disk_texts();}
        if self.mode==7 && self.file_plan.is_some() {self.file_texts();}
        if self.mode==8 {self.song_texts();}
        if self.mode==9 {self.overview_texts();}
    }

    // Place the visible ink, independently of the backing bitmap margins.
    // The card's own spring moves its centre inward as settings grow.
    // Some(mirror) while docked in a top corner (left: 1, right: -1); bottom corners are left to the taskbar
    fn corner_sx(&self) -> Option<f32> {
        (self.edge<2 && self.frac<=1e-6).then_some(if self.edge==0 {1.0} else {-1.0})
    }
    // The bottom edge belongs to the taskbar: the drop runs along it like a wave to the nearer side and docks there.
    fn slide_off_bottom(&mut self, pt: POINT) {
        let r=unsafe {dock_work_rect(MonitorFromPoint(pt,MONITOR_DEFAULTTONEAREST))};
        let left=pt.x-r.left<=r.right-pt.x;
        let y=r.bottom-(60.0*self.s) as i32;
        self.dive=Some((if left {0} else {1},POINT {x:if left {r.left} else {r.right-1},y}));
        self.fly=true;self.gentle=false;self.landing=None;
    }
    // A landing near a top corner nests in that corner and rolls into it with a bounce.
    fn snap_corner(&mut self, edge: usize, pt: POINT) -> (usize, POINT) {
        let r=unsafe {dock_work_rect(MonitorFromPoint(pt,MONITOR_DEFAULTTONEAREST))};
        let zone=(CORNER_ZONE*self.s) as i32;
        let (dl,dr)=(pt.x-r.left,r.right-1-pt.x);
        if edge<3 && pt.y-r.top<zone && dl.min(dr)<zone {
            let e=if dl<=dr {0} else {1};
            self.roll=Sp {x:1.0,v:0.0,t:1.0,k:150.0,c:20.0};
            return (e,POINT {x:if e==0 {r.left} else {r.right-1},y:r.top});
        }
        self.roll=Sp::new(1.0,170.0,17.0);
        (edge,pt)
    }
    fn along_origin(&self) -> f32 {
        let (lo, hi, start) = if self.horiz() {
            (self.mon.top, self.mon.bottom, self.wy)
        } else {
            (self.mon.left, self.mon.right, self.wx)
        };
        let half0 = PL / 2.0 + 32.0;
        let (cw,ch)=self.card_size();
        let half1 = (if self.horiz() { ch } else { cw }) / 2.0 + 32.0;
        let half = (half0 + (half1 - half0) * self.big.x.clamp(0.0, 1.0)) * self.s;
        dock_center(lo, hi, self.frac, half) - start as f32
    }

    fn attachment_offset(&self) -> f32 {
        let (lo,hi,start) = if self.horiz() {(self.mon.top,self.mon.bottom,self.wy)} else {(self.mon.left,self.mon.right,self.wx)};
        lo as f32+self.frac*(hi-lo) as f32-start as f32-self.along_origin()
    }

    // edge space <-> window px
    // the corner frame while docked in a top corner: diagonal when roll=0, the plain edge frame when roll=1
    fn corner_frame(&self)->Option<[f32;6]> {
        if self.attention.running() {return None;} // the greeting character stands on the plain edge
        self.corner_sx().map(|mirror| {
            let roll=self.roll.x.clamp(0.0,1.0);let y0=(self.mon.top-self.wy) as f32;
            [(1.0-roll)*std::f32::consts::FRAC_PI_4,roll*(self.along_origin()-y0),self.plane(),y0,mirror,26.0*self.s*(1.0-roll).clamp(0.0,1.0)]
        })
    }
    fn to_xy(&self,n:f32,a:f32)->(f32,f32) {
        if let Some(f)=self.corner_frame() {return corner_to_xy(&f,n,a);}
        let p=self.plane();match self.edge {0=>(p+n,self.along_origin()+a),1=>(p-n,self.along_origin()+a),2=>(self.along_origin()+a,p+n),_=>(self.along_origin()+a,p-n)}
    }
    fn plane(&self)->f32 {match self.edge {0=>(self.mon.left-self.wx) as f32,1=>(self.mon.right-self.wx) as f32,2=>(self.mon.top-self.wy) as f32,_=>(self.mon.bottom-self.wy) as f32}}


    fn to_na(&self,x:f32,y:f32)->(f32,f32) {
        if let Some(f)=self.corner_frame() {return corner_to_na(&f,x,y);}
        let p=self.plane();match self.edge {0=>(x-p,y-self.along_origin()),1=>(p-x,y-self.along_origin()),2=>(y-p,x-self.along_origin()),_=>(p-y,x-self.along_origin())}
    }


    fn cur(&self) -> usize {
        self.order[self.idx.rem_euclid(NB as i32) as usize]
    }

    fn btn_at(&self, x: f32, y: f32) -> Option<usize> {
        let (n, a) = self.to_na(x, y);
        let s = self.s;
        ((n - PW / 2.0 * s).abs() <= 26.0 * s && (a + 8.0 * s).abs() <= 26.0 * s).then(|| self.cur())
    }

    fn choice_text(&mut self) {
        let selected = self.theme;
        let index = if self.choice>=0 {self.choice as usize} else {selected};
        let label = self.language.tr(THEMES[index].0);
        self.t_choice=text_ink(label,12.0*self.s);
    }
    fn choice_count(&self) -> usize { THEMES.len() }
    fn choice_center(&self,index: usize) -> (f32,f32) {
        let (x,y)=self.card_origin(); let s=self.s;
        (x+(SW/2.0+(index%4) as f32*47.0-70.5)*s,y+(47.0+(index/4) as f32*39.0)*s)
    }
    fn parallax(&self) -> (f32,f32) {
        let (ox,oy)=self.to_xy(0.0,0.0);
        let (x,y)=self.to_xy(self.par_n.x*1.4*self.s,self.par_a.x*1.8*self.s);
        (x-ox,y-oy)
    }
    fn choice_draw_center(&self,index:usize) -> (f32,f32) {
        let (x,y)=self.choice_center(index); let (px,py)=self.parallax();
        (x+px*0.7+self.choice_x[index].x*self.s,y+py*0.7+self.choice_y[index].x*self.s)
    }
    fn step_choice_motion(&mut self,dt:f32,mouse:Option<(f32,f32)>) -> bool {
        let mut dirty=false;
        for i in 0..16 {
            let (cx,cy)=self.choice_center(i);
            let (x,y,force)=if let Some((mx,my))=mouse {
                let (dx,dy)=((mx-cx)/self.s,(my-cy)/self.s);
                let force=(-(dx*dx+dy*dy)/(65.0*65.0)).exp();
                ((dx/24.0).clamp(-1.0,1.0)*3.0*force,(dy/24.0).clamp(-1.0,1.0)*2.5*force,force)
            } else {(0.0,0.0,0.0)};
            self.choice_x[i].t=x; self.choice_y[i].t=y; self.choice_force[i].t=force;
            self.choice_presence[i].t=if i==self.theme {0.0} else {1.0};
            dirty |= self.choice_x[i].step(dt)|self.choice_y[i].step(dt)|self.choice_force[i].step(dt)|self.choice_presence[i].step(dt);
        }
        dirty
    }
    fn choice_at(&self,x: f32,y: f32) -> Option<usize> {
        (0..self.choice_count()).filter(|&i| i!=self.theme && self.choice_presence[i].x>0.35).find(|&i| {
            let (cx,cy)=self.choice_draw_center(i);
            (x-cx).abs()<=19.0*self.s && (y-cy).abs()<=16.0*self.s
        })
    }
    fn picker_back_at(&self,x: f32,y: f32) -> bool {
        let (ox,oy)=self.card_origin();
        x>=ox+8.0*self.s && x<=ox+110.0*self.s && y>=oy+2.0*self.s && y<=oy+29.0*self.s
    }
    fn cycle_size(&mut self) {
        self.size=(self.size+1)%SIZES.len(); self.zs.t=SIZES[self.size].1;
    }
    fn open_picker(&mut self) {
        self.picker.t=1.0; self.choice = -1;
        self.choice_x=[Sp::new(0.0,180.0,13.0);16];
        self.choice_y=[Sp::new(0.0,180.0,13.0);16];
        self.choice_force=[Sp::new(0.0,180.0,13.0);16];
        for i in 0..16 {self.choice_presence[i]=Sp::new(if i==self.theme {0.0} else {1.0},260.0,32.0);}
        self.choice_press=[Sp {x:0.72,v:0.0,t:1.0,k:520.0,c:13.0};16];
        self.choice_glyph=[Sp {x:0.6,v:0.0,t:1.0,k:420.0,c:11.0};16];
        self.choice_text(); self.settings_hover(-1);
    }
    fn select_choice(&mut self,index: usize) -> bool {
        if index>=self.choice_count() {return false;}
        if index!=self.theme {
            let previous=self.theme;
            self.choice_presence[previous].t=1.0;
            self.choice_press[previous].x=0.72;
            self.choice_presence[index].t=0.0;
            self.theme=index; let (x,y)=self.choice_draw_center(index);
            self.fills.push((index,0.0,x,y));
            self.big.v=(self.big.v+1.2).min(2.4);
            self.spread.v=(self.spread.v+0.8).min(1.6);
        }
        self.stexts(); true
    }
    fn picker_click(&mut self,x: f32,y: f32) {
        if self.picker_back_at(x,y) { self.picker.t=0.0; self.choice = -1; return; }
        let Some(index)=self.choice_at(x,y) else {return};
        self.choice_press[index].x=0.74; self.choice_glyph[index].x=0.6;
        let previous=self.theme;
        if self.select_choice(index) {
            if previous!=self.theme {
                if let Some(fill)=self.fills.last_mut() {fill.2=x; fill.3=y;}
            }
            self.save_settings();
        }
    }

    // settings card top-left (window px)
    fn card_size(&self) -> (f32,f32) {
        if self.last_card==9 {(OV_W,OV_HEAD+self.ov_rows as f32*OV_ROW+OV_FOOT)} else if self.last_card==4 {(200.0,140.0)} else if self.last_card==5 {(220.0,186.0)} else if self.last_card==8 {(300.0,212.0)} else if self.last_card==6 {(316.0,250.0+60.0*self.disk_detail.x.clamp(0.0,1.0))} else if self.last_card==7 {(260.0,if self.file_extract {226.0}else {316.0})} else {(SW,SH)}
    }

    fn card_origin(&self) -> (f32, f32) {
        let s = self.s;
        let (cw,ch)=self.card_size();
        let plane=self.plane();
        match self.edge {
            0 => (plane, self.along_origin() - ch * s / 2.0),
            1 => (plane - cw * s, self.along_origin() - ch * s / 2.0),
            2 => (self.along_origin() - cw * s / 2.0, plane),
            _ => (self.along_origin() - cw * s / 2.0, plane - ch * s),
        }
    }

    // settings tile centres (window px), 2 x 2
    fn tile_c(&self, r: usize) -> (f32, f32) {
        let (ox, oy) = self.card_origin();
        let s = self.s;
        // each row is a tile (about 24 above its centre) plus its value text (48 below), with room for the EN/ES switch
        (ox + SW * s * if r.is_multiple_of(2) { 0.29 } else { 0.71 }, oy + if r < 2 { 48.0 } else { 134.0 } * s)
    }

    fn row_at(&self, x: f32, y: f32) -> Option<usize> {
        (0..SET_ICON.len()).find(|&r| {
            let (cx, cy) = self.tile_c(r);
            (x-cx).abs()<=36.0*self.s && y>=cy-32.0*self.s && y<=cy+50.0*self.s
        })
    }

    fn attention_along(&self)->f32 {
        let (lo,hi,start)=if self.horiz() {(self.mon.top,self.mon.bottom,self.wy)} else {(self.mon.left,self.mon.right,self.wx)};
        dock_center(lo,hi,self.frac,52.0*self.s)-start as f32-self.along_origin()
    }
    fn mascot_rect(&self)->[f32;4] {
        let rise=self.attention.rise.x;let melt=self.attention.melting();
        let (cx,cy)=self.to_xy((-34.0+58.0*rise)*self.s,self.attention_along());
        let stretch=(self.attention.rise.v*0.018).clamp(-0.08,0.1);
        [cx,cy,48.0*self.s*(1.0-stretch+melt*0.3),48.0*self.s*(1.0+stretch-melt*0.4)]
    }
    fn mascot_at(&self,x:f32,y:f32)->bool {
        if !self.attention.running() {return false;}
        let world=POINT {x:(self.wx as f32+x) as i32,y:(self.wy as f32+y) as i32};
        if !on_monitor(self.mon,world) {return false;}
        let (n,a)=self.to_na(x,y);self.shape().d(n,a)<0.5
    }
    fn shape(&self) -> Shape {
        let s = self.s;
        let horiz = self.horiz();
        let pk = self.peek.x.max(0.0);
        let mut pa = if self.attention.running() {self.attention_along()} else {self.lean.x+self.attachment_offset()*(1.0-self.open.x.clamp(0.0,1.0))};
        let corner=self.corner_frame();
        if corner.is_some() {pa*=self.roll.x.clamp(0.0,1.0);}
        let big = self.big.x;
        let (cw,ch)=self.card_size();
        let (sn, sa) = if horiz { (cw, ch / 2.0) } else { (ch, cw / 2.0) };
        let ext0 = PEEK * pk + PW * self.open.x.max(0.0);
        let ha0 = PL / 2.0 * (0.25 + 0.75 * self.spread.x.max(0.0)) + 10.0 * pk;
        let swell=if self.attention.running() {self.attention.rise.x.max(0.0)} else {0.0};
        let ext = (ext0 + (sn - PW) * big * self.open.x.clamp(0.0, 1.0)+18.0*swell) * s;
        let ha = (ha0 + (sa - PL / 2.0) * big * self.spread.x.clamp(0.0, 1.0)+14.0*swell) * s;
        let kf=30.0*s*(ext/(60.0*s)).clamp(0.0,1.0)+0.01;
        if !self.attention.running() {
            let (lo,hi,start)=if horiz {(self.mon.top,self.mon.bottom,self.wy)} else {(self.mon.left,self.mon.right,self.wx)};
            let origin=start as f32+self.along_origin();let half=(ha+kf+2.0*s).min((hi-lo) as f32/2.0);
            pa=(origin+pa).clamp(lo as f32+half,hi as f32-half)-origin;
        }
        // the liquid label grows out of the drop next to the button
        let tp = self.tip.x.max(0.0);
        let tl = self.t_tips.get(self.cur()).map_or(0.0, |t| t.w as f32) + 40.0 * s;
        let tip = if tp > 0.01 {
            // it grows out of the ink itself: its inner end starts 20 px inside the drop, its size runs to 0 smoothly
            let thick = 15.0 * s * tp.min(1.0).sqrt();
            let inset = 20.0 * s;
            if horiz {
                let long = ((tl + inset) / 2.0 * tp).max(thick);
                [ext - inset + long, -8.0 * s, long, thick]
            } else {
                let long = (tl / 2.0 * tp).max(thick);
                [ext - inset + thick + 12.0 * s * tp.min(1.0), -8.0 * s, thick, long]
            }
        } else {
            [0.0; 4]
        };
        // corner: the bubble leaves the button level with the screen and grows toward its middle
        let corner_now=self.corner_frame();
        let (tip,tip_u)=match corner_now {
            Some(f) if tp>0.01 => {
                let (c,sn)=(f[0].cos(),f[0].sin());let (nn,aa)=(PW/2.0*s+f[5],-8.0*s+f[1]);
                let (bux,buy)=(nn*c-aa*sn,nn*sn+aa*c);
                let thick=15.0*s*tp.min(1.0).sqrt();let long=((tl+20.0*s)/2.0*tp).max(thick);
                ([0.0;4],Some([bux-18.0*s+long,buy,long,thick]))
            }
            _ => (tip,None),
        };
        // ripples run along the edge only after the drop lands there (a throw, a sink, rising from the sea);
        // opening it or the greeting never ripple the edge
        let (mut rip,mut drops)=((0.0,0.0),[(0.0,0.0,0.0);2]);
        if self.land_t>=0.0 && !self.attention.running() {
            let t=self.land_t;let f=self.land_f;
            rip=if self.soft {(6.0*s*(f/0.45)*(-2.0*t).exp(),t*0.7)} else {(7.0*s*f.min(1.0)*(-2.2*t).exp(),t*0.8)};
            if !self.soft {drops=impact_drops(self.edge,self.land_velocity,f,t,s,pa);}
        }
        let bridge=if self.pull.x>0.02 {
            let root=((self.pull_anchor.0-self.pull_normal.0*5.0)*s,(self.pull_anchor.1-self.pull_normal.1*5.0)*s);
            let tip=(self.pull_n.x*s,self.pull_a.x*s);let length=len(tip.0-root.0,tip.1-root.1)/s;
            let force=self.pull.x.clamp(0.0,1.0);
            // a thick, rounded pull of ink (it used to thin to a 1 px filament that read as a stray line)
            Some(ink_web::Bridge::new(root,tip,self.pull_normal,(-self.pull_n.v*s*0.006,-self.pull_a.v*s*0.006),[12.0*s*force,5.0*s*force,6.0*s*force/(1.0+length/40.0).sqrt(),1.0]))
        } else {None};
        let ball=self.detach_ball();
        let tail_edge=self.to_na(self.tail.0-self.wx as f32,self.tail.1-self.wy as f32);
        let neck=if ball.3>0.01 {
            let length=len(ball.0,ball.1-pa)/s;
            Some(ink_web::Bridge::new((0.0,pa),(ball.0,ball.1),(1.0,0.0),(0.0,(tail_edge.1-ball.1).clamp(-12.0*s,12.0*s)*0.3),[ball.2*0.55,ball.2*0.65,ball.2*0.25*ball.3*ball.3/(1.0+length/20.0).sqrt(),ball.3]))
        } else {None};
        let radius=40.0*s;let (hn,cn)=((ext+radius)*0.5,(ext-radius)*0.5);
        let mouse_core=sd_box(self.mouse.0-cn,self.mouse.1-pa,hn,ha,(110.0*(1.0-big)+30.0*big)*s);
        // A pull wholly inside opaque ink cannot affect either its contour or the text mask.
        let mouse=if self.mpres.x>0.01 && big<0.5 && mouse_core> -109.0*s { (self.mouse.0,self.mouse.1,3.5*s*self.mpres.x.clamp(0.0,1.0)) } else {(0.0,0.0,0.0)};
        let mut shape = Shape {
            ext,
            ha,
            rad: (110.0 * (1.0 - big) + 30.0 * big) * s,
            kf,
            wob: (self.open.v.abs() * 0.6 + self.spread.v.abs() * 0.4 + self.car.v.abs() * 1.5 + self.big.v.abs() * 0.5).min(6.0) * s * 0.5,
            t: self.time,
            ph: self.ph,
            s,
            pa,
            mouse,
            ball,
            tip,
            drops,
            bridge,neck,
            surface:if self.attention.running() {self.mascot_surface.clone()} else {None},
            surface_rect:self.mascot_rect(),
            surface_map:(self.edge,self.plane(),self.along_origin()),
            corner,
            tip_u,
            surface_blend:(14.0+12.0*swell)*s*if self.attention.rise.t==0.0 {(swell/0.15).clamp(0.001,1.0)} else {1.0},
            surface_erosion:(1.0-self.attention.opacity())*35.0*s,
            rip,
            arrival:self.arrival.filter(|_|self.land_t>=0.0 && self.land_t<0.28).map(|f| {
                let project=|p:(f32,f32)|self.to_na(p.0-self.wx as f32,p.1-self.wy as f32);
                let dir=match self.edge {0=>f.dir,1=>(-f.dir.0,f.dir.1),2=>(f.dir.1,f.dir.0),_=>(-f.dir.1,f.dir.0)};
                let q=(self.land_t/0.28).clamp(0.0,1.0);
                Arrival {head:project(f.head),tail:project(f.tail),r:f.r,dir,tail_r:f.tail_r,wall:f.wall,mix:q*q*(3.0-2.0*q)}
            }),
        };
        // in a corner the splash, its droplets and the arrival ball belong to an edge frame: drop them there
        if shape.corner.is_some() {shape.rip=(0.0,0.0);shape.drops=[(0.0,0.0,0.0);2];shape.arrival=None;}
        shape
    }

    // cursor distance from the edge (logical px), or huge when it is not alongside the drop
    fn near(&self, pt: POINT) -> f32 {
        if !on_monitor(self.mon, pt) { return 1e9; }
        if let (Some(mirror),false)=(self.corner_sx(),self.active) {
            let (ux,uy)=(mirror*((pt.x-self.wx) as f32-self.plane()),(pt.y-self.mon.top) as f32);
            return if ux> -1.0 && uy> -1.0 && len(ux,uy)<220.0*self.s {ux.min(uy).max(0.0)/self.s} else {1e9};
        }
        let (n, a) = self.to_na((pt.x-self.wx) as f32, (pt.y-self.wy) as f32);
        let along = ((a-self.attachment_offset()).abs()/self.s-PL/2.0).max(0.0);
        len(n.max(0.0)/self.s,along)
    }

    fn open_panel(&mut self) {
        self.roll.k=170.0;self.roll.c=17.0;
        if self.attention.running() {self.open.x=self.open.x.max(self.attention.rise.x*0.35);self.attention.stop();self.ink_key=[f32::NAN;16];}
        if self.active && self.open.t>0.0 { self.raise(); return; }
        if self.hidden {
            self.hidden=false;
            unsafe { ShowWindow(self.hwnd,SW_SHOWNOACTIVATE); }
        }
        self.place();
        self.active = true;
        self.manual_open=true;self.away=0.0;
        self.land_t = -1.0;
        self.open = Sp { x: self.open.x, v: 0.0, t: 1.0, k: 240.0, c: 17.0 };
        self.spread = Sp { x: self.spread.x, v: 0.0, t: 1.0, k: 170.0, c: 15.0 };
        self.splash = Sp { x: 0.0, v: 7.0, t: 0.0, k: 90.0, c: 7.0 };
        self.ph = self.rnd() * std::f32::consts::TAU;
        self.since = 0.0;
        self.started = false;
        self.press = [Sp::new(0.6, 520.0, 13.0); NB];
        self.car = Sp::new(self.idx as f32, 260.0, 16.0);
        self.big = Sp::new(0.0, 190.0, 16.0);
        self.tip = Sp::new(0.0, 230.0, 14.0);
        self.mode = if self.busy.is_some() {1} else {0};
        self.mode_t=0.0;
        self.hover = -1;
        self.ov = Sp::new(if self.mode==1 {1.0} else {0.0}, 260.0, 24.0);
        self.res = Sp::new(0.0, 260.0, 20.0);
        self.away = 0.0;
    }

    fn open_settings(&mut self) {
        if self.mode==1 { self.raise(); return; }
        if !self.active {
            self.open_panel();
        }
        if self.autostart.is_none() && self.startup_job.is_none() {
            self.startup_job = Some(startup_job(None));
            self.stexts();
        }
        self.mode = 3;
        self.last_card=3;
        self.picker=Sp::new(0.0,230.0,22.0);
        self.choice = -1;
        self.big.t = 1.0;
        self.tip.t = 0.0;
        self.rp = [Sp { x: 0.6, v: 0.0, t: 1.0, k: 520.0, c: 13.0 }; NSET];
    }

    fn open_monitor(&mut self) {
        if self.mode==1 {return;}
        if !self.active {self.open_panel();}
        self.mode=4;self.last_card=4;self.big.t=1.0;self.tip.t=0.0;
        self.stats=performance::Snapshot::default();
        self.stats_texts();
    }
    fn stats_texts(&mut self) {
        let snapshot=self.stats;
        let percent=|value:Option<f64>| value.map_or_else(|| "—".to_owned(),|v|format!("{v:.0}%"));
        let gb=|value:u64| value as f64/(1024.0*1024.0*1024.0);
        let available=if snapshot.total==0 {self.language.tr("Disponible: —").to_owned()} else {format!("{:.1} {}",gb(snapshot.available),self.language.tr("GB disponibles"))};
        let standby=snapshot.standby.map_or_else(|| self.language.tr("Caché: —").to_owned(),|v|format!("{:.1} {}",gb(v),self.language.tr("GB de caché incluidos")));
        let labels=[self.language.tr("‹ Volver").to_owned(),self.language.tr("Rendimiento").to_owned(),"CPU".to_owned(),"RAM".to_owned(),"GPU".to_owned(),
            percent(snapshot.cpu),percent(snapshot.ram_percent()),percent(snapshot.gpu),available,standby,self.language.tr(snapshot.advice()).to_owned()];
        self.t_stats=labels.iter().enumerate().map(|(i,t)|if i<2 {text_ink(t,9.0*self.s)} else {text(t,if (5..=7).contains(&i) {18.0} else if i==8 {11.0} else {9.0}*self.s,600)}).collect();
    }
    fn monitor_back_at(&self,x:f32,y:f32)->bool {
        let (ox,oy)=self.card_origin();
        x>=ox+8.0*self.s && x<=ox+64.0*self.s && y>=oy+2.0*self.s && y<=oy+29.0*self.s
    }

    fn language_at(&self,x:f32,y:f32)->bool {
        if self.mode!=3 || self.open.t==0.0 || self.picker.t>0.0 {return false;}
        let (ox,oy)=self.card_origin();
        (x-(ox+118.0*self.s)).abs()<=29.0*self.s && (y-(oy+LANG_Y*self.s)).abs()<=13.0*self.s
    }
    fn language_position(&self,x:f32)->f32 {
        let (ox,_)=self.card_origin();
        ((x-ox-105.0*self.s)/(26.0*self.s)).clamp(0.0,1.0)
    }
    fn set_language(&mut self,language:Language) {
        if language!=self.language {
            self.other_labels=Some(LanguageLabels {tips:self.t_tips.clone(),settings:self.t_val.clone(),back:self.t_back.clone(),choice:self.t_choice.clone(),stats:self.t_stats.clone()});
        }
        self.language=language;
        self.language_slide.t=language as u8 as f32;
        self.language_text.t=language as u8 as f32;
        UI_LANGUAGE.store(language as u8,Ordering::Relaxed);
        self.font_px=(0,0);self.retext();
    }

    fn settings_hover(&mut self, hovered: i32) {
        hover_feedback(self.shover,hovered,&mut self.rp,&mut self.sgp);
        self.shover = hovered;
    }

    fn step_setting_buttons(&mut self, dt: f32) -> bool {
        let mut dirty = false;
        for r in 0..NSET {
            let hovered = self.shover == r as i32;
            self.rp[r].t = 1.0;
            self.row_hov[r].t = if hovered { 1.0 } else { 0.0 };
            self.rh[r].t = if hovered { 1.0 } else { 0.0 };
            dirty |= self.rp[r].step(dt) | self.row_hov[r].step(dt)
                | self.sgp[r].step(dt) | self.rh[r].step(dt);
        }
        dirty
    }

    fn step_away(&mut self,inside:bool,dt:f32) {
        if inside {self.manual_open=false;}
        self.away=if inside || self.down.is_some() {0.0}else {self.away+dt};
        // a found song waits for you (it opens wherever the cursor happens to be); hover it and leave to close it
        let delay=if self.manual_open {if self.mode>=8 {30.0} else {3.0}}else if self.mode!=0 {0.45}else {0.25};
        if self.away>delay && self.open.t>0.0 {self.close();}
    }
    fn poll_disk(&mut self)->bool {
        let mut changed=false;let mut finished=false;
        if let Some(job)=&self.disk_job {loop {match job.receiver.try_recv() {
            Ok(snapshot)=>{finished|=snapshot.done;self.disk_snapshot=snapshot;changed=true;},
            Err(std::sync::mpsc::TryRecvError::Empty)=>break,
            Err(std::sync::mpsc::TryRecvError::Disconnected)=>{finished=true;break;}
        }}}
        if finished {self.disk_job=None;changed=true;}
        if changed {
            let total=self.disk_snapshot.total().max(1) as f32;for i in 0..8 {self.disk_mix[i].t=self.disk_snapshot.sizes[i] as f32/total;}
            if self.active && self.mode==6 && self.open.t>0.0 && (self.disk_job.is_none() || self.disk_texts_at.elapsed().as_secs_f32() >= 1.0) {self.disk_texts_at=Instant::now();self.disk_texts();}
        }changed
    }
    fn close(&mut self) {
        self.manual_open = false;
        self.ov_drag=None;
        self.language_drag=false;self.language_slide.t=self.language as u8 as f32;
        self.perf_session=None;
        // exits are faster than entrances, and land without a bounce
        self.roll.t=1.0;self.roll.k=220.0;self.roll.c=20.0;
        self.open = Sp { t: 0.0, k: 320.0, c: 34.0, ..self.open };
        self.spread = Sp { t: 0.0, k: 300.0, c: 32.0, ..self.spread };
        self.big.t = 0.0;
        self.tip = Sp { t: 0.0, k: 400.0, c: 40.0, ..self.tip };
    }

    fn rest(&mut self) {
        self.pull=Sp::new(0.0,260.0,25.0);
        self.perf_session=None;self.file_receive=0.0;self.manual_open=false;
        if self.last_card==6 {self.last_card=3;self.built=(9,0);}
        self.disp_shot=None; // the screen snapshot only lives while the display card is out
        self.t_disk.clear();self.disk_labels.clear();self.disk_drive_labels.clear();
        if self.last_card==7 {self.last_card=3;self.built=(9,0);self.t_file.clear();}
        self.active = false;
        self.mode = 0;
        self.open = Sp::new(0.0, 240.0, 17.0);
        self.spread = Sp::new(0.0, 170.0, 15.0);
        if self.land_t < 0.0 {
            self.peek = Sp::new(0.0, 260.0, 14.0);
        }
        self.splash = Sp::new(0.0, 90.0, 7.0);
        self.big = Sp::new(0.0, 190.0, 16.0);
        self.tip = Sp::new(0.0, 230.0, 14.0);
        self.place();
        self.render();
        // Keep hot drawing pages resident; trimming causes page faults on reopening.
    }

    fn disk_texts(&mut self) {
        let stats=&self.disk_snapshot;let selected=self.disk_selected;
        let mut labels=vec![self.language.tr("‹ Volver").to_owned(),self.language.tr("Disco").to_owned(),disk::format(stats.total()),
            if stats.capacity==0 {self.language.tr("Sin analizar").to_owned()} else {format!("{} · {} {}",self.language.tr(if self.disk_job.is_some() {"Analizando"} else if stats.done {"Analizados"} else {"Parcial"}),disk::format(stats.free),self.language.tr("libres"))},self.language.tr(if self.disk_job.is_some() {"Cancelar"} else {"Analizar"}).to_owned(),self.disk_root.to_string_lossy().chars().take(14).collect()];
        labels.extend(disk::NAMES.iter().map(|s|self.language.tr(s).to_owned()));
        labels.extend(stats.sizes.iter().map(|v|disk::format(*v)));
        labels.push(format!("{} · {}",self.language.tr(disk::NAMES[selected]),disk::format(stats.sizes[selected])));
        let advice=stats.top[selected].first().map_or(disk::Advice::Personal,|i|i.advice);labels.push(self.language.tr(advice.text()).to_owned());
        for i in 0..3 {
            labels.push(stats.top[selected].get(i).map_or_else(||"—".to_owned(),|item| {
                let name=item.path.file_name().unwrap_or_default().to_string_lossy();let short:String=name.chars().take(39).collect();
                format!("{}{} · {}",short,if name.chars().count()>39 {"…"} else {""},disk::format(item.bytes))
            }));
        }
        labels.push(self.language.tr(if selected<2 {"Desinstalar apps"} else {"Revisar limpieza"}).to_owned());labels.push(format!("{} {} · {} {}",stats.files,self.language.tr("archivos"),stats.skipped,self.language.tr("omitidos")));
        labels.push(self.language.tr(if self.disk_detail.t>0.5 {"Menos"}else {"Archivos"}).to_owned());
        labels[3]=if stats.capacity==0 {self.language.tr("Sin analizar").to_owned()}else {format!("{} · {} {}",disk::format(stats.total()),disk::format(stats.free),self.language.tr("libres"))};
        if stats.skipped>0 || (stats.capacity>0 && !stats.done && self.disk_job.is_none()) {labels[3].push_str(&format!(" · {}",self.language.tr("Parcial")));}
        if stats.capacity==0 {labels[23]=self.language.tr("Elige un disco y pulsa Analizar").to_owned();}
        if self.disk_text_scale!=self.s {self.t_disk.clear();self.disk_labels.clear();self.disk_text_scale=self.s;self.disk_drive_labels.clear();}
        for (i,label) in labels.iter().enumerate() {
            if self.disk_labels.get(i)!=Some(label) {
                let size=if i==2 {19.0} else if i==1 {12.0} else if i==22 {11.0} else if i==23||i==28 {8.0} else if i==0||i==4||i==27||(6..14).contains(&i) {10.0} else {9.0}*self.s;
                let ink=i==0||i==1||i==4||i==22||i==27||i==29||(6..14).contains(&i);
                let width=if (6..14).contains(&i) {220.0}else if (14..22).contains(&i) {51.0}else if i==5 {42.0}else if i==28 {130.0}else if i==27 {145.0}else {288.0}*self.s;
                let value=if i==23 {text_wrap(label,size,288.0*self.s)}else {text_fit(label,size,if i==2 {700}else {500},ink,width)};
                if i<self.t_disk.len() {self.t_disk[i]=value;} else {self.t_disk.push(value);}
            }
        }self.disk_labels=labels;
        if self.disk_drive_labels.len()!=self.disk_drives.len() {self.disk_drive_labels=self.disk_drives.iter().map(|p|text(&p.to_string_lossy().chars().take(2).collect::<String>(),10.0*self.s,600)).collect();}
    }
    fn open_disk(&mut self) {
        self.open_panel();self.mode=6;self.last_card=6;self.big.t=1.0;self.tip.t=0.0;self.manual_open=true;
        self.disk_detail=Sp::new(0.0,190.0,25.0);self.disk_picker=Sp::new(0.0,190.0,25.0);self.disk_drives=disk::roots();self.disk_drive_labels.clear();
        self.built=(9,0);self.place();self.disk_texts();
    }
    fn start_disk(&mut self,root:std::path::PathBuf) {
        self.disk_picker.t=0.0;self.disk_reveal=Sp::new(0.0,160.0,27.0);self.disk_root=root;self.disk_snapshot=disk::Snapshot::default();self.disk_mix=[Sp::new(0.0,190.0,24.0);8];
        self.disk_job=Some(disk::Scan::start(self.disk_root.clone()));self.disk_texts();self.anim=true;
    }
    fn disk_tiles(&self)->[[f32;4];8] {disk::map(self.disk_mix.map(|f|f.x.max(0.0)))}
    fn disk_at(&self,x:f32,y:f32)->Option<usize> {
        let (ox,oy)=self.card_origin();let (x,y)=((x-ox)/self.s,(y-oy)/self.s);
        if y<28.0 {return if x<75.0 {Some(14)} else if x>244.0 {Some(8)} else if x>185.0 {Some(9)} else {None};}
        let footer=213.0+60.0*self.disk_detail.x.clamp(0.0,1.0);
        if (footer-4.0..footer+24.0).contains(&y) {if x<170.0 {return Some(13);}
 if x>200.0 {return Some(16);}}
        if self.disk_picker.t>0.5 {
            if (14.0..302.0).contains(&x) && (42.0..106.0).contains(&y) {let i=((y-42.0)/(64.0/3.0)) as usize*9+((x-14.0)/32.0) as usize;if i<self.disk_drives.len() {return Some(20+i);}}return None;
        }
        if self.disk_detail.x>0.8 && (203.0..254.0).contains(&y) {let i=((y-203.0)/17.0) as usize;if self.disk_snapshot.top[self.disk_selected].get(i).is_some() {return Some(10+i);}}
        for (i,r) in self.disk_tiles().iter().enumerate() {if r[2]>0.0 && r[3]>0.0 && (14.0+r[0]..14.0+r[0]+r[2]).contains(&x) && (42.0+r[1]..42.0+r[1]+r[3]).contains(&y) {return Some(i);}}None
    }

    fn disk_click(&mut self,x:f32,y:f32) {
        match self.disk_at(x,y) {
            Some(i @ 0..=7)=>{self.disk_selected=i;self.disk_focus.t=i as f32;self.disk_texts();}
            Some(8)=>{if self.disk_job.is_some() {self.disk_job=None;self.disk_snapshot.done=false;self.disk_texts();} else {self.start_disk(self.disk_root.clone());}}
            Some(9)=>{if self.disk_job.is_none() {self.disk_drives=disk::roots();self.disk_drive_labels.clear();self.disk_picker.t=1.0-self.disk_picker.t;self.disk_texts();}}
            Some(i @ 20..=45)=>{if let Some(root)=self.disk_drives.get(i-20).cloned() {self.disk_root=root;self.disk_picker.t=0.0;self.disk_reveal.t=0.0;self.disk_snapshot=disk::Snapshot::default();self.disk_detail.t=0.0;for spring in &mut self.disk_mix {spring.t=0.0;}self.disk_texts();}}
            Some(16)=>{if !self.disk_snapshot.top[self.disk_selected].is_empty() {self.disk_detail.t=1.0-self.disk_detail.t;self.disk_texts();}}
            Some(i @ 10..=12)=>{if let Some(item)=self.disk_snapshot.top[self.disk_selected].get(i-10) {if let Some(parent)=item.path.parent() {let path:Vec<_>=parent.as_os_str().encode_wide().chain(Some(0)).collect();unsafe {ShellExecuteW(self.hwnd,w("open").as_ptr(),path.as_ptr(),null(),null(),SW_SHOWNORMAL);}}}}
            Some(13)=>unsafe {ShellExecuteW(self.hwnd,w("open").as_ptr(),w(if self.disk_selected<2 {"ms-settings:appsfeatures"} else {"ms-settings:storagesense"}).as_ptr(),null(),null(),SW_SHOWNORMAL);},
            Some(14)=>self.wheel(1.0),_=>{}
        }
    }
    fn display_texts(&mut self) {
        self.disp_stretched=self.display.stretched(); // asked once per change, not every frame
        let action=if self.display.pending() {"Conservar"} else {"Quitar estirado"};
        let title=format!("{} {}",self.language.tr("Pantalla"),self.display.device.chars().filter(char::is_ascii_digit).collect::<String>());
        let sizes=self.display.sizes.map(|(w,h)|format!("{w}×{h}"));
        let labels=["‹ Volver",&title,&sizes[0],&sizes[1],&sizes[2],action,"Juego: ventana sin bordes",self.display.status];
        self.t_display=labels.iter().enumerate().map(|(i,label)|text_fit(self.language.tr(label),if i==1 {12.0}else if (2..5).contains(&i) {8.5}else {10.0}*self.s,600,i==0||i==1||i==5,if (2..5).contains(&i) {54.0}else if i==1 {120.0}else {196.0}*self.s)).collect();
    }
    // VIP: hide the drop, let the person pick the song's name on screen, analyse it, then show the result card
    #[cfg(feature = "vip")]
    fn find_song(&mut self) {
        let hm=unsafe {MonitorFromWindow(self.hwnd,MONITOR_DEFAULTTONEAREST)};
        let dpi={let (mut x,mut y)=(96,96);unsafe {GetDpiForMonitor(hm,MDT_EFFECTIVE_DPI,&mut x,&mut y);}x as f32/96.0};
        unsafe {ShowWindow(self.hwnd,SW_HIDE);}
        let found=song::find(monitor_rect(hm),self.language,dpi);
        unsafe {ShowWindow(self.hwnd,SW_SHOWNOACTIVATE);}
        self.last=Instant::now();
        // cancelled: the drop tucks away as soon as the cursor is elsewhere, no lingering tooltip
        let Some(card)=found else {self.manual_open=false;self.hover= -1;self.hov_t=0.0;self.tip=Sp::new(0.0,400.0,40.0);self.anim=true;return;};
        self.song=Some(card);
        self.mode=8;self.last_card=8;self.big.t=1.0;self.tip.t=0.0;self.manual_open=true;self.away=0.0;self.built=(9,0);self.place();self.song_texts();self.anim=true;
    }
    // ---- the big menu ----
    fn open_overview(&mut self) {
        if self.mode==1 || self.drag || self.fly {return;}
        if !self.active {self.open_panel();}
        let avail=((self.mon.bottom-self.mon.top) as f32/self.s-OV_HEAD-OV_FOOT-90.0)/OV_ROW;
        self.ov_rows=(avail.floor().max(4.0) as usize).min(NB);
        self.ov_order=self.order;
        for (p,&i) in self.ov_order.iter().enumerate() {self.ov_y[i]=Sp::new(p as f32,300.0,26.0);}
        let at=self.idx.rem_euclid(NB as i32) as f32;
        self.ov_scroll=Sp::new((at-(self.ov_rows as f32-1.0)/2.0).round().clamp(0.0,(NB-self.ov_rows) as f32),220.0,26.0);
        self.ov_drag=None;self.ov_hover=-1;
        self.mode=9;self.last_card=9;self.big.t=1.0;self.tip.t=0.0;self.manual_open=true;self.away=0.0;
        self.rp=[Sp {x:0.6,v:0.0,t:1.0,k:520.0,c:13.0};NSET];
        self.built=(9,0);self.place();self.overview_texts();self.anim=true;
    }
    // back to the carousel; an unsaved order is dropped
    fn exit_overview(&mut self) {
        self.ov_drag=None;self.mode=0;self.big.t=0.0;self.since=0.0;self.started=false;
        self.press=[Sp::new(0.6,520.0,13.0);NB];self.anim=true;
    }
    fn overview_texts(&mut self) {
        let s=self.s;let tr=|t:&str|self.language.tr(t).to_owned();
        self.t_ov=vec![text_ink(&tr("‹ Volver"),12.0*s),text_ink(&tr("Tus botones"),12.0*s),
            text_fit(&tr("Arrastra para ordenar"),9.5*s,500,false,120.0*s),text_fit(&tr("Guardar"),11.0*s,700,false,80.0*s)];
    }
    // the list's row under a window-space y, in rows from the top of the list (scroll included)
    fn ov_pointer_row(&self,y:f32)->f32 {let (_,oy)=self.card_origin();((y-oy)/self.s-OV_HEAD)/OV_ROW+self.ov_scroll.x-0.5}
    fn ov_row_at(&self,x:f32,y:f32)->Option<usize> {
        let (ox,oy)=self.card_origin();let (lx,ly)=((x-ox)/self.s,(y-oy)/self.s);
        if !(6.0..OV_W-6.0).contains(&lx) || !(OV_HEAD..OV_HEAD+self.ov_rows as f32*OV_ROW).contains(&ly) {return None;}
        let p=self.ov_pointer_row(y).round();
        (p>=0.0 && p<NB as f32).then_some(p as usize)
    }
    fn ov_save_center(&self)->(f32,f32) {let (ox,oy)=self.card_origin();(ox+(OV_W-58.0)*self.s,oy+(OV_HEAD+self.ov_rows as f32*OV_ROW+OV_FOOT/2.0)*self.s)}
    fn ov_save_at(&self,x:f32,y:f32)->bool {let (cx,cy)=self.ov_save_center();(x-cx).abs()<46.0*self.s && (y-cy).abs()<18.0*self.s}
    // the held row follows the pointer; the others slide out of its way; the list scrolls at its ends
    fn step_overview(&mut self,ly:f32,dt:f32)->bool {
        let mut dirty=self.ov_scroll.step(dt);
        if let Some((item,grab,moved))=self.ov_drag {
            let moved=moved || self.down.is_some_and(|(_,_,y0)|(ly-y0).abs()>4.0*self.s);
            self.ov_drag=Some((item,grab,moved));
            if moved {
                let pointer=self.ov_pointer_row(ly);
                let rel=pointer+0.5-self.ov_scroll.x;
                let max=(NB-self.ov_rows) as f32;
                if rel<0.7 {self.ov_scroll.t=(self.ov_scroll.t-6.0*dt).max(0.0);} else if rel>self.ov_rows as f32-0.7 {self.ov_scroll.t=(self.ov_scroll.t+6.0*dt).min(max);}
                let row=(pointer+grab).clamp(-0.3,NB as f32-0.7);
                self.ov_y[item].x=row;self.ov_y[item].v=0.0;
                let slot=row.round().clamp(0.0,NB as f32-1.0) as usize;
                let from=self.ov_order.iter().position(|&i|i==item).unwrap_or(slot);
                if slot<from {self.ov_order[slot..=from].rotate_right(1);} else if slot>from {self.ov_order[from..=slot].rotate_left(1);}
                dirty=true;
            }
        }
        for (p,&i) in self.ov_order.iter().enumerate() {
            if self.ov_drag.is_some_and(|(d,_,m)|d==i && m) {continue;}
            self.ov_y[i].t=p as f32;dirty|=self.ov_y[i].step(dt);
        }
        dirty
    }
    fn overview_click(&mut self,x:f32,y:f32) {
        if let Some((item,_,moved))=self.ov_drag.take() {
            if moved {let p=self.ov_order.iter().position(|&i|i==item).unwrap_or(0);self.ov_y[item].t=p as f32;self.anim=true;return;}
            // a plain click on a row: use that button (its place in the saved carousel)
            self.idx=self.position_of(item);self.car=Sp::new(self.idx as f32,260.0,16.0);
            self.exit_overview();self.press[item].x=0.74;self.gp[item].x=0.6;self.run(item);return;
        }
        let (ox,oy)=self.card_origin();
        if x<ox+75.0*self.s && y<oy+28.0*self.s {self.exit_overview();return;}
        if self.ov_save_at(x,y) {
            self.rp[0].x=0.74;self.sgp[0].x=0.6;
            let current=self.cur();
            self.order=self.ov_order;
            save("order",self.order.iter().map(|i|i.to_string()).collect::<Vec<_>>().join(" "));
            self.idx=self.position_of(current);self.car=Sp::new(self.idx as f32,260.0,16.0);
            self.exit_overview();
        }
    }

    fn song_texts(&mut self) {
        let s=self.s;let tr=|t:&str|self.language.tr(t).to_owned();
        let (romaji,english,detail)=match &self.song {
            Some(Some(c))=>(c.romaji.clone(),c.english.clone(),if c.original!=c.romaji {format!("{} · {}",c.original,c.artist)} else {c.artist.clone()}),
            _=>(tr("No la encuentro"),tr("La busco con Google Lens en tu navegador"),String::new()),
        };
        self.t_song=vec![text_ink(&tr("‹ Volver"),12.0*s),text_ink(&tr("Canción"),12.0*s),text_fit(&romaji,14.0*s,700,false,162.0*s),
            text_fit(&english,11.0*s,500,false,162.0*s),text_fit(&detail,10.0*s,500,false,162.0*s),
            text(&tr("YouTube"),9.0*s,600),text(&tr("Spotify"),9.0*s,600),text(&tr("Apple Music"),9.0*s,600)];
    }
    fn song_at(&self,x:f32,y:f32)->Option<usize> {
        let (ox,oy)=self.card_origin();let (x,y)=((x-ox)/self.s,(y-oy)/self.s);
        if !matches!(self.song,Some(Some(_))) {return None;}
        (0..3).find(|i|(x-(80.0+70.0*(*i as f32))).abs()<24.0 && (y-164.0).abs()<24.0)
    }
    fn open_display(&mut self) {
        let hm=unsafe {MonitorFromWindow(GetForegroundWindow(),MONITOR_DEFAULTTONEAREST)};
        self.disp_shot=capture_43(hm); // before the card grows over the screen
        let device=monitor_name(hm);
        self.open_panel();self.display.open(device);self.mode=5;self.last_card=5;self.big.t=1.0;self.tip.t=0.0;self.manual_open=true;self.built=(9,0);self.place();self.display_texts();
    }
    fn display_at(&self,x:f32,y:f32)->Option<usize> {
        let (ox,oy)=self.card_origin();let (x,y)=((x-ox)/self.s,(y-oy)/self.s);
        (0..3).find(|i|(x-(46.0+64.0*(*i as f32))).abs()<30.0 && (y-132.0).abs()<13.0)
            .or_else(||((self.display.active() || self.disp_stretched) && (40.0..180.0).contains(&x) && (148.0..168.0).contains(&y)).then_some(3))
    }
    fn file_texts(&mut self) {
        let Some(plan)=&self.file_plan else {return;};let tr=|s|self.language.tr(s).to_owned();
        let shorten=|s:std::borrow::Cow<'_,str>|{let t:String=s.chars().take(42).collect();format!("{}{}",t,if s.chars().count()>42 {"…"}else {""})};
        let labels=[tr("‹ Cancelar"),tr(if plan.extract {"Extraer"}else {"Comprimir"}),shorten(plan.input.file_name().unwrap_or_default().to_string_lossy()),shorten(plan.output.file_name().unwrap_or_default().to_string_lossy()),tr("Formato"),if plan.extract {tr("Carpeta nueva")}else if plan.format==0 {"ZIP".into()}else {"RAR".into()},tr("Compresión"),tr(files::LEVELS[plan.level]),tr("Partes"),tr(files::PARTS[plan.split].0),tr("Nombre y ubicación"),shorten(plan.output.parent().unwrap_or(std::path::Path::new(".")).to_string_lossy()),tr(if plan.extract {"Extraer"}else {"Comprimir"}),tr(plan.problem().unwrap_or(if plan.extract {"Siempre dentro de una carpeta nueva"}else {"El tamaño final depende del contenido"}))];
        self.t_file=labels.iter().enumerate().map(|(i,label)|text_fit(label,if i==1 {12.0}else if i==3 {11.0}else if i==13 {8.0}else if matches!(i,0|4|6|8|10|12|5|7|9) {10.0}else {9.0}*self.s,if matches!(i,3|5|7|9) {600}else {500},matches!(i,0|1|4|6|8|10|12),if matches!(i,4|6|8) {76.0}else if matches!(i,5|7|9) {66.0}else if i==1 {145.0}else {228.0}*self.s)).collect();
    }
    fn resume_file(&mut self) {
        self.mode=7;self.last_card=7;self.big.t=1.0;self.tip.t=0.0;self.manual_open=true;self.away=0.0;self.built=(9,0);self.place();self.file_texts();self.anim=true;
    }
    fn start_file(&mut self,path:std::path::PathBuf) {
        if self.busy.is_some() {return;}
        let Ok(plan)=files::Plan::new(path) else {return;};self.file_extract=plan.extract;self.file_plan=Some(plan);
        self.idx=self.position_of(6);self.open_panel();self.car=Sp::new(self.idx as f32,260.0,16.0);self.mode=7;self.last_card=7;self.big.t=0.0;self.file_receive=0.36;self.press[6].x=0.82;self.press[6].t=0.88;self.tip.t=0.0;self.manual_open=true;self.built=(9,0);self.place();self.file_texts();self.anim=true;
    }
    fn step_file_receive(&mut self,dt:f32)->bool {
        if self.file_receive<=0.0 {return false;}
        if self.mode!=7 || self.file_plan.is_none() {self.file_receive=0.0;self.press[6].t=1.0;return false;}
        if self.open.x>0.7 {self.file_receive=(self.file_receive-dt).max(0.0);}
        self.press[6].t=if self.file_receive>0.0 {0.88}else {1.0};if self.file_receive==0.0 {self.big.t=1.0;}true
    }
    fn file_at(&self,x:f32,y:f32)->Option<usize> {
        let (ox,oy)=self.card_origin();let (x,y)=((x-ox)/self.s,(y-oy)/self.s);
        if x<85.0 && y<28.0 {return Some(5);}
        let run=if self.file_extract {146.0}else {242.0};
        if (x-130.0).abs()<36.0 && (run-28.0..run+43.0).contains(&y) {return Some(3);}
        if (43.0..69.0).contains(&y) || (if self.file_extract {76.0..121.0}else {173.0..216.0}).contains(&y) {return Some(4);}
        if !self.file_extract && (86.0..150.0).contains(&y) {
            for i in 0..3 {if (x-(46.0+84.0*i as f32)).abs()<=40.0 {return Some(i);}}
        }
        None
    }
    fn file_click(&mut self,x:f32,y:f32) {
        if self.file_receive>0.0 {return;}
        let Some(i)=self.file_at(x,y) else {return;};if i<4 {self.rp[i].x=0.74;self.sgp[i].x=0.6;}
        if i==5 {self.file_plan=None;self.file_receive=0.0;self.mode=0;self.big.t=0.0;self.anim=true;return;}
        if i==3 {if self.file_plan.as_ref().is_some_and(|p|p.problem().is_none()) {self.run_file();}return;}
        let title=self.language.tr("Nombre y ubicación de salida");
        if let Some(plan)=&mut self.file_plan {match i {0=>plan.change_format(),1=>plan.level=(plan.level+1)%3,2=>plan.split=(plan.split+1)%files::PARTS.len(),4=>{files::choose_output(self.hwnd,plan,title);},_=>{}}}self.file_texts();self.anim=true;
    }
    fn run_file(&mut self) {
        let Some(plan)=self.file_plan.take() else {return;};self.idx=self.position_of(6);self.car=Sp::new(self.idx as f32,260.0,16.0);self.kb=6;
        self.mode=1;self.mode_t=0.0;self.big.t=0.0;self.picker.t=0.0;self.tip.t=0.0;self.perf_session=None;self.ov.t=1.0;self.res=Sp::new(0.0,240.0,18.0);self.anim=true;
        let flag=Arc::new(AtomicU8::new(0));let worker=flag.clone();std::thread::spawn(move || {worker.store(if files::run(plan).is_ok() {1}else {2},Ordering::Release);});self.busy=Some(flag);
    }
    fn click(&mut self, x: f32, y: f32) {
        if self.attention.running() {self.attention.dismiss();self.hold=true;return;}
        if !self.active {
            self.open_panel();
            return;
        }
        if self.open.t == 0.0 {
            return;
        }
        if self.mode==9 {self.overview_click(x,y);return;}
        if self.mode==8 {
            let (ox,oy)=self.card_origin();
            if x<ox+75.0*self.s && y<oy+28.0*self.s {self.wheel(1.0);return;}
            if let (Some(i),Some(Some(card)))=(self.song_at(x,y),&self.song) {
                self.rp[i].x=0.74;self.sgp[i].x=0.6;
                // open in the person's own default browser, as the normal user
                files::open_url(&card.links[i]);
                self.anim=true;
            }
            return;
        }
        if self.mode==7 {self.file_click(x,y);return;}
        if self.mode==6 {self.disk_click(x,y);return;}
        if self.mode==5 {
            let (ox,oy)=self.card_origin();
            if x<ox+75.0*self.s && y<oy+28.0*self.s {if self.display.pending() {self.display.restore();}self.wheel(1.0);return;}
            if let Some(i)=self.display_at(x,y) {
                self.rp[i].x=0.74;self.sgp[i].x=0.6;
                if i<3 {if self.display.apply(i) {self.disp_sel=Some(i);}} else if self.display.pending() {self.display.confirm();} else {self.display.unstretch();self.disp_sel=None;}
                self.display_texts();self.anim=true;
            }return;
        }
        if self.mode==4 {if self.monitor_back_at(x,y) {self.wheel(1.0);} return;}
        if self.mode == 3 {
            if self.picker.t>0.0 { self.picker_click(x,y); return; }
            if self.language_at(x,y) {
                self.set_language(if self.language_position(x)>=0.5 {Language::Spanish} else {Language::English});
                self.save_settings();return;
            }
            let Some(r) = self.row_at(x, y) else { return };
            self.rp[r].x = 0.74;
            self.sgp[r].x = 0.6;
            match r {
                0 => { self.open_picker(); return; }
                1 => self.cycle_size(),
                2 => self.games = (self.games + 1) % GAMES.len(),
                _ => {
                    if self.startup_job.is_none() {
                        self.startup_job = Some(startup_job(Some(!self.autostart.unwrap_or(false))));
                    }
                }
            }
            self.save_settings();
            self.stexts();
            return;
        }
        if self.mode != 0 {
            return;
        }
        let Some(i) = self.btn_at(x, y) else { return };
        self.press[i].x = 0.74;
        self.gp[i].x = 0.6;
        self.run(i);
    }

    fn position_of(&self, item: usize) -> i32 {self.order.iter().position(|&i|i==item).unwrap_or(0) as i32}

    // what each button does, by its id (not its place in the carousel)
    fn run(&mut self, i: usize) {
        self.tip.t = 0.0;
        self.hov_t = 0.0;
        match i {
            3 => self.open_settings(),
            4 => self.open_monitor(),
            6 => {if self.file_plan.is_some() {self.resume_file();}else if let Some(path)=files::choose(self.hwnd) {self.start_file(path);}},
            7 => self.open_display(),
            8 => self.open_disk(),
            #[cfg(feature = "vip")]
            9 => self.find_song(),
            5 => unsafe {
                PostMessageW(self.hwnd, WM_CLOSE, 0, 0);
            },
            _ => {
                self.mode = 1;
                self.mode_t = 0.0;
                self.kb = i;
                self.before = mem().0;
                self.ov.t = 1.0;
                let flag = Arc::new(AtomicU8::new(0));
                let f2 = flag.clone();
                let kind = KIND[i];
                std::thread::spawn(move || {
                    let ok = purge(kind);
                    f2.store(if ok { 1 } else { 2 }, Ordering::Release);
                });
                self.busy = Some(flag);
            }
        }
    }

    // scrolling swaps the one visible button: the old one squashes away, the next pops in, the ink stretches
    fn wheel(&mut self, delta: f32) {
        if self.active && self.mode==9 {
            let max=(NB-self.ov_rows) as f32;
            self.ov_scroll.t=(self.ov_scroll.t+if delta>0.0 {-1.0} else {1.0}).clamp(0.0,max);self.anim=true;return;
        }
        self.reset_pull();
        self.language_drag=false;self.language_slide.t=self.language as u8 as f32;
        if self.active && self.mode==7 {self.mode=0;self.big.t=0.0;self.file_receive=0.0;self.press[6].t=1.0;}
        if self.active && (self.mode==3 || self.mode==4 || self.mode==5 || self.mode==6) {
            if self.mode==3 && self.picker.t>0.0 { self.picker.t=0.0; self.choice = -1; return; }
            self.mode = 0;
            self.perf_session=None;
            self.big.t = 0.0;
            self.since = 0.0;
            self.started = false;
            self.press = [Sp::new(0.6, 520.0, 13.0); NB];
            return;
        }
        if !self.active || self.mode != 0 {
            return;
        }
        // every wheel event is a full step with its own ink kick: spinning fast back and forth replays the whole
        // animation each time, which is the feel people liked
        self.idx += if delta > 0.0 { -1 } else { 1 };
        self.car.t = self.idx as f32;
        let c = self.cur();
        if c==7 {display::prewarm(unsafe {monitor_name(MonitorFromWindow(GetForegroundWindow(),MONITOR_DEFAULTTONEAREST))});}
        if c==6 && self.file_plan.is_some() {self.resume_file();}
        self.anim=true;
        self.press[c].x = 0.72;
        self.gp[c].x = 0.7;
        self.spread.v += 4.0;
        self.tip.t = 0.0;
        self.hov_t = 0.0;
    }

    fn background_at(&self,x:f32,y:f32) -> bool {
        let (n,a)=self.to_na(x,y);
        if self.shape().d(n,a)>0.5 {return false;}
        if self.mode==7 {return self.file_at(x,y).is_none();}
        if self.mode==8 {return self.song_at(x,y).is_none();}
        if self.mode==9 {let (ox,oy)=self.card_origin();return self.ov_row_at(x,y).is_none() && !self.ov_save_at(x,y) && !(x<ox+75.0*self.s && y<oy+28.0*self.s);}
        if self.mode==6 {return self.disk_at(x,y).is_none();}
        if self.mode==4 {return !self.monitor_back_at(x,y);}
        if self.mode==5 {let (ox,oy)=self.card_origin();return self.display_at(x,y).is_none() && !(x<ox+75.0*self.s && y<oy+28.0*self.s);}
        if self.mode==3 {
            if self.picker.t>0.0 {self.choice_at(x,y).is_none() && !self.picker_back_at(x,y)}
            else {self.row_at(x,y).is_none() && !self.language_at(x,y)}
        } else {self.btn_at(x,y).is_none()}
    }

    fn start_drag(&mut self, pt: POINT) {
        self.attention.stop();self.last_flight=None;self.arrival=None;
        self.pull=Sp::new(0.0,260.0,25.0);
        let Some((_,cx,cy))=self.down.take() else {return;};
        self.drag = true;
        self.perf_session=None;
        self.carry_scale=Sp::new(self.s,220.0,23.0);self.carry_monitor=null_mut();
        self.mode = 0;
        self.land_t = -1.0;

        self.drag_candidate=false;
        self.dx = self.wx as f32 + cx;
        self.dy = self.wy as f32 + cy;
        self.dsx = Sp { x: self.dx, v: 0.0, t: pt.x as f32, k: 700.0, c: 42.0 };
        self.dsy = Sp { x: self.dy, v: 0.0, t: pt.y as f32, k: 700.0, c: 42.0 };
        self.cvel = (0.0, 0.0);
        self.lpt = pt;
        self.jel = Sp::new(0.0, 300.0, 8.0);
        // the docked ink shrinks back while a ball is pulled out of it on a neck; it swells with a soft bounce
        self.pop = Sp { x: 0.45, v: 0.0, t: 1.0, k: 260.0, c: 11.0 };
        self.detach = 0.0;
        self.open = Sp { t: 0.0, k: 260.0, c: 30.0, ..self.open };
        self.spread = Sp { t: 0.0, k: 260.0, c: 30.0, ..self.spread };
        self.big.t = 0.0;
        self.tip.t = 0.0;
        self.picker.t=0.0; self.peek.t=0.0;
        self.tail = (self.dx, self.dy, 0.0, 0.0);
    }

    // the detaching ball in edge space, while it is still attached to the docked drop
    fn detach_ball(&self) -> (f32, f32, f32, f32) {
        if self.detach < 0.0 {
            return (0.0, 0.0, 0.0, 0.0);
        }
        let (n, a) = self.to_na(self.dx - self.wx as f32, self.dy - self.wy as f32);
        let q=(self.detach/0.18).max(len(n,a-self.attachment_offset())/(72.0*self.s)).clamp(0.0,1.0);
        (n,a,26.0*self.s*self.pop.x.max(0.2),1.0-q*q*(3.0-2.0*q))
    }

    // the tail chases the drop on a looser spring; how far it trails is how stretched the ink looks
    fn step_tail(&mut self, dt: f32) {
        let (mut x, mut y, mut vx, mut vy) = self.tail;
        let n = (dt * 240.0).ceil().max(1.0) as i32;
        let h = dt / n as f32;
        for _ in 0..n {
            vx += (420.0 * (self.dx - x) - 22.0 * vx) * h;
            vy += (420.0 * (self.dy - y) - 22.0 * vy) * h;
            x += vx * h;
            y += vy * h;
        }
        let max = 22.0 * self.s;
        let (ox, oy) = (x - self.dx, y - self.dy);
        let d = len(ox, oy);
        if d > max {
            (x, y) = (self.dx + ox / d * max, self.dy + oy / d * max);
        }
        self.tail = (x, y, vx, vy);
        self.step_float_beads(dt);
    }
    fn step_float_beads(&mut self,dt:f32)->bool {
        self.bead_cooldown=(self.bead_cooldown-dt).max(0.0);
        let n=(dt*240.0).ceil().max(1.0) as usize;let h=dt/n as f32;let mut moving=false;
        for b in &mut self.float_beads {
            if b.4<0.0 {continue;}moving=true;b.4+=dt;
            if b.4>=0.55 {b.4= -1.0;continue;}
            for _ in 0..n {b.2*=(-1.8*h).exp();b.3+=(360.0*self.s-1.8*b.3)*h;b.0+=b.2*h;b.1+=b.3*h;}
        }
        moving
    }
    fn particle_bounds(&self,mut bounds:[f32;4])->[f32;4] {
        for b in self.float_beads.iter().filter(|b|b.4>=0.0) {
            let r=3.5*self.s+6.0*self.s;
            bounds=[bounds[0].min(b.0-r),bounds[1].min(b.1-r),bounds[2].max(b.0+r),bounds[3].max(b.1+r)];
        }bounds
    }
    fn fit_particle_view(&mut self,core:[f32;4]) {
        let b=self.particle_bounds(core);let needed=((b[2]-b[0]).ceil() as i32,(b[3]-b[1]).ceil() as i32);
        if needed.0>self.bw || needed.1>self.bh {
            let grow=|old:i32,need:i32|if need>old {((need.max(old+old/4)+127)/128)*128} else {old};
            self.resize_surface(grow(self.bw,needed.0),grow(self.bh,needed.1));self.built=(9,0);
        }
        self.wx=((b[0]+b[2]-self.bw as f32)*0.5).floor() as i32;
        self.wy=((b[1]+b[3]-self.bh as f32)*0.5).floor() as i32;
        self.particle_view=true;self.ink_key=[f32::NAN;16];
    }
    fn draw_float_beads(&mut self) {
        let s=self.s;let th=self.th();let (wx,wy)=(self.wx as f32,self.wy as f32);
        let px=unsafe {std::slice::from_raw_parts_mut(self.bits,(self.bw*self.bh) as usize)};
        let mut cv=Cv {px,w:self.bw,h:self.bh};
        for b in self.float_beads.iter().filter(|b|b.4>=0.0) {
            let r=3.5*s;let opacity=bead_opacity(b.4);
            let (x,y)=(b.0-wx,b.1-wy);
            cv.fill([x-r-1.0,y-r-1.0,x+r+1.0,y+r+1.0],|px,py| {let d=(len((px-x)/(r*0.85),(py-y)/r)-1.0)*r*0.85;(d,ink_color(d,0.0,0.0,s,&th),opacity)});
        }
    }

    fn reset_pull(&mut self) {
        self.pull=Sp::new(0.0,260.0,25.0);self.pull_last=None;self.pull_wait=3.0;self.pull_age=0.0;
        self.ink_key=[f32::NAN;16];
    }
    fn step_pull(&mut self,dt:f32,pointer:Option<(f32,f32)>)->bool {
        self.pull_wait=(self.pull_wait-dt).max(0.0);
        let point=pointer.map(|(n,a)|(n/self.s,a/self.s));
        let speed=point.zip(self.pull_last).map_or(0.0,|(p,old)|len(p.0-old.0,p.1-old.1)/dt.max(0.001));self.pull_last=point;
        let mut target=None;
        if self.pull.t>0.0 {self.pull_age+=dt;}
        if let Some((n,a))=point {
            if self.pull.t>0.0 {
                if self.pull_age<0.2 && len(n-self.pull_anchor.0,a-self.pull_anchor.1)<34.0 {target=Some((n,a));}
            } else if self.pull.x<0.03 && self.pull_wait==0.0 && speed>180.0 && n>3.0 {
                let shape=self.shape();let (ext,ha,pa)=(shape.ext/self.s,shape.ha/self.s,shape.pa/self.s);
                let (hn,cn)=((ext+40.0)/2.0,(ext-40.0)/2.0);let r=(shape.rad/self.s).min(hn).min(ha);
                let sd=|x:f32,y:f32|sd_box(x-cn,y-pa,hn,ha,r);let d=sd(n,a);
                if (-2.0..=6.0).contains(&d) {
                    let (gn,ga)=(sd(n+0.1,a)-d,sd(n,a+0.1)-d);let g=len(gn,ga).max(0.001);
                    self.pull_age=0.0;self.pull_normal=(gn/g,ga/g);self.pull_anchor=(n-gn/g*d,a-ga/g*d);
                    self.pull_n=Sp::new(self.pull_anchor.0,320.0,26.0);self.pull_a=Sp::new(self.pull_anchor.1,320.0,26.0);target=Some((n,a));
                }
            }
        }
        if let Some((n,a))=target {self.pull.t=0.55;self.pull_n.t=n;self.pull_a.t=a;}
        else {
            if self.pull.t>0.0 {
                self.pull_wait=3.0;
            }
            self.pull.t=0.0;self.pull_n.t=self.pull_anchor.0;self.pull_a.t=self.pull_anchor.1;
        }
        let dirty=self.pull.step(dt)|self.pull_n.step(dt)|self.pull_a.step(dt);
        if dirty {self.ink_key=[f32::NAN;16];}dirty
    }

    // let go: thrown along the cursor's velocity (or to the nearest edge on a gentle release)
    fn release(&mut self) {
        self.pop.v-=2.0;
        self.drag = false;
        self.landing = None;
        self.gentle = false;
        let mut pointer = POINT { x: self.dx as i32, y: self.dy as i32 };
        unsafe { GetCursorPos(&mut pointer); }
        self.cvel=latest_throw_velocity(self.cvel,((pointer.x-self.lpt.x) as f32,(pointer.y-self.lpt.y) as f32),self.last.elapsed().as_secs_f32());
        let r = unsafe { monitor_rect(MonitorFromPoint(pointer, MONITOR_DEFAULTTONEAREST)) };
        let speed = len(self.cvel.0,self.cvel.1);
        let hm = unsafe { MonitorFromPoint(pointer,MONITOR_DEFAULTTONEAREST) };
        if let Some(target) = release_target(dock_work_rect(hm), pointer, self.s).filter(|_| speed<=500.0) {
            self.fmon = r;
            self.landing = Some(target);
            self.fly = true;
            self.gentle = true;
            self.fv = (0.0, 0.0);
            return;
        }
        let (vx, vy) = (0.6*self.dsx.v+0.4*self.cvel.0, 0.6*self.dsy.v+0.4*self.cvel.1);
        let sp = len(vx, vy);
        let r = unsafe { monitor_rect(MonitorFromPoint(POINT { x: self.dx as i32, y: self.dy as i32 }, MONITOR_DEFAULTTONEAREST)) };
        // the throw keeps the hand's real speed (capped); gravity and the floor do the rest, so it can be
        // tossed up, fall, bounce and be caught again. Let go still, it simply drops.
        let max = 4200.0 * self.s.max(1.0);
        let k = if sp > max { max / sp } else { 1.0 };
        self.fv = (vx * k, vy * k);
        self.fmon = r;
        self.fly = true;
        self.bounces = 0;
    }


    fn reappear(&mut self) {
        self.gone = false;
        let Some((e,pt))=self.landing else {return;};
        self.pop = Sp::new(1.0, 260.0, 11.0);
        self.emerge = true; // ocean waves first, then the drop rises out of them
        self.land(e, pt);
    }

    // it hit an edge: the drop sinks in there and splashes
    fn land(&mut self, edge: usize, pt: POINT) {
        if edge!=3 {
            let hm=unsafe {MonitorFromPoint(pt,MONITOR_DEFAULTTONEAREST)};let safe=dock_work_rect(hm);
            if !on_monitor(safe,pt) {
                let point=POINT {x:pt.x.clamp(safe.left,safe.right-1),y:pt.y.clamp(safe.top,safe.bottom-1)};
                self.landing=Some((edge,point));self.gentle=true;self.fly=true;return;
            }
        }
        self.fly = false;self.detach= -1.0;
        self.landing = None;
        self.arrival=self.last_flight.map(|mut f| {f.tail=(f.tail.0+self.dx-f.head.0,f.tail.1+self.dy-f.head.1);f.head=(self.dx,self.dy);f});
        self.land_velocity=impact_velocity(edge,self.fv,self.s);
        self.land_f=impact_force(self.land_velocity);
        let r = self.fmon;
        if edge == 3 { self.slide_off_bottom(pt); return; }
        let (edge,pt)=self.snap_corner(edge,pt);
        self.edge = edge;
        let hm = unsafe { MonitorFromPoint(POINT { x:pt.x.clamp(r.left,r.right-1),y:pt.y.clamp(r.top,r.bottom-1) },MONITOR_DEFAULTTONEAREST) };
        self.monitor_name = monitor_name(hm);
        let r = dock_work_rect(hm);
        self.frac = if self.horiz() {
            (pt.y - r.top) as f32 / (r.bottom - r.top).max(1) as f32
        } else {
            (pt.x - r.left) as f32 / (r.right - r.left).max(1) as f32
        };
        self.frac = self.frac.clamp(0.0,1.0);
        self.anchor = POINT { x: pt.x.clamp(r.left, r.right - 1), y: pt.y.clamp(r.top, r.bottom - 1) };

        self.soft = false;
        // set the landing up before rest() draws, so the first docked frame already shows the ink (no blank frame)
        self.peek = Sp { x: 1.0 + 1.2 * self.land_f, v: 0.0, t: 0.0, k: 200.0, c: 10.0 };
        if self.emerge {
            self.emerge = false;
            // born hidden under the waves, it swells up slowly and settles back like a swell, not a pop
            self.peek = Sp { x: 0.0, v: 3.6, t: 0.0, k: 30.0, c: 7.0 };
            self.land_f = 0.7;
            self.soft = true;
        }
        if self.gentle {
            // continue from exactly what the ball showed past the edge, then sink in slowly with soft waves
            self.gentle = false;
            let r = self.fmon;
            let out = match edge {
                0 => self.dx - r.left as f32,
                1 => r.right as f32 - self.dx,
                2 => self.dy - r.top as f32,
                _ => r.bottom as f32 - self.dy,
            };
            let shown = (26.0 * self.s * self.pop.x.max(0.2) + out).max(0.0);
            self.peek = Sp { x: (shown / (PEEK * self.s)).clamp(0.0, 2.6), v: 0.0, t: 0.0, k: 80.0, c: 17.0 };
            self.land_f = 0.45;
            self.soft = true;
        }
        self.land_t = 0.0;
        self.hold = true;
        self.rest();
        self.save_position();
        self.anim = true;
    }

    fn attention_idle(&self)->bool {
        !self.active && !self.drag && !self.fly && !self.gone && !self.hidden && self.detach<0.0 && self.land_t<0.0 && self.down.is_none() && self.busy.is_none()
    }
    fn step_attention(&mut self,dt:f32,pointer:Option<(f32,f32)>) {
        if let Some((x,y))=pointer {
            let world=POINT {x:(self.wx as f32+x) as i32,y:(self.wy as f32+y) as i32};
            if self.mascot_at(x,y) || self.near(world)<6.0 {self.attention.dismiss();self.hold=true;}
        }
        let along=self.attention_along();
        if self.attention.step(dt) {
            self.arrival=None;
            self.lean.x=along-self.attachment_offset();
            let rise=self.attention.rise;
            self.land_t=0.0;self.land_f=(3.0+4.0*rise.x.max(0.0))*0.075;self.land_velocity=(0.0,0.0);self.soft=true;
            self.peek=Sp {x:self.peek.x+1.5*rise.x.max(0.0),v:1.5*rise.v,t:0.0,k:rise.k,c:rise.c};
        }
        self.ink_key=[f32::NAN;16];self.anim=true;self.render();
    }

    fn step_fills(&mut self,dt:f32)->bool {
        if self.fills.is_empty() {return false;}
        for fill in &mut self.fills {fill.1+=dt;}
        while self.fills.first().is_some_and(|f|f.1>WATER_T) {self.theme_base=self.fills.remove(0).0;}
        true
    }
    fn tick(&mut self) {
        if self.layout_dirty && !self.drag && !self.fly && !self.gone {
            self.layout_dirty = false;
            self.place();
            self.render();
        }
        let now = Instant::now();
        if !self.hwnd.is_null() && !self.tray_ready && now >= self.tray_check {
            self.tray_ready = unsafe { tray(self.hwnd,true) };
            self.tray_check = now + std::time::Duration::from_secs(if self.tray_ready { 10 } else { 2 });
        }
        if !self.hidden && (self.active || self.peek.x > 0.01 || self.drag || self.fly || self.gone)
            && now.duration_since(self.last_raise.get()).as_millis() >= 200 {
            self.raise();
        }
        let dt = (now - self.last).as_secs_f32().min(0.05);
        self.last = now;
        let disk_updated=self.poll_disk();
        let receiving=self.step_file_receive(dt);
        let event_dirty=std::mem::take(&mut self.ui_dirty);
        let coloring=self.step_fills(dt);
        let display_changed=self.display.tick();if display_changed {self.display_texts();}
        let mut pt = POINT { x: 0, y: 0 };
        unsafe { GetCursorPos(&mut pt) };
        self.time += dt;
        let startup_result = self.startup_job.as_ref().map(|rx| rx.try_recv());
        let mut startup_dirty = false;
        if let Some(Ok(result)) = startup_result {
            self.startup_error=result.is_err();
            if let Ok(on)=result {self.autostart=Some(on);}
            self.startup_job = None;
            self.stexts();
            startup_dirty = true;
        } else if matches!(startup_result, Some(Err(std::sync::mpsc::TryRecvError::Disconnected))) {
            self.startup_job = None;
            self.startup_error=true;
            self.stexts();
            startup_dirty = true;
        }

        if now>=self.ram_next {
            self.ram_next=now+std::time::Duration::from_secs(15);
            let (used,total)=mem();
            let idle=self.attention_idle();
            if total>1.0 && self.attention.poll(used/total,now.duration_since(self.ram_clock).as_secs_f64(),idle) {self.ink_key=[f32::NAN;16];}
        }
        if self.drag {
            // the carried drop stays round: a soft spring behind the cursor, wobbling like jelly when jerked
            let inst = ((pt.x - self.lpt.x) as f32 / dt.max(1e-3), (pt.y - self.lpt.y) as f32 / dt.max(1e-3));
            let dv = len(inst.0 - self.cvel.0, inst.1 - self.cvel.1);
            self.cvel = (self.cvel.0 * 0.25 + inst.0 * 0.75, self.cvel.1 * 0.25 + inst.1 * 0.75);
            self.lpt = pt;
            self.jel.v += (dv * 0.00008).min(0.9);
            self.dsx.t = pt.x as f32;
            self.dsy.t = pt.y as f32;
            self.dsx.step(dt);
            self.dsy.step(dt);
            self.jel.step(dt);
            self.pop.step(dt);
            self.sq.t = self.press_edge();
            self.sq.step(dt);
            self.dx=self.dsx.x;self.dy=self.dsy.x;
            if self.detach<0.0 {self.step_carry_scale(dt);}
            self.step_tail(dt);
            self.anim = true;
            self.advance_detach(dt);
            self.render_motion(len(self.dsx.v,self.dsy.v),(self.dsx.v,self.dsy.v));
            return;
        }
        if self.gone {
            self.burst_t += dt;
            for b in &mut self.burst {
                b.0+=b.2*dt;b.1+=b.3*dt;
                let drag=(-4.0*dt).exp();b.2*=drag;b.3=b.3*drag+260.0*self.s*dt;
            }
            if let Some((_,point))=self.landing {
                let q=((self.burst_t-0.07)/(self.burst_duration-0.07)).clamp(0.0,1.0);
                let p=return_progress(self.burst_t,self.burst_duration);
                self.dx=self.burst_from.0+(point.x as f32-self.burst_from.0)*p;
                self.dy=self.burst_from.1+(point.y as f32-self.burst_from.1)*p;
                self.step_tail(dt);
                if q>=1.0 {self.reappear();return;}
            }
            self.anim=true;self.render_burst();
            return;
        }
        if self.fly {
            self.advance_detach(dt);
            self.step_carry_scale(dt);
            if let Some((edge, target)) = self.dive {
                // sinking under the floor like into the sea, melting into it; then it surfaces through the side's waves
                let floor=self.fmon.bottom as f32;
                self.fv=(self.fv.0*(-6.0*dt).exp(),(self.fv.1*0.9).max(220.0*self.s));
                self.dx+=self.fv.0*dt;self.dy+=self.fv.1*dt;
                self.jel.step(dt);self.pop.step(dt);self.sq.t=self.press_edge();self.sq.step(dt);self.step_tail(dt);
                if self.dy>floor+40.0*self.s {
                    self.dive=None;self.emerge=true;self.fv=(0.0,0.0);
                    self.dx=target.x as f32;self.dy=target.y as f32;
                    self.land(edge,target);
                    return;
                }
                self.anim=true;
                self.render_motion(len(self.fv.0,self.fv.1),self.fv);
                return;
            }
            if let Some((edge, target)) = self.landing {
                let (ox, oy) = (target.x as f32-self.dx, target.y as f32-self.dy);
                let distance = len(ox,oy);
                let speed = (distance*14.0).clamp(260.0*self.s, 1200.0*self.s);
                if distance <= speed*dt {
                    self.dx = target.x as f32;
                    self.dy = target.y as f32;
                    self.land(edge,target);
                    return;
                }
                self.fv = (ox/distance*speed,oy/distance*speed);
                self.dx += self.fv.0*dt;
                self.dy += self.fv.1*dt;
                self.jel.step(dt); self.pop.step(dt);
                self.sq.t = self.press_edge(); self.sq.step(dt);
                self.step_tail(dt);
                self.anim = true;
                self.render_motion(speed,self.fv);
                return;
            }
            let previous = (self.dx,self.dy);
            self.fv.1 += GRAVITY * self.s * dt;
            self.fv.0 *= (-0.25 * dt).exp();
            self.dx += self.fv.0 * dt;
            self.dy += self.fv.1 * dt;
            self.jel.step(dt);
            self.pop.step(dt);
            self.sq.t = self.press_edge();
            self.sq.step(dt);
            self.step_tail(dt);
            let (monitor,hit)=trace_flight(&self.screens,self.fmon,previous,(self.dx,self.dy));
            self.fmon=monitor;
            if let Some((3,p)) = hit.filter(|_| self.fv.1 > 700.0 * self.s && self.bounces < 4) {
                // the floor is the taskbar's: it bounces off it, losing energy and squashing on each hit
                self.dx = p.x as f32;
                self.dy = p.y as f32 - 2.0;
                self.fv = (self.fv.0 * 0.8, -self.fv.1 * 0.55);
                self.bounces += 1;
                self.jel.v += 1.4; self.pop.v -= 2.5;
                self.anim = true;
                self.render_motion(len(self.fv.0, self.fv.1), self.fv);
            } else if let Some((e,p)) = hit {
                self.dx = p.x as f32;
                self.dy = p.y as f32;
                self.land(e, p);
            } else {
                self.anim = true;
                self.render_motion(len(self.fv.0, self.fv.1), self.fv);
            }
            return;
        }
        if let Some((t0, x, y)) = self.down {
            if self.drag_candidate && pickup_ready(t0.elapsed().as_secs_f32(),(pt.x as f32-self.wx as f32-x,pt.y as f32-self.wy as f32-y),self.s) {
                self.start_drag(pt);
                return;
            }
        }

        let particles=self.step_float_beads(dt);
        if self.particle_view && !self.float_beads.iter().any(|b|b.4>=0.0) && !(self.arrival.is_some() && self.land_t>=0.0 && self.land_t<0.28) {self.particle_view=false;self.place();}
        if !self.active {
            self.anim = false;
            // Games are allowed by default; delay/hide policies remain optional.
            // Proximity waits for a visible cursor; the global shortcut bypasses it.
            let fs = if self.games == 0 {0} else {fs_state()};
            let hide = fs != 0 && self.games == 2;
            if hide != self.hidden {
                self.hidden = hide;
                unsafe { ShowWindow(self.hwnd, if hide { SW_HIDE } else { SW_SHOWNOACTIVATE }) };
            }
            if hide {
                self.dwell = 0.0;
                return;
            }
            if self.attention.running() {
                self.step_attention(dt,Some((pt.x as f32-self.wx as f32,pt.y as f32-self.wy as f32)));return;
            }
            let wait = if fs != 0 { 0.6 } else { 0.05 };
            let n = if grabbed() && self.down.is_none() { 1e9 } else { self.near(pt) };
            self.near_idle = n < PROXIMITY * 1.5;
            // the ink is drawn to the cursor: it swells the closer you get and leans along the edge toward it
            if n < PROXIMITY && fs == 0 {
                let (_, a) = self.to_na((pt.x - self.wx) as f32, (pt.y - self.wy) as f32);
                self.peek.t = peek_strength(n);
                self.lean.t = if self.corner_sx().is_some() {0.0} else if self.land_t>=0.0 {self.lean.t} else {a.clamp(-(PL / 2.0 - 18.0) * self.s, (PL / 2.0 - 18.0) * self.s)};
            } else {
                self.peek.t = 0.0;
                if self.land_t<0.0 {self.lean.t = 0.0;}
            }
            if self.hold && n > 16.0 {
                self.hold = false;
            }
            if self.hold {
                self.peek.t = self.peek.t.min(1.0);
            }
            self.dwell = if n <= 6.0 && !self.hold { self.dwell + dt } else { 0.0 };
            if self.dwell > wait {
                self.dwell = 0.0;
                self.open_panel();
            } else {
                let mut moving = self.peek.step(dt) | self.lean.step(dt) | self.roll.step(dt) | particles | coloring | display_changed | event_dirty;
                if self.land_t >= 0.0 {
                    self.land_t += dt;
                    if self.land_t > if self.soft { 1.5 } else { 1.6 } {
                        self.land_t = -1.0;
                    }
                    moving = true;
                }
                if moving {
                    self.anim = true;
                    self.render();
                }
                return;
            }
        }
        self.anim = true;
        let monitoring=self.mode==4 && self.open.t>0.0;
        if monitoring && self.perf_session.is_none() {self.perf_session=Some(performance::Session::start());}
        if !monitoring {self.perf_session=None;}
        let mut stats_dirty=false;
        if let Some(session)=&self.perf_session {
            while let Ok(snapshot)=session.receiver.try_recv() {self.stats=snapshot;stats_dirty=true;}
        }
        if stats_dirty {self.stats_texts();}
        self.mode_t += dt;
        self.since += dt;
        let (lx, ly) = ((pt.x - self.wx) as f32, (pt.y - self.wy) as f32);
        // "inside" is the ink's own box, independently of backing-buffer capacity.
        let pad = 24.0 * self.s;
        let b = self.bb;
        let inside = on_monitor(self.mon, pt) && lx > b[0] as f32 - pad && ly > b[1] as f32 - pad && lx < b[2] as f32 + pad && ly < b[3] as f32 + pad;
        // a click anywhere outside Gota tucks it away
        let pressed=unsafe {GetAsyncKeyState(VK_LBUTTON as i32)<0 || GetAsyncKeyState(VK_RBUTTON as i32)<0};
        if pressed && !self.was_pressed && !inside && self.active && self.open.t>0.0 && self.mode!=1 && self.down.is_none() {self.close();}
        self.was_pressed=pressed;
        let ov_dirty=self.mode==9 && self.step_overview(ly,dt);
        let mut disk_dirty=ov_dirty;
        if self.mode==6 {
            disk_dirty=disk_updated;
            self.disk_hover=self.disk_at(lx,ly).map_or(-1,|i|i as i32);
            for spring in &mut self.disk_mix {disk_dirty|=spring.step(dt);}
            self.disk_reveal.t=if self.disk_snapshot.total()>0 {1.0}else {0.0};self.disk_activity.t=if self.disk_job.is_some() {1.0}else {0.0};
            disk_dirty|=self.disk_focus.step(dt)|self.disk_detail.step(dt)|self.disk_picker.step(dt)|self.disk_reveal.step(dt)|self.disk_activity.step(dt);
            disk_dirty|=self.disk_job.is_some();
        }
        let mut dirty = startup_dirty || stats_dirty || particles || coloring || display_changed || self.display.pending() || disk_dirty || event_dirty || receiving;

        match self.mode {
            0 | 3 | 4 | 5 | 6 | 7 | 8 | 9 => {
                self.step_away(inside,dt);
                let hv = if self.open.t > 0.0 && self.mode == 0 { self.btn_at(lx, ly).map_or(-1, |i| i as i32) } else { -1 };
                hover_feedback(self.hover,hv,&mut self.press,&mut self.gp);
                self.hov_t = if hv >= 0 && hv == self.hover { self.hov_t + dt } else { 0.0 };
                self.hover = hv;
                let show = self.hov_t > if self.cur()>=6 {0.35} else {TIP_AFTER};
                self.tip.t = if show { 1.0 } else { 0.0 };
                self.tip.c = if show { 14.0 } else { 40.0 };
                self.tip.k = if show { 230.0 } else { 400.0 };
                let sh = if self.mode == 3 && self.open.t > 0.0 && self.picker.t==0.0 && !self.language_at(lx,ly) { self.row_at(lx, ly).map_or(-1, |r| r as i32) } else { -1 };
                let sh=if self.mode==9 {self.ov_hover=self.ov_row_at(lx,ly).map_or(-1,|p|p as i32);if self.ov_save_at(lx,ly) {0} else {-1}} else if self.mode==5 {self.display_at(lx,ly).map_or(-1,|i|i as i32)} else if self.mode==8 {self.song_at(lx,ly).map_or(-1,|i|i as i32)} else if self.mode==7 {self.file_at(lx,ly).filter(|i|*i<4).map_or(-1,|i|i as i32)}else {sh};
                self.settings_hover(sh);
            }
            1 => {
                self.hover = -1;
                if self.mode_t > if self.kb==6 {0.15} else {0.45} && self.busy.as_ref().is_some_and(|f| f.load(Ordering::Acquire) != 0) {
                    let ok = self.busy.as_ref().is_some_and(|f| f.load(Ordering::Acquire) == 1);
                    self.busy = None;
                    let (used, total) = mem();
                    let pct = ((self.before - used) / total * 100.0).max(0.0);
                    let label = if !ok {self.language.tr("Falló").into()} else if self.kb==6 {self.language.tr("Listo").into()} else {format!("−{:.0}%",pct)};
                    self.t_msg = text(&label, 15.0 * self.s, 700);
                    self.mode = 2;
                    self.mode_t = 0.0;
                    self.res.t = 1.0;
                    self.press[self.kb].x = 0.62; // the button bounces as the number lands
                }
            }
            _ => {
                if self.mode_t > 2.4 && self.open.t > 0.0 && !inside {
                    self.close();
                }
            }
        }

        if !self.started && self.since > 0.03 {
            self.started = true;
            self.press.iter_mut().for_each(|p| p.t = 1.0);
        }
        for i in 0..NB {
            self.hov[i].t = if self.hover == i as i32 { 1.0 } else { 0.0 };
            dirty |= self.hov[i].step(dt);
            dirty |= self.press[i].step(dt);
            dirty |= self.gp[i].step(dt);
        }
        dirty |= self.step_setting_buttons(dt);
        self.language_hover.t=if self.language_at(lx,ly) || (self.mode==7 && self.file_at(lx,ly)==Some(4)) {1.0} else {0.0};
        if self.language_drag {self.language_slide.t=self.language_position(lx);}
        dirty |= self.language_slide.step(dt) | self.language_text.step(dt) | self.language_hover.step(dt);
        let choice = if self.mode==3 && self.picker.t>0.0 && self.open.t>0.0 {
            self.choice_at(lx,ly).map_or(-1,|i| i as i32)
        } else {-1};
        if choice!=self.choice {
            hover_feedback(self.choice,choice,&mut self.choice_press,&mut self.choice_glyph);
            self.choice=choice; self.choice_text(); dirty=true;
        }
        if self.mode==3 && (self.picker.x>0.005 || self.picker.t>0.0) {
            dirty |= self.step_choice_motion(dt,if self.picker.t>0.0 && inside {Some((lx,ly))} else {None});
        }
        dirty |= self.picker.step(dt);
        for i in 0..16 {
            self.choice_hover[i].t=if choice==i as i32 {1.0} else {0.0};
            dirty |= self.choice_hover[i].step(dt)|self.choice_press[i].step(dt)|self.choice_glyph[i].step(dt);
        }
        for i in 0..NB {
            self.ih[i].t = if self.hover == i as i32 { 1.0 } else { 0.0 };
            dirty |= self.ih[i].step(dt);
        }

        self.peek.t = 0.0;
        self.lean.t = 0.0;
        if self.corner_sx().is_some() {self.roll.t=if self.big.t>0.0 || self.open.t==0.0 {1.0} else {0.0};} // open: nested diagonally in the corner
        if !self.display.active() {self.disp_sel=None;}
        self.disp_prev.t=if self.mode==5 && (self.row_hov[..3].iter().any(|h|h.t>0.5) || self.display.active()) {1.0} else {0.0};
        dirty |= self.disp_prev.step(dt);
        for sp in [&mut self.roll, &mut self.lean, &mut self.open, &mut self.spread, &mut self.peek, &mut self.splash, &mut self.car, &mut self.big, &mut self.tip, &mut self.ov, &mut self.res] {
            dirty |= sp.step(dt);
        }
        {
            let (n, a) = self.to_na(lx, ly);
            let s = self.s;
            let previous_mouse = self.mouse;
            if inside && self.open.t > 0.0 {
                let (normal,along,offset)=if self.mode==3 || self.mode==4 || self.mode==5 || self.mode==6 || self.mode==7 {
                    {let (cw,ch)=self.card_size();
                        (if self.horiz() {cw/2.0} else {ch/2.0},if self.horiz() {ch/2.0} else {cw/2.0},0.0)}
                } else {(PW/2.0,PL/2.0,8.0)};
                self.par_n.t=((n-normal*s)/(normal*s)).clamp(-1.0,1.0);
                self.par_a.t=((a+offset*s)/(along*s)).clamp(-1.0,1.0);
                self.mpres.t = 1.0;
                self.mouse = (n, a);
            } else {
                self.par_n.t = 0.0;
                self.par_a.t = 0.0;
                self.mpres.t = 0.0;
            }
            for sp in [&mut self.par_n, &mut self.par_a, &mut self.mpres] {
                dirty |= sp.step(dt);
            }
            dirty |= self.mpres.x > 0.01 && self.mouse != previous_mouse;
        }
        let pointer=if self.open.t>0.0 && self.active && on_monitor(self.mon,pt) {Some(self.to_na(lx,ly))} else {None};
        dirty |= self.step_pull(dt,pointer);
        if self.zs.step(dt) {
            self.s = self.panel_scale(self.dpi,self.zs.x,self.mon);
            let required = self.panel_scale(self.dpi,self.zs.x.max(self.zs.t),self.mon)*1.02;
            let (n,a) = (((SW+M)*required) as i32,((SW+2.0*M)*required) as i32);
            let (width,height) = if self.horiz() {(n,a)} else {(a,n)};
            if width>self.bw || height>self.bh ||
                (self.zs.v==0.0 && (self.bw as f32>width as f32*1.5 || self.bh as f32>height as f32*1.5)) {
                self.build(); self.place();
            }
            if self.zs.v == 0.0 { self.retext(); } // labels at the old size for ~0.3 s are not noticeable
            dirty = true;
        }
        dirty |= self.mode == 1 || self.since < 0.5; // the loader never stops; pop-in fades are time-based

        self.anim = dirty;
        if self.open.t == 0.0 && self.open.x < 0.02 {
            self.rest();
        } else if dirty {
            let t0 = Instant::now();
            self.render();
            // create %TEMP%\gota_fps.txt before launch to log frame pacing and render cost (ms)
            if self.fps_log {
                use std::io::Write;
                if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(std::env::temp_dir().join("gota_fps.txt")) {
                    let _ = writeln!(f, "{:.2} {:.2}", dt * 1000.0, t0.elapsed().as_secs_f32() * 1000.0);
                }
            }
        }
    }

    fn raise(&self) {
        if self.hwnd.is_null() || self.hidden {return;}
        self.last_raise.set(Instant::now());
        unsafe {
            let mut needs=GetWindowLongPtrW(self.hwnd,GWL_EXSTYLE) as u32&WS_EX_TOPMOST==0;let mut ours:RECT=zeroed();GetWindowRect(self.hwnd,&mut ours);
            let mut above=GetWindow(self.hwnd,GW_HWNDPREV);let pid=GetCurrentProcessId();
            for _ in 0..128 {
                if needs || above.is_null() {break;}let mut other_pid=0;GetWindowThreadProcessId(above,&mut other_pid);
                if other_pid!=pid && IsWindowVisible(above)!=0 && GetWindowLongPtrW(above,GWL_EXSTYLE) as u32&WS_EX_TOPMOST!=0 {
                    let mut r:RECT=zeroed();if GetWindowRect(above,&mut r)!=0 && r.left<ours.right && r.right>ours.left && r.top<ours.bottom && r.bottom>ours.top {needs=true;}
                }above=GetWindow(above,GW_HWNDPREV);
            }
            if needs {SetWindowPos(self.hwnd,HWND_TOPMOST,0,0,0,0,SWP_NOMOVE|SWP_NOSIZE|SWP_NOACTIVATE|SWP_NOOWNERZORDER|SWP_NOSENDCHANGING);}
        }
    }

    fn present(&self, monitor: RECT) {
        if !self.hwnd.is_null() && unsafe {GetWindowLongPtrW(self.hwnd,GWL_EXSTYLE) as u32&WS_EX_TOPMOST==0} {self.raise();}
        unsafe {
            let r = presentation_rect(self.wx,self.wy,self.bw,self.bh,Some(monitor));
            if r.right <= r.left || r.bottom <= r.top { return; }
            let src = POINT { x: r.left-self.wx, y: r.top-self.wy };
            let dst = POINT { x: r.left, y: r.top };
            let sz = SIZE { cx: r.right-r.left, cy: r.bottom-r.top };
            let bf = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
            UpdateLayeredWindow(self.hwnd, self.sdc, &dst, &sz, self.mdc, &src, 0, &bf, ULW_ALPHA);
        }
    }

    // how pressed against the nearest edge the carried drop is (0 free, 1 flattened)
    fn press_edge(&self) -> f32 {
        let mr = if self.fly { self.fmon } else { unsafe { monitor_rect(MonitorFromPoint(POINT { x: self.dx as i32, y: self.dy as i32 }, MONITOR_DEFAULTTONEAREST)) } };
        let d=edge_distances(mr,self.dx,self.dy,&self.screens).into_iter().fold(f32::INFINITY,f32::min);
        let r = 26.0 * self.s;
        (1.0 - d / (r * 2.3)).clamp(0.0, 1.0)
    }

    // the burst: a core that collapses fast and droplets that shrink as they fly, all melting together at first
    fn render_burst(&mut self) {
        let (bw, bh, s) = (self.bw, self.bh, self.s);
        self.wx = self.dx as i32 - bw / 2;
        self.wy = self.dy as i32 - bh / 2;
        let px = unsafe { std::slice::from_raw_parts_mut(self.bits, (bw * bh) as usize) };
        px.fill(0);
        self.ink_key = [0.0; 16];
        self.bb = [0, 0, bw, bh];
        let t = self.burst_t;
        let (cx, cy) = (bw as f32 / 2.0, bh as f32 / 2.0);
        let (oldx,oldy)=(cx+self.burst_from.0-self.dx,cy+self.burst_from.1-self.dy);
        let core = 26.0 * s * (1.0 - t / 0.18).max(0.0);
        let life = (1.0 - t / 0.55).max(0.0).powf(0.8);
        let drops:[(f32,f32,f32);9]=std::array::from_fn(|i|self.burst.get(i).map_or((0.0,0.0,0.0),|b|(oldx+b.0,oldy+b.1,b.4*life)));
        let head=15.0*s*((t-0.045)/0.12).clamp(0.0,1.0);
        let (tailx,taily)=(cx+self.tail.0-self.dx,cy+self.tail.1-self.dy);
        if head>0.3 {self.last_flight=Some(FlightForm {head:(self.dx,self.dy),tail:(self.tail.0,self.tail.1),r:(head,head),dir:(1.0,0.0),tail_r:head*0.42,wall:0.0});}
        let k = 10.0 * s * (1.0 - t / 0.25).max(0.05);
        let th = self.th();
        let sd = |x: f32, y: f32| {
            let mut d=if core>0.3 {len(x-oldx,y-oldy)-core} else {1e9};
            if head>0.3 {
                d=smin(d,drop_distance(x-cx,y-cy,(head,head),(1.0,0.0),(tailx-cx,taily-cy),head*0.42),7.0*s);
            }
            for &(bx, by, r) in &drops {
                if r > 0.3 {
                    d = smin(d, len(x - bx, y - by) - r, k);
                }
            }
            d
        };
        let (mut x0,mut y0,mut x1,mut y1)=(cx.min(tailx)-head-8.0*s,cy.min(taily)-head-8.0*s,cx.max(tailx)+head+8.0*s,cy.max(taily)+head+8.0*s);
        if core>0.3 {x0=x0.min(oldx-core-4.0);y0=y0.min(oldy-core-4.0);x1=x1.max(oldx+core+4.0);y1=y1.max(oldy+core+4.0);}
        for &(bx, by, r) in &drops {
            if r<=0.3 {continue;}
            x0 = x0.min(bx - r - k);
            y0 = y0.min(by - r - k);
            x1 = x1.max(bx + r + k);
            y1 = y1.max(by + r + k);
        }
        for y in (y0.max(0.0) as i32)..(y1.min(bh as f32) as i32) {
            for x in (x0.max(0.0) as i32)..(x1.min(bw as f32) as i32) {
                let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
                let d = sd(fx, fy);
                if d < 0.5 {
                    px[(y * bw + x) as usize] = ink(d,0.0,0.0,s,&th);
                }
            }
        }
        self.present(desktop_bounds(&self.screens,self.fmon));
    }

    fn advance_detach(&mut self,dt:f32) {
        if self.detach<0.0 {return;}
        self.detach+=dt;
        for spring in [&mut self.open,&mut self.spread,&mut self.big,&mut self.tip,&mut self.picker,&mut self.peek] {spring.step(dt);}
        if self.detach>=0.3 {
            self.detach= -1.0;self.active=false;
            self.open=Sp::new(0.0,240.0,17.0);self.spread=Sp::new(0.0,170.0,15.0);
        }
    }
    fn render_motion(&mut self,speed:f32,velocity:(f32,f32)) {
        if self.detach>=0.0 {
            let r=26.0*self.s*self.pop.x.max(0.2);
            self.last_flight=Some(FlightForm {head:(self.dx,self.dy),tail:(self.dx,self.dy),r:(r,r),dir:(1.0,0.0),tail_r:0.0,wall:0.0});
            self.render();
        } else {self.render_ball(speed,velocity);}
    }

    // carried or flying drop: a head of ink plus a trailing tail melted into it (a teardrop when it moves)
    fn render_ball(&mut self, sp: f32, v: (f32, f32)) {
        let margin=150.0*self.s;self.fit_particle_view([self.dx-margin,self.dy-margin,self.dx+margin,self.dy+margin]);
        let (bw, bh, s) = (self.bw, self.bh, self.s);
        let px = unsafe { std::slice::from_raw_parts_mut(self.bits, (bw * bh) as usize) };
        px.fill(0);
        self.ink_key = [0.0; 16];
        self.bb = [0, 0, bw, bh];
        let r = 26.0 * s * self.pop.x.max(0.2);
        let mr = if self.fly { self.fmon } else { unsafe { monitor_rect(MonitorFromPoint(POINT { x: self.dx as i32, y: self.dy as i32 }, MONITOR_DEFAULTTONEAREST)) } };
        let ds=edge_distances(mr,self.dx,self.dy,&self.screens);
        let e = (0..4).min_by(|&a, &b| ds[a].total_cmp(&ds[b])).unwrap_or(0);
        let q = self.sq.x.clamp(0.0, 1.0);
        let (ux, uy) = if sp > 1.0 { (v.0 / sp, v.1 / sp) } else { (1.0, 0.0) };
        let st = 1.0 + (sp / 7000.0).min(0.12) * (1.0 - q) + self.jel.x.clamp(-0.08, 0.08);
        // near an edge it sinks into it like into water: the screen edge becomes a surface it melts into
        let (wx, wy) = (self.wx as f32, self.wy as f32);
        let wall_at = [mr.left as f32 - wx, mr.right as f32 - wx, mr.top as f32 - wy, mr.bottom as f32 - wy][e];
        let wk = if ds[e].is_finite() {r*0.9*q} else {0.0};
        let (ra, rb) = (r * st, r / st.sqrt());
        let (cx,cy)=(self.dx-self.wx as f32,self.dy-self.wy as f32);
        let (tox, toy) = (self.tail.0 - self.dx, self.tail.1 - self.dy);
        let rt = r * 0.6;
        self.last_flight=Some(FlightForm {head:(self.dx,self.dy),tail:(self.dx+tox,self.dy+toy),r:(ra,rb),dir:(ux,uy),tail_r:rt,wall:wk});
        let th = self.th();
        let sd = |x: f32, y: f32| {
            let (qx, qy) = (x - cx, y - cy);
            let d=drop_distance(qx,qy,(ra,rb),(ux,uy),(tox,toy),rt);
            if wk > 0.3 {
                let wall = match e {
                    0 => x - wall_at,
                    1 => wall_at - x,
                    2 => y - wall_at,
                    _ => wall_at - y,
                };
                // only melt into the edge right next to the drop, or a hairline would run along the whole edge
                let al = if e < 2 { y - cy } else { x - cx };
                let kl = wk * (-(al / (2.2 * r)).powi(2)).exp();
                // and keep the part past the edge to a short band, in case another monitor continues there
                let wall = wall.abs().max(al.abs() - 3.0 * r);
                if kl > 0.3 { smin(d, wall, kl) } else { d }
            } else {
                d
            }
        };
        let m=(ra.max(rb)+len(tox,toy)+rt+r*0.75+wk+8.0*s).ceil() as i32;
        for y in (cy as i32 - m).max(0)..(cy as i32 + m).min(bh) {
            for x in (cx as i32 - m).max(0)..(cx as i32 + m).min(bw) {
                let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
                let d = sd(fx, fy);
                px[(y * bw + x) as usize] = ink(d,0.0,0.0,s,&th);
            }
        }
        self.draw_float_beads();
        self.present(desktop_bounds(&self.screens,mr));
    }

    fn render(&mut self) {
        if self.detach>=0.0 || self.float_beads.iter().any(|b|b.4>=0.0) || (self.arrival.is_some() && self.land_t>=0.0 && self.land_t<0.28) {
            let (x,y)=self.to_xy(0.0,0.0);let (x,y)=(x+self.wx as f32,y+self.wy as f32);let m=220.0*self.s;
            let r=60.0*self.s;
            let core=if self.detach>=0.0 {[(x-m).min(self.dx-r),(y-m).min(self.dy-r),(x+m).max(self.dx+r),(y+m).max(self.dy+r)]} else {[x-m,y-m,x+m,y+m]};
            self.fit_particle_view(core);
        }
        let s = self.s;
        let language_mix=if self.language==Language::Spanish {self.language_text.x} else {1.0-self.language_text.x};
        let text_scale=if self.language==Language::Spanish {s} else {-s};
        let (bw, bh) = (self.bw, self.bh);
        let px = unsafe { std::slice::from_raw_parts_mut(self.bits, (bw * bh) as usize) };
        let shp = self.shape();
        let o = self.open.x;
        let origin = self.along_origin();
        let wat=Arc::new(Water::new(self.theme_base,&self.fills,s,bw as usize,bh as usize));
        let wkey = self.theme_base as f32 + self.fills.iter().map(|f| f.1 + 10.0 * (f.0 as f32 + 1.0)).sum::<f32>();
        let edge = self.edge;
        let (w, h) = (bw as f32, bh as f32);
        let plane=self.plane();
        let frame=self.corner_frame();
        let na = move |x: f32, y: f32| if let Some(f)=frame {corner_to_na(&f,x,y)} else {match edge {
            0 => (x-plane, y - origin),
            1 => (plane-x, y - origin),
            2 => (y-plane, x - origin),
            _ => (plane-y, x - origin),
        }};

        // the ink layer is cached: hovering, pressing and the loader only redraw what sits on top of it
        // sub-pixel changes (splash tail, wobble, bulge position) must not force a full re-shade
        let key = [shp.ext, shp.ha, shp.wob, shp.kf, (self.splash.x*64.0).round(), if shp.wob > 0.2 * self.s { self.time } else { 0.0 }, self.big.x, self.tip.x, self.land_t, wkey, shp.pa, (shp.mouse.0/(2.0*self.s)).round(), (shp.mouse.1/(2.0*self.s)).round(), (shp.mouse.2*16.0).round(), self.zs.x+self.roll.x*8.0, origin];
        if key == self.ink_key && self.ink.len() == px.len() && self.detach < 0.0 {
            px.copy_from_slice(&self.ink);
        } else {
            if self.ink.len()==px.len() {px.copy_from_slice(&self.ink);} else {px.fill(0);}
            let frame = RasterFrame { shape: shp.clone(), edge, w, h, origin, water: wat.clone(),clip:Some([self.mon.left-self.wx,self.mon.top-self.wy,self.mon.right-self.wx,self.mon.bottom-self.wy]) };

            // only the drop's box is shaded, split across threads; last frame's box is cleared first
            let splashing = self.land_t >= 0.0 || self.attention.running();
            let mn = shp.ext.max(shp.tip[0] + shp.tip[2]).max(shp.ball.0 + shp.ball.2).max(shp.bridge.map_or(0.0,|b|b.bounds[2])).max(shp.drops.iter().filter(|b|b.2>0.3).map(|b|b.0+b.2).fold(0.0,f32::max)) + shp.kf + shp.wob + if splashing { 80.0 } else { 24.0 } * s;
            // the fillets reach about kf past the drop's ends, and the drop leans by pa: keep all of it in the box
            let ma = (shp.ha + shp.pa.abs()).max(shp.ball.1.abs() + shp.ball.2).max(shp.tip[3] + 8.0 * s).max(shp.bridge.map_or(0.0,|b|b.bounds[1].abs().max(b.bounds[3].abs()))).max(shp.drops.iter().filter(|b|b.2>0.3).map(|b|b.1.abs()+b.2).fold(0.0,f32::max)) + 2.0 * shp.kf + shp.wob + if splashing { 170.0 } else { 14.0 } * s;
            let min_n=shp.arrival.map_or(0.0,|f|(f.head.0-f.r.0.max(f.r.1)-20.0*s).min(f.tail.0-f.tail_r-20.0*s).min(0.0)).min(if shp.ball.2>0.3 {shp.ball.0-shp.ball.2-2.0*s} else {0.0});
            let (x0, y0) = self.to_xy(min_n, -ma);
            let (x1, y1) = self.to_xy(mn, ma);
            let bb = if shp.ext < 0.6 && !splashing && shp.ball.2<0.3 {
                [0; 4]
            } else {
                [
                    x0.min(x1).max(0.0) as i32,
                    y0.min(y1).max(0.0) as i32,
                    x0.max(x1).min(w).ceil() as i32,
                    y0.max(y1).min(h).ceil() as i32,
                ]
            };
            // in a corner the drop turns around the corner point: the edge-space box would miss it, so shade the window
            let bb = if shp.corner.is_some() && bb != [0; 4] {[0, 0, w.ceil() as i32, h.ceil() as i32]} else {bb};
            self.inner_mask.resize(px.len(), 0);
            let old = self.bb;
            for y in old[1]..old[3] {
                px[(y * bw + old[0]) as usize..(y * bw + old[2]) as usize].fill(0);
                self.inner_mask[(y * bw + old[0]) as usize..(y * bw + old[2]) as usize].fill(0);
            }
            self.bb = bb;
            if bb[2] > bb[0] && bb[3] > bb[1] {
                let area = (bb[2]-bb[0]) * (bb[3]-bb[1]);
                if area > 20_000 {
                    self.raster.get_or_insert_with(RasterPool::new).draw(frame, bb, bw as usize, px, &mut self.inner_mask);
                } else {
                    for y in bb[1]..bb[3] {
                        for x in bb[0]..bb[2] {
                            let i = (y * bw + x) as usize;
                            let (color, mask) = frame.shade(x, y);
                            px[i] = color;
                            self.inner_mask[i] = mask;
                        }
                    }
                }
            }
            self.ink.clear();
            self.ink.extend_from_slice(px);
            self.ink_key = key;
        }

        if self.attention.running() {
            let [cx,cy,hx,hy]=self.mascot_rect();let opacity=self.attention.opacity();let th=self.th();
            let mut cv=Cv {px,w:bw,h:bh};
            let eyes=((self.attention.rise.x-0.42)/0.25).clamp(0.0,1.0);
            let blink=if (1.25..1.45).contains(&self.attention.t) {0.2} else {1.0};
            let facing=if self.edge==1 {-1.0} else {1.0};
            for (ex,ey,rx,ry,angle) in [(26.5,35.5,3.4,5.4,-0.157),(37.0,34.5,3.6,5.9,0.14)] {
                let (x,y)=(cx+((ex/32.0-1.0)*hx+self.attention.look.x*2.0*s)*facing,cy+(ey/32.0-1.0)*hy);
                let (rx,ry)=(rx/32.0*hx,ry/32.0*hy*blink*(1.0-self.attention.melting()*0.8));
                cv.fill([x-rx-2.0*s,y-ry-2.0*s,x+rx+2.0*s,y+ry+2.0*s],|px,py| {let (u,v)=rot(px-x,py-y,angle*facing);((len(u/rx,v/ry)-1.0)*rx.min(ry),th.text,opacity*eyes)});
            }
        }
        let ca = ((o - 0.5) / 0.4).clamp(0.0, 1.0) * if self.corner_sx().is_some() {let r=self.roll.x.clamp(0.0,1.0);1.0-4.0*r*(1.0-r)} else {1.0}; // hidden mid-turn
        if ca > 0.0 {
            // nothing on top of the ink may touch its edge: it fades out 3 px before
            // Reuse the distance coverage calculated with the ink. Buttons used
            // to evaluate the full liquid SDF again for every face/lip/icon pixel.
            let mask = &self.inner_mask;
            let inner = move |x: f32, y: f32| {
                mask.get(y as usize * bw as usize + x as usize).copied().unwrap_or(0) as f32 / 255.0
            };
            let mut cv = Cv { px, w: bw, h: bh };
            let horiz = self.horiz();
            let big = self.big.x.clamp(0.0, 1.0);
            let (pn, pa) = (self.par_n.x, self.par_a.x);
            let (gox, goy) = self.parallax();

            // the button: a tile on a lip (it presses down into it) with a heavy glyph, like the Japanese kit
            let st = 1.0 + (self.car.v.abs() * 0.06).min(0.35);
            let ap0 = ((self.since - 0.03) / 0.10).clamp(0.0, 1.0) * ca * (1.0 - big * 2.0).max(0.0);
            let base = self.car.x.floor() as i32;
            for k in base - 1..=base + 2 {
                let off = k as f32 - self.car.x;
                if off.abs() >= 1.0 || ap0 < 0.01 {
                    continue;
                }
                let i = self.order[k.rem_euclid(NB as i32) as usize];
                let ap = ap0 * (1.0 - off.abs()).powf(0.7);
                let (p, og) = (self.press[i].x, if i == self.cur() { self.hov[i].x } else { 0.0 });
                // in a corner the drop sits diagonally but the buttons still scroll straight up and down
                let (bx, by) = if self.corner_frame().is_some() {let (x,y)=self.to_xy(PW / 2.0 * s + pn * 1.0 * s, -8.0 * s + pa * 1.2 * s);(x,y+off*PITCH*s)}
                    else {self.to_xy(PW / 2.0 * s + pn * 1.0 * s, (off * PITCH - 8.0) * s + pa * 1.2 * s)};
                let (qa,qn,lift,face_y) = button_pose(p,og);
                let scroll_scale = 1.0-0.3*off.abs();
                let (qa,qn) = (qa*scroll_scale*st,qn*scroll_scale/st.sqrt());
                let (qx, qy) = if horiz { (qn, qa) } else { (qa, qn) };
                let (hx, hy) = (BTN * s * qx, BTN * s * qy);
                let rr = 13.0 * s * qx.min(qy);
                let lift = lift*s;
                let bb = [bx - hx - 2.0, by - hy - lift - 2.0, bx + hx + 2.0, by + hy + lift + 2.0];
                let fy = by+face_y*s;
                cv.fill(bb, |x, y| (sd_box(x - bx, y - by - lift, hx, hy, rr), wat.at(x, y).lip, ap * inner(x, y)));
                cv.fill(bb, |x, y| (sd_box(x - bx, y - fy, hx, hy, rr), wat.at(x, y).face, ap * inner(x, y)));

                let busy = (self.mode == 1 || self.mode == 2) && i == self.kb;
                let (ov, res) = if busy { (self.ov.x.clamp(0.0, 1.0), self.res.x.clamp(0.0, 1.0)) } else { (0.0, 0.0) };
                // glyph: pops on hover and scroll, shrinks and fades as the loader takes over
                let receiving=i==6 && self.mode==7 && self.file_plan.is_some();
                let intake=if receiving {(1.0-self.file_receive/0.36).clamp(0.0,1.0)}else {0.0};
                let ia = ap * (1.0 - ov)*if receiving {(1.0-intake*4.0).clamp(0.0,1.0)}else {1.0};
                if ia > 0.01 {
                    let k = (1.0 - 0.5 * ov) * self.gp[i].x.max(0.3);
                    let half = 1.7 + 0.2 * og;
                    let (gx, gy) = (s * qx * k, s * qy * k);
                    let (cx, cy) = (bx + gox, fy + goy);
                    let ihv = self.ih[i].x;
                    cv.fill([bx - hx, fy - hy, bx + hx, fy + hy], |x, y| {
                        let face = (0.5 - sd_box(x - bx, y - fy, hx, hy, rr) - 1.5 * s).clamp(0.0, 1.0);
                        ((icon(ICON[i], (x - cx) / gx, (y - cy) / gy, ihv) - half) * s * k, wat.at(x, y).glyph, ia * inner(x, y) * face)
                    });
                }
                if receiving {
                    let opening=(intake*std::f32::consts::FRAC_PI_2).sin();let slot_y=fy+4.0*s;let width=14.0*s*opening;
                    cv.fill([bx-width,slot_y-3.0*s,bx+width,slot_y+3.0*s],|x,y|(sd_box(x-bx,y-slot_y,width,2.5*s*opening,2.0*s),wat.at(x,y).glyph,ap*inner(x,y)));
                    let paper_y=fy+(-18.0+30.0*intake)*s;let alpha=ap*(intake*8.0).min(1.0);
                    cv.fill([bx-6.0*s,paper_y-8.0*s,bx+6.0*s,paper_y+8.0*s],|x,y|((sd_box(x-bx,y-paper_y,5.0*s,7.0*s,1.5*s).abs()-0.7*s),wat.at(x,y).glyph,alpha*((slot_y-y)/(2.0*s)).clamp(0.0,1.0)*inner(x,y)));
                }
                // loader: three droplets orbiting and melting together
                let la = ap * ov * (1.0 - res);
                if la > 0.01 {
                    let t = self.time;
                    let balls: [(f32, f32, f32);3] = std::array::from_fn(|j| {
                            let an = t * 6.0 + j as f32 * 2.094;
                            let rad = 6.5 * s * (1.0 + 0.2 * (t * 3.0).sin());
                            (bx + an.cos() * rad, fy + an.sin() * rad, (3.2 + 0.8 * (t * 5.0 + j as f32).sin()) * s)
                        });
                    cv.fill([bx - hx, fy - hy, bx + hx, fy + hy], |x, y| {
                        let mut d = len(x - bx, y - fy) - 2.0 * s;
                        for b in &balls {
                            d = smin(d, len(x - b.0, y - b.1) - b.2, 5.0 * s);
                        }
                        (d, wat.at(x, y).glyph, la)
                    });
                }
                if res > 0.01 {
                    let t = &self.t_msg;
                    cv.text(t, bx - t.w as f32 / 2.0, fy - t.h as f32 / 2.0, wat.at(bx, fy).glyph, ap * res);
                }
            }

            // A sliding five-mark window of ink beads: the current one is a long pill in its tool's colour, the
            // others shrink with distance and fade out at the window's ends; the row stretches while the carousel spins.
            if ap0>0.01 {
                let base=self.car.x.floor() as i32;
                let stretch=1.0+(self.car.v.abs()*0.05).min(0.45);
                for page in base-3..=base+3 {
                    let off=page as f32-self.car.x;let alpha=(2.6-off.abs()).clamp(0.0,1.0);if alpha<=0.0 {continue;}
                    let on=(1.0-off.abs()).clamp(0.0,1.0);let i=self.order[page.rem_euclid(NB as i32) as usize];
                    let size=(1.0-0.17*off.abs()).max(0.55);
                    // in a corner the beads run down the nearest screen edge, level with the button, instead of the diagonal
                    let corner=self.corner_frame().filter(|_|self.roll.x<0.5);
                    let (dx,dy)=if let Some(f)=corner {
                        let (_,by)=self.to_xy(PW/2.0*s,-8.0*s);(f[2]+f[4]*12.0*s,by+off*8.5*stretch*s)
                    } else {self.to_xy((PW/2.0+off*8.5*stretch+pn*0.5)*s,(30.0+pa*0.8)*s)};
                    let (across,along)=(2.0*size*s,(2.0+2.8*on)*size*s*(1.0+(stretch-1.0)*on));
                    let (rw,rh)=if horiz || corner.is_some() {(across,along)} else {(along,across)};
                    let theme=wat.at(dx,dy);let color=mix(mix(theme.ink,theme.text,0.32),COL[i],on);
                    cv.fill([dx-rw-2.0,dy-rh-2.0,dx+rw+2.0,dy+rh+2.0],|x,y|(sd_box(x-dx,y-dy,rw,rh,across),color,ap0*alpha*inner(x,y)));
                }
            }

            // liquid label: fades in once its bubble has grown out of the drop
            let ta = ((self.tip.x - 0.15) / 0.35).clamp(0.0, 1.0) * ca;
            if let (true,Some(t),Some(f))=(ta>0.01,shp.tip_u,shp.corner) {
                let label=&self.t_tips[self.cur()];let tw=label.w as f32;
                let outer=t[0]+t[2];let centre=outer-20.0*s-tw/2.0;let lo=t[0]-t[2]+40.0*s;let hi=outer-6.0*s;
                let (x0,y0,mirror)=(f[2],f[3],f[4]);
                let (cx,cy)=(x0+mirror*centre,y0+t[1]);
                let mask:PixelMask=Box::new(move |x,_| {let ux=mirror*(x-x0);((ux-lo)/(6.0*s)).clamp(0.0,1.0)*((hi-ux)/(6.0*s)).clamp(0.0,1.0)});
                cv.localized((label,self.other_labels.as_ref().and_then(|l|l.tips.get(self.cur()))),(cx,cy-label.h as f32/2.0),wat.at(cx,cy).text,(ta,language_mix,0.5,text_scale),mask);
            }
            if ta > 0.01 && shp.tip[2] > 0.5 {
                let t = &self.t_tips[self.cur()];
                let tw = t.w as f32;
                let (ext, tip) = (shp.ext, shp.tip);
                let (cn, ca2, mask): (_, _, PixelMask) = if horiz {
                    // slides outward with the bubble's tip; shows only past the drop's edge and inside the bubble
                    let outer = tip[0] + tip[2];
                    let lo = ext + 2.0 * s;
                    let hi = outer - 6.0 * s;
                    (outer - 20.0 * s - tw / 2.0, tip[1], Box::new(move |x, y| {
                        let (n, _) = na(x, y);
                        ((n - lo) / (6.0 * s)).clamp(0.0, 1.0) * ((hi - n) / (6.0 * s)).clamp(0.0, 1.0)
                    }))
                } else {
                    let (c, half) = (tip[1], tip[3] - 10.0 * s);
                    (tip[0], tip[1], Box::new(move |x, y| {
                        let (_, a) = na(x, y);
                        ((half - (a - c).abs()) / (6.0 * s)).clamp(0.0, 1.0)
                    }))
                };
                let (cx, cy) = self.to_xy(cn, ca2);
                cv.localized((t,self.other_labels.as_ref().and_then(|l|l.tips.get(self.cur()))),(cx,cy-t.h as f32/2.0),wat.at(cx,cy).text,(ta,language_mix,0.5,text_scale),mask);
            }

            // settings: four Japanese tiles (icon on a face, pressed into a lip), each with its value under it
            let sa0 = ((big - 0.55) / 0.45).clamp(0.0, 1.0) * ca;
            let picker = self.picker.x.clamp(0.0,1.0);
            let sa = if self.last_card==3 {sa0*(1.0-picker)} else {0.0};
            if sa > 0.01 {
                for r in 0..NSET {
                    let ap = sa * ((self.big.x - 0.6 - 0.05 * r as f32) / 0.25).clamp(0.0, 1.0);
                    if ap < 0.01 {
                        continue;
                    }
                    let (tx, ty) = self.tile_c(r);
                    let (tx, ty) = (tx + gox * 0.5, ty + goy * 0.5);
                    let p = self.rp[r].x;
                    let og = self.row_hov[r].x;
                    let (qa,qn,lift,face_y) = button_pose(p,og);
                    let (hx,hy) = (BTN*s*qa,BTN*s*qn);
                    let rr = 13.0*s*qa.min(qn);
                    let lift = lift*s;
                    let bb = [tx - hx - 2.0, ty - hy - lift - 2.0, tx + hx + 2.0, ty + hy + lift + 2.0];
                    let fy = ty+face_y*s;
                    cv.fill(bb, |x, y| (sd_box(x - tx, y - ty - lift, hx, hy, rr), wat.at(x, y).lip, ap * inner(x, y)));
                    cv.fill(bb, |x, y| (sd_box(x - tx, y - fy, hx, hy, rr), wat.at(x, y).face, ap * inner(x, y)));
                    let k = self.sgp[r].x.max(0.3);
                    let (gx, gy) = (s * (hx / (BTN * s)) * k, s * (hy / (BTN * s)) * k);
                    let rhv = self.rh[r].x;
                    let half = 1.7 + 0.2 * og;
                    cv.fill([tx - hx, fy - hy, tx + hx, fy + hy], |x, y| {
                        let face = (0.5 - sd_box(x - tx, y - fy, hx, hy, rr) - 1.5 * s).clamp(0.0, 1.0);
                        ((icon(if r == 3 && self.autostart == Some(true) { 11 } else { SET_ICON[r] }, (x - tx) / gx, (y - fy) / gy, rhv) - half) * s * k, wat.at(x, y).glyph, ap * inner(x, y) * face)
                    });
                    let _ = rhv;
                    let t = &self.t_val[r];
                    cv.localized((t,self.other_labels.as_ref().and_then(|l|l.settings.get(r))),(tx,ty+30.0*s),wat.at(tx,ty).text,(ap*0.9,language_mix,0.5,text_scale),inner);
                }
                if self.t_language.len()==2 {
                    let (ox,oy)=self.card_origin();
                    let (cx,cy)=(ox+118.0*s+gox*0.5,oy+LANG_Y*s+goy*0.5);
                    let th=wat.at(cx,cy);
                    let hover=self.language_hover.x;
                    let track=std::array::from_fn(|i|th.ink[i]*0.82+th.text[i]*0.18);
                    cv.fill([cx-28.0*s,cy-9.0*s,cx+28.0*s,cy+10.0*s],|x,y|
                        (sd_box(x-cx,y-cy,27.0*s,8.0*s,8.0*s),track,sa*inner(x,y)));
                    let shift=self.language_slide.x;
                    let tx=cx+(-13.0+26.0*shift)*s;
                    let stretch=(self.language_slide.v.abs()*0.3).min(1.2);
                    let (hx,hy)=((11.8+stretch+hover*0.2)*s,(6.0-stretch*0.2)*s);
                    cv.fill([tx-hx-1.0,cy-hy-1.0,tx+hx+1.0,cy+hy+3.0*s],|x,y|
                        (sd_box(x-tx,y-cy-1.5*s,hx,hy,hy),th.lip,sa*inner(x,y)));
                    cv.fill([tx-hx-1.0,cy-hy-1.0,tx+hx+1.0,cy+hy+1.0],|x,y|
                        (sd_box(x-tx,y-cy,hx,hy,hy),th.face,sa*inner(x,y)));
                    for (i,label) in self.t_language.iter().enumerate() {
                        let x=cx+(-13.0+26.0*i as f32)*s-label.w as f32/2.0;
                        let y=cy-label.h as f32/2.0;
                        let mask=|px:f32,py:f32|(0.5-sd_box(px-tx,py-cy,hx,hy,hy)).clamp(0.0,1.0);
                        cv.text_m(label,x,y,th.text,sa*0.85,|px,py|(1.0-mask(px,py))*inner(px,py));
                        cv.text_m(label,x,y,th.glyph,sa,|px,py|mask(px,py)*inner(px,py));
                    }
                }
            }
            // The choices live in the same liquid card, not in a second window.
            let alpha=if self.last_card==3 {sa0*picker} else {0.0};
            if alpha>0.01 {
                let (ox,oy)=self.card_origin();
                let back=&self.t_back;
                cv.localized((back,self.other_labels.as_ref().map(|l|&l.back)),(ox+14.0*s+gox,oy+7.0*s+goy),wat.at(ox+50.0*s,oy+16.0*s).text,(alpha*0.85,language_mix,0.0,text_scale),|_,_|1.0);
                for i in 0..self.choice_count() {
                    let (cx,cy)=self.choice_draw_center(i);
                    let row=i/4;
                    let entry=((picker-0.05*row as f32)/0.75).clamp(0.0,1.0);
                    let presence=self.choice_presence[i].x.clamp(0.0,1.0);
                    // the chosen colour stays on the grid (with its ring) instead of leaving a hole
                    let alpha=alpha*entry*if i==self.theme {presence.max(0.9)} else {presence};
                    if alpha<0.005 {continue;}
                    let cy=cy+6.0*s*(1.0-entry);
                    let h=self.choice_hover[i].x;
                    let (qa,qn,_,face_y)=button_pose(self.choice_press[i].x,h);
                    let merge=if i==self.theme {1.0+0.28*(1.0-presence)} else {0.92+0.08*presence};
                    let (qa,qn)=(qa*(0.92+0.08*entry)*merge,qn*(0.92+0.08*entry)*merge);
                    let fy=cy+face_y*s;
                    let border=0.6*s;
                    let angle=(i as f32*1.73).sin()*0.8+h*0.18+((self.choice_press[i].v*0.018)+(self.choice_x[i].v+self.choice_y[i].v)*0.008).clamp(-0.16,0.16);
                    let (cos,sin)=(angle.cos(),angle.sin());
                    let variation=(i as f32*2.3).sin()*0.08;
                    let pull=self.choice_force[i].x.max(0.0)*1.7;
                    let (mx,my)=(self.choice_x[i].x*5.0,self.choice_y[i].x*5.0);
                    let distance=|x:f32,y:f32| {
                        let (x,y)=((x-cx)/(s*qa),(y-fy)/(s*qn));
                        let attraction=if pull>0.01 {pull*(-((x-mx).powi(2)+(y-my).powi(2))/(11.0*11.0)).exp()} else {0.0};
                        let (x,y)=(x*cos+y*sin,-x*sin+y*cos);
                        let body=len(x/(1.0+variation),y-1.0)-10.8;
                        let tip=len(x-5.5,y+7.0)-6.1;
                        let tail=len(x+7.5,y-4.0)-5.2;
                        (smin(smin(body,tip,4.0),tail,4.0)-attraction)*s*qa.min(qn)
                    };
                    let theme=THEMES[i].1;
                    let rim_color=wat.at(cx,cy).text;
                    let bb=[cx-23.0*s,fy-23.0*s,cx+23.0*s,fy+26.0*s];
                    // Composite the fine outline and ink in one raster pass.
                    cv.fill(bb,|x,y| {
                        let d=distance(x,y);
                        let face=(0.5-d).clamp(0.0,1.0);
                        let outline=(0.5-d+border).clamp(0.0,1.0)*0.5*(1.0-face); // visible even when the swatch matches the ink
                        let coverage=face+outline;
                        if coverage<=0.002 {return (1.0,[0.0;3],0.0);}
                        let color=if face>0.0 && d>= -7.0*s {
                            ink_color(d,0.0,0.0,s,&theme)
                        } else {theme.ink};
                        let color=[(color[0]*face+rim_color[0]*outline)/coverage,
                                   (color[1]*face+rim_color[1]*outline)/coverage,
                                   (color[2]*face+rim_color[2]*outline)/coverage];
                        (-1.0,color,alpha*inner(x,y)*coverage)
                    });
                    if i==self.theme {
                        // the chosen colour wears a thin ring
                        cv.fill([cx-27.0*s,fy-27.0*s,cx+27.0*s,fy+30.0*s],|x,y|((distance(x,y)-4.0*s).abs()-0.75*s,rim_color,alpha*0.85*inner(x,y)));
                    }
                }
                let label=&self.t_choice;
                cv.localized((label,self.other_labels.as_ref().map(|l|&l.choice)),(ox+SW*s/2.0+gox,oy+183.0*s+goy),wat.at(ox+SW*s/2.0,oy+190.0*s).text,(alpha*0.9,language_mix,0.5,text_scale),|_,_|1.0);
            }
            if self.last_card==7 && sa0>0.01 && self.t_file.len()==14 {
                let (ox,oy)=self.card_origin();let theme=wat.at(ox+130.0*s,oy+100.0*s);let labels=&self.t_file;
                for (i,x,y,align,alpha) in [(0,12.0,9.0,0.0,0.85),(1,248.0,9.0,1.0,1.0),(2,130.0,32.0,0.5,0.55),(3,130.0,52.0,0.5,0.95),(10,130.0,if self.file_extract {85.0}else {183.0},0.5,0.8+0.2*self.language_hover.x),(11,130.0,if self.file_extract {106.0}else {204.0},0.5,0.5)] {
                    let label=&labels[i];cv.text_m(label,ox+x*s-label.w as f32*align,oy+y*s,theme.text,sa0*alpha,inner);
                }
                // a brush stroke under the output name and under its folder
                let underline=|w:f32|w.max(40.0*s).min(200.0*s);
                let w3=underline(labels[3].w as f32);brush_stroke(&mut cv,(ox+130.0*s-w3*0.55,oy+70.0*s),(ox+130.0*s+w3*0.55,oy+68.0*s),2.2*s,theme.text,sa0*0.35,1.3,s,&inner);
                if !self.file_extract {
                    for i in 0..3 {
                        let (bx,by)=(ox+(46.0+84.0*i as f32)*s,oy+110.0*s);
                        let p=self.rp[i].x;let h=self.row_hov[i].x;
                        let (rx,ry)=(37.0*s*(1.0+(1.0-p)*0.3)*(1.0+0.05*h),20.0*s*p*(1.0+0.05*h));
                        ink_blot(&mut cv,(bx,by),(rx,ry),theme.face,sa0,2.1+i as f32*1.9,s,&inner);
                        let value=&labels[5+i*2];cv.text_m(value,bx-value.w as f32/2.0,by-value.h as f32/2.0+(1.0-p)*3.0*s,theme.glyph,sa0,inner);
                        let name=&labels[4+i*2];cv.text_m(name,bx-name.w as f32/2.0,oy+136.0*s,theme.text,sa0*0.6,inner);
                    }
                    let w11=underline(labels[11].w as f32);brush_stroke(&mut cv,(ox+130.0*s-w11*0.55,oy+221.0*s),(ox+130.0*s+w11*0.55,oy+219.0*s),1.8*s,theme.text,sa0*0.25,4.2,s,&inner);
                }
                if self.file_plan.as_ref().is_some_and(|p|p.problem().is_some()) {
                    let note=&labels[13];cv.text_m(note,ox+130.0*s-note.w as f32/2.0,oy+if self.file_extract {199.0}else {289.0}*s,theme.text,sa0*0.75,inner);
                }
                let (cx,cy)=(ox+130.0*s,oy+if self.file_extract {146.0}else {242.0}*s);
                tile(&mut cv,(cx,cy),BTN,self.rp[3].x,self.row_hov[3].x,(self.sgp[3].x,self.rh[3].x),13,&theme,sa0,s,&inner);
                cv.text_m(&labels[12],cx-labels[12].w as f32/2.0,cy+27.0*s,theme.text,sa0,inner);
            }
            if self.last_card==6 && sa0>0.01 && self.t_disk.len()==30 {
                let (ox,oy)=self.card_origin();let theme=wat.at(ox+158.0*s,oy+100.0*s);let labels=&self.t_disk;
                let footer=213.0+60.0*self.disk_detail.x.clamp(0.0,1.0);
                for (i,x,y,align,alpha) in [(0,12.0,9.0,0.0,0.9),(1,158.0,9.0,0.5,1.0),(3,14.0,113.0,0.0,0.65),(4,301.0,10.0,1.0,0.95),(5,210.0,10.0,0.5,0.85),(27,14.0,footer,0.0,0.9),(29,301.0,footer,1.0,if self.disk_snapshot.top[self.disk_selected].is_empty() {0.3}else {0.75})] {
                    let label=&labels[i];cv.text_m(label,ox+x*s-label.w as f32*align,oy+y*s,theme.text,sa0*alpha,inner);
                }
                cv.fill([ox+230.0*s,oy+14.0*s,ox+238.0*s,oy+21.0*s],|x,y|(seg(x,y,ox+231.0*s,oy+16.0*s,ox+234.0*s,oy+19.0*s).min(seg(x,y,ox+234.0*s,oy+19.0*s,ox+237.0*s,oy+16.0*s))-0.65*s,theme.text,sa0*0.65*inner(x,y)));
                let tiles=self.disk_tiles();let picker=self.disk_picker.x.clamp(0.0,1.0);let chart=sa0*(1.0-picker);
                if self.disk_snapshot.total()==0 {cv.fill([ox+14.0*s,oy+42.0*s,ox+302.0*s,oy+106.0*s],|x,y|(sd_box(x-ox-158.0*s,y-oy-74.0*s,144.0*s,32.0*s,9.0*s),mix(theme.ink,theme.text,0.06),chart*inner(x,y)));}
                // each category is a wash of ink: soft colour, a brushed irregular rim and dry-brush streaks;
                // while scanning the rims bleed slowly, and the chosen one is washed deeper
                let bleed=self.disk_activity.x.clamp(0.0,1.0);let t=self.time;
                for (i,r) in tiles.iter().enumerate() {if r[2]<0.5 || r[3]<0.5 {continue;}
                    let focus=(1.0-(self.disk_focus.x-i as f32).abs()).clamp(0.0,1.0);let hover=if self.disk_hover==i as i32 {1.0}else {0.0};
                    let (cx,cy)=(ox+(14.0+r[0]+r[2]*0.5)*s,oy+(42.0+r[1]+r[3]*0.5)*s);let (rx,ry)=((r[2]*0.5-1.6).max(0.0)*s,(r[3]*0.5-1.6).max(0.0)*s);
                    let radius=(5.0*s).min(rx.min(ry));let color=mix(theme.ink,disk::COLORS[i],0.38+0.4*focus+0.1*hover);
                    let front=ox+(14.0+288.0*self.disk_reveal.x.clamp(0.0,1.0))*s;let seed=i as f32*1.37;
                    cv.fill([cx-rx-3.0*s,cy-ry-3.0*s,cx+rx+3.0*s,cy+ry+3.0*s],|x,y| {
                        let base=sd_box(x-cx,y-cy,rx,ry,radius);
                        if base>2.5*s {return (1.0,color,0.0);}
                        let d=if base< -2.5*s {base} else {base+1.1*s*wob(x/s,y/s,seed+t*0.9*bleed)};
                        let streak=0.9+0.2*((y/s*0.42+seed).fract()-0.5).abs();
                        let rim=(1.0-(-d/(4.0*s)).clamp(0.0,1.0))*0.25;
                        (d,mix(color,disk::COLORS[i],rim*focus),chart*streak*((front-x)/(8.0*s)).clamp(0.0,1.0)*inner(x,y))
                    });
                }
                for (i,label) in self.disk_drive_labels.iter().enumerate() {let (cx,cy)=(ox+(14.0+(i%9) as f32*32.0+16.0)*s,oy+(42.0+(i/9) as f32*64.0/3.0+64.0/6.0)*s);let selected=self.disk_drives[i]==self.disk_root;let hover=self.disk_hover==20+i as i32;
                    if selected||hover {cv.fill([cx-14.0*s,cy-9.0*s,cx+14.0*s,cy+9.0*s],|x,y|(sd_box(x-cx,y-cy,14.0*s,9.0*s,7.0*s),mix(theme.ink,theme.text,0.16),sa0*picker*inner(x,y)));}
                    cv.text_m(label,cx-label.w as f32*0.5,cy-label.h as f32*0.5,theme.text,sa0*picker,inner);
                }
                if self.disk_snapshot.total()>0 {
                    let chosen=self.disk_selected;let (name,value)=(&labels[6+chosen],&labels[14+chosen]);let cy=oy+146.0*s;
                    cv.fill([ox+14.0*s,cy-3.0*s,ox+20.0*s,cy+3.0*s],|x,y|(len(x-ox-17.0*s,y-cy)-3.0*s,disk::COLORS[chosen],sa0*inner(x,y)));
                    cv.text_m(name,ox+29.0*s,cy-name.h as f32*0.5,theme.text,sa0,inner);cv.text_m(value,ox+301.0*s-value.w as f32,cy-value.h as f32*0.5,theme.text,sa0*0.8,inner);
                }
                for i in 0..3 {let hover=self.disk_hover==10+i as i32;cv.text_m(&labels[24+i],ox+14.0*s,oy+(209.0+17.0*i as f32)*s,theme.text,sa0*self.disk_detail.x.clamp(0.0,1.0)*if hover {1.0} else {0.7},inner);}
            }
            if self.last_card==5 && sa0>0.01 && self.t_display.len()==8 {
                let (ox,oy)=self.card_origin();let theme=wat.at(ox+110.0*s,oy+70.0*s);let color=theme.text;
                let back=&self.t_display[0];cv.text_m(back,ox+12.0*s,oy+9.0*s,color,sa0,inner);
                let title=&self.t_display[1];cv.text_m(title,ox+208.0*s-title.w as f32,oy+8.0*s,color,sa0*0.6,inner);
                // Live preview: a 16:9 monitor showing a 4:3 scene. Without a profile the scene sits between black
                // bars; hovering a profile (or with one applied) it stretches to fill the screen, sun and hills widening
                // exactly as the game will.
                let (cx,cy)=(ox+110.0*s+gox*0.4,oy+70.0*s+goy*0.4);let (hx,hy)=(66.0*s,37.0*s);
                let stretch=self.disp_prev.x;let native=hy*4.0/3.0;let pw=native+(hx-native)*stretch;
                let sky=mix(theme.face,theme.ink,0.2);let sun=COL[7];let far=mix(theme.ink,theme.text,0.2);let hill=mix(theme.ink,theme.text,0.34);
                cv.fill([cx-hx-2.0,cy-hy-2.0,cx+hx+2.0,cy+hy+2.0],|x,y| {
                    let d=sd_box(x-cx,y-cy,hx,hy,5.0*s);let (u,v)=(x-cx,y-cy);
                    let bars=(u.abs()-pw+0.5).clamp(0.0,1.0);
                    let sx=u/pw.max(1.0)*native; // scene x in its native 4:3 pixels: stretching widens everything
                    let c=if let Some((tw,th,shot))=&self.disp_shot {
                        // the person's own screen: its centre 4:3 area, pillarboxed or stretched like the game will be
                        let tx=(((sx/native+1.0)*0.5*(*tw as f32)) as i32).clamp(0,tw-1);
                        let ty=((((v/hy)+1.0)*0.5*(*th as f32)) as i32).clamp(0,th-1);
                        let p=shot[(ty*tw+tx) as usize];
                        [((p>>16)&255) as f32/255.0,((p>>8)&255) as f32/255.0,(p&255) as f32/255.0]
                    } else {
                        let mut c=mix(sky,mix(sky,theme.ink,0.45),((v/hy)+1.0)*0.5);
                        c=mix(c,sun,(0.5-(len(sx+22.0*s,v+11.0*s)-8.0*s)).clamp(0.0,1.0));
                        let ridge=|centre:f32,peak:f32,base:f32,width:f32| v-(base-peak*(1.0-(sx-centre).abs()/width).max(0.0));
                        c=mix(c,far,(ridge(16.0*s,22.0*s,10.0*s,42.0*s)+0.5).clamp(0.0,1.0));
                        mix(c,hill,(ridge(-24.0*s,15.0*s,22.0*s,36.0*s)+0.5).clamp(0.0,1.0))
                    };
                    (d,mix(c,theme.ink,bars),sa0*inner(x,y))
                });
                cv.fill([cx-hx-3.0*s,cy-hy-3.0*s,cx+hx+3.0*s,cy+hy+3.0*s],|x,y|(sd_box(x-cx,y-cy,hx,hy,5.0*s).abs()-1.1*s,color,sa0*0.55*inner(x,y)));
                cv.fill([cx-16.0*s,cy+hy,cx+16.0*s,cy+hy+12.0*s],|x,y|(seg(x,y,cx,cy+hy+1.5*s,cx,cy+hy+8.0*s).min(seg(x,y,cx-12.0*s,cy+hy+9.0*s,cx+12.0*s,cy+hy+9.0*s))-1.1*s,color,sa0*0.5*inner(x,y)));
                // profiles: small pills; the applied one is filled, the others are drawn in outline
                for i in 0..3 {
                    // inset from the card's rounded corners so the outer pills are never clipped
                    let (px,py)=(ox+(46.0+64.0*i as f32)*s,oy+132.0*s);
                    let (qa,qn,_,fy)=button_pose(self.rp[i].x,self.row_hov[i].x);let py=py+fy*s;
                    let (rw,rh)=(30.0*s*qa,10.0*s*qn);let alpha=sa0*if self.display.supported[i] {1.0} else {0.3};
                    let filled=if self.disp_sel==Some(i) {1.0} else {0.0};
                    cv.fill([px-rw-2.0,py-rh-2.0,px+rw+2.0,py+rh+2.0],|x,y| {
                        let d=sd_box(x-px,y-py,rw,rh,rh);
                        if filled>0.5 {(d,theme.face,alpha*inner(x,y))} else {(d.abs()-0.8*s,color,alpha*(0.35+0.4*self.row_hov[i].x)*inner(x,y))}
                    });
                    let label=&self.t_display[2+i];
                    cv.text_m(label,px-label.w as f32/2.0,py-label.h as f32/2.0,if filled>0.5 {theme.glyph} else {color},alpha,inner);
                }
                // while a profile waits for confirmation: a draining line and "Keep"; once kept: "Restore"; errors only
                if self.display.pending() {let remaining=self.display.remaining();cv.fill([ox+40.0*s,oy+147.0*s,ox+180.0*s,oy+149.0*s],|x,y|(sd_box(x-(ox+40.0*s+70.0*s*remaining),y-(oy+148.0*s),70.0*s*remaining,0.8*s,0.8*s),color,sa0*0.6*inner(x,y)));}
                if self.display.active() || self.disp_stretched {
                    let action=&self.t_display[5];
                    cv.text_m(action,ox+110.0*s-action.w as f32/2.0,oy+(154.0+2.0*(1.0-self.rp[3].x)-self.row_hov[3].x)*s,color,sa0,inner);
                } else if self.display.status.starts_with("No") || self.display.status.starts_with("Sin") || self.display.status.starts_with("Modo") {
                    let status=&self.t_display[7];cv.text_m(status,ox+110.0*s-status.w as f32/2.0,oy+154.0*s,color,sa0*0.7,inner);
                }
            }
            if self.last_card==8 && sa0>0.01 && self.t_song.len()==8 {
                let (ox,oy)=self.card_origin();let theme=wat.at(ox+150.0*s,oy+90.0*s);let color=theme.text;let t=&self.t_song;
                cv.text_m(&t[0],ox+12.0*s,oy+9.0*s,color,sa0,inner);
                cv.text_m(&t[1],ox+288.0*s-t[1].w as f32,oy+8.0*s,color,sa0*0.6,inner);
                // artwork: a rounded square that eases in with a slight scale
                let (ax,ay,side)=(ox+18.0*s,oy+38.0*s,92.0*s);
                cv.fill([ax-6.0*s,ay-2.0*s,ax+side+8.0*s,ay+side+10.0*s],|x,y| {
                    let d=sd_box(x-ax-side/2.0,y-ay-side/2.0-4.0*s,side/2.0,side/2.0,12.0*s);
                    (-1.0,[0.0;3],sa0*0.35*(-d.max(0.0)/(5.0*s)).exp()*(d>0.0) as u8 as f32*inner(x,y))
                });
                if let Some(Some(SongCard {art:Some((aw,ah,pixels)),..}))=&self.song {
                    let (aw,ah)=(*aw as f32,*ah as f32);
                    cv.fill([ax,ay,ax+side,ay+side],|x,y| {
                        let d=sd_box(x-ax-side/2.0,y-ay-side/2.0,side/2.0,side/2.0,10.0*s);
                        let (u,v)=(((x-ax)/side*aw) as usize,((y-ay)/side*ah) as usize);
                        let p=pixels.get((v.min(ah as usize-1)*aw as usize+u.min(aw as usize-1))*4..).map_or([0.0;3],|q|[q[2] as f32/255.0,q[1] as f32/255.0,q[0] as f32/255.0]);
                        (d,p,sa0*inner(x,y))
                    });
                } else {
                    cv.fill([ax,ay,ax+side,ay+side],|x,y|(sd_box(x-ax-side/2.0,y-ay-side/2.0,side/2.0,side/2.0,10.0*s),mix(theme.ink,theme.text,0.1),sa0*inner(x,y)));
                    cv.fill([ax,ay,ax+side,ay+side],|x,y|((icon(16,(x-ax-side/2.0)/(2.2*s),(y-ay-side/2.0)/(2.2*s),0.0)-1.6)*2.2*s,mix(theme.ink,theme.text,0.45),sa0*inner(x,y)));
                }
                cv.fill([ax-1.0,ay-1.0,ax+side+1.0,ay+side+1.0],|x,y|(sd_box(x-ax-side/2.0,y-ay-side/2.0,side/2.0,side/2.0,10.0*s).abs()-0.5*s,[1.0;3],sa0*0.12*inner(x,y)));
                // title block centred against the artwork
                let tx=ox+124.0*s;let block=t[2].h as f32+6.0*s+t[3].h as f32+4.0*s+t[4].h as f32;let ty=ay+side/2.0-block/2.0;
                cv.text_m(&t[2],tx,ty,color,sa0,inner);
                cv.text_m(&t[3],tx,ty+t[2].h as f32+6.0*s,color,sa0*0.65,inner);
                cv.text_m(&t[4],tx,ty+t[2].h as f32+6.0*s+t[3].h as f32+4.0*s,color,sa0*0.45,inner);
                if matches!(self.song,Some(Some(_))) {
                    for i in 0..3 {
                        let (cx,cy)=(ox+(80.0+70.0*i as f32)*s,oy+160.0*s);
                        tile(&mut cv,(cx,cy),16.0,self.rp[i].x,self.row_hov[i].x,(self.sgp[i].x,self.rh[i].x),[17,18,19][i],&theme,sa0,s,&inner);
                        let l=&t[5+i];cv.text_m(l,cx-l.w as f32/2.0,cy+21.0*s,color,sa0*0.7,inner);
                    }
                }
            }
            // the big menu: every button in a column, the held one lifted and following the pointer
            if self.last_card==9 && sa0>0.01 && self.t_ov.len()==4 {
                let (ox,oy)=self.card_origin();let theme=wat.at(ox+OV_W/2.0*s,oy+60.0*s);let color=theme.text;let t=&self.t_ov;
                cv.text_m(&t[0],ox+12.0*s,oy+9.0*s,color,sa0,inner);
                cv.text_m(&t[1],ox+(OV_W-12.0)*s-t[1].w as f32,oy+8.0*s,color,sa0*0.6,inner);
                let (top,bottom)=(oy+OV_HEAD*s,oy+(OV_HEAD+self.ov_rows as f32*OV_ROW)*s);
                // rows fade out at the list's ends instead of being cut
                let clip=|x:f32,y:f32| inner(x,y)*((y-top)/(10.0*s)).clamp(0.0,1.0)*((bottom-y)/(10.0*s)).clamp(0.0,1.0);
                let held=self.ov_drag.filter(|d|d.2).map(|d|d.0);
                let mut items:Vec<usize>=self.ov_order.to_vec();if let Some(h)=held {items.retain(|&i|i!=h);items.push(h);}
                for &i in &items {
                    let cy=oy+(OV_HEAD+(self.ov_y[i].x+0.5-self.ov_scroll.x)*OV_ROW)*s;
                    if cy<top-OV_ROW*s || cy>bottom+OV_ROW*s {continue;}
                    let lifted=(held==Some(i)) as u8 as f32;
                    let p=self.ov_order.iter().position(|&o|o==i).unwrap_or(0) as i32;
                    let hov=if held.is_none() && self.ov_hover==p {1.0} else {lifted};
                    let plate=0.07*hov+0.10*lifted;
                    if plate>0.0 {
                        let cx=ox+OV_W/2.0*s;
                        cv.fill([ox+6.0*s,cy-21.0*s,ox+(OV_W-6.0)*s,cy+21.0*s],|x,y|(sd_box(x-cx,y-cy,(OV_W/2.0-10.0)*s,18.0*s,13.0*s),theme.text,sa0*plate*clip(x,y)));
                    }
                    tile(&mut cv,(ox+32.0*s,cy-2.0*s*lifted),13.0,self.press[i].x,hov,(1.0,0.0),ICON[i],&theme,sa0,s,&clip);
                    if let Some(l)=self.t_tips.get(i) {cv.text_m(l,ox+56.0*s,cy-l.h as f32/2.0-2.0*s*lifted,color,sa0*(0.8+0.2*hov),&clip);}
                    // grip: two columns of three dots
                    let gx=ox+(OV_W-24.0)*s;
                    cv.fill([gx-6.0*s,cy-9.0*s,gx+6.0*s,cy+9.0*s],|x,y| {
                        let (dx,dy)=(((x-gx)/s).abs()-2.5,((y-cy)/s).abs());let dy=dy.min((dy-5.0).abs());
                        ((dx*dx+dy*dy).sqrt()*s-1.3*s,color,sa0*(0.3+0.4*hov)*clip(x,y))
                    });
                }
                // footer: the hint, and Save as a filled pill
                let (sx,sy)=self.ov_save_center();
                cv.text_m(&t[2],ox+16.0*s,sy-t[2].h as f32/2.0,color,sa0*0.55,inner);
                let (qa,qn,_,fy)=button_pose(self.rp[0].x,self.row_hov[0].x);let sy=sy+fy*s;
                let (rw,rh)=(42.0*s*qa,14.0*s*qn);
                cv.fill([sx-rw-2.0,sy-rh-2.0,sx+rw+2.0,sy+rh+2.0],|x,y|(sd_box(x-sx,y-sy,rw,rh,rh),theme.face,sa0*inner(x,y)));
                cv.text_m(&t[3],sx-t[3].w as f32/2.0,sy-t[3].h as f32/2.0,theme.glyph,sa0,inner);
            }
            if self.last_card==4 && sa0>0.01 && self.t_stats.len()==11 {
                let (ox,oy)=self.card_origin();
                let (cw,ch)=self.card_size();
                let color=wat.at(ox+cw*s/2.0,oy+ch*s/2.0).text;
                cv.localized((&self.t_stats[0],self.other_labels.as_ref().and_then(|l|l.stats.first())),(ox+14.0*s+gox,oy+8.0*s+goy),color,(sa0,language_mix,0.0,text_scale),|_,_|1.0);
                let title=&self.t_stats[1];
                cv.localized((title,self.other_labels.as_ref().and_then(|l|l.stats.get(1))),(ox+cw*s-14.0*s+gox,oy+8.0*s+goy),color,(sa0*0.75,language_mix,1.0,text_scale),|_,_|1.0);
                for i in 0..3 {
                    let x=ox+(cw*(i as f32+0.5)/3.0)*s+gox*0.5;
                    let label=&self.t_stats[2+i];
                    cv.text(label,x-label.w as f32/2.0,oy+34.0*s+goy*0.5,color,sa0*0.75);
                    let value=&self.t_stats[5+i];
                    cv.text(value,x-value.w as f32/2.0,oy+47.0*s+goy*0.5,color,sa0);
                }
                for (index,line) in [(8,82.0),(9,99.0),(10,121.0)] {
                    let t=&self.t_stats[index];
                    cv.localized((t,self.other_labels.as_ref().and_then(|l|l.stats.get(index))),(ox+cw*s/2.0+gox,oy+line*s+goy),color,(sa0*if index==9 {0.7} else {0.95},language_mix,0.5,text_scale),|_,_|1.0);
                }
            }
        }
        self.draw_float_beads();
        self.present(if self.particle_view {desktop_bounds(&self.screens,self.mon)} else {self.mon});
    }
}

impl Drop for App {
    fn drop(&mut self) {
        unsafe {
            if !self.stock_bmp.is_null() { SelectObject(self.mdc, self.stock_bmp); }
            if !self.bmp.is_null() { DeleteObject(self.bmp); }
            DeleteDC(self.mdc);
            ReleaseDC(null_mut(), self.sdc);
        }
    }
}

// Win32 can reenter wndproc during drawing, capture changes or destruction.
// Queue input instead of borrowing the App again inside those callbacks.
enum Event {
    Down(Instant, f32, f32), Up(f32, f32), CaptureLost, Wheel(f32),
    StackChanged, Motion(i32,i32), Open, Toggle, Overview, Greet, Settings, Layout, TrayRestart, Files(Vec<std::path::PathBuf>),
}
thread_local! {
    static EVENTS: std::cell::RefCell<std::collections::VecDeque<Event>> = const {
        std::cell::RefCell::new(std::collections::VecDeque::new())
    };
}
fn enqueue(event: Event) {EVENTS.with(|q| {
    let mut q=q.borrow_mut();if (matches!(&event,Event::Motion(..)) && matches!(q.back(),Some(Event::Motion(..)))) || (matches!(&event,Event::StackChanged) && matches!(q.back(),Some(Event::StackChanged))) {*q.back_mut().unwrap()=event;return;}q.push_back(event);
});}
unsafe extern "system" fn stack_event(_:HWINEVENTHOOK,event:u32,hwnd:HWND,object:i32,child:i32,_:u32,_:u32) {
    if !hwnd.is_null() && (event==EVENT_SYSTEM_FOREGROUND || (object==OBJID_WINDOW && child==CHILDID_SELF as i32)) {enqueue(Event::StackChanged);}
}
fn next_event() -> Option<Event> { EVENTS.with(|q| q.borrow_mut().pop_front()) }

impl App {
    fn event(&mut self, event: Event) {
        if matches!(&event,Event::StackChanged) {self.raise();return;}
        if let Event::Motion(x,y)=&event {if self.cursor_seen==(*x,*y) {return;}self.cursor_seen=(*x,*y);}
        self.anim=true;self.ui_dirty=true;
        match event {
            Event::StackChanged | Event::Motion(..) => {},
            Event::Down(at,x,y) => {
                if self.fly {
                    // caught in mid-air: keep its speed in the springs so the hand-over is seamless, and squeeze it
                    let mut pt=POINT {x:0,y:0};unsafe {GetCursorPos(&mut pt)};
                    self.fly=false;self.landing=None;self.gentle=false;self.drag=true;self.detach= -1.0;
                    self.dsx=Sp {x:self.dx,v:self.fv.0,t:pt.x as f32,k:700.0,c:42.0};
                    self.dsy=Sp {x:self.dy,v:self.fv.1,t:pt.y as f32,k:700.0,c:42.0};
                    self.cvel=self.fv;self.lpt=pt;self.pop.v-=3.0;self.anim=true;
                    return;
                }
                let (x,y)=(x-self.wx as f32,y-self.wy as f32);
                self.language_drag=self.language_at(x,y);
                self.drag_candidate=self.background_at(x,y);
                if self.mode==9 && self.open.t>0.0 {
                    if let Some(p)=self.ov_row_at(x,y) {let item=self.ov_order[p];self.ov_drag=Some((item,self.ov_y[item].x-self.ov_pointer_row(y),false));}
                }
                self.down=Some((at,x,y));
            }
            Event::Up(x, y) => {
                let was = self.down.take();
                self.drag_candidate=false;
                if self.language_drag {
                    self.language_drag=false;
                    self.set_language(if self.language_position(x-self.wx as f32)>=0.5 {Language::Spanish} else {Language::English});
                    self.save_settings();
                } else if self.drag { self.release(); } else if was.is_some() { self.click(x-self.wx as f32, y-self.wy as f32); }
            }
            Event::CaptureLost => {
                self.down = None;
                self.language_drag=false;self.language_slide.t=self.language as u8 as f32;
                self.drag_candidate=false;
                if self.drag { self.release(); }
            }
            Event::Wheel(delta) => self.wheel(delta),
            Event::Open => self.open_panel(),
            Event::Toggle => {
                if self.mode==1 { self.manual_open=true; self.raise(); }
                else if self.active && self.open.t>0.0 { self.close(); }
                else { self.open_panel(); self.manual_open=true; }
            }
            Event::Greet => {
                if self.attention_idle() && !grabbed() && self.attention.greet() {
                    self.ink_key=[f32::NAN;16];self.anim=true;
                }
            }
            Event::Files(paths) => {if paths.len()==1 {if self.mode==6 {let path=if paths[0].is_dir() {paths[0].clone()} else {paths[0].parent().unwrap_or(&paths[0]).to_path_buf()};self.start_disk(path);} else {self.start_file(paths[0].clone());}}},
            Event::Settings => self.open_settings(),
            Event::Overview => if self.mode==9 {self.exit_overview();} else {self.open_overview();},
            Event::Layout => {self.layout_dirty=true;self.screens=screen_rects();self.carry_monitor=null_mut();}
            Event::TrayRestart => {
                self.tray_ready = false;
                self.tray_check = Instant::now();
            }
        }
    }
}

// Modify first to refresh an existing entry; add if Explorer has forgotten it.
fn ensure_tray(mut notify: impl FnMut(u32) -> bool) -> bool {
    notify(NIM_MODIFY) || notify(NIM_ADD)
}

unsafe fn tray_icon() -> HICON {
    let instance = GetModuleHandleW(null());
    let resource = std::ptr::without_provenance::<u16>(1);
    let small = LoadImageW(instance,resource,IMAGE_ICON,
        GetSystemMetrics(SM_CXSMICON),GetSystemMetrics(SM_CYSMICON),LR_SHARED);
    if !small.is_null() { return small; }
    let original = LoadIconW(instance,resource);
    if !original.is_null() { original } else { LoadIconW(null_mut(),IDI_APPLICATION) }
}

unsafe fn tray(h: HWND, add: bool) -> bool {
    let mut nid: NOTIFYICONDATAW = zeroed();
    nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = h;
    nid.uID = 1;
    if add {
        nid.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_STATE;
        nid.dwStateMask = NIS_HIDDEN;
        nid.dwState = 0;
        nid.uCallbackMessage = TRAY_MSG;
        nid.hIcon = tray_icon();
        for (i, c) in concat!("Gota ", env!("CARGO_PKG_VERSION")).encode_utf16().enumerate() {
            nid.szTip[i] = c;
        }
        ensure_tray(|operation| Shell_NotifyIconW(operation,&nid) != 0)
    } else {
        Shell_NotifyIconW(NIM_DELETE, &nid) != 0
    }
}

unsafe extern "system" fn wndproc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if TASKBAR_CREATED.get().is_some_and(|&message| message != 0 && message == m) {
        enqueue(Event::TrayRestart);
        return 0;
    }
    let xy = || {
        let mut pt = POINT { x: (lp & 0xffff) as i16 as i32, y: ((lp >> 16) & 0xffff) as i16 as i32 };
        ClientToScreen(h, &mut pt);
        (pt.x as f32,pt.y as f32)
    };
    match m {
        WM_MOUSEMOVE => {let mut p=POINT {x:0,y:0};GetCursorPos(&mut p);enqueue(Event::Motion(p.x,p.y));0}
        WM_DROPFILES => {
            let drop=wp as HDROP;let count=DragQueryFileW(drop,u32::MAX,null_mut(),0);let mut paths=Vec::new();
            if count==1 {let len=DragQueryFileW(drop,0,null_mut(),0);if len>0 && len<32768 {
                let mut path=vec![0u16;len as usize+1];DragQueryFileW(drop,0,path.as_mut_ptr(),len+1);
                use std::os::windows::ffi::OsStringExt;paths.push(std::path::PathBuf::from(std::ffi::OsString::from_wide(&path[..len as usize])));
            }}DragFinish(drop);enqueue(Event::Files(paths));0
        }
        WM_LBUTTONDOWN => {
            let (x, y) = xy();
            enqueue(Event::Down(Instant::now(), x, y));
            SetCapture(h);
            0
        }
        WM_RBUTTONUP => { enqueue(Event::Overview); 0 }
        WM_LBUTTONUP => {
            let (x, y) = xy();
            enqueue(Event::Up(x, y));
            ReleaseCapture();
            0
        }
        WM_CAPTURECHANGED => {
            if lp as HWND != h { enqueue(Event::CaptureLost); }
            0
        }
        WM_MOUSEWHEEL => {
            enqueue(Event::Wheel(((wp >> 16) & 0xffff) as i16 as f32));
            0
        }
        WM_HOTKEY if wp == 1 => { enqueue(Event::Toggle); 0 }
        WM_HOTKEY if wp == 2 => { enqueue(Event::Greet); 0 }
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        WM_DISPLAYCHANGE | WM_DPICHANGED | WM_SETTINGCHANGE => {
            enqueue(Event::Layout);
            0
        }
        TRAY_MSG => {
            match lp as u32 {
                WM_LBUTTONUP => enqueue(Event::Open),
                WM_RBUTTONUP => {
                    let menu = CreatePopupMenu();
                    AppendMenuW(menu, MF_STRING, 1, w(Language::from_setting(Some(UI_LANGUAGE.load(Ordering::Relaxed) as f32)).tr("Ajustes")).as_ptr());
                    AppendMenuW(menu, MF_STRING, 3, w(Language::from_setting(Some(UI_LANGUAGE.load(Ordering::Relaxed) as f32)).tr("Desinstalar Gota…")).as_ptr());
                    AppendMenuW(menu, MF_SEPARATOR, 0, null());
                    AppendMenuW(menu, MF_STRING, 2, w(Language::from_setting(Some(UI_LANGUAGE.load(Ordering::Relaxed) as f32)).tr("Salir")).as_ptr());
                    let mut pt = POINT { x: 0, y: 0 };
                    GetCursorPos(&mut pt);
                    SetForegroundWindow(h);
                    let cmd = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.x, pt.y, 0, h, null());
                    DestroyMenu(menu);
                    match cmd {
                        1 => enqueue(Event::Settings),
                        2 => { PostMessageW(h, WM_CLOSE, 0, 0); }
                        3 => {
                            let lang=Language::from_setting(Some(UI_LANGUAGE.load(Ordering::Relaxed) as f32));
                            let ask=w(lang.tr("¿Quitar Gota de este equipo? Se borran el inicio con Windows, la copia instalada y los ajustes."));
                            if MessageBoxW(h,ask.as_ptr(),w("Gota").as_ptr(),MB_YESNO|MB_ICONQUESTION)==IDYES {
                                uninstall();
                                PostMessageW(h, WM_CLOSE, 0, 0);
                            }
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
            0
        }
        WM_DESTROY => {
            tray(h, false);
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(h, m, wp, lp),
    }
}

fn main() {
    // native faults (access violations…) skip the panic hook: log the code and the offset into the exe so a
    // friend's crash.log can be matched against the build's .pdb
    unsafe extern "system" fn native_crash(e:*const windows_sys::Win32::System::Diagnostics::Debug::EXCEPTION_POINTERS)->i32 {
        let r=&*(*e).ExceptionRecord;let base=windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(std::ptr::null()) as usize;
        let _=std::fs::create_dir_all(cfg());
        let _=std::fs::write(cfg().join("crash.log"),format!("Gota {} {:?}
exception {:08X} at exe+{:X}
",env!("CARGO_PKG_VERSION"),std::time::SystemTime::now(),r.ExceptionCode as u32,(r.ExceptionAddress as usize).wrapping_sub(base)));
        0
    }
    unsafe {windows_sys::Win32::System::Diagnostics::Debug::SetUnhandledExceptionFilter(Some(native_crash));}
    std::panic::set_hook(Box::new(|info| {
        let _=std::fs::create_dir_all(cfg());
        let _=std::fs::write(cfg().join("crash.log"),format!("Gota {} {:?}\n{info}\n",env!("CARGO_PKG_VERSION"),std::time::SystemTime::now()));
    }));
    if let Some(code)=files::worker() {std::process::exit(code);}
    unsafe {
        let language=Language::from_setting(load_nums("settings").get(4).copied());
        UI_LANGUAGE.store(language as u8,Ordering::Relaxed);
        // purging memory lists needs admin: relaunch elevated (the logon task starts it elevated already)
        if IsUserAnAdmin() == 0 {
            // an elevated Gota already holds the mutex: say so instead of asking for admin again
            let probe = CreateMutexW(null(), 0, w("Local\\GotaRAM").as_ptr());
            let busy = matches!(GetLastError(), ERROR_ALREADY_EXISTS | ERROR_ACCESS_DENIED);
            if !probe.is_null() { CloseHandle(probe); }
            if busy {
                MessageBoxW(null_mut(), w(language.tr("Gota ya está abierta: acerca el ratón al borde donde la dejaste, o usa su icono junto al reloj.")).as_ptr(),
                    w("Gota").as_ptr(), MB_OK|MB_ICONINFORMATION);
                return;
            }
            let mut p = [0u16; 1024];
            GetModuleFileNameW(null_mut(), p.as_mut_ptr(), 1024);
            if ShellExecuteW(null_mut(), w("runas").as_ptr(), p.as_ptr(), null(), null(), SW_SHOWNORMAL) as isize <= 32 {
                MessageBoxW(null_mut(), w(language.tr("Gota necesita permiso de administrador para vaciar la memoria de Windows. Vuelve a abrirla y acepta el aviso.")).as_ptr(),
                    w("Gota").as_ptr(), MB_OK|MB_ICONINFORMATION);
            }
            return;
        }
        let mutex = CreateMutexW(null(), 1, w("Local\\GotaRAM").as_ptr());
        if GetLastError() == ERROR_ALREADY_EXISTS {
            if !mutex.is_null() { CloseHandle(mutex); }
            MessageBoxW(null_mut(),
                w(language.tr("Gota ya está abierta. Cierra la versión anterior con el botón de apagado de la gota, o desde el Administrador de tareas > Gota > Finalizar tarea. Después vuelve a abrir esta versión.")).as_ptr(),
                w(concat!("Gota ",env!("CARGO_PKG_VERSION"))).as_ptr(),MB_OK|MB_ICONINFORMATION);
            return;
        }
        let _ = TASKBAR_CREATED.set(RegisterWindowMessageW(w("TaskbarCreated").as_ptr()));
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let hi = GetModuleHandleW(null());
        let cls = w("GotaRAM");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: hi,
            lpszClassName: cls.as_ptr(),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hIcon: LoadIconW(hi, std::ptr::without_provenance::<u16>(1)),
            ..zeroed()
        };
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
            cls.as_ptr(), cls.as_ptr(), WS_POPUP, 0, 0, 1, 1,
            null_mut(), null_mut(), hi, null(),
        );
        assert!(!hwnd.is_null(), "Cannot create Gota window");
        // Explorer runs at medium integrity; Gota is elevated. Allow just its
        // registered taskbar broadcast through UIPI so restart recovery works.
        if let Some(&message) = TASKBAR_CREATED.get() {
            if message != 0 { ChangeWindowMessageFilterEx(hwnd,message,MSGFLT_ALLOW,null_mut()); }
        }
        DragAcceptFiles(hwnd,1);
        for message in [WM_DROPFILES,WM_COPYDATA,0x0049] {ChangeWindowMessageFilterEx(hwnd,message,MSGFLT_ALLOW,null_mut());}
        RegisterHotKey(hwnd,1,MOD_CONTROL|MOD_ALT|MOD_NOREPEAT,VK_G as u32);
        RegisterHotKey(hwnd,2,MOD_CONTROL|MOD_ALT|MOD_SHIFT|MOD_NOREPEAT,VK_G as u32);
        let stack_hooks=[SetWinEventHook(EVENT_SYSTEM_FOREGROUND,EVENT_SYSTEM_FOREGROUND,null_mut(),Some(stack_event),0,0,WINEVENT_OUTOFCONTEXT|WINEVENT_SKIPOWNPROCESS),SetWinEventHook(EVENT_OBJECT_SHOW,EVENT_OBJECT_REORDER,null_mut(),Some(stack_event),0,0,WINEVENT_OUTOFCONTEXT|WINEVENT_SKIPOWNPROCESS)];
        let mut a = Box::new(App::new(hwnd));
        a.display.recover();
        a.rest();
        a.startup_job=Some(startup_job(None));
        a.stexts();
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);

        // animating: one frame per display refresh (DwmFlush waits for vsync); idle: wake every 40 ms
        let mut msg: MSG = zeroed();
        loop {
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                if msg.message == WM_QUIT {
                    a.save_position();
                    a.save_settings();
                    for hook in stack_hooks {if !hook.is_null() {UnhookWinEvent(hook);}}
                    UnregisterHotKey(hwnd,1);
                    UnregisterHotKey(hwnd,2);
                    drop(a);
                    if !mutex.is_null() { CloseHandle(mutex); }
                    return;
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            while let Some(event) = next_event() { a.event(event); }
            if a.anim {
                a.tick();
                if DwmFlush() != 0 {
                    Sleep(8);
                }
            } else {
                // poll fast only while the cursor is near the drop, so approaching it reacts within a frame
                MsgWaitForMultipleObjects(0, null(), 0, if a.near_idle { 8 } else { 40 }, QS_ALLINPUT);
                a.tick();
            }
        }
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disk_map_preserves_proportions_and_empty_categories() {
        assert_eq!(disk::map([0.0;8]),[[0.0;4];8]);let weights=[1.0,0.0,2.0,3.0,0.0,4.0,5.0,0.0];let tiles=disk::map(weights);
        for (i,r) in tiles.iter().enumerate() {assert!((r[2]*r[3]-288.0*64.0*weights[i]/15.0).abs()<0.01);assert!(r[0]>=0.0 && r[1]>=0.0 && r[0]+r[2]<=288.01 && r[1]+r[3]<=64.01);}
        let mut a=fixture(0,0.5,1.0,false);a.disk_mix[2].x=1.0;assert_eq!(a.disk_tiles()[2],[0.0,0.0,288.0,64.0]);
    }
    #[test]
    fn tool_labels_fit_long_names_and_both_languages_at_each_scale() {
        for scale in [1.0,1.5,2.0] {for language in [Language::English,Language::Spanish] {
            let long="Un nombre larguísimo 空 para comprobar los archivos y carpetas con nombres muy extensos.png";
            let fitted=text_fit(long,11.0*scale,600,false,228.0*scale);assert!(fitted.w as f32<=228.0*scale);
            let mut a=fixture(0,0.5,1.0,false);a.s=scale;a.language=language;a.disk_snapshot.sizes=[u64::MAX/16;8];a.disk_snapshot.files=u64::MAX;a.disk_snapshot.skipped=u64::MAX;
            a.disk_snapshot.top[0].push(disk::Item {path:std::path::PathBuf::from(long),bytes:1024,advice:disk::Advice::Uninstall});a.disk_texts();
            assert!(a.t_disk[23].h as f32<=30.0*scale);assert!(a.t_disk[24].w as f32<=288.0*scale);assert!(a.t_disk[28].w as f32<=130.0*scale);
            for i in 0..8 {assert!(a.t_disk[6+i].w as f32<=220.0*scale);assert!(a.t_disk[14+i].w as f32<=51.0*scale);}
        }}
    }
    #[test]
    fn deep_pointer_motion_reuses_the_same_opaque_ink_layer() {
        let mut a=fixture(0,0.5,1.0,false);a.mode=6;a.last_card=6;a.big.x=1.0;a.big.t=1.0;a.mpres.x=0.4;
        a.mouse=(158.0*a.s,0.0);assert_eq!(a.shape().mouse.2,0.0);a.render();let key=a.ink_key;
        a.mouse=(153.0*a.s,2.0*a.s);a.render();assert_eq!(a.ink_key,key);
        // cards never bulge toward the pointer: any motion over them keeps the cached ink layer
        a.mouse=(5.0*a.s,0.0);assert_eq!(a.shape().mouse.2,0.0);
    }
    #[test]
    fn aligned_text_fast_path_matches_direct_alpha_compositing() {
        let label=Txt {w:2,h:2,a:vec![0,64,128,255]};let mut actual=vec![0xff203040;36];let mut expected=actual.clone();let color=[0.8,0.6,0.4];
        Cv {px:&mut actual,w:6,h:6}.text_m(&label,2.0,3.0,color,0.7,|_,_|1.0);
        for y in 0..2 {for x in 0..2 {over(&mut expected[(y+3)*6+x+2],color,0.7*label.a[y*2+x] as f32/255.0);}}
        assert_eq!(actual,expected);
    }
    #[test]
    fn disk_panel_keeps_actions_inside_and_does_not_start_a_scan_until_requested() {
        for edge in [0,1,2] {for frac in [0.0,1.0] {
            let mut a=fixture(edge,frac,2.0,false);a.active=true;a.mode=6;a.last_card=6;a.big.x=1.0;a.big.t=1.0;
            a.s=a.panel_scale(a.dpi,2.5,a.mon);a.build();a.disk_texts();assert!(a.disk_job.is_none());
            for spring in &mut a.disk_mix {spring.x=1.0;}let (ox,oy)=a.card_origin();
            for (i,r) in a.disk_tiles().iter().enumerate() {let (x,y)=(ox+(14.0+r[0]+r[2]*0.5)*a.s,oy+(42.0+r[1]+r[3]*0.5)*a.s);assert_eq!(a.disk_at(x,y),Some(i));assert!(!a.background_at(x,y));}
            a.disk_drives=vec![std::path::PathBuf::from("C:/"),std::path::PathBuf::from("D:/")];a.disk_picker.t=1.0;
            a.disk_click(ox+(14.0+32.0+16.0)*a.s,oy+(42.0+64.0/6.0)*a.s);assert_eq!(a.disk_root,std::path::PathBuf::from("D:/"));assert!(a.disk_job.is_none());assert_eq!(a.disk_picker.t,0.0);
            a.wheel(120.0);assert_eq!(a.mode,0);assert!(a.disk_job.is_none());
        }}
    }
    #[test]
    fn pointer_motion_wakes_animation_without_queueing_redundant_mouse_samples() {
        while next_event().is_some() {}enqueue(Event::Motion(12,34));enqueue(Event::Motion(12,34));enqueue(Event::Wheel(120.0));enqueue(Event::Motion(12,34));
        assert!(matches!(next_event(),Some(Event::Motion(..))));assert!(matches!(next_event(),Some(Event::Wheel(_))));assert!(matches!(next_event(),Some(Event::Motion(..))));assert!(next_event().is_none());
        let mut a=fixture(0,0.5,1.0,false);a.anim=false;a.event(Event::Motion(12,34));assert!(a.anim);a.anim=false;a.event(Event::Motion(12,34));assert!(!a.anim);
    }
    #[test]
    fn tool_carousel_stays_compact_and_display_controls_match_their_hit_areas() {
        for step in -80..80 {
            let position=step as f32/8.0;let base=position.floor() as i32;
            let visible=(base-1..=base+2).filter(|p|(1.5-(*p as f32-position).abs()).clamp(0.0,1.0)>0.0).count();assert!(visible<=3);
        }
        for edge in [0,1,2] {
            let mut a=fixture(edge,0.5,1.0,false);a.active=true;a.mode=5;a.last_card=5;a.big.x=1.0;a.big.t=1.0;
            let (ox,oy)=a.card_origin();
            for i in 0..3 {assert_eq!(a.display_at(ox+(46.0+64.0*i as f32)*a.s,oy+132.0*a.s),Some(i));}
            assert!(a.background_at(ox+110.0*a.s,oy+110.0*a.s));
            a.wheel(120.0);assert_eq!(a.mode,0);assert_eq!(a.big.t,0.0);
        }
    }
    #[test]
    fn stacking_events_ignore_accessibility_children_and_do_not_wake_the_renderer() {
        while next_event().is_some() {}
        unsafe {
            stack_event(null_mut(),EVENT_OBJECT_SHOW,1usize as HWND,OBJID_CLIENT,0,0,0);
            assert!(next_event().is_none());
            for _ in 0..20 {stack_event(null_mut(),EVENT_OBJECT_REORDER,1usize as HWND,OBJID_WINDOW,0,0,0);}
        }
        assert!(matches!(next_event(),Some(Event::StackChanged)));assert!(next_event().is_none());
        let mut a=fixture(0,0.5,1.0,false);a.anim=false;a.ui_dirty=false;a.event(Event::StackChanged);
        assert!(!a.anim && !a.ui_dirty);
    }
    #[test]
    fn file_options_follow_the_carousel_and_receiving_finishes_before_expansion() {
        let mut a=fixture(0,0.5,1.0,false);a.active=true;a.mode=7;a.last_card=7;a.idx=6;a.car=Sp::new(6.0,260.0,16.0);a.file_plan=Some(files::Plan {input:"C:/input.txt".into(),output:"C:/output.zip".into(),extract:false,format:0,level:2,split:1});
        a.file_receive=0.36;a.big.t=0.0;for _ in 0..40 {a.step_file_receive(1.0/60.0);}assert_eq!(a.file_receive,0.0);assert_eq!(a.big.t,1.0);assert!(a.busy.is_none());
        a.wheel(-120.0);assert_eq!(a.cur(),7);assert_eq!(a.mode,0);assert!(a.file_plan.is_some());a.wheel(120.0);assert_eq!(a.cur(),6);assert_eq!(a.mode,7);assert_eq!(a.file_plan.as_ref().unwrap().level,2);assert_eq!(a.file_plan.as_ref().unwrap().split,1);
    }
    #[test]
    fn collapsed_file_options_keep_the_pending_input_until_cancel_or_run() {
        let mut a=fixture(0,0.5,1.0,false);a.active=true;a.mode=7;a.last_card=7;a.idx=6;a.file_plan=Some(files::Plan {input:"C:/input.txt".into(),output:"C:/output.zip".into(),extract:false,format:0,level:2,split:1});
        a.close();a.rest();assert!(a.file_plan.is_some());assert!(a.t_file.is_empty());a.open_panel();let (x,y)=a.to_xy(PW/2.0*a.s,-8.0*a.s);a.click(x,y);assert_eq!(a.mode,7);assert_eq!(a.file_plan.as_ref().unwrap().level,2);
    }
    #[test]
    fn a_drop_thrown_up_rises_falls_and_bounces_off_the_floor() {
        let mut a=fixture(0,0.5,1.0,false);a.active=false;a.fly=true;
        a.mon=RECT {left:0,top:0,right:1600,bottom:900};a.fmon=a.mon;a.screens=vec![a.mon];
        a.dx=800.0;a.dy=700.0;a.fv=(0.0,-1100.0);a.tail=(800.0,700.0,0.0,0.0);a.bounces=0;
        let (mut top,mut fell)=(a.dy,false);
        for _ in 0..400 {
            a.last=Instant::now()-std::time::Duration::from_secs_f32(1.0/120.0);a.tick();
            top=top.min(a.dy);fell|=a.fv.1>0.0;if a.bounces>0 {break;}
        }
        // it rises v²/2g and comes back down instead of flying to the top edge
        let rise=1100.0f32.powi(2)/(2.0*GRAVITY*a.s);
        // (the test's real frame times wobble around 1/120 s, so allow a margin around the ideal arc)
        assert!(fell && (700.0-top)>rise*0.85 && (700.0-top)<rise*1.2,"peak at {top}, expected rise {rise}");
        assert!(a.fly && a.bounces==1 && a.fv.1<0.0,"bounced off the floor");
    }
    #[test]
    fn file_forms_keep_options_and_background_dragging_without_starting_a_job() {
        for extract in [false,true] {for edge in [0,1,2] {
            let mut a=fixture(edge,0.5,1.0,false);a.mode=7;a.last_card=7;a.file_extract=extract;a.big.x=1.0;a.big.t=1.0;a.build();
            let (ox,oy)=a.card_origin();let point=|x:f32,y:f32|(ox+x*a.s,oy+y*a.s);
            let (x,y)=point(130.0,if extract {146.0}else {242.0});assert_eq!(a.file_at(x,y),Some(3));
            let (x,y)=point(130.0,52.0);assert_eq!(a.file_at(x,y),Some(4));
            let (x,y)=point(20.0,if extract {160.0}else {250.0});assert!(a.background_at(x,y));assert!(a.busy.is_none());
            // the three options are ink seals side by side; a point between two of them hits nothing
            if !extract {for i in 0..3 {let (x,y)=point(46.0+84.0*i as f32,110.0);assert_eq!(a.file_at(x,y),Some(i));}
                let (x,y)=point(130.0,160.0);assert_eq!(a.file_at(x,y),None);}
        }}
    }
    #[test]
    #[ignore]
    fn native_memory_review() {
        use windows_sys::Win32::System::ProcessStatus::*;
        fn memory()->(usize,usize) {unsafe {let mut p:PROCESS_MEMORY_COUNTERS_EX=zeroed();p.cb=size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
            assert_ne!(GetProcessMemoryInfo(GetCurrentProcess(),&mut p as *mut _ as *mut PROCESS_MEMORY_COUNTERS,p.cb),0);(p.WorkingSetSize,p.PrivateUsage)}}
        let start=memory();let mut a=fixture(0,0.5,1.0,false);a.render();let hud=memory();
        a.mode=6;a.last_card=6;a.big.x=1.0;a.big.t=1.0;a.build();a.disk_snapshot.sizes=[1;8];a.disk_texts();a.render();let disk=memory();
        a.mode=0;a.last_card=3;a.big.x=0.0;a.big.t=0.0;a.t_disk.clear();a.disk_labels.clear();a.disk_snapshot=disk::Snapshot::default();a.build();a.render();let back=memory();
        eprintln!("Native render memory (test harness) WS/private MiB: start {:.1}/{:.1}, HUD {:.1}/{:.1}, disk {:.1}/{:.1}, back {:.1}/{:.1}",start.0 as f64/1048576.0,start.1 as f64/1048576.0,hud.0 as f64/1048576.0,hud.1 as f64/1048576.0,disk.0 as f64/1048576.0,disk.1 as f64/1048576.0,back.0 as f64/1048576.0,back.1 as f64/1048576.0);
        assert!(disk.1.saturating_sub(hud.1)<32*1024*1024);
    }
    #[test]
    #[ignore]
    fn file_receive_review() {
        let out=std::path::PathBuf::from(std::env::var("GOTA_REVIEW_DIR").unwrap());std::fs::create_dir_all(&out).unwrap();
        let mut a=fixture(0,0.5,1.0,false);a.active=true;a.mode=7;a.last_card=7;a.idx=6;a.car=Sp::new(6.0,260.0,16.0);a.press[6].x=0.82;a.file_plan=Some(files::Plan {input:"C:/Ink.png".into(),output:"C:/Ink.zip".into(),extract:false,format:0,level:1,split:0});a.build();a.wx=a.mon.left;a.wy=backing_start(a.mon.top,a.mon.bottom,0.5,a.bh);
        for (i,age) in [0.30,0.21,0.12,0.0].into_iter().enumerate() {a.file_receive=age;a.render();let mut bytes=Vec::new();bytes.extend_from_slice(&a.bw.to_le_bytes());bytes.extend_from_slice(&a.bh.to_le_bytes());bytes.extend_from_slice(unsafe {std::slice::from_raw_parts(a.bits as *const u8,(a.bw*a.bh*4) as usize)});std::fs::write(out.join(format!("receive-{i}.bgra")),bytes).unwrap();}
    }
    #[test]
    #[ignore]
    fn tools_review() {
        let out=std::env::var("GOTA_REVIEW_DIR").unwrap();std::fs::create_dir_all(&out).unwrap();
        for dpi in [1.0,2.0] {for edge in [0,2] {for page in [6,7,8,9,10,11,12,13,14] {
            let mut a=fixture(edge,0.5,dpi,false);a.idx=page.min(8);a.car.x=a.idx as f32;a.car.t=a.car.x;
            if page==9 {a.mode=5;a.last_card=5;a.big.x=1.0;a.big.t=1.0;a.s=a.panel_scale(dpi,1.5,a.mon);a.build();
                if edge==0 {a.wx=a.mon.left;a.wy=backing_start(a.mon.top,a.mon.bottom,0.5,a.bh);}else {a.wx=backing_start(a.mon.left,a.mon.right,0.5,a.bw);a.wy=a.mon.top;}
                a.display.supported=[true;3];a.display_texts();}
            if page==10 || page>=13 {
                a.mode=6;a.last_card=6;a.big.x=1.0;a.big.t=1.0;a.s=a.panel_scale(dpi,1.5,a.mon);a.build();
                if edge==0 {a.wx=a.mon.left;a.wy=backing_start(a.mon.top,a.mon.bottom,0.5,a.bh);}else {a.wx=backing_start(a.mon.left,a.mon.right,0.5,a.bw);a.wy=a.mon.top;}
                a.disk_reveal.x=1.0;a.disk_reveal.t=1.0;a.disk_snapshot.sizes=[51,24,58,9,36,46,34,12].map(|n|n*1024*1024*1024);a.disk_snapshot.capacity=512*1024*1024*1024;a.disk_snapshot.free=160*1024*1024*1024;a.disk_snapshot.files=45000;a.disk_snapshot.done=true;a.disk_selected=5;a.disk_focus.x=5.0;a.disk_focus.t=5.0;
                a.disk_snapshot.top[5]=(0..3).map(|i|disk::Item {path:std::path::PathBuf::from(["Browser cache","Old crash dump","Shader cache"][i]),bytes:(3-i as u64)*1024*1024*1024,advice:disk::Advice::Cache}).collect();
                let total=a.disk_snapshot.total() as f32;for i in 0..8 {a.disk_mix[i].x=a.disk_snapshot.sizes[i] as f32/total;a.disk_mix[i].t=a.disk_mix[i].x;}
                if page==13 {a.disk_detail.x=1.0;a.disk_detail.t=1.0;}
                if page==14 {a.disk_picker.x=1.0;a.disk_picker.t=1.0;a.disk_drives=["C:/","D:/","E:/"].map(std::path::PathBuf::from).to_vec();}
                a.disk_texts();
            }
            if page==11 || page==12 {
                a.mode=7;a.last_card=7;a.file_extract=page==12;a.big.x=1.0;a.big.t=1.0;a.s=a.panel_scale(dpi,1.5,a.mon);a.build();
                if edge==0 {a.wx=a.mon.left;a.wy=backing_start(a.mon.top,a.mon.bottom,0.5,a.bh);}else {a.wx=backing_start(a.mon.left,a.mon.right,0.5,a.bw);a.wy=a.mon.top;}
                a.file_plan=Some(files::Plan {input:std::path::PathBuf::from(if page==12 {"C:/Example/Ink.zip"}else {"C:/Example/Ink sketch.png"}),output:std::path::PathBuf::from(if page==12 {"C:/Example/Ink"}else {"C:/Example/Ink sketch.zip"}),extract:page==12,format:0,level:1,split:0});a.file_texts();
            }
            let mut times=Vec::new();for frame in 0..100 {
                a.time=frame as f32/144.0;if page<9 {a.car.x=a.idx as f32+0.4*(frame as f32*0.08).sin();a.car.v=4.6*(frame as f32*0.08).cos();}
                else {a.mouse=(110.0*a.s+15.0*(frame as f32*0.08).sin(),0.0);a.mpres.x=0.4;}
                let start=Instant::now();a.render();times.push(start.elapsed().as_secs_f64()*1000.0);
            }
            times.sort_by(f64::total_cmp);eprintln!("Tools dpi={dpi} edge={edge} page={page}: median {:.2} ms p95 {:.2} ms",times[50],times[95]);
            let mut data=Vec::new();data.extend_from_slice(&a.bw.to_le_bytes());data.extend_from_slice(&a.bh.to_le_bytes());data.extend_from_slice(unsafe {std::slice::from_raw_parts(a.bits as *const u8,(a.bw*a.bh*4) as usize)});
            std::fs::write(std::path::Path::new(&out).join(format!("tool-{dpi}-{edge}-{page}.bgra")),data).unwrap();
        }}}
    }

    #[test]
    fn order_file_is_validated_and_drives_the_carousel() {
        assert_eq!(parse_order(&[]),std::array::from_fn::<usize,NB,_>(|i|i));
        let o=parse_order(&[3.0,3.0,99.0,-1.0,0.0]);
        assert_eq!((o[0],o[1]),(3,0));
        let mut sorted=o.to_vec();sorted.sort();assert_eq!(sorted,(0..NB).collect::<Vec<_>>());
        let mut a=fixture(0,0.5,1.0,false);a.order=o;a.idx=0;assert_eq!(a.cur(),3);a.idx=1;assert_eq!(a.cur(),0);
        assert_eq!(a.position_of(3),0);
    }

    #[test]
    fn dragging_a_row_in_the_big_menu_reorders_and_save_keeps_it() {
        let mut a=fixture(0,0.5,1.0,false);a.active=true;a.open=Sp::new(1.0,240.0,17.0);a.open.t=1.0;
        a.open_overview();assert_eq!(a.mode,9);assert_eq!(a.ov_scroll.x,0.0);
        let (ox,oy)=a.card_origin();let x=ox+100.0*a.s;
        let y0=oy+(OV_HEAD+0.5*OV_ROW)*a.s;
        assert_eq!(a.ov_row_at(x,y0),Some(0));assert!(!a.background_at(x,y0));
        a.event(Event::Down(Instant::now(),x+a.wx as f32,y0+a.wy as f32));
        assert!(a.ov_drag.is_some());
        let y1=y0+2.0*OV_ROW*a.s;
        for k in 1..=30 {a.step_overview(y0+(y1-y0)*k as f32/30.0,1.0/60.0);}
        assert_eq!(&a.ov_order[..3],&[1,2,0]);
        assert_eq!(a.order[0],0,"nothing is kept before Save");
        a.event(Event::Up(x+a.wx as f32,y1+a.wy as f32));assert!(a.ov_drag.is_none());assert_eq!(a.mode,9);
        let (sx,sy)=a.ov_save_center();a.overview_click(sx,sy);
        assert_eq!(&a.order[..3],&[1,2,0]);assert_eq!(a.mode,0);
        // a plain click on a row runs that button: Settings
        a.open_overview();let p=a.ov_order.iter().position(|&i|i==3).unwrap() as f32;
        let y=oy+(OV_HEAD+(p+0.5-a.ov_scroll.x)*OV_ROW)*a.s;
        a.event(Event::Down(Instant::now(),x+a.wx as f32,y+a.wy as f32));a.event(Event::Up(x+a.wx as f32,y+a.wy as f32));
        assert_eq!(a.mode,3);assert_eq!(a.cur(),3);
    }

    #[test]
    fn thrown_landing_ripples_the_edge_and_throws_two_drops() {
        let mut a=fixture(0,0.5,1.0,false);a.active=false;a.open.x=0.0;a.spread.x=0.0;
        a.soft=false;a.land_t=0.08;a.land_f=1.0;a.land_velocity=(2300.0,-1800.0);
        a.land_t=0.1;let shape=a.shape();assert!(shape.rip.0>0.0);
        a.attention.greet();assert_eq!(a.shape().rip.0,0.0,"the greeting never ripples the edge");
        assert_eq!(shape.drops.len(),2);assert!(shape.drops.iter().all(|d|d.2>0.3));
    }

    #[test]
    fn closing_settings_leaves_no_language_pixels_behind() {
        for edge in [0,2] {
            let mut a=fixture(edge,0.5,1.0,true);a.last_card=3;a.render();
            a.open.t=0.0;a.spread.t=0.0;a.big.t=0.0;
            for _ in 0..45 {a.open.step(1.0/60.0);a.spread.step(1.0/60.0);a.big.step(1.0/60.0);a.render();}
            a.open=Sp::new(0.0,240.0,17.0);a.spread=Sp::new(0.0,170.0,15.0);a.big=Sp::new(0.0,190.0,16.0);a.active=false;a.mode=0;a.peek.x=1.0;a.render();
            let mut clean=fixture(edge,0.5,1.0,false);clean.open.x=0.0;clean.spread.x=0.0;clean.big.x=0.0;clean.active=false;clean.peek.x=1.0;clean.render();
            assert_eq!((a.bw,a.bh),(clean.bw,clean.bh));
            let old=unsafe {std::slice::from_raw_parts(a.bits,(a.bw*a.bh) as usize)};
            let fresh=unsafe {std::slice::from_raw_parts(clean.bits,(clean.bw*clean.bh) as usize)};
            assert!(old.iter().zip(fresh).all(|(a,b)|a==b),"settings pixels survived the close on edge {edge}");
        }
    }
    #[test]
    fn pending_colour_finishes_while_the_drop_is_closed() {
        let mut a=fixture(0,0.5,1.0,false);a.active=false;a.open.x=0.0;a.spread.x=0.0;a.peek.x=1.0;a.hold=true;
        let (x,y)=a.to_xy(30.0*a.s,0.0);a.theme=7;a.theme_base=0;a.fills=vec![(7,0.0,x,y)];
        for _ in 0..90 {a.last=Instant::now()-std::time::Duration::from_secs_f32(1.0/60.0);a.tick();}
        assert!(a.fills.is_empty());assert_eq!(a.theme_base,a.theme);
        a.attention.greet();for _ in 0..120 {a.attention.step(1.0/120.0);}a.render();
        let (x,y)=a.to_xy(5.0*a.s,0.0);let pixel=unsafe {*a.bits.add(y as usize*a.bw as usize+x as usize)};
        assert!(pixel>>24>240 && ((pixel>>16)&255)>220);
    }

    #[test]
    fn moving_drop_matches_the_original_soft_silhouette() {
        for scale in [1.0,2.0] {for tail in [(0.0,0.0),(-34.0,0.0),(18.0,-25.0)] {
            for x in (-60..60).step_by(3) {for y in (-60..60).step_by(3) {
                let (x,y)=(x as f32*scale,y as f32*scale);
                let head=(len(x/(31.0*scale),y/(24.0*scale))-1.0)*24.0*scale;
                let original=smin(head,len(x-tail.0*scale,y-tail.1*scale)-15.6*scale,19.5*scale);
                assert!((drop_distance(x,y,(31.0*scale,24.0*scale),(1.0,0.0),(tail.0*scale,tail.1*scale),15.6*scale)-original).abs()<0.0001);
            }}
        }}
    }
    #[test]
    fn mascot_and_eyes_are_mirrored_on_the_right_edge() {
        let mut left=fixture(0,0.5,1.0,false);let mut right=fixture(1,0.5,1.0,false);
        for a in [&mut left,&mut right] {
            a.active=false;a.open.x=0.0;a.spread.x=0.0;a.attention.greet();
            for _ in 0..120 {a.attention.step(1.0/120.0);}a.render();
        }
        assert_eq!((left.bw,left.bh),(right.bw,right.bh));
        let l=unsafe {std::slice::from_raw_parts(left.bits,(left.bw*left.bh) as usize)};
        let r=unsafe {std::slice::from_raw_parts(right.bits,(right.bw*right.bh) as usize)};
        for y in 0..left.bh {for x in 0..left.bw {
            let (a,b)=(l[(y*left.bw+x) as usize],r[(y*right.bw+right.bw-1-x) as usize]);
            for channel in [0,8,16,24] {assert!((((a>>channel)&255) as i32-((b>>channel)&255) as i32).abs()<=1,"mirror mismatch at {x},{y}");}
        }}
    }
    #[test]
    fn loose_ink_is_sparse_and_fades_without_shrinking_into_dust() {
        // moving ink never sheds beads, however fast it is thrown
        let mut a=fixture(0,0.5,1.0,false);a.drag=true;a.detach= -1.0;a.dx=500.0;a.dy=300.0;a.tail=(470.0,300.0,0.0,0.0);
        for speed in [1200.0,1800.0,4000.0] {a.cvel=(speed*a.s,0.0);for _ in 0..60 {a.step_tail(1.0/120.0);}}
        assert!(a.float_beads.iter().all(|b|b.4<0.0));
        assert_eq!(bead_opacity(0.1),1.0);assert_eq!(bead_opacity(0.55),0.0);
        assert!(bead_opacity(0.4)>bead_opacity(0.5));
    }
    #[test]
    fn greeting_waits_until_the_drop_is_idle() {
        let mut a=fixture(0,0.5,1.0,false);a.active=false;assert!(a.attention_idle());
        a.active=true;a.event(Event::Greet);assert!(!a.attention.running());a.active=false;
        a.fly=true;assert!(!a.attention_idle());a.fly=false;
        a.drag=true;assert!(!a.attention_idle());a.drag=false;
        a.land_t=0.1;assert!(!a.attention_idle());a.land_t= -1.0;
        a.busy=Some(Arc::new(AtomicU8::new(0)));a.event(Event::Greet);assert!(!a.attention.running());a.busy=None;
        assert!(a.attention_idle());
    }

    #[test]
    fn colour_spreads_from_the_clicked_drop_and_new_clicks_remain_local() {
        let mut previous=0.0;
        for frame in 0..120 {
            let p=fill_progress(frame as f32/120.0);
            assert!(p>=previous); previous=p;
        }
        assert_eq!(fill_progress(0.0),0.0);
        assert!(fill_progress(0.3)>0.35 && fill_progress(0.3)<0.7);
        assert!(fill_progress(0.5)<1.0);
        assert_eq!(fill_progress(WATER_T),1.0);
        let fresh=Water::new(0,&[(2,0.0,50.0,60.0)],1.0,300,200);
        assert_eq!(fresh.at(50.0,60.0).ink,THEMES[2].1.ink);
        assert_eq!(fresh.at(299.0,199.0).ink,THEMES[0].1.ink);
        let growing=Water::new(0,&[(2,0.2,50.0,60.0)],1.0,300,200);
        assert_eq!(growing.at(130.0,60.0).ink,THEMES[2].1.ink);
        assert_eq!(growing.at(299.0,199.0).ink,THEMES[0].1.ink);
        let layered=Water::new(0,&[(2,0.4,50.0,60.0),(3,0.0,220.0,150.0)],1.0,300,200);
        assert_eq!(layered.at(50.0,60.0).ink,THEMES[2].1.ink);
        assert_eq!(layered.at(220.0,150.0).ink,THEMES[3].1.ink);
        let complete=Water::new(0,&[(2,WATER_T,50.0,60.0)],1.0,300,200);
        for (x,y) in [(0.0,0.0),(299.0,0.0),(0.0,199.0),(299.0,199.0)] {
            assert_eq!(complete.at(x,y).ink,THEMES[2].1.ink);
        }
    }

    #[test]
    fn every_settings_background_can_be_picked_up_without_stealing_controls() {
        let mut a=fixture(0,0.5,1.0,true);
        a.start_drag(POINT {x:0,y:0});
        assert!(!a.drag);
        a.active=true;
        let (ox,oy)=a.card_origin();
        let background=(ox+SW*a.s/2.0,oy+SH*a.s/2.0);
        assert!(a.background_at(background.0,background.1));
        for i in 0..NSET {
            let (x,y)=a.tile_c(i);
            assert!(!a.background_at(x,y));
            assert!(!a.background_at(x,y+42.0*a.s));
            assert_eq!(a.row_at(x,y+42.0*a.s),Some(i));
        }
        a.open_picker(); a.picker.x=1.0;
        let (x,y)=a.choice_draw_center(a.theme);
        assert!(a.background_at(x,y));
        let i=(a.theme+1)%THEMES.len();
        let point=a.choice_draw_center(i);
        assert!(!a.background_at(point.0,point.1));
        assert!(!a.background_at(ox+25.0*a.s,oy+15.0*a.s));
        let origin=(a.wx as f32+x,a.wy as f32+y);
        a.event(Event::Down(Instant::now(),origin.0,origin.1));
        assert!(a.drag_candidate);
        a.start_drag(POINT {x:(origin.0+20.0) as i32,y:(origin.1+10.0) as i32});
        assert_eq!((a.dx,a.dy),origin);
        assert!(a.drag && a.down.is_none() && a.big.x==1.0 && a.big.t==0.0 && a.picker.t==0.0);
        let mut last=1.0;
        for step in 0..=30 {
            a.detach=step as f32/100.0;
            let neck=a.detach_ball().3;
            assert!(neck<=last && neck>=0.0); last=neck;
        }
        assert_eq!(last,0.0);
    }

    #[test]
    fn dragging_does_not_discard_a_running_cleanup() {
        let mut a=fixture(0,0.5,1.0,false);
        a.busy=Some(Arc::new(AtomicU8::new(0)));
        a.active=false;
        a.open_panel();
        assert_eq!(a.mode,1);
        assert_eq!(a.ov.x,1.0);
        assert!(a.busy.is_some());
    }

    #[test]
    fn startup_status_checks_disabled_tasks_and_both_xml_encodings() {
        let enabled="<Task><Settings><Enabled>true</Enabled></Settings></Task>";
        let disabled="<Task><Settings><Enabled>false</Enabled></Settings></Task>";
        assert!(task_enabled(enabled.as_bytes()));
        assert!(!task_enabled(disabled.as_bytes()));
        assert!(!task_enabled(b"ERROR: Access denied"));
        let utf16:Vec<u8>=enabled.encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert!(task_enabled(&utf16));
        let mut a=fixture(0,0.5,1.0,false);
        let (tx,rx)=std::sync::mpsc::channel(); tx.send(Err(())).unwrap();
        a.startup_job=Some(rx); a.tick();
        assert!(a.startup_error && a.startup_job.is_none() && a.autostart.is_none());
    }

    #[test]
    fn selected_drop_merges_away_and_is_not_a_marked_button() {
        let mut a=fixture(0,0.5,1.0,true);
        a.open_picker();
        let old=a.theme; let next=(old+1)%THEMES.len();
        let point=a.choice_draw_center(old);
        assert_eq!(a.choice_presence[old].x,0.0);
        assert_eq!(a.choice_at(point.0,point.1),None);
        assert!(a.select_choice(next));
        for _ in 0..240 {a.step_choice_motion(1.0/120.0,None);}
        assert_eq!((a.choice_presence[next].x,a.choice_presence[old].x),(0.0,1.0));
    }

    #[test]
    fn pointer_motion_has_inertia_returns_home_and_keeps_hit_targets_aligned() {
        let mut a=fixture(0,0.5,1.0,true); a.open_picker();
        let i=(a.theme+1)%THEMES.len();
        let (x,y)=a.choice_center(i);
        for _ in 0..20 {a.step_choice_motion(1.0/120.0,Some((x+20.0*a.s,y+10.0*a.s)));}
        assert!(a.choice_x[i].x>0.5 && a.choice_y[i].x>0.2 && a.choice_force[i].x>0.1);
        let point=a.choice_draw_center(i);
        assert_eq!(a.choice_at(point.0,point.1),Some(i));
        let before=a.choice_x[i].x;
        a.step_choice_motion(1.0/120.0,None);
        assert!((a.choice_x[i].x-before).abs()<0.4);
        for _ in 0..600 {a.step_choice_motion(1.0/120.0,None);}
        assert_eq!((a.choice_x[i].x,a.choice_y[i].x,a.choice_force[i].x),(0.0,0.0,0.0));
    }

    #[test]
    fn fractional_text_motion_does_not_snap_to_whole_pixels() {
        let t=Txt {w:1,h:1,a:vec![255]};
        let mut a=vec![0;16]; let mut b=vec![0;16];
        Cv {px:&mut a,w:4,h:4}.text(&t,1.1,1.25,[1.0;3],1.0);
        Cv {px:&mut b,w:4,h:4}.text(&t,1.2,1.25,[1.0;3],1.0);
        assert_ne!(a,b);
        let sum:u32=a.iter().map(|p|p>>24).sum();
        assert!((252..=255).contains(&sum));
    }

    #[test]
    fn edge_waves_travel_as_a_continuous_damped_surface() {
        let at_start=edge_wave(0.0,0.0,12.0,1.0);assert_eq!(at_start,12.0);
        assert!(edge_wave(0.0,0.3,12.0,1.0)<0.0);
        assert!(edge_wave(43.5,0.3,12.0,1.0)>10.0);
        for a in -300..300 {
            let a=a as f32;
            assert!((edge_wave(a,0.3,12.0,1.0)-edge_wave(-a,0.3,12.0,1.0)).abs()<0.001);
            assert!((edge_wave(a*2.0,0.3,24.0,2.0)-2.0*edge_wave(a,0.3,12.0,1.0)).abs()<0.001);
            assert!((edge_wave(a+0.01,0.3,12.0,1.0)-edge_wave(a,0.3,12.0,1.0)).abs()<0.02);
        }
        assert_eq!(edge_wave(260.0,1.0,12.0,1.0),0.0);
        assert!(edge_wave(259.9,1.0,12.0,1.0).abs()<0.001);
        for a in -260..260 {assert!(edge_wave(a as f32,4.0,12.0*(-10.4f32).exp(),1.0).abs()<0.001);}
    }

    #[test]
    fn fast_flat_ink_is_pixel_identical_to_the_full_liquid_distance() {
        let a=fixture(0,0.5,1.0,true);
        for theme in 0..THEMES.len() {
            let mut shape=a.shape(); shape.wob=4.0; shape.t=0.17;
            shape.mouse=(90.0,12.0,4.0); shape.rip=(3.0,0.15);
            let frame=RasterFrame {shape,edge:0,w:a.bw as f32,h:a.bh as f32,origin:a.along_origin(),
                clip:None,water:Arc::new(Water::new(theme,&[],a.s,a.bw as usize,a.bh as usize))};
            for y in (0..a.bh).step_by(5) {for x in (0..a.bw).step_by(5) {
                assert_eq!(frame.shade_impl(x,y,true),frame.shade_impl(x,y,false));
            }}
        }
    }

    #[test]
    fn size_button_cycles_six_presets_without_a_picker() {
        let mut a=fixture(0,0.5,1.0,true);
        let start=a.size;
        for _ in 0..6 {
            a.cycle_size();
            assert_eq!(a.picker.t,0.0);
            assert_eq!(a.zs.t,SIZES[a.size].1);
        }
        assert_eq!(a.size,start);
    }

    #[test]
    fn visual_pickers_select_directly_and_back_keeps_selection() {
        let mut a=fixture(0,0.5,1.0,true);
        a.active=true;
        let initial=a.theme;
        a.open_picker();
        assert_eq!(a.theme,initial);
        for _ in 0..300 {
            for p in &mut a.choice_press {p.step(1.0/120.0);}
            for p in &mut a.choice_glyph {p.step(1.0/120.0);}
        }
        assert!(a.choice_press.iter().all(|p| p.x==1.0));
        assert!(a.choice_glyph.iter().all(|p| p.x==1.0));
        for i in 0..THEMES.len() {
            let (x,y)=a.choice_center(i);
            if i==a.theme || a.choice_presence[i].x<=0.35 {assert_eq!(a.choice_at(x,y),None);}
            else {assert_eq!(a.choice_at(x,y),Some(i));}
            assert!(a.select_choice(i));
            assert_eq!(a.theme,i);
        }
        let selected=a.theme;
        let (x,y)=a.card_origin();
        a.picker_click(x+25.0*a.s,y+15.0*a.s);
        assert_eq!((a.picker.t,a.theme),(0.0,selected));
        assert!(!a.select_choice(THEMES.len()));
        a.open_picker();
        a.wheel(120.0);
        assert_eq!(a.picker.t,0.0);
    }

    #[test]
    fn manually_opened_tools_collapse_after_the_pointer_leaves() {
        let mut a=fixture(0,0.5,1.0,false);a.active=true;a.mode=6;a.manual_open=true;
        a.step_away(true,0.1);assert!(!a.manual_open);a.step_away(false,0.61);assert_eq!(a.open.t,0.0);
        a.open.t=1.0;a.manual_open=true;a.away=0.0;a.step_away(false,0.7);assert_eq!(a.open.t,1.0);a.step_away(false,2.4);assert_eq!(a.open.t,0.0);
        a.open.t=1.0;a.manual_open=false;a.event(Event::Toggle);assert_eq!(a.open.t,0.0);
    }
    #[test]
    fn disk_scan_survives_navigation_and_collapse_and_updates_without_text_masks() {
        let root=std::env::current_dir().unwrap().join("target").join(format!("background-disk-test-{}",std::process::id()));std::fs::create_dir_all(&root).unwrap();
        for i in 0..64 {std::fs::write(root.join(format!("ink-{i}.txt")),[0u8;10]).unwrap();}
        let mut a=fixture(0,0.5,1.0,false);a.active=true;a.mode=6;a.last_card=6;a.start_disk(root.clone());
        a.wheel(120.0);assert!(a.disk_job.is_some());a.close();assert!(a.disk_job.is_some());a.rest();assert!(a.disk_job.is_some());assert!(a.t_disk.is_empty());a.anim=false;
        for _ in 0..200 {a.poll_disk();if a.disk_job.is_none() {break;}std::thread::sleep(std::time::Duration::from_millis(5));}
        assert!(a.disk_job.is_none());assert!(a.disk_snapshot.done);assert_eq!(a.disk_snapshot.files,64);assert_eq!(a.disk_snapshot.total(),640);assert!(a.t_disk.is_empty());assert!(!a.anim);
        a.open_disk();assert_eq!(a.disk_snapshot.total(),640);assert!(!a.t_disk.is_empty());drop(a);std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn fullscreen_shortcut_does_not_restart_or_hide_in_flight_cleanup() {
        let mut a=fixture(0,0.5,1.0,false);
        a.active=true; a.mode=1;
        a.busy=Some(Arc::new(AtomicU8::new(0)));
        a.event(Event::Toggle); a.event(Event::Open); a.event(Event::Settings);
        assert_eq!(a.mode,1);
        assert!(a.manual_open && a.busy.is_some());
    }

    #[test]
    fn resting_ink_adapts_inward_without_changing_the_saved_impact() {
        for edge in 0..3 {
            for fraction in [0.0,0.002,0.02,0.98,1.0] {
                let mut a=fixture(edge,fraction,1.0,false);
                a.open.x=0.0; a.peek.x=1.0;
                let shape=a.shape();
                // at the very top of a side edge the drop nests in the corner instead, centred on the diagonal
                if a.corner_sx().is_some() {assert!(shape.corner.is_some() && shape.pa.abs()<1e-6);continue;}
                let (lo,hi,start) = if a.horiz() {(a.mon.top,a.mon.bottom,a.wy)} else {(a.mon.left,a.mon.right,a.wx)};
                let actual = start as f32+a.along_origin()+shape.pa;
                let half=shape.ha+shape.kf+2.0*a.s;
                let expected=(lo as f32+fraction*(hi-lo) as f32).clamp(lo as f32+half,hi as f32-half);
                assert!((actual-expected).abs()<0.001);
            }
        }
    }

    #[test]
    fn position_round_trip_keeps_monitor_fraction_and_migrates_bottom_only() {
        let monitor = RECT {left:-1920,top:-1080,right:0,bottom:0};
        for edge in 0..3 { for fraction in [0.0,0.01953125,0.453125,0.999,1.0] {
            let text = position_text(edge,fraction,monitor,"DISPLAY-ARRIBA");
            let (saved_edge,saved_fraction,anchor,name) = parse_position(&text);
            assert_eq!((saved_edge,saved_fraction,name),(edge,fraction,String::from("DISPLAY-ARRIBA")));
            assert_eq!((anchor.x,anchor.y),(-960,-540));
        }}
        let (edge,frac,_,_) = parse_position("3 0.8 -960 -540");
        assert_eq!((edge,frac),(1,1.0));
        let (edge,frac,_,_) = parse_position("0 NaN -960 -540");
        assert_eq!((edge,frac),(0,0.5));
    }

    #[test]
    fn atomic_position_file_preserves_monitor_and_precise_fraction() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target").join(format!("gota-state-test-{}",std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("pos");
        atomic_save(&path,"1 0.036458332 -960 -540\n\\\\.\\DISPLAY2").unwrap();
        let original = std::fs::read_to_string(&path).unwrap();
        atomic_save(&path,&original).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(),original);
        assert!(!path.with_extension(format!("{}.tmp",std::process::id())).exists());
        std::fs::remove_file(path).unwrap(); std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn bottom_is_not_a_docking_target_and_large_sizes_fit_work_area() {
        let r = RECT { left:0,top:0,right:1920,bottom:1040 };
        assert!(release_target(r,POINT {x:960,y:1039},1.0).is_none());
        let (edge,pt) = release_target(r,POINT {x:20,y:1039},1.0).unwrap();
        assert_eq!((edge,pt.x,pt.y),(0,0,1039));
        for &(_,zoom) in &SIZES {
            let scale = visible_scale(2.0,zoom,r);
            assert!(SW*scale <= (r.right-r.left-24) as f32+0.001);
            assert!(SH*scale <= (r.bottom-r.top-24) as f32+0.001);
        }
        assert_eq!((THEMES.len(),SIZES.len()),(16,6));
    }

    #[test]
    fn floating_drop_crosses_shared_seams_without_a_wall_rectangle() {
        let mut a = fixture(0,0.5,1.0,false);
        unsafe {
            a.hwnd = CreateWindowExW(WS_EX_LAYERED|WS_EX_TOOLWINDOW|WS_EX_NOACTIVATE,
                w("STATIC").as_ptr(),w("Gota moving clip test").as_ptr(),WS_POPUP,
                0,0,1,1,null_mut(),null_mut(),GetModuleHandleW(null()),null());
            assert!(!a.hwnd.is_null());
            a.screens=vec![RECT {left:0,top:-1080,right:1920,bottom:0},RECT {left:0,top:0,right:1920,bottom:1080}];
            for (top,bottom,y) in [(-1080,0,-1.0),(0,1080,1.0)] {
                a.fmon = RECT {left:0,top,right:1920,bottom};
                a.dx=960.0; a.dy=y; a.tail=(a.dx,a.dy,0.0,0.0);
                a.fly=true; a.sq.x=1.0;
                a.render_ball(300.0,(0.0,300.0));
                let mut actual:RECT=zeroed(); GetWindowRect(a.hwnd,&mut actual);
                assert!(actual.top<0 && actual.bottom>0);
                let pixels=std::slice::from_raw_parts(a.bits,(a.bw*a.bh) as usize);
                assert_eq!((pixels[0],pixels[(a.bw-1) as usize],pixels[((a.bh-1)*a.bw) as usize],pixels[pixels.len()-1]),(0,0,0,0));
                a.fly=false; a.gone=true; a.burst_t=0.1;
                a.render_burst(); GetWindowRect(a.hwnd,&mut actual);
                assert!(actual.top<0 && actual.bottom>0);
                let pixels=std::slice::from_raw_parts(a.bits,(a.bw*a.bh) as usize);
                assert_eq!((pixels[0],pixels[(a.bw-1) as usize],pixels[((a.bh-1)*a.bw) as usize],pixels[pixels.len()-1]),(0,0,0,0));
                a.gone=false;
            }
            DestroyWindow(a.hwnd); a.hwnd=null_mut();
        }
    }

    #[test]
    fn tray_registration_refreshes_or_recovers_after_shell_restart() {
        let mut operations = Vec::new();
        assert!(ensure_tray(|operation| { operations.push(operation); operation == NIM_ADD }));
        assert_eq!(operations,vec![NIM_MODIFY,NIM_ADD]);
        operations.clear();
        assert!(ensure_tray(|operation| { operations.push(operation); true }));
        assert_eq!(operations,vec![NIM_MODIFY]);
        assert!(!ensure_tray(|_| false));
        let mut a = fixture(0,0.5,1.0,false);
        a.tray_ready = true;
        a.tray_check = Instant::now()+std::time::Duration::from_secs(10);
        a.event(Event::TrayRestart);
        assert!(!a.tray_ready && a.tray_check <= Instant::now());
    }

    #[test]
    #[ignore = "Requires an interactive Explorer session"]
    fn tray_shell_round_trip() {
        unsafe {
            let h = CreateWindowExW(WS_EX_TOOLWINDOW|WS_EX_NOACTIVATE,w("STATIC").as_ptr(),
                w("Gota tray test").as_ptr(),WS_POPUP,0,0,1,1,null_mut(),null_mut(),GetModuleHandleW(null()),null());
            assert!(!h.is_null());
            struct Cleanup(HWND);
            impl Drop for Cleanup { fn drop(&mut self) { unsafe { tray(self.0,false); DestroyWindow(self.0); } } }
            let _cleanup = Cleanup(h);
            assert!(tray(h,true), "Explorer refused tray registration: Win32 {}, shell {:?}, taskbar {:?}",GetLastError(),GetShellWindow(),FindWindowW(w("Shell_TrayWnd").as_ptr(),null()));
            assert!(tray(h,true), "Explorer refused tray refresh");
            assert!(tray(h,false), "Explorer refused tray deletion");
            assert!(tray(h,true), "Explorer refused tray recovery");
        }
    }

    #[test]
    fn tray_icon_resource_loads_at_runtime() {
        assert!(!unsafe { tray_icon() }.is_null());
    }

    #[test]
    fn release_preserves_near_corner_position_on_stacked_monitors() {
        for r in [RECT { left:-1920,top:-1080,right:0,bottom:0 },
                  RECT { left:-1920,top:0,right:0,bottom:1080 }] {
            for scale in [1.0,1.5,2.0] {
                for right in [false,true] { for bottom in [false,true] {
                    let x = if right { r.right-1 } else { r.left };
                    let y = if bottom { r.bottom-1 } else { r.top };
                    let pointer = POINT { x: x+if right {-40} else {40}, y:y+if bottom {-35} else {35} };
                    let (_,target) = release_target(r,pointer,scale).unwrap();
                    let expected = if bottom { (x,pointer.y) } else { (pointer.x,y) };
                    assert_eq!((target.x,target.y),expected);
                    let (_,exact) = release_target(r,POINT {x,y},scale).unwrap();
                    assert_eq!((exact.x,exact.y),(x,y));
                    assert!(on_monitor(r,target));
                }}
            }
        }
    }

    #[test]
    fn throws_land_at_first_intersection_not_the_first_axis_checked() {
        let r = RECT { left:0,top:0,right:100,bottom:100 };
        let (edge,pt) = flight_hit(r,(50.0,50.0),(130.0,-100.0)).unwrap();
        assert_eq!((edge,pt.x,pt.y),(2,77,0));
        let (edge,pt) = flight_hit(r,(50.0,50.0),(150.0,150.0)).unwrap();
        assert_eq!((edge,pt.x,pt.y),(1,99,99));
        assert!(flight_hit(r,(50.0,50.0),(60.0,60.0)).is_none());
        let (edge,pt) = flight_hit(r,(-3.0,30.0),(-40.0,30.0)).unwrap();
        assert_eq!((edge,pt.x,pt.y),(0,0,30));
    }

    #[test]
    fn discovery_is_gentle_at_distance_and_ignores_neighbour_monitor() {
        assert!(peek_strength(150.0)>0.0 && peek_strength(150.0)<0.1);
        assert!(peek_strength(100.0)>peek_strength(150.0));
        assert_eq!(peek_strength(PROXIMITY),0.0);
        assert_eq!(peek_strength(0.0),1.0);
        let mut a = fixture(3,0.5,1.0,false);
        a.mon = RECT { left:-1920,top:-1080,right:0,bottom:0 };
        a.wx = -1000; a.wy = -a.bh;
        let (x,_) = a.to_xy(0.0,0.0);
        assert!(a.near(POINT { x:a.wx+x as i32,y:-150 })<PROXIMITY);
        assert_eq!(a.near(POINT { x:a.wx+x as i32,y:0 }),1e9);
    }

    #[test]
    fn cropped_layer_is_topmost_and_keeps_screen_input_coordinates() {
        let mut a = fixture(0,0.0,1.0,false);
        unsafe {
            a.hwnd = CreateWindowExW(WS_EX_LAYERED|WS_EX_TOOLWINDOW|WS_EX_NOACTIVATE,
                w("STATIC").as_ptr(),w("Gota clipping test").as_ptr(),WS_POPUP,
                0,0,1,1,null_mut(),null_mut(),GetModuleHandleW(null()),null());
            assert!(!a.hwnd.is_null());
            a.mon = RECT { left:0,top:-400,right:300,bottom:0 };
            a.wx = -100; a.wy = -500;
            a.present(a.mon);
            let mut actual: RECT = zeroed();
            assert_ne!(GetWindowRect(a.hwnd,&mut actual),0);
            assert_eq!((actual.left,actual.top,actual.right,actual.bottom),(0,-400,300,0));
            assert_ne!(GetWindowLongW(a.hwnd,GWL_EXSTYLE) as u32 & WS_EX_TOPMOST,0);
            a.event(Event::Down(Instant::now(),10.0,-300.0));
            let (_,x,y) = a.down.unwrap();
            assert_eq!((x,y),(110.0,200.0));
            DestroyWindow(a.hwnd);
            a.hwnd = null_mut();
        }
    }

    #[test]
    fn hud_and_settings_share_identical_hover_and_release_physics() {
        let mut a = fixture(0,0.5,1.0,true);
        a.press = [Sp::new(1.0,520.0,13.0);NB];
        for next in [0,-1,0,1,-1] {
            let previous = a.shover;
            a.settings_hover(next);
            hover_feedback(previous,next,&mut a.press,&mut a.gp);
            for _ in 0..40 {
                a.step_setting_buttons(1.0/120.0);
                for i in 0..NSET {
                    a.press[i].step(1.0/120.0); a.gp[i].step(1.0/120.0);
                    a.hov[i].t = if next == i as i32 {1.0} else {0.0};
                    a.hov[i].step(1.0/120.0);
                    a.ih[i].t = if next == i as i32 {1.0} else {0.0};
                    a.ih[i].step(1.0/120.0);
                    assert_eq!(button_pose(a.press[i].x,a.hov[i].x),button_pose(a.rp[i].x,a.row_hov[i].x));
                    assert_eq!((a.gp[i].x,a.ih[i].x),(a.sgp[i].x,a.rh[i].x));
                }
            }
        }
    }

    #[test]
    fn settings_face_animates_on_exit_and_reaches_rest() {
        let mut a = fixture(0,0.5,1.0,true);
        for button in 0..NSET {
            a.settings_hover(button as i32);
            for _ in 0..300 { a.step_setting_buttons(1.0/120.0); }
            let before = (a.rp[button].x,a.row_hov[button].x);
            a.settings_hover(-1);
            assert_eq!((a.rp[button].x,a.row_hov[button].x),before);
            assert!(a.step_setting_buttons(1.0/120.0));
            assert!(a.row_hov[button].x>0.0 && a.row_hov[button].x<before.1);
            assert_ne!(a.rp[button].x,before.0);
            for _ in 0..400 { a.step_setting_buttons(1.0/120.0); }
            assert_eq!((a.rp[button].x,a.row_hov[button].x),(1.0,0.0));
            assert!(!a.step_setting_buttons(1.0/120.0));
        }
    }

    #[test]
    fn cross_monitor_flight_keeps_momentum_and_only_lands_on_desktop_edges() {
        let upper=RECT {left:0,top:-1000,right:1000,bottom:0};
        let lower=RECT {left:0,top:0,right:1000,bottom:1000};
        let screens=[upper,lower];
        let (monitor,hit)=trace_flight(&screens,upper,(500.0,-20.0),(510.0,40.0));
        assert_eq!((monitor.top,monitor.bottom),(0,1000));assert!(hit.is_none());
        let (monitor,hit)=trace_flight(&screens,lower,(500.0,20.0),(510.0,-40.0));
        assert_eq!((monitor.top,monitor.bottom),(-1000,0));assert!(hit.is_none());
        let (_,hit)=trace_flight(&screens,upper,(500.0,-20.0),(510.0,1100.0));
        let (edge,point)=hit.unwrap();assert_eq!((edge,point.y),(3,999));
        let distances=edge_distances(upper,500.0,-1.0,&screens);
        assert!(distances[3].is_infinite() && distances[2].is_finite());
        let mut size=Sp::new(1.0,220.0,23.0);size.t=2.0;size.step(1.0/60.0);
        assert!(size.x>1.0 && size.x<1.1);
    }

    #[test]
    fn performance_card_reuses_ink_navigation_and_background_dragging() {
        let mut a=fixture(0,0.5,1.0,false);a.active=true;
        assert!(a.perf_session.is_none());
        a.open_monitor();a.big.x=1.0;
        assert_eq!((a.mode,a.last_card,a.t_stats.len()),(4,4,11));
        let (x,y)=a.card_origin();
        assert!(!a.background_at(x+25.0*a.s,y+15.0*a.s));
        assert!(a.background_at(x+a.card_size().0*a.s/2.0,y+110.0*a.s));
        a.wheel(120.0);
        assert_eq!((a.mode,a.big.t),(0,0.0));assert!(a.perf_session.is_none());
    }

    #[test]
    fn impact_keeps_throw_direction_scales_with_energy_and_returns_to_edge() {
        let velocity=impact_velocity(0,(-2400.0,-2400.0),1.0);
        assert_eq!(velocity,(2400.0,-2400.0));
        assert_eq!(impact_velocity(0,(-4800.0,-4800.0),2.0),velocity);
        let strong=impact_force(velocity);let weak=impact_force((400.0,-400.0));
        assert!(strong>weak && strong<=1.4);
        let drops=impact_drops(0,velocity,strong,0.12,1.0,0.0);
        assert!(drops.iter().all(|&(n,a,r)|n>0.0 && a<0.0 && r>0.0));
        assert_eq!(drops.len(),2);
        assert!(drops[0].0>impact_drops(0,(400.0,-400.0),weak,0.12,1.0,0.0)[0].0);
        assert!(impact_drops(0,velocity,strong,1.6,1.0,0.0).iter().all(|d|d.2==0.0));
        let right=impact_drops(2,(2400.0,2400.0),strong,0.12,1.0,0.0);
        assert!(right.iter().all(|d|d.1>0.0));
    }
    #[test]
    fn impact_spray_is_visible_on_contact_despite_the_body_morph() {
        for edge in 0..3 {for scale in [1.0,2.0] {
            let mut a=fixture(edge,0.5,scale,false);a.active=false;a.open.x=0.0;a.spread.x=0.0;
            let (x,y)=a.to_xy(0.0,0.0);a.dx=a.wx as f32+x;a.dy=a.wy as f32+y;
            a.arrival=Some(FlightForm {head:(a.dx,a.dy),tail:(a.dx,a.dy),r:(26.0*scale,26.0*scale),dir:(1.0,0.0),tail_r:15.6*scale,wall:0.0});
            a.soft=false;a.land_f=1.0;a.land_velocity=(2300.0,-1800.0);a.peek.x=2.5;
            for time in [0.0,1.0/120.0,1.0/60.0] {
                a.land_t=time;let shape=a.shape();assert!(shape.arrival.unwrap().mix<0.02);
                let mut body=shape.clone();body.drops=[(0.0,0.0,0.0);2];
                for &(n,along,r) in &shape.drops {
                    assert!(r>5.0*scale && shape.d(n,along)< -4.0*scale);
                    assert!(body.d(n,along)>0.0);
                }
                a.render();
                for &(n,along,_) in &shape.drops {
                    let (x,y)=a.to_xy(n,along);let (x,y)=(x as usize,y as usize);
                    let pixel=unsafe {*a.bits.add(y*a.bw as usize+x)};
                    assert!(pixel>>24>240);
                }
            }
        }}
    }

    #[test]
    fn carried_ink_sheds_a_bounded_number_of_beads_and_lets_them_fade() {
        let mut a=fixture(0,0.5,1.0,false);a.drag=true;a.detach= -1.0;
        a.dx=500.0;a.dy=300.0;a.tail=(460.0,300.0,0.0,0.0);a.cvel=(1800.0*a.s,0.0);
        for _ in 0..30 {a.step_tail(1.0/120.0);}
        assert!(a.float_beads.iter().all(|b|b.4<0.0)); // carrying sheds nothing
        a.drag=false;a.fv=(0.0,0.0);
        for _ in 0..240 {a.step_tail(1.0/120.0);}
        assert!(a.float_beads.iter().all(|b|b.4<0.0));
    }

    #[test]
    fn return_path_is_continuous_and_taskbar_has_a_clearance_strip() {
        let mut previous=0.0;
        for frame in 0..=120 {
            let value=return_progress(frame as f32/120.0,0.7);
            assert!(value>=previous && value-previous<0.025);previous=value;
        }
        assert_eq!(return_progress(0.0,0.7),0.0);assert_eq!(return_progress(0.7,0.7),1.0);
        let work=RECT {left:-1920,top:-1080,right:0,bottom:0};
        let safe=dock_area(work,1.0);assert_eq!((safe.left,safe.top,safe.right,safe.bottom),(-1920,-1080,0,-72));
        assert_eq!(dock_area(work,2.0).bottom,-144);
        assert!(release_target(safe,POINT {x:-1,y:-10},1.0).is_none());
        let small=dock_area(RECT {left:0,top:0,right:100,bottom:20},4.0);assert!(small.bottom>small.top);
    }
    #[test]
    fn cursor_ink_is_one_brief_pull_with_a_cooldown_and_no_scroll_residue() {
        let mut a=fixture(0,0.5,1.0,false);a.active=true;let ext=a.shape().ext;
        a.step_pull(1.0/120.0,Some((ext-6.0*a.s,0.0)));
        a.step_pull(1.0/120.0,Some((ext,0.0)));
        for _ in 0..15 {a.step_pull(1.0/120.0,Some((ext+18.0*a.s,5.0*a.s)));}
        assert!(a.shape().bridge.is_some());assert_eq!(a.float_beads.len(),1);
        a.step_pull(1.0/120.0,None);assert!(a.pull_wait>2.0);
        a.mode=3;a.big.x=1.0;a.wheel(120.0);assert!(a.shape().bridge.is_none());
        for _ in 0..150 {a.step_pull(1.0/120.0,None);}
        assert!(!a.step_pull(1.0/120.0,None));
    }
    #[test]
    fn lower_edge_of_the_hud_is_not_cut_flat_by_the_monitor_clip() {
        for edge in [0,1] {for settings in [false,true] {
            let a=fixture(edge,1.0,1.0,settings);let shape=a.shape();
            let along=(a.mon.bottom-a.wy) as f32-a.along_origin()-0.5;
            for n in 2..(shape.ext/a.s) as usize {assert!(shape.d(n as f32*a.s,along)>=0.5);}
            assert_eq!(a.frac,1.0);
        }}
    }

    #[test]
    fn throw_uses_the_latest_cursor_motion_and_neck_releases_early() {
        assert!(!pickup_ready(0.02,(2.0,1.0),1.0));
        assert!(pickup_ready(0.02,(7.0,0.0),1.0));
        assert!(!pickup_ready(0.02,(7.0,0.0),2.0));
        assert!(pickup_ready(HOLD+0.01,(0.0,0.0),1.0));
        assert_eq!(latest_throw_velocity((100.0,0.0),(12.0,0.0),0.01),(925.0,0.0));
        assert_eq!(latest_throw_velocity((100.0,0.0),(12.0,0.0),0.0),(100.0,0.0));
        let mut a=fixture(0,0.5,1.0,false);a.detach=0.1;a.dx=a.mon.left as f32+100.0*a.s;a.dy=a.mon.top as f32+500.0;
        assert_eq!(a.detach_ball().3,0.0);
        a.open=Sp {x:1.0,t:0.0,v:0.0,k:240.0,c:17.0};
        a.advance_detach(0.05);
        assert!(a.detach>=0.0 && a.open.x>0.0);
        assert_eq!(a.detach_ball().3,0.0);
        for _ in 0..24 {a.advance_detach(1.0/120.0);}
        assert!(a.detach<0.0);assert_eq!(a.open.x,0.0);
        a.detach=0.1;a.dx=a.mon.left as f32-45.0;a.dy=(a.mon.top+a.mon.bottom) as f32*0.5;a.pop.x=1.0;
        a.render_motion(600.0,(-600.0,0.0));
        let (x,y)=((a.dx-a.wx as f32) as usize,(a.dy-a.wy as f32) as usize);
        let pixels=unsafe {std::slice::from_raw_parts(a.bits,(a.bw*a.bh) as usize)};
        assert!(pixels[y*a.bw as usize+x]>>24>240);

    }

    #[test]
    fn attention_fits_corners_dismisses_on_touch_and_does_not_change_saved_position() {
        for edge in 0..3 {for frac in [0.0,1.0] {
            let mut a=fixture(edge,frac,1.0,false);a.active=false;a.open=Sp::new(0.0,240.0,17.0);a.spread=Sp::new(0.0,170.0,15.0);
            let saved=(a.edge,a.frac);assert!(a.attention.poll(0.8,0.0,true));
            for _ in 0..120 {a.attention.step(1.0/120.0);}
            let [cx,cy,hx,hy]=a.mascot_rect();
            for y in (0..a.mascot.h).step_by(4) {for x in (0..a.mascot.w).step_by(4) {
                if a.mascot.a[(y*a.mascot.w+x) as usize]<128 {continue;}
                let (px,py)=(a.wx as f32+cx+(x as f32/a.mascot.w as f32*2.0-1.0)*hx,a.wy as f32+cy+(y as f32/a.mascot.h as f32*2.0-1.0)*hy);
                if edge<2 {assert!(py>=a.mon.top as f32 && py<a.mon.bottom as f32);} else {assert!(px>=a.mon.left as f32 && px<a.mon.right as f32);}
            }}
            assert!(a.mascot_at(cx,cy));a.step_attention(1.0/60.0,Some((cx,cy)));
            assert!(a.attention.melting()>0.0 && a.hold);
            for _ in 0..70 {if a.attention.running() {a.step_attention(1.0/120.0,None);}}
            assert!(!a.attention.running());assert!(a.land_t>=0.0);assert_eq!((a.edge,a.frac),saved);
        }}
    }
    #[test]
    fn opening_the_app_cancels_the_mascot_without_leaving_it_over_the_menu() {
        let mut a=fixture(0,0.5,1.0,false);a.active=false;a.open.t=0.0;
        a.attention.poll(0.8,0.0,true);a.attention.step(0.05);
        a.event(Event::Toggle);
        assert!(a.active && a.open.t>0.0);assert!(!a.attention.running());
        assert!(!a.attention.poll(0.8,1000.0,true));
    }

    #[test]
    fn mascot_is_a_wide_continuous_part_of_the_ink_surface() {
        let mut a=fixture(0,0.5,1.0,false);a.active=false;a.open.x=0.0;a.spread.x=0.0;
        a.attention.poll(0.8,0.0,true);for _ in 0..120 {a.attention.step(1.0/120.0);}
        let shape=a.shape();let center=a.attention_along();
        for n in 0..28 {assert!(shape.d(n as f32*a.s,center)<0.0);}
        for y in [-12.0,0.0,12.0] {assert!(shape.d(10.0*a.s,center+y*a.s)<0.0);}
        assert!(shape.surface.is_some());assert_eq!(shape.ball.2,0.0);
    }
    #[test]
    fn distant_falling_particles_remain_visible_until_their_lifetime_ends() {
        let mut a=fixture(0,0.5,1.0,false);a.screens=vec![RECT {left:0,top:0,right:1920,bottom:1080}];a.fmon=a.screens[0];
        a.dx=1100.0;a.dy=450.0;a.tail=(a.dx,a.dy,0.0,0.0);a.pop.x=1.0;
        a.float_beads[0]=(250.0,300.0,40.0,0.0,0.15);
        a.step_float_beads(1.0/60.0);assert!(a.float_beads[0].4>=0.0);
        a.render_ball(0.0,(0.0,0.0));
        let b=a.float_beads[0];let (x,y)=((b.0-a.wx as f32) as i32,(b.1-a.wy as f32) as i32);
        assert!(x>=0 && y>=0 && x<a.bw && y<a.bh);
        let pixels=unsafe {std::slice::from_raw_parts(a.bits,(a.bw*a.bh) as usize)};assert!(pixels[(y*a.bw+x) as usize]>>24>200);
        a.fly=false;a.active=false;a.edge=0;a.mon=a.screens[0];a.open.x=0.0;a.spread.x=0.0;a.peek.x=1.0;a.land_t=0.1;
        a.wx=a.mon.left;a.wy=backing_start(a.mon.top,a.mon.bottom,a.frac,a.bh);a.render();
        let (x,y)=((b.0-a.wx as f32) as i32,(b.1-a.wy as f32) as i32);
        let pixels=unsafe {std::slice::from_raw_parts(a.bits,(a.bw*a.bh) as usize)};assert!(pixels[(y*a.bw+x) as usize]>>24>200);
        let (x,y)=(-40-a.wx,300-a.wy);assert_eq!(pixels[(y*a.bw+x) as usize]>>24,0);
        for _ in 0..70 {a.step_float_beads(1.0/120.0);}assert!(a.float_beads.iter().all(|b|b.4<0.0));
    }
    #[test]
    fn first_docked_frame_preserves_the_incoming_drop_pixels() {
        let mut a=fixture(0,0.5,1.0,false);a.fly=true;a.fmon=a.mon;a.screens=vec![a.mon];
        a.dx=a.mon.left as f32;a.dy=340.0;a.tail=(a.dx,a.dy,0.0,0.0);a.pop.x=1.0;a.sq.x=0.0;
        a.render_ball(0.0,(0.0,0.0));
        let points:Vec<_>=(-25..40).step_by(3).flat_map(|x|(-25..25).step_by(4).map(move |y|(x as f32,y as f32))).collect();
        let before:Vec<_>=points.iter().map(|&(x,y)| {let (px,py)=((a.dx+x*a.s-a.wx as f32) as i32,(a.dy+y*a.s-a.wy as f32) as i32);unsafe {*a.bits.add((py*a.bw+px) as usize)}}).collect();
        a.arrival=a.last_flight;a.fly=false;a.active=false;a.soft=true;a.land_t=0.0;a.open.x=0.0;a.spread.x=0.0;a.peek.x=2.5;
        a.wx=a.mon.left;a.wy=backing_start(a.mon.top,a.mon.bottom,a.frac,a.bh);a.render();
        for ((x,y),old) in points.into_iter().zip(before) {
            let (px,py)=((a.dx+x*a.s-a.wx as f32) as i32,(a.dy+y*a.s-a.wy as f32) as i32);
            let new=unsafe {*a.bits.add((py*a.bw+px) as usize)};
            assert!(((old>>24) as i32-(new>>24) as i32).abs()<=1,"arrival alpha changed at {x},{y}");
        }
    }

    #[test]
    fn mascot_return_transfers_its_motion_without_restarting_a_second_bounce() {
        let mut a=fixture(0,0.5,1.0,false);a.active=false;a.open.x=0.0;a.spread.x=0.0;
        a.attention.poll(0.8,0.0,true);
        for _ in 0..312 {a.attention.step(1.0/120.0);}
        for _ in 0..100 {
            let previous=a.shape().ext;a.step_attention(1.0/120.0,None);
            if !a.attention.running() {
                assert!((a.shape().ext-previous).abs()<a.s);
                assert!(a.peek.x<0.1 && a.peek.v<=0.0);
                return;
            }
        }
        panic!("mascot did not finish returning");
    }

    #[test]
    fn matte_ink_has_no_directional_specular_highlight() {
        for (_,theme) in THEMES {assert_eq!(ink_color(-1.2,0.0,-1.0,1.0,&theme),ink_color(-1.2,0.0,1.0,1.0,&theme));}
    }

    #[test]
    fn handwritten_labels_fit_both_languages_and_long_startup_status() {
        let mut a=fixture(0,0.5,1.0,true);a.startup_error=true;
        for language in [Language::English,Language::Spanish] {
            a.set_language(language);
            for theme in 0..THEMES.len() {
                a.theme=theme;a.stexts();
                for label in &a.t_val {assert!(label.w as f32<=104.0*a.s,"label width: {}",label.w);}
                assert!(a.t_choice.w as f32<=200.0*a.s);
            }
        }
    }

    #[test]
    fn language_text_fades_after_drag_and_reverses_without_a_jump() {
        let mut a=fixture(0,0.5,1.0,true);a.set_language(Language::English);
        a.language_text=Sp::new(0.0,240.0,26.0);a.language_slide.x=1.0;
        a.set_language(Language::Spanish);
        assert_eq!((a.language_text.x,a.language_text.t),(0.0,1.0));
        for _ in 0..10 {a.language_text.step(1.0/120.0);}
        let value=a.language_text.x;a.set_language(Language::English);
        assert_eq!(a.language_text.x,value);assert_eq!(a.t_language.len(),2);
        let english=Txt {w:1,h:1,a:vec![180]};let spanish=Txt {w:1,h:1,a:vec![255]};
        let mut before=vec![0;48];let mut after=vec![0;48];
        Cv {px:&mut before,w:6,h:8}.localized((&spanish,Some(&english)),(3.0,3.0),[1.0;3],(0.9,0.4,0.5,1.0),|_,_|1.0);
        Cv {px:&mut after,w:6,h:8}.localized((&english,Some(&spanish)),(3.0,3.0),[1.0;3],(0.9,0.6,0.5,-1.0),|_,_|1.0);
        for (a,b) in before.iter().zip(after) {assert!(((*a>>24) as i32-(b>>24) as i32).abs()<=1);}
    }

    #[test]
    fn language_switch_is_local_reversible_and_leaves_other_settings_intact() {
        let mut a=fixture(0,0.5,1.0,true);a.active=true;
        let settings=(a.theme,a.size,a.games);
        let (ox,oy)=a.card_origin();
        for x in [105.0,131.0] {
            assert!(a.language_at(ox+x*a.s,oy+LANG_Y*a.s));
            assert!(!a.background_at(ox+x*a.s,oy+LANG_Y*a.s));
        }
        assert_eq!(a.language_position(ox+105.0*a.s),0.0);
        assert_eq!(a.language_position(ox+131.0*a.s),1.0);
        a.set_language(Language::English);a.language_slide.x=0.0;
        a.set_language(Language::Spanish);
        assert_eq!(a.language_slide.x,0.0);
        assert_eq!(a.language_slide.t,1.0);
        for _ in 0..400 {a.language_slide.step(1.0/120.0);}
        assert_eq!(a.language_slide.x,1.0);
        assert_eq!(a.language.tr("Ajustes"),"Ajustes");
        a.set_language(Language::English);
        assert_eq!(a.language_slide.x,1.0);
        assert_eq!(a.language.tr("Ajustes"),"Settings");
        assert_eq!((a.theme,a.size,a.games),settings);
        a.language_drag=true;a.event(Event::CaptureLost);
        assert!(!a.language_drag);
        assert_eq!(a.language_slide.t,0.0);
        a.language_drag=true;a.wheel(120.0);
        assert!(!a.language_drag);
        a.open_settings();a.open_picker();
        assert!(!a.language_at(ox+105.0*a.s,oy+LANG_Y*a.s));
    }

    #[test]
    fn compact_monitor_fits_edges_and_keeps_its_text_inside() {
        for edge in 0..3 {for frac in [0.0,0.5,1.0] {for dpi in [1.0,2.0] {
            let mut a=fixture(edge,frac,dpi,false);
            assert_eq!(a.card_size(),(SW,SH));
            a.open_monitor();a.big.x=1.0;
            assert_eq!(a.card_size(),(200.0,140.0));
            let (x,y)=a.card_origin();let (cw,ch)=a.card_size();
            assert!(x>=-0.01 && y>=-0.01);
            assert!(x+cw*a.s<=a.bw as f32+0.01 && y+ch*a.s<=a.bh as f32+0.01);
            a.stats=performance::Snapshot {total:100,available:5,commit:Some((95,100)),..Default::default()};
            a.stats_texts();
            for text in &a.t_stats[8..] {assert!(text.w as f32<=(cw-28.0)*a.s);}
        }}}
    }

    #[test]
    fn controls_adapt_to_corners_without_changing_the_saved_impact() {
        assert_eq!(dock_center(-1920, 0, 0.0, 44.0), -1876.0);
        assert_eq!(dock_center(-1920, 0, 1.0, 44.0), -44.0);
        assert_eq!(dock_center(0, 60, 1.0, 100.0), 30.0);
    }

    #[test]
    fn hover_exit_is_continuous_interruptible_and_settles() {
        let mut h = Sp::new(0.0, 400.0, 16.0);
        h.t = 1.0;
        for _ in 0..12 { h.step(1.0 / 120.0); }
        let before = (h.x, h.v);
        h.t = 0.0;
        assert_eq!((h.x, h.v), before);
        h.step(1.0 / 120.0);
        assert!(h.x > 0.0);
        assert!((h.x - before.0).abs() < 0.1);
        h.t = 1.0;
        for _ in 0..300 { h.step(1.0 / 120.0); }
        assert_eq!(h.x, 1.0);
        h.t = 0.0;
        for _ in 0..300 { h.step(1.0 / 120.0); }
        assert_eq!((h.x, h.v), (0.0, 0.0));
        assert!(!h.step(1.0 / 120.0));
    }

    fn fixture(edge: usize, frac: f32, dpi: f32, settings: bool) -> App {
        let mut a = App::new(null_mut());
        a.order = std::array::from_fn(|i| i);
        a.edge = edge;
        a.frac = frac;
        a.dpi = dpi;
        a.s = dpi * 1.5;
        a.zs = Sp::new(1.5, 220.0, 13.0);
        a.theme = 0;
        a.size = 2;
        a.theme_base = 0;
        a.mon = RECT { left: -1920, top: -200, right: 0, bottom: 880 };
        a.build();
        let c = if a.horiz() { backing_start(a.mon.top,a.mon.bottom,frac,a.bh) }
            else { backing_start(a.mon.left,a.mon.right,frac,a.bw) };
        (a.wx,a.wy) = match edge {
            0 => (a.mon.left,c), 1 => (a.mon.right-a.bw,c),
            2 => (c,a.mon.top), _ => (c,a.mon.bottom-a.bh),
        };
        a.open.x = 1.0;
        a.open.t = 1.0;
        a.spread.x = 1.0;
        a.big.x = if settings { 1.0 } else { 0.0 };
        a.mode = if settings { 3 } else { 0 };
        a.since = 1.0;
        a
    }

    #[test]
    fn corners_keep_buttons_and_settings_visible_and_hit_testable() {
        for edge in 0..4 {
            for frac in [0.0, 1.0] {
                for dpi in [1.0, 1.5, 2.0] {
                    for settings in [false, true] {
                        let a = fixture(edge, frac, dpi, settings);
                        let points: Vec<_> = if settings {
                            (0..NSET).map(|r| { let (x,y) = a.tile_c(r); assert_eq!(a.row_at(x,y), Some(r)); (x,y) }).collect()
                        } else {
                            let (x,y) = a.to_xy(PW / 2.0 * a.s, -8.0 * a.s);
                            assert_eq!(a.btn_at(x,y), Some(0));
                            let (n,along) = a.to_na(x,y);
                            assert!((n - PW / 2.0 * a.s).abs() < 0.001 && (along + 8.0 * a.s).abs() < 0.001);
                            vec![(x,y)]
                        };
                        for (x,y) in points {
                            let margin = BTN * a.s;
                            let (x,y) = (x + a.wx as f32, y + a.wy as f32);
                            assert!(x - margin >= a.mon.left as f32 && x + margin <= a.mon.right as f32, "edge {edge}, frac {frac}, dpi {dpi}");
                            assert!(y - margin >= a.mon.top as f32 && y + margin <= a.mon.bottom as f32, "edge {edge}, frac {frac}, dpi {dpi}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn persistent_raster_matches_single_thread_for_uneven_tiles() {
        let a = fixture(0, 0.0, 1.0, false);
        let mut pool = RasterPool::new();
        for shift in [0.0, 15.0] {
            let mut shape = a.shape();
            shape.pa = shift;
            let frame = RasterFrame { shape, edge: 0, w: 96.0, h: 80.0, origin: 44.0,
                clip:None,water: Arc::new(Water::new(0,&[],1.0,96,80)) };
            let mut pixels = vec![0; 96*80];
            let mut mask = vec![0; 96*80];
            pool.draw(frame.clone(), [3, 2, 93, 69], 96, &mut pixels, &mut mask);
            for y in 0..80 { for x in 0..96 {
                let expected = if (3..93).contains(&x) && (2..69).contains(&y) { frame.shade(x,y) } else { (0,0) };
                assert_eq!((pixels[(y*96+x) as usize],mask[(y*96+x) as usize]), expected);
            }}
        }
    }

    #[test]
    fn stationary_panel_sleeps_and_capture_loss_cancels_press() {
        let mut a = fixture(0, 0.5, 1.0, false);
        a.active = true;
        a.started = true;
        a.open = Sp::new(1.0, 240.0, 17.0);
        a.spread = Sp::new(1.0, 170.0, 15.0);
        a.render();
        // Keep open while checking the idle scheduler, regardless of cursor position.
        a.down = Some((Instant::now(), 42.0 * a.s, a.along_origin() - 8.0 * a.s));
        for _ in 0..10 { a.tick(); }
        assert!(!a.anim);
        a.event(Event::CaptureLost);
        assert!(a.down.is_none());
    }

    // Optional reproducible raster benchmark and visual snapshots, no elevation or purge.
    #[test]
    #[ignore]
    fn flight_review() {
        use std::io::Write;
        let out=std::env::var("GOTA_REVIEW_DIR").unwrap();std::fs::create_dir_all(&out).unwrap();
        let mut a=fixture(0,0.5,1.0,false);a.active=false;a.fly=true;
        a.mon=RECT {left:0,top:0,right:900,bottom:600};a.fmon=a.mon;a.screens=vec![a.mon];a.fv=(1200.0,0.0);
        a.open=Sp::new(0.0,240.0,17.0);a.spread=Sp::new(0.0,170.0,15.0);a.pop.x=1.0;a.tail=(200.0,300.0,0.0,0.0);
        let mut file=std::io::BufWriter::new(std::fs::File::create(std::path::Path::new(&out).join("flight.bgra")).unwrap());
        file.write_all(&900i32.to_le_bytes()).unwrap();file.write_all(&600i32.to_le_bytes()).unwrap();let mut scene=vec![0u32;900*600];
        for frame in 0..150 {
            let dt=1.0/60.0;
            if frame<35 {
                a.dx=200.0+frame as f32*20.0;a.dy=300.0;a.step_tail(dt);a.sq.t=a.press_edge();a.sq.step(dt);a.render_ball(1200.0,a.fv);
            } else {
                if frame==35 {
                    a.dx=900.0;a.dy=300.0;a.arrival=a.last_flight.map(|mut f|{f.tail=(f.tail.0+900.0-f.head.0,f.tail.1+300.0-f.head.1);f.head=(900.0,300.0);f});
                    a.fly=false;a.edge=1;a.frac=0.5;a.land_t=0.0;a.land_velocity=impact_velocity(1,a.fv,a.s);a.land_f=impact_force(a.land_velocity);
                    a.peek=Sp {x:1.0+1.2*a.land_f,v:0.0,t:0.0,k:200.0,c:10.0};
                    a.wx=a.mon.right-a.bw;a.wy=backing_start(a.mon.top,a.mon.bottom,a.frac,a.bh);
                } else {a.land_t+=dt;a.peek.step(dt);a.step_float_beads(dt);}
                a.render();
            }
            scene.fill(0);let pixels=unsafe {std::slice::from_raw_parts(a.bits,(a.bw*a.bh) as usize)};
            for y in 0..600i32 {let sy=y-a.wy;if sy<0 || sy>=a.bh {continue;}
                let x0=a.wx.max(0);let x1=(a.wx+a.bw).min(900);if x1>x0 {scene[(y*900+x0) as usize..(y*900+x1) as usize].copy_from_slice(&pixels[(sy*a.bw+x0-a.wx) as usize..(sy*a.bw+x1-a.wx) as usize]);}
            }
            file.write_all(unsafe {std::slice::from_raw_parts(scene.as_ptr() as *const u8,scene.len()*4)}).unwrap();
        }
    }

    #[test]
    #[ignore]
    fn attention_review() {
        use std::io::Write;
        let out=std::env::var("GOTA_REVIEW_DIR").unwrap();std::fs::create_dir_all(&out).unwrap();
        for touch in [false,true] {
            let mut a=fixture(0,0.5,1.0,false);a.active=false;a.open=Sp::new(0.0,240.0,17.0);a.spread=Sp::new(0.0,170.0,15.0);
            a.attention.poll(0.8,0.0,true);
            let mut file=std::io::BufWriter::new(std::fs::File::create(std::path::Path::new(&out).join(format!("attention-{touch}.bgra"))).unwrap());
            file.write_all(&a.bw.to_le_bytes()).unwrap();file.write_all(&a.bh.to_le_bytes()).unwrap();
            let mut times=Vec::new();
            for frame in 0..270 {
                let start=Instant::now();let dt=1.0/60.0;
                if a.attention.running() {
                    let pointer=if touch && frame==90 {let [x,y,_,_]=a.mascot_rect();Some((x,y))} else {None};
                    a.step_attention(dt,pointer);
                } else {a.peek.step(dt);a.lean.step(dt);if a.land_t>=0.0 {a.land_t+=dt;if a.land_t>1.5 {a.land_t= -1.0;}}a.render();}
                times.push(start.elapsed().as_secs_f64()*1000.0);
                let pixels=unsafe {std::slice::from_raw_parts(a.bits as *const u8,(a.bw*a.bh*4) as usize)};file.write_all(pixels).unwrap();
                if frame==75 {let mut data=Vec::new();data.extend_from_slice(&a.bw.to_le_bytes());data.extend_from_slice(&a.bh.to_le_bytes());data.extend_from_slice(pixels);std::fs::write(std::path::Path::new(&out).join(format!("attention-{touch}.still.bgra")),data).unwrap();}
            }
            times.sort_by(f64::total_cmp);eprintln!("Attention touch={touch}: median {:.2} ms, p95 {:.2} ms",times[times.len()/2],times[times.len()*95/100]);
        }
    }

    #[test]
    #[ignore]
    fn liquid_review() {
        use std::io::Write;
        let out=std::env::var("GOTA_REVIEW_DIR").unwrap();std::fs::create_dir_all(&out).unwrap();
        let mut a=fixture(0,0.5,1.0,true);a.active=true;a.set_language(Language::English);
        a.language_slide=Sp::new(0.0,240.0,20.0);a.language_text=Sp::new(0.0,240.0,26.0);
        let mut file=std::io::BufWriter::new(std::fs::File::create(std::path::Path::new(&out).join("liquid-motion.bgra")).unwrap());
        file.write_all(&a.bw.to_le_bytes()).unwrap();file.write_all(&a.bh.to_le_bytes()).unwrap();
        let mut times=Vec::new();
        for sample in 0..240 {
            let frame=sample/2;let dt=1.0/60.0;let frame_start=Instant::now();
            if frame<40 {
                if frame==8 && sample%2==0 {a.set_language(Language::Spanish);}
                if frame==26 && sample%2==0 {a.set_language(Language::English);}
                a.language_slide.step(dt);a.language_text.step(dt);a.render();
            } else if frame<80 {
                if frame==40 && sample%2==0 {a.mode=0;a.big.x=0.0;}
                let ext=a.shape().ext;
                let pointer=if frame<44 {Some((ext,0.0))} else if frame<61 {Some((ext+((sample-88) as f32*1.8).min(60.0)*a.s,(12.0+((sample-88) as f32*0.07).sin()*14.0)*a.s))} else {None};
                a.step_pull(dt,pointer);a.render();
            } else {
                if frame==80 && sample%2==0 {
                    a.active=false;a.open=Sp::new(0.0,240.0,17.0);a.spread=Sp::new(0.0,170.0,15.0);
                    a.pull=Sp::new(0.0,260.0,25.0);
                    a.land_velocity=(2400.0,-2400.0);a.land_f=impact_force(a.land_velocity);a.soft=false;
                    a.peek=Sp {x:1.0+1.2*a.land_f,v:0.0,t:0.0,k:200.0,c:10.0};
                }
                a.land_t=(sample-160) as f32/60.0;a.peek.step(dt);a.render();
            }
            times.push(frame_start.elapsed().as_secs_f64()*1000.0);
            let pixels=unsafe {std::slice::from_raw_parts(a.bits as *const u8,(a.bw*a.bh*4) as usize)};
            file.write_all(pixels).unwrap();
            if sample%2==0 && [0,17,48,52,57,66,85,90].contains(&frame) {
                let mut data=Vec::new();data.extend_from_slice(&a.bw.to_le_bytes());data.extend_from_slice(&a.bh.to_le_bytes());data.extend_from_slice(pixels);
                std::fs::write(std::path::Path::new(&out).join(format!("liquid-{frame}.bgra")),data).unwrap();
            }
        }
        times.sort_by(f64::total_cmp);eprintln!("Liquid render: median {:.2} ms, p95 {:.2} ms",times[times.len()/2],times[times.len()*95/100]);
    }

    #[test]
    #[ignore]
    fn corner_review() {
        let out=std::env::var("GOTA_REVIEW_DIR").expect("Set GOTA_REVIEW_DIR");std::fs::create_dir_all(&out).unwrap();
        for edge in [0,1] {for (k,(roll,open,peek)) in [(0.0,0.0,1.4),(0.0,0.0,2.4),(0.0,1.0,0.0),(1.0,1.0,0.0)].into_iter().enumerate() {
            let mut a=fixture(edge,0.0,1.0,false);a.roll=Sp::new(roll,170.0,17.0);a.open.x=open;a.spread.x=open;a.peek.x=peek;a.active=open>0.0;
            a.since=1.0;a.render();
            let mut data=Vec::new();data.extend_from_slice(&a.bw.to_le_bytes());data.extend_from_slice(&a.bh.to_le_bytes());
            data.extend_from_slice(unsafe {std::slice::from_raw_parts(a.bits as *const u8,(a.bw*a.bh*4) as usize)});
            std::fs::write(std::path::Path::new(&out).join(format!("cornerdock-{edge}-{k}.bgra")),data).unwrap();
        }}
        {
            let mut a=fixture(0,0.0,1.0,false);a.roll=Sp::new(1.0,170.0,17.0);a.open.x=1.0;a.spread.x=1.0;a.active=true;a.since=1.0;a.tip.x=1.0;a.render();
            let mut data=Vec::new();data.extend_from_slice(&a.bw.to_le_bytes());data.extend_from_slice(&a.bh.to_le_bytes());
            data.extend_from_slice(unsafe {std::slice::from_raw_parts(a.bits as *const u8,(a.bw*a.bh*4) as usize)});
            std::fs::write(std::path::Path::new(&out).join("cornertip.bgra"),data).unwrap();
            // closing in the corner, frame by frame
            a.tip.x=0.0;a.active=false;a.close();a.peek.t=0.0;
            for k in 0..16 {
                for _ in 0..2 {let dt=1.0/60.0;a.open.step(dt);a.spread.step(dt);a.roll.step(dt);a.peek.step(dt);a.big.step(dt);a.tip.step(dt);}
                a.render();
                let mut data=Vec::new();data.extend_from_slice(&a.bw.to_le_bytes());data.extend_from_slice(&a.bh.to_le_bytes());
                data.extend_from_slice(unsafe {std::slice::from_raw_parts(a.bits as *const u8,(a.bw*a.bh*4) as usize)});
                std::fs::write(std::path::Path::new(&out).join(format!("cornerclose-{k:02}.bgra")),data).unwrap();
            }
        }
        {
            let mut a=fixture(0,0.5,1.0,false);a.active=true;a.open=Sp::new(1.0,240.0,17.0);a.spread=Sp::new(1.0,170.0,15.0);
            a.open_overview();a.big.x=1.0;a.since=1.0;a.wx=a.mon.left;a.wy=backing_start(a.mon.top,a.mon.bottom,0.5,a.bh);
            a.ov_hover=1;a.ov_drag=Some((2,0.0,true));a.ov_y[2].x=3.4;a.render();
            let mut data=Vec::new();data.extend_from_slice(&a.bw.to_le_bytes());data.extend_from_slice(&a.bh.to_le_bytes());
            data.extend_from_slice(unsafe {std::slice::from_raw_parts(a.bits as *const u8,(a.bw*a.bh*4) as usize)});
            std::fs::write(std::path::Path::new(&out).join("overview.bgra"),data).unwrap();
        }
        for stretched in [0,1] {
            let mut a=fixture(0,0.5,1.0,false);a.mode=5;a.last_card=5;a.big.x=1.0;a.big.t=1.0;a.s=a.panel_scale(1.0,1.5,a.mon);a.build();
            a.wx=a.mon.left;a.wy=backing_start(a.mon.top,a.mon.bottom,0.5,a.bh);a.display.supported=[true;3];a.display_texts();
            a.disp_shot=capture_43(unsafe {MonitorFromPoint(POINT {x:0,y:0},MONITOR_DEFAULTTOPRIMARY)});
            a.disp_prev.x=stretched as f32;a.disp_sel=(stretched==1).then_some(1);a.since=1.0;a.render();
            let mut data=Vec::new();data.extend_from_slice(&a.bw.to_le_bytes());data.extend_from_slice(&a.bh.to_le_bytes());
            data.extend_from_slice(unsafe {std::slice::from_raw_parts(a.bits as *const u8,(a.bw*a.bh*4) as usize)});
            std::fs::write(std::path::Path::new(&out).join(format!("display-{stretched}.bgra")),data).unwrap();
        }
        {
            let mut a=fixture(0,0.5,1.0,false);a.mode=8;a.last_card=8;a.big.x=1.0;a.big.t=1.0;a.build();
            a.wx=a.mon.left;a.wy=backing_start(a.mon.top,a.mon.bottom,0.5,a.bh);
            let art:Vec<u8>=(0..160*160).flat_map(|i| {let (x,y)=(i%160,i/160);[(200-y) as u8,(80+x/2) as u8,(120+y/3) as u8,255]}).collect();
            a.song=Some(Some(SongCard {romaji:"Ano yume wo nazotte".into(),english:"Following that dream".into(),original:"あの夢をなぞって".into(),artist:"YOASOBI".into(),art:Some((160,160,art)),links:[String::new(),String::new(),String::new()]}));
            a.song_texts();a.since=1.0;a.render();
            let mut data=Vec::new();data.extend_from_slice(&a.bw.to_le_bytes());data.extend_from_slice(&a.bh.to_le_bytes());
            data.extend_from_slice(unsafe {std::slice::from_raw_parts(a.bits as *const u8,(a.bw*a.bh*4) as usize)});
            std::fs::write(std::path::Path::new(&out).join("song.bgra"),data).unwrap();
        }
    }
    #[test]
    #[ignore = "writes review frames"]
    fn detach_review() {
        let out=std::env::var("GOTA_REVIEW_DIR").unwrap();std::fs::create_dir_all(&out).unwrap();
        let mut a=fixture(1,0.5,1.0,false);a.active=true;a.open=Sp::new(1.0,240.0,17.0);a.spread=Sp::new(1.0,170.0,15.0);a.since=1.0;
        let (cx,cy)=a.to_xy(PW/2.0*a.s,0.0);let (sx,sy)=(a.wx as f32+cx,a.wy as f32+cy);
        a.detach=0.0;a.pop=Sp::new(0.45,260.0,11.0);a.pop.t=1.0;a.open.t=0.0;a.open.k=260.0;a.open.c=30.0;a.spread.t=0.0;a.spread.k=260.0;a.spread.c=30.0;
        for k in 0..12 {
            let dt=1.0/60.0;a.detach+=dt;a.open.step(dt);a.spread.step(dt);a.pop.step(dt);
            a.dx=sx-6.0*k as f32*a.s;a.dy=sy-14.0*k as f32*a.s;a.render();
            let mut data=Vec::new();data.extend_from_slice(&a.bw.to_le_bytes());data.extend_from_slice(&a.bh.to_le_bytes());
            data.extend_from_slice(unsafe {std::slice::from_raw_parts(a.bits as *const u8,(a.bw*a.bh*4) as usize)});
            std::fs::write(std::path::Path::new(&out).join(format!("detach-{k}.bgra")),data).unwrap();
        }
    }
    #[test]
    #[ignore = "writes review frames"]
    fn render_review() {
        let out = std::env::var("GOTA_REVIEW_DIR").expect("Set GOTA_REVIEW_DIR");
        std::fs::create_dir_all(&out).unwrap();
        for language in [Language::English,Language::Spanish] {
            let mut a=fixture(0,0.5,1.0,true);
            a.set_language(language);a.language_slide.x=language as u8 as f32;a.language_text.x=language as u8 as f32;a.render();
            let mut data=Vec::new();data.extend_from_slice(&a.bw.to_le_bytes());data.extend_from_slice(&a.bh.to_le_bytes());
            data.extend_from_slice(unsafe {std::slice::from_raw_parts(a.bits as *const u8,(a.bw*a.bh*4) as usize)});
            std::fs::write(std::path::Path::new(&out).join(format!("language-{}.bgra",language as u8)),data).unwrap();
        }

        for edge in 0..3 {
            for frac in [0.0, 1.0] {
                for settings in [false, true] {
                    let mut a = fixture(edge, frac, 1.0, settings);
                    a.render();
                    let mut data = Vec::new();
                    data.extend_from_slice(&a.bw.to_le_bytes());
                    data.extend_from_slice(&a.bh.to_le_bytes());
                    let pixels = unsafe { std::slice::from_raw_parts(a.bits as *const u8, (a.bw * a.bh * 4) as usize) };
                    data.extend_from_slice(pixels);
                    std::fs::write(std::path::Path::new(&out).join(format!("corner-{edge}-{frac}-{settings}.bgra")), data).unwrap();
                }
            }
        }
        let mut a = fixture(0,0.5,1.0,true);
        a.settings_hover(0);
        for _ in 0..300 { a.step_setting_buttons(1.0/120.0); }
        let mut elapsed = 0;
        for frame in [0,1,6,12,24,120] {
            if frame == 1 { a.settings_hover(-1); }
            for _ in elapsed..frame { a.step_setting_buttons(1.0/120.0); }
            elapsed = frame;
            a.render();
            let mut data = Vec::new();
            data.extend_from_slice(&a.bw.to_le_bytes()); data.extend_from_slice(&a.bh.to_le_bytes());
            data.extend_from_slice(unsafe { std::slice::from_raw_parts(a.bits as *const u8,(a.bw*a.bh*4) as usize) });
            std::fs::write(std::path::Path::new(&out).join(format!("hover-exit-{frame}.bgra")),data).unwrap();
        }
        for kind in [1] {
            let mut a=fixture(0,0.5,1.0,true);
            a.open_picker(); a.picker.x=1.0;
            for _ in 0..120 {a.choice_press.iter_mut().for_each(|p| {p.step(1.0/120.0);});}
            a.render();
            let mut data=Vec::new();
            data.extend_from_slice(&a.bw.to_le_bytes()); data.extend_from_slice(&a.bh.to_le_bytes());
            data.extend_from_slice(unsafe {std::slice::from_raw_parts(a.bits as *const u8,(a.bw*a.bh*4) as usize)});
            std::fs::write(std::path::Path::new(&out).join(format!("picker-{kind}.bgra")),data).unwrap();
        }
        {
            let mut a=fixture(0,0.5,1.0,true);
            a.mode=4;a.last_card=4;
            a.stats=performance::Snapshot {total:16*1024*1024*1024,available:6*1024*1024*1024,standby:Some(4*1024*1024*1024),
                commit:Some((18*1024*1024*1024,30*1024*1024*1024)),cpu:Some(12.0),gpu:Some(23.0)};
            a.stats_texts();a.render();
            let mut data=Vec::new();data.extend_from_slice(&a.bw.to_le_bytes());data.extend_from_slice(&a.bh.to_le_bytes());
            data.extend_from_slice(unsafe {std::slice::from_raw_parts(a.bits as *const u8,(a.bw*a.bh*4) as usize)});
            std::fs::write(std::path::Path::new(&out).join("performance-example.bgra"),data).unwrap();
        }
        for theme in 0..THEMES.len() {
            let mut a = fixture(0,0.5,1.0,true);
            a.theme=theme; a.theme_base=theme; a.stexts(); a.render();
            let mut data = Vec::new();
            data.extend_from_slice(&a.bw.to_le_bytes()); data.extend_from_slice(&a.bh.to_le_bytes());
            data.extend_from_slice(unsafe { std::slice::from_raw_parts(a.bits as *const u8,(a.bw*a.bh*4) as usize) });
            std::fs::write(std::path::Path::new(&out).join(format!("theme-{theme}.bgra")),data).unwrap();
        }
        for dpi in [1.0, 2.0] {
            let mut a = fixture(0, 0.5, dpi, true);
            let start = Instant::now();
            for frame in 0..120 {
                a.time = frame as f32 / 120.0;
                a.mpres.x = 1.0;
                a.mouse = (40.0 * a.s, (frame as f32 * 0.1).sin() * 20.0 * a.s);
                a.render();
            }
            eprintln!("Settings raster, DPI {dpi}, 150% size: {:.2} ms/frame", start.elapsed().as_secs_f64() * 1000.0 / 120.0);
            let mut a=fixture(0,0.5,dpi,true);
            a.open_picker(); a.picker.x=1.0;
            let start=Instant::now();
            for frame in 0..120 {
                let phase=frame as f32/20.0;
                let (ox,oy)=a.card_origin();
                let mouse=(ox+(SW/2.0+phase.sin()*70.0)*a.s,oy+(SH/2.0+phase.cos()*55.0)*a.s);
                a.step_choice_motion(1.0/120.0,Some(mouse));
                a.par_n.t=phase.sin(); a.par_a.t=phase.cos();
                a.par_n.step(1.0/120.0); a.par_a.step(1.0/120.0);
                let (n,along)=a.to_na(mouse.0,mouse.1);
                a.mouse=(n,along); a.mpres.x=1.0;
                a.render();
            }
            eprintln!("Palette + pointer springs, DPI {dpi}, 150% size: {:.2} ms/frame",start.elapsed().as_secs_f64()*1000.0/120.0);
        }
    }
}
