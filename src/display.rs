use std::{mem::{size_of,zeroed},ptr::null,time::{Duration,Instant}};
use windows_sys::Win32::Graphics::Gdi::*;
pub const PRESETS:[(u32,u32);3]=[(1440,1080),(1920,1440),(2880,2160)];
fn wide(s:&str)->Vec<u16> {s.encode_utf16().chain(Some(0)).collect()}
fn current(device:&str)->Option<DEVMODEW> {unsafe {let mut mode:DEVMODEW=zeroed();mode.dmSize=size_of::<DEVMODEW>() as u16;(EnumDisplaySettingsW(wide(device).as_ptr(),ENUM_CURRENT_SETTINGS,&mut mode)!=0).then_some(mode)}}
// The monitor's desktop rectangle for a device, from its current mode.
fn bounds(device:&str)->Option<windows_sys::Win32::Foundation::RECT> {
    let m=current(device)?;let p=unsafe {m.Anonymous1.Anonymous2.dmPosition};
    Some(windows_sys::Win32::Foundation::RECT {left:p.x,top:p.y,right:p.x+m.dmPelsWidth as i32,bottom:p.y+m.dmPelsHeight as i32})
}
// Borderless "windowed fullscreen" games keep their old size after a resolution change until you press F11
// twice. Every visible captionless window that covered the old monitor is resized to the new one instead,
// asynchronously (a busy game never blocks Gota), and once more a moment later for games that re-place themselves.
fn refit(old:windows_sys::Win32::Foundation::RECT,new:windows_sys::Win32::Foundation::RECT) {
    use windows_sys::Win32::{Foundation::*,UI::WindowsAndMessaging::*};
    struct Ctx {old:RECT,new:RECT,pid:u32}
    unsafe extern "system" fn visit(h:HWND,data:LPARAM)->BOOL {
        let ctx=&*(data as *const Ctx);
        if IsWindowVisible(h)==0 || IsIconic(h)!=0 {return 1;}
        let mut pid=0;GetWindowThreadProcessId(h,&mut pid);if pid==ctx.pid {return 1;}
        let style=GetWindowLongW(h,GWL_STYLE) as u32;if style&WS_CAPTION==WS_CAPTION || style&WS_CHILD!=0 {return 1;}
        let mut cls=[0u16;64];let n=GetClassNameW(h,cls.as_mut_ptr(),64).max(0) as usize;
        if ["Progman","WorkerW","Shell_TrayWnd","Shell_SecondaryTrayWnd"].contains(&String::from_utf16_lossy(&cls[..n]).as_str()) {return 1;}
        let mut r:RECT=std::mem::zeroed();if GetWindowRect(h,&mut r)==0 {return 1;}
        // it filled the old monitor (within a couple of pixels): it is a borderless fullscreen window
        let near=|a:i32,b:i32|(a-b).abs()<=2;
        if near(r.left,ctx.old.left) && near(r.top,ctx.old.top) && near(r.right,ctx.old.right) && near(r.bottom,ctx.old.bottom) {
            SetWindowPos(h,std::ptr::null_mut(),ctx.new.left,ctx.new.top,ctx.new.right-ctx.new.left,ctx.new.bottom-ctx.new.top,
                SWP_NOZORDER|SWP_NOACTIVATE|SWP_NOOWNERZORDER|SWP_FRAMECHANGED|SWP_ASYNCWINDOWPOS);
        }
        1
    }
    let ctx=Ctx {old,new,pid:std::process::id()};
    unsafe {EnumWindows(Some(visit),&ctx as *const Ctx as LPARAM);}
}
fn refit_games(device:&str,old:Option<windows_sys::Win32::Foundation::RECT>) {
    let (Some(old),Some(new))=(old,bounds(device)) else {return;};
    if (old.left,old.top,old.right,old.bottom)==(new.left,new.top,new.right,new.bottom) {return;}
    refit(old,new);
    // some games re-place their window after WM_DISPLAYCHANGE: fit once more after they settle
    std::thread::spawn(move||{std::thread::sleep(Duration::from_millis(700));refit(old,new);refit(new,new);});
}
fn change(device:&str,mode:&DEVMODEW,flags:u32)->bool {unsafe {ChangeDisplaySettingsExW(wide(device).as_ptr(),mode,std::ptr::null_mut(),flags,null())==DISP_CHANGE_SUCCESSFUL}}
// Probing every mode with CDS_TEST takes tens to hundreds of ms: cache it per device and warm it off the UI thread.
static CACHE:std::sync::Mutex<Vec<(String,Vec<DEVMODEW>)>>=std::sync::Mutex::new(Vec::new());
pub fn prewarm(device:String) {
    if CACHE.lock().is_ok_and(|c|c.iter().any(|(d,_)|*d==device)) {return;}
    std::thread::spawn(move||{compatible(&device);});
}
fn compatible(device:&str)->Vec<DEVMODEW> {
    if let Some(hit)=CACHE.lock().ok().and_then(|c|c.iter().find(|(d,_)|d==device).map(|(_,m)|m.clone())) {return hit;}
    let modes=probe(device);
    if let Ok(mut c)=CACHE.lock() {if !c.iter().any(|(d,_)|d==device) {c.push((device.to_owned(),modes.clone()));}}
    modes
}
fn probe(device:&str)->Vec<DEVMODEW> {
    let Some(current)=current(device) else {return Vec::new();};let mut modes=Vec::new();
    for i in 0..4096 {unsafe {
        let mut mode:DEVMODEW=zeroed();mode.dmSize=size_of::<DEVMODEW>() as u16;if EnumDisplaySettingsW(wide(device).as_ptr(),i,&mut mode)==0 {break;}
        if mode.dmPelsWidth as u64*3!=mode.dmPelsHeight as u64*4 || mode.dmPelsHeight==0 || mode.dmBitsPerPel!=current.dmBitsPerPel {continue;}
        mode.Anonymous1.Anonymous2.dmPosition=current.Anonymous1.Anonymous2.dmPosition;mode.Anonymous1.Anonymous2.dmDisplayOrientation=current.Anonymous1.Anonymous2.dmDisplayOrientation;
        mode.Anonymous1.Anonymous2.dmDisplayFixedOutput=DMDFO_STRETCH;mode.dmFields|=DM_DISPLAYFIXEDOUTPUT|DM_POSITION|DM_DISPLAYORIENTATION|DM_DISPLAYFREQUENCY;modes.push(mode);
    }}
    fastest_modes(modes,|mode|change(device,mode,CDS_TEST))
}
fn fastest_modes(mut modes:Vec<DEVMODEW>,mut accepted:impl FnMut(&DEVMODEW)->bool)->Vec<DEVMODEW> {
    // 0 and 1 mean the driver default, not a known refresh rate.
    modes.sort_by_key(|m|std::cmp::Reverse(if m.dmDisplayFrequency<2 {0}else {m.dmDisplayFrequency}));
    let mut valid:Vec<DEVMODEW>=Vec::new();
    for mode in modes {if !valid.iter().any(|m|(m.dmPelsWidth,m.dmPelsHeight)==(mode.dmPelsWidth,mode.dmPelsHeight)) && accepted(&mode) {valid.push(mode);}}
    valid
}
fn candidate(device:&str,size:(u32,u32))->Option<DEVMODEW> {compatible(device).into_iter().find(|m|(m.dmPelsWidth,m.dmPelsHeight)==size)}
fn profiles(available:&[(u32,u32)])->Vec<(u32,u32)> {
    let mut selected:Vec<_>=PRESETS.into_iter().filter(|p|available.contains(p)).collect();
    let mut fallback=available.to_vec();fallback.sort_by_key(|p|std::cmp::Reverse(p.0 as u64*p.1 as u64));
    for size in fallback {if selected.len()==3 {break;}
        if !selected.contains(&size) {selected.push(size);}}
    selected.sort_by_key(|p|p.0 as u64*p.1 as u64);selected
}
struct Saved {device:String,mode:DEVMODEW}
impl Saved {
    fn text(&self)->String {unsafe {let a=self.mode.Anonymous1.Anonymous2;format!("{}\n{} {} {} {} {} {} {} {} {}",self.device,self.mode.dmPelsWidth,self.mode.dmPelsHeight,self.mode.dmBitsPerPel,self.mode.dmDisplayFrequency,self.mode.Anonymous2.dmDisplayFlags,a.dmDisplayOrientation,a.dmDisplayFixedOutput,a.dmPosition.x,a.dmPosition.y)}}
    fn parse(text:&str)->Option<Self> {
        let (device,values)=text.split_once('\n')?;let v:Vec<i64>=values.split_whitespace().map(str::parse).collect::<Result<_,_>>().ok()?;
        if v.len()!=9 || !(1..=32768).contains(&v[0]) || !(1..=32768).contains(&v[1]) || !(1..=64).contains(&v[2]) || !(0..=1000).contains(&v[3]) || !(0..=3).contains(&v[5]) || !(0..=2).contains(&v[6]) {return None;}
        let mut mode=current(device)?;mode.dmPelsWidth=v[0] as u32;mode.dmPelsHeight=v[1] as u32;mode.dmBitsPerPel=v[2] as u32;mode.dmDisplayFrequency=v[3] as u32;mode.Anonymous2.dmDisplayFlags=v[4] as u32;
        mode.Anonymous1.Anonymous2.dmDisplayOrientation=v[5] as u32;mode.Anonymous1.Anonymous2.dmDisplayFixedOutput=v[6] as u32;
        mode.Anonymous1.Anonymous2.dmPosition.x=i32::try_from(v[7]).ok()?;mode.Anonymous1.Anonymous2.dmPosition.y=i32::try_from(v[8]).ok()?;
        mode.dmFields|=DM_PELSWIDTH|DM_PELSHEIGHT|DM_BITSPERPEL|DM_DISPLAYFREQUENCY|DM_DISPLAYFLAGS|DM_DISPLAYORIENTATION|DM_DISPLAYFIXEDOUTPUT|DM_POSITION;
        Some(Self {device:device.to_owned(),mode})
    }
}
pub struct Session {pub device:String,pub sizes:[(u32,u32);3],pub supported:[bool;3],pub status:&'static str,saved:Option<Saved>,deadline:Option<Instant>}
impl Default for Session {fn default()->Self {Self {device:String::new(),sizes:PRESETS,supported:[false;3],status:"Elige un perfil",saved:None,deadline:None}}}
impl Session {
    pub fn recover(&mut self) {
        if let Ok(text)=std::fs::read_to_string(crate::cfg().join("display-backup")) {self.saved=Saved::parse(&text);if self.saved.is_some() {self.restore();}}
    }
    pub fn open(&mut self,device:String) {
        if let Some(saved)=&self.saved {self.device=saved.device.clone();} else {self.device=device;}
        let available:Vec<_>=compatible(&self.device).iter().map(|m|(m.dmPelsWidth,m.dmPelsHeight)).collect();
        self.sizes=PRESETS;self.supported=[false;3];
        for (i,size) in profiles(&available).into_iter().enumerate() {self.sizes[i]=size;self.supported[i]=true;}
        if !self.active() {self.status=if self.supported.iter().any(|v|*v) {"Elige un perfil"}else {"Sin modos 4:3 compatibles"};}
    }
    pub fn active(&self)->bool {self.saved.is_some()}
    // The screen runs in a mode other than the one Windows has saved as the person's own (a stretched profile,
    // even one left over from an earlier session): there is something to undo.
    pub fn stretched(&self)->bool {
        let registry=unsafe {let mut m:DEVMODEW=zeroed();m.dmSize=size_of::<DEVMODEW>() as u16;(EnumDisplaySettingsW(wide(&self.device).as_ptr(),ENUM_REGISTRY_SETTINGS,&mut m)!=0).then_some(m)};
        match (current(&self.device),registry) {(Some(c),Some(r))=>(c.dmPelsWidth,c.dmPelsHeight)!=(r.dmPelsWidth,r.dmPelsHeight),_=>false}
    }
    // Undo any stretch: Gota's own backup if it has one, otherwise the mode saved in Windows settings.
    pub fn unstretch(&mut self)->bool {
        if self.saved.is_some() {return self.restore();}
        let before=bounds(&self.device);
        let ok=unsafe {ChangeDisplaySettingsExW(wide(&self.device).as_ptr(),null(),std::ptr::null_mut(),0,null())==DISP_CHANGE_SUCCESSFUL};
        if ok {refit_games(&self.device,before);self.status="Pantalla restaurada";} else {self.status="No se pudo restaurar";}
        ok
    }
    pub fn pending(&self)->bool {self.deadline.is_some()}
    pub fn remaining(&self)->f32 {self.deadline.map_or(0.0,|d|d.saturating_duration_since(Instant::now()).as_secs_f32()/15.0)}
    pub fn apply(&mut self,index:usize)->bool {
        let Some(size)=self.sizes.get(index).copied().filter(|_|self.supported[index]) else {return false;};
        let Some(mode)=candidate(&self.device,size) else {self.status="Modo no compatible";return false;};
        if self.saved.is_none() {
            let Some(original)=current(&self.device) else {self.status="No se pudo aplicar";return false;};
            let saved=Saved {device:self.device.clone(),mode:original};
            if std::fs::create_dir_all(crate::cfg()).and_then(|_|crate::atomic_save(&crate::cfg().join("display-backup"),&saved.text())).is_err() {self.status="No se pudo guardar";return false;}
            self.saved=Some(saved);
        }
        let before=bounds(&self.device);
        if !change(&self.device,&mode,CDS_FULLSCREEN) {self.status="No se pudo aplicar";return false;}
        refit_games(&self.device,before);
        self.deadline=Some(Instant::now()+Duration::from_secs(15));self.status="Confirma en 15 segundos";true
    }
    pub fn confirm(&mut self) {if self.saved.is_some() {self.deadline=None;self.status="Perfil activo";}}
    pub fn restore(&mut self)->bool {
        if let Some(saved)=&self.saved {
            let before=bounds(&saved.device);
            let ok=change(&saved.device,&saved.mode,CDS_RESET)
                || unsafe {ChangeDisplaySettingsExW(wide(&saved.device).as_ptr(),null(),std::ptr::null_mut(),0,null())==DISP_CHANGE_SUCCESSFUL};
            if ok {refit_games(&saved.device,before);}
            self.saved=None;self.deadline=None;let _=std::fs::remove_file(crate::cfg().join("display-backup"));
            if !ok {self.status="No se pudo restaurar";return false;}
        }self.status="Pantalla restaurada";true
    }
    pub fn tick(&mut self)->bool {if self.deadline.is_some_and(|d|Instant::now()>=d) {self.deadline=Some(Instant::now()+Duration::from_secs(1));self.restore();true} else {false}}
}
impl Drop for Session {fn drop(&mut self) {if self.saved.is_some() {self.restore();}}}
#[cfg(test)]mod tests {
    use super::*;
    #[test]
    #[ignore]
    fn live_display_modes_are_tested_without_applying_them() {
        for n in 1..=8 {let device=format!("\\\\.\\DISPLAY{n}");let Some(before)=current(&device) else {continue;};
            for size in [(1024,768),(1152,864),(1280,960),(1400,1050),(1440,1080)] {eprintln!("{device} {}x{} validated Hz={:?}",size.0,size.1,candidate(&device,size).map(|m|m.dmDisplayFrequency));}
            eprintln!("current mode test code={}",unsafe {ChangeDisplaySettingsExW(wide(&device).as_ptr(),&before,std::ptr::null_mut(),CDS_TEST,null())});
            let mut session=Session::default();session.open(device.clone());eprintln!("profiles {:?}, enabled {:?}",session.sizes,session.supported);
            let after=current(&device).unwrap();assert_eq!((before.dmPelsWidth,before.dmPelsHeight,before.dmDisplayFrequency),(after.dmPelsWidth,after.dmPelsHeight,after.dmDisplayFrequency));
        }
    }
    #[test]fn each_resolution_uses_its_highest_valid_hz_and_rejected_rates_fall_back() {
        let mode=|w,h,hz| {let mut m:DEVMODEW=unsafe {zeroed()};m.dmPelsWidth=w;m.dmPelsHeight=h;m.dmDisplayFrequency=hz;m};
        let modes=vec![mode(1400,1050,60),mode(1400,1050,160),mode(1400,1050,144),mode(1400,1050,180),mode(1400,1050,0),mode(1400,1050,1),mode(1280,960,60),mode(1280,960,0)];
        let selected=fastest_modes(modes,|m|m.dmDisplayFrequency!=180);
        assert_eq!(selected.len(),2);assert_eq!((selected[0].dmPelsWidth,selected[0].dmDisplayFrequency),(1400,160));assert_eq!((selected[1].dmPelsWidth,selected[1].dmDisplayFrequency),(1280,60));
        assert_eq!(fastest_modes(vec![mode(1024,768,1)],|_|true)[0].dmDisplayFrequency,1);
        assert!(fastest_modes(vec![mode(1024,768,60)],|_|false).is_empty());
    }
    #[test]fn profiles_use_real_modes_when_the_requested_resolution_is_missing() {
        let available=[(640,480),(1024,768),(1152,864),(1280,960),(1400,1050)];
        assert_eq!(profiles(&available),vec![(1152,864),(1280,960),(1400,1050)]);
        let mut with_presets=available.to_vec();with_presets.extend(PRESETS);assert_eq!(profiles(&with_presets),PRESETS);
        assert_eq!(profiles(&[(1440,1080),(1440,1080)]),vec![(1440,1080)]);assert!(profiles(&[]).is_empty());
    }
    #[test]fn presets_are_four_by_three_and_idle_has_no_display_work() {
        for (w,h) in PRESETS {assert_eq!(w*3,h*4);}
        let mut state=Session::default();assert!(!state.tick());assert!(!state.pending());assert!(!state.active());assert!(!state.apply(99));
        assert!(Saved::parse("invalid\n-1 0").is_none());
    }
}
