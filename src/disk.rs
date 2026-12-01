use std::{path::{Path,PathBuf},fs,sync::{Arc,atomic::{AtomicBool,Ordering},mpsc::{self,Receiver,SyncSender}},time::{Duration,Instant},os::windows::fs::MetadataExt};
use windows_sys::Win32::{System::{Threading::*,WindowsProgramming::{DRIVE_FIXED,DRIVE_REMOVABLE}},Storage::FileSystem::*};
pub const NAMES:[&str;8]=["Apps","Juegos","Medios","Documentos","Desarrollo","Cachés","Sistema","Otros"];
pub const COLORS:[[f32;3];8]=[[0.32,0.65,0.96],[0.53,0.75,0.42],[0.8,0.55,0.78],[0.42,0.76,0.74],[0.68,0.62,0.94],[0.97,0.65,0.35],[0.65,0.68,0.73],[0.8,0.77,0.58]];
#[derive(Clone,Copy,Debug,PartialEq)]pub enum Advice {Personal,Cache,System,Uninstall,Review}
impl Advice {pub fn text(self)->&'static str {match self {
    Self::Personal=>"Son archivos personales. Revisa antes de borrar.",Self::Cache=>"Caché regenerable: cierra la app antes de revisarla.",
    Self::System=>"Archivos de sistema: no borrar manualmente.",Self::Uninstall=>"Usa el desinstalador para quitar apps o juegos.",Self::Review=>"Puede regenerarse. Revisa el proyecto antes de borrar."
}}}
#[derive(Clone)]pub struct Item {pub path:PathBuf,pub bytes:u64,pub advice:Advice}
#[derive(Clone,Default)]pub struct Snapshot {pub sizes:[u64;8],pub top:[Vec<Item>;8],pub files:u64,pub skipped:u64,pub done:bool,pub free:u64,pub capacity:u64}
impl Snapshot {pub fn total(&self)->u64 {self.sizes.iter().copied().fold(0,u64::saturating_add)}}
fn classify(path:&Path)->(usize,Advice) {
    let text=path.to_string_lossy().to_lowercase().replace('/',"\\");let ext=path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    if text.contains("\\programdata\\package cache\\") || text.ends_with("\\pagefile.sys") || text.ends_with("\\swapfile.sys") || text.ends_with("\\hiberfil.sys") {return (6,Advice::System);}
    if text.contains("\\$recycle.bin\\") {return (5,Advice::Personal);}
    if ["\\appdata\\local\\temp\\","\\windows\\temp\\","\\crashdumps\\","\\appdata\\local\\d3dscache\\","\\steamapps\\shadercache\\"].iter().any(|p|text.contains(p)) ||
        (text.contains("\\appdata\\") && ["\\cache\\","\\code cache\\","\\gpucache\\","\\dxcache\\"].iter().any(|p|text.contains(p))) {return (5,Advice::Cache);}
    if text.contains("\\windows\\") || text.contains("\\recovery\\") || text.contains("\\system volume information\\") || text.contains("\\$extend\\") {return (6,Advice::System);}
    if text.contains("\\steamapps\\common\\") || text.contains("\\epic games\\") || text.contains("\\juegos\\") {return (1,Advice::Uninstall);}
    if text.contains("\\program files") || text.contains("\\appdata\\local\\programs\\") {return (0,Advice::Uninstall);}
    if text.contains("\\appdata\\") || text.contains("\\programdata\\") {return (0,Advice::Personal);}
    if text.contains("\\node_modules\\") {return (4,Advice::Review);}
    if ["mp4","mov","mkv","avi","mp3","wav","flac","png","jpg","jpeg","raw","nef","cr2","psd"].contains(&ext.as_str()) {return (2,Advice::Personal);}
    if ["doc","docx","pdf","txt","xlsx","pptx","odt","md"].contains(&ext.as_str()) {return (3,Advice::Personal);}
    if ["rs","cs","py","js","ts","tsx","cpp","h","sln","csproj","ipynb"].contains(&ext.as_str()) {return (4,Advice::Personal);}
    (7,Advice::Personal)
}
pub fn map(weights:[f32;8])->[[f32;4];8] {
    fn split(items:&[(usize,f32)],r:[f32;4],out:&mut [[f32;4];8]) {
        if items.len()==1 {out[items[0].0]=r;return;}
        let total: f32=items.iter().map(|i|i.1).sum();let mut sum=0.0;let mut cut=1;let mut distance=f32::INFINITY;
        for (i,item) in items.iter().enumerate().take(items.len()-1) {sum+=item.1;let diff=(sum-total*0.5).abs();if diff<distance {distance=diff;cut=i+1;}}
        let fraction=items[..cut].iter().map(|i|i.1).sum::<f32>()/total;let mut left=r;let mut right=r;
        if r[2]>=r[3] {left[2]*=fraction;right[0]+=left[2];right[2]-=left[2];}else {left[3]*=fraction;right[1]+=left[3];right[3]-=left[3];}
        split(&items[..cut],left,out);split(&items[cut..],right,out);
    }
    let items:Vec<_>=weights.into_iter().enumerate().filter(|(_,w)|w.is_finite() && *w>0.0).collect();let mut out=[[0.0;4];8];
    if !items.is_empty() {split(&items,[0.0,0.0,288.0,64.0],&mut out);}out
}
pub fn format(bytes:u64)->String {let units=["B","KB","MB","GB","TB"];let mut value=bytes as f64;let mut unit=0;while value>=1024.0 && unit<4 {value/=1024.0;unit+=1;}if unit==0 {format!("{bytes} B")}else {format!("{value:.1} {}",units[unit])}}
pub fn roots()->Vec<PathBuf> {let mask=unsafe {GetLogicalDrives()};(0..26).filter(|i|mask&(1<<i)!=0).map(|i|PathBuf::from(format!("{}:\\",(b'A'+i) as char))).filter(|p| {use std::os::windows::ffi::OsStrExt;let w:Vec<_>=p.as_os_str().encode_wide().chain(Some(0)).collect();matches!(unsafe {GetDriveTypeW(w.as_ptr())},DRIVE_FIXED|DRIVE_REMOVABLE)}).collect()}
fn scan(root:&Path,cancel:&AtomicBool,sender:&SyncSender<Snapshot>)->Snapshot {
    use std::os::windows::ffi::OsStrExt;
    let mut result=Snapshot::default();let wide:Vec<_>=root.as_os_str().encode_wide().chain(Some(0)).collect();unsafe {GetDiskFreeSpaceExW(wide.as_ptr(),std::ptr::null_mut(),&mut result.capacity,&mut result.free);}
    let mut stack=Vec::new();match fs::read_dir(root) {Ok(dir)=>stack.push(dir),Err(_)=>result.skipped+=1};let mut sent=Instant::now();let mut visited=0u64;
    while !cancel.load(Ordering::Relaxed) {
        let Some(dir)=stack.last_mut() else {break;};let Some(entry)=dir.next() else {stack.pop();continue;};
        let Ok(entry)=entry else {result.skipped+=1;continue;};let Ok(metadata)=entry.metadata() else {result.skipped+=1;continue;};
        // Junctions, symlinks and cloud placeholders are neither followed nor hydrated.
        let attrs=metadata.file_attributes();if attrs&(FILE_ATTRIBUTE_REPARSE_POINT|FILE_ATTRIBUTE_OFFLINE|0x40000|0x400000)!=0 {result.skipped+=1;continue;}
        if metadata.is_dir() {
            if stack.len()>=128 {result.skipped+=1;continue;}
            match fs::read_dir(entry.path()) {Ok(dir)=>stack.push(dir),Err(_)=>result.skipped+=1}
        } else if metadata.is_file() {
            let size=metadata.len();let path=entry.path();let (category,advice)=classify(&path);
            // shortcut: logical sizes can count hard links twice; use file IDs and allocated sizes for exact physical accounting.
            result.sizes[category]=result.sizes[category].saturating_add(size);result.files+=1;
            let items=&mut result.top[category];if size>0 && (items.len()<3 || size>items.last().unwrap().bytes) {items.push(Item {path,bytes:size,advice});items.sort_by_key(|i|std::cmp::Reverse(i.bytes));items.truncate(3);}
        }
        visited+=1;if visited.is_multiple_of(256) {std::thread::sleep(Duration::from_millis(1));}
        if sent.elapsed()>Duration::from_millis(250) {let _=sender.try_send(result.clone());sent=Instant::now();}
    }result.done=true;result
}
pub struct Scan {pub receiver:Receiver<Snapshot>,cancel:Arc<AtomicBool>}
impl Scan {pub fn start(root:PathBuf)->Self {
    let (sender,receiver)=mpsc::sync_channel(1);let cancel=Arc::new(AtomicBool::new(false));let worker=cancel.clone();
    std::thread::spawn(move || {unsafe {SetThreadPriority(GetCurrentThread(),THREAD_PRIORITY_LOWEST);}let result=scan(&root,&worker,&sender);let _=sender.send(result);});Self {receiver,cancel}
}}
impl Drop for Scan {fn drop(&mut self) {self.cancel.store(true,Ordering::Relaxed);}}
#[cfg(test)]mod tests {
    use super::*;
    #[test]fn rules_keep_projects_and_system_data_out_of_cleaning_advice() {
        assert_eq!(classify(Path::new("C:\\Windows\\System32\\driver.sys")),(6,Advice::System));
        assert_eq!(classify(Path::new("C:\\ProgramData\\Package Cache\\setup.bin")),(6,Advice::System));
        assert_eq!(classify(Path::new("C:\\Users\\a\\AppData\\Local\\Temp\\old.bin")),(5,Advice::Cache));
        assert_eq!(classify(Path::new("A:\\project\\node_modules\\file.js")),(4,Advice::Review));
        assert_eq!(classify(Path::new("C:\\Users\\a\\AppData\\Local\\Programs\\App\\node_modules\\file.js")),(0,Advice::Uninstall));
        assert_eq!(classify(Path::new("A:\\photos\\holiday.jpg")),(2,Advice::Personal));
        assert_eq!(classify(Path::new("C:\\System Volume Information\\restore.bin")),(6,Advice::System));
    }
    #[test]fn scan_keeps_totals_but_only_a_bounded_top_list() {
        let root=std::env::current_dir().unwrap().join("target").join(format!("disk-test-{}",std::process::id()));fs::create_dir_all(&root).unwrap();
        for i in 1..=12 {fs::write(root.join(format!("test{i}.txt")),vec![0;i*10]).unwrap();}
        let (sender,_receiver)=mpsc::sync_channel(1);let snapshot=scan(&root,&AtomicBool::new(false),&sender);
        assert_eq!(snapshot.files,12);assert_eq!(snapshot.total(),780);assert_eq!(snapshot.top[3].len(),3);assert_eq!(snapshot.top[3][0].bytes,120);assert!(snapshot.done);
        let cancelled=scan(&root,&AtomicBool::new(true),&sender);assert_eq!(cancelled.files,0);fs::remove_dir_all(root).unwrap();
    }
}
