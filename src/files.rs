use std::{ffi::{OsStr,OsString},fs::{self,OpenOptions},io::{BufRead,BufReader,Read,Write},os::windows::{ffi::{OsStrExt,OsStringExt},process::CommandExt},path::{Path,PathBuf},process::{Command,Stdio},ptr::{null,null_mut},mem::{size_of,zeroed},sync::OnceLock};
use windows_sys::Win32::{Foundation::*,Security::*,System::Threading::*,Storage::FileSystem::MoveFileW,UI::{WindowsAndMessaging::*}};
pub const LEVELS:[&str;3]=["Rápido","Equilibrado","Compacto"];
pub const PARTS:[(&str,u64);6]=[("Sin dividir",0),("100 MB",100*1024*1024),("500 MB",500*1024*1024),("1 GB",1024*1024*1024),("2 GB",2*1024*1024*1024),("4 GB",4*1024*1024*1024-1024)];
fn error()->std::io::Error {std::io::Error::last_os_error()}
fn invalid()->std::io::Error {std::io::Error::new(std::io::ErrorKind::InvalidData,"Unsupported archive or destination")}
fn wide(s:&OsStr)->Vec<u16> {s.encode_wide().chain(Some(0)).collect()}
fn safe_name(name:&[u8])->bool {
 !name.is_empty() && !matches!(name[0],b'/'|b'\\') && !name.iter().any(|b|*b<32 || *b==b':') && !name.split(|b|matches!(b,b'/'|b'\\')).any(|p| {
  if p.is_empty() {return false;}let base=p.split(|b|*b==b'.').next().unwrap().to_ascii_uppercase();
  p==b".." || matches!(p.last(),Some(b'.'|b' ')) || [b"CON".as_slice(),b"PRN",b"AUX",b"NUL"].contains(&base.as_slice()) || (base.len()==4 && (&base[..3]==b"COM" || &base[..3]==b"LPT") && (b'1'..=b'9').contains(&base[3]))
 })
}
struct Engines {seven:Option<PathBuf>,rar:Option<PathBuf>}
fn engines()->&'static Engines {static ENGINES:OnceLock<Engines>=OnceLock::new();ENGINES.get_or_init(|| {
 let find=|folder:&str,exe:&str|["ProgramFiles","ProgramFiles(x86)"].iter().filter_map(std::env::var_os).map(|p|PathBuf::from(p).join(folder).join(exe)).find(|p|p.is_file());
 Engines {seven:find("7-Zip","7z.exe"),rar:find("WinRAR","Rar.exe")}
})}
fn is_rar(path:&Path)->bool {path.extension().is_some_and(|e|e.eq_ignore_ascii_case("rar")||e.eq_ignore_ascii_case("r00"))}
fn is_archive(path:&Path)->bool {path.is_file() && path.extension().is_some_and(|e|["zip","rar","7z","001","r00"].iter().any(|v|e.eq_ignore_ascii_case(v)))}
fn unique(path:&Path,folder:bool)->std::io::Result<PathBuf> {
 let parent=path.parent().ok_or_else(invalid)?;let base=if folder {path.file_name()}else {path.file_stem()}.ok_or_else(invalid)?;
 for i in 0..1000 {let mut name=base.to_os_string();if i>0 {name.push(format!(" ({})",i+1));}
  if !folder {if let Some(ext)=path.extension() {name.push(".");name.push(ext);}}let output=parent.join(name);if !output.try_exists()? {return Ok(output);}
 }Err(invalid())
}
#[derive(Clone)]pub struct Plan {pub input:PathBuf,pub output:PathBuf,pub extract:bool,pub format:usize,pub level:usize,pub split:usize}
impl Plan {
 pub fn new(input:PathBuf)->std::io::Result<Self> {
  let input=fs::canonicalize(input)?;let extract=is_archive(&input);let parent=input.parent().ok_or_else(invalid)?;
  let name=if extract {input.file_stem()}else {input.file_name()}.ok_or_else(invalid)?;let mut name=name.to_os_string();if !extract {name.push(".zip");}
  let output=unique(&parent.join(name),extract)?;Ok(Self {input,output,extract,format:0,level:1,split:0})
 }
 pub fn change_format(&mut self) {if !self.extract {self.format=1-self.format;self.output.set_extension(if self.format==0 {"zip"}else {"rar"});if let Ok(output)=unique(&self.output,false) {self.output=output;}}}
 pub fn problem(&self)->Option<&'static str> {
  if self.extract {
   if engines().seven.is_some() || (is_rar(&self.input)&&engines().rar.is_some()) || self.input.extension().is_some_and(|e|e.eq_ignore_ascii_case("zip")) {return None;}return Some("Extraer este formato requiere 7-Zip");
  }
  if self.format==1 && engines().rar.is_none() {return Some("RAR requiere WinRAR instalado");}
  if self.format==0 && self.split>0 && engines().seven.is_none() {return Some("Dividir ZIP requiere 7-Zip");}
  if self.input.is_dir() && fs::canonicalize(self.output.parent()?).ok()?.starts_with(&self.input) {return Some("Elige un destino fuera de la carpeta original");}None
 }
}
struct JobDir(PathBuf);
impl JobDir {fn new(parent:&Path)->std::io::Result<Self> {for i in 0..1000 {let path=parent.join(format!(".gota-job-{}-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos(),i));match fs::create_dir(&path) {Ok(())=>return Ok(Self(path)),Err(e) if e.kind()==std::io::ErrorKind::AlreadyExists=>continue,Err(e)=>return Err(e)}}Err(invalid())}}
impl Drop for JobDir {fn drop(&mut self) {let _=fs::remove_dir_all(&self.0);}}
fn command(exe:&Path)->Command {let mut cmd=Command::new(exe);cmd.creation_flags(CREATE_NO_WINDOW|BELOW_NORMAL_PRIORITY_CLASS).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());cmd}
fn status(cmd:&mut Command)->std::io::Result<()> {if cmd.status()?.success() {Ok(())}else {Err(invalid())}}
fn validate_listing(exe:&Path,input:&Path)->std::io::Result<()> {
 let mut child=command(exe).args(["l","-slt","-ba","-sccUTF-8","--"]).arg(input).stdout(Stdio::piped()).spawn()?;let mut reader=BufReader::new(child.stdout.take().ok_or_else(invalid)?);let mut valid=true;
 loop {let mut line=String::new();let count=match reader.by_ref().take(65537).read_line(&mut line) {Ok(count)=>count,Err(e)=>{let _=child.kill();let _=child.wait();return Err(e);}};if count==0 {break;}
 if count>=65537 {valid=false;break;}
  let line=line.trim_end_matches(['\r','\n']);
  if let Some(path)=line.strip_prefix("Path = ") {if !safe_name(path.as_bytes()) {valid=false;break;}}
  if ["Symbolic Link = ","Hard Link = ","Copy Link = ","Reparse Point = "].iter().any(|key|line.strip_prefix(key).is_some_and(|v|!v.is_empty())) || line=="Alternate Stream = +" || line=="Encrypted = +" || line.strip_prefix("Attributes = ").is_some_and(|v|v.trim().starts_with('l')) {valid=false;break;}
 }
 if !valid {let _=child.kill();}drop(reader);if !child.wait()?.success() || !valid {return Err(invalid());}Ok(())
}
fn fallback_zip(input:&Path,output:&Path,extract:bool,level:usize,job:&JobDir)->std::io::Result<()> {
 let helper=job.0.join("zip-helper.exe");let mut file=OpenOptions::new().write(true).create_new(true).open(&helper)?;file.write_all(include_bytes!(concat!(env!("OUT_DIR"),"/gota-zip.exe")))?;drop(file);
 status(command(&helper).arg(if extract {"extract"}else {"zip"}).arg(input).arg(output).arg(level.to_string()))
}
fn archive(plan:&Plan)->std::io::Result<()> {
 if plan.level>=3 || plan.split>=PARTS.len() || plan.format>=2 || plan.problem().is_some() {return Err(invalid());}
 let parent=plan.output.parent().ok_or_else(invalid)?;if !safe_name(plan.output.file_name().ok_or_else(invalid)?.to_string_lossy().as_bytes()) {return Err(invalid());}
 let job=JobDir::new(parent)?;
 if plan.extract {
  if plan.output.try_exists()? {return Err(invalid());}
  if let Some(exe)=&engines().seven {validate_listing(exe,&plan.input)?;}
  fs::create_dir(&plan.output)?;
  let result=if let Some(exe)=&engines().seven {
   let mut out=OsString::from("-o");out.push(&plan.output);status(command(exe).args(["x","-y","-aoa","-bd","-bso0","-bsp0","-bse0"]).arg(out).arg("--").arg(&plan.input))
  } else if is_rar(&plan.input) {if let Some(exe)=&engines().rar {let mut out=plan.output.as_os_str().to_os_string();out.push("\\");status(command(exe).args(["x","-y","-o-","-inul","-p-","--"]).arg(&plan.input).arg(out))}else {Err(invalid())}}
  else {fallback_zip(&plan.input,&plan.output,true,plan.level,&job)};
  if result.is_err() {let _=fs::remove_dir_all(&plan.output);}return result;
 }
 let destination=job.0.join(if plan.format==0 {"payload.zip"}else {"payload.rar"});let part=PARTS[plan.split].1;let source=Path::new(".").join(plan.input.file_name().ok_or_else(invalid)?);
 if plan.format==1 {
  let exe=engines().rar.as_ref().ok_or_else(invalid)?;let mut cmd=command(exe);cmd.current_dir(plan.input.parent().ok_or_else(invalid)?).args(["a","-inul","-y","-mt1","-md4m"]).arg(["-m1","-m3","-m5"][plan.level]);if plan.input.is_dir() {cmd.arg("-r");}
 if part>0 {cmd.arg(format!("-v{part}b"));}status(cmd.arg("--").arg(&destination).arg(source))?;
 } else if let Some(exe)=&engines().seven {
  let mut cmd=command(exe);cmd.current_dir(plan.input.parent().ok_or_else(invalid)?).args(["a","-tzip","-y","-bd","-bso0","-bsp0","-bse0","-mmt=1"]).arg(["-mx=1","-mx=5","-mx=9"][plan.level]);if part>0 {cmd.arg(format!("-v{part}b"));}status(cmd.arg("--").arg(&destination).arg(source))?;
 } else {fallback_zip(&plan.input,&destination,false,plan.level,&job)?;}
 let stem=plan.output.file_stem().ok_or_else(invalid)?;let mut outputs=Vec::new();
 for entry in fs::read_dir(&job.0)? {let entry=entry?;let name=entry.file_name();let name=name.to_string_lossy();if let Some(suffix)=name.strip_prefix("payload") {let mut target=stem.to_os_string();target.push(suffix);let target=parent.join(target);if target.try_exists()? {return Err(invalid());}outputs.push((entry.path(),target));}}
 if outputs.is_empty() {return Err(invalid());}let mut published=Vec::new();
 for (source,target) in outputs {
  if unsafe {MoveFileW(wide(source.as_os_str()).as_ptr(),wide(target.as_os_str()).as_ptr())}==0 {for path in published {let _=fs::remove_file(path);}return Err(error());}published.push(target);
 }Ok(())
}
fn quote(argument:&OsStr)->Vec<u16> {
    let mut out=vec![34];let mut slashes=0;
    for c in argument.encode_wide() {if c==92 {slashes+=1;continue;}
        if c==34 {out.extend(std::iter::repeat_n(92,slashes*2+1));}else {out.extend(std::iter::repeat_n(92,slashes));}out.push(c);slashes=0;}
    out.extend(std::iter::repeat_n(92,slashes*2));out.push(34);out
}

// The normal-user worker owns file work; the elevated UI never extracts files itself.
// The desktop shell's own (non-elevated) token, to start things as the signed-in user rather than as admin.
unsafe fn shell_token()->std::io::Result<HANDLE> {
    let mut pid=0;GetWindowThreadProcessId(GetShellWindow(),&mut pid);
    let process=OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION,0,pid);if process.is_null() {return Err(error());}
    let mut token=null_mut();let opened=OpenProcessToken(process,TOKEN_QUERY|TOKEN_DUPLICATE,&mut token);CloseHandle(process);if opened==0 {return Err(error());}
    let mut primary=null_mut();let duplicated=DuplicateTokenEx(token,TOKEN_QUERY|TOKEN_DUPLICATE|TOKEN_ASSIGN_PRIMARY,null(),SecurityImpersonation,TokenPrimary,&mut primary);CloseHandle(token);if duplicated==0 {return Err(error());}
    Ok(primary)
}
// Opens a link in the person's default browser, as the normal user (not as Gota's admin process).
pub fn open_url(url:&str)->bool {
    unsafe {
        if let Ok(primary)=shell_token() {
            let mut dir=[0u16;260];let n=windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW(dir.as_mut_ptr(),260) as usize;
            let rundll=format!("{}\rundll32.exe",String::from_utf16_lossy(&dir[..n.min(260)]));
            let exe:Vec<u16>=rundll.encode_utf16().chain(Some(0)).collect();
            let mut line:Vec<u16>=format!("rundll32.exe url.dll,FileProtocolHandler {url}").encode_utf16().chain(Some(0)).collect();
            let mut startup:STARTUPINFOW=zeroed();startup.cb=size_of::<STARTUPINFOW>() as u32;let mut info:PROCESS_INFORMATION=zeroed();
            let ok=CreateProcessWithTokenW(primary,0,exe.as_ptr(),line.as_mut_ptr(),0,null(),null(),&startup,&mut info)!=0;CloseHandle(primary);
            if ok {CloseHandle(info.hThread);CloseHandle(info.hProcess);return true;}
        }
        // no separate shell token (UAC off): the shell's default handler for the link
        let (verb,target):(Vec<u16>,Vec<u16>)=("open".encode_utf16().chain(Some(0)).collect(),url.encode_utf16().chain(Some(0)).collect());
        windows_sys::Win32::UI::Shell::ShellExecuteW(null_mut(),verb.as_ptr(),target.as_ptr(),null(),null(),1) as isize>32
    }
}
pub fn run(plan:Plan)->std::io::Result<()> {
 let exe=std::env::current_exe()?;let action=OsString::from(if plan.extract {"extract"} else if plan.format==1 {"rar"} else {"zip"});let level=OsString::from(plan.level.to_string());let split=OsString::from(plan.split.to_string());
 let arguments=[exe.as_os_str(),OsStr::new("--archive"),&action,&level,&split,plan.input.as_os_str(),plan.output.as_os_str()];let mut line=Vec::new();for arg in arguments {if !line.is_empty() {line.push(32);}line.extend(quote(arg));}line.push(0);
    unsafe {
        let primary=shell_token()?;
        let mut startup:STARTUPINFOW=zeroed();startup.cb=size_of::<STARTUPINFOW>() as u32;let mut info:PROCESS_INFORMATION=zeroed();
        let exe:Vec<_>=exe.as_os_str().encode_wide().chain(Some(0)).collect();
        let launched=CreateProcessWithTokenW(primary,0,exe.as_ptr(),line.as_mut_ptr(),CREATE_NO_WINDOW|BELOW_NORMAL_PRIORITY_CLASS,null(),null(),&startup,&mut info);CloseHandle(primary);
        if launched==0 {return Err(error());}CloseHandle(info.hThread);WaitForSingleObject(info.hProcess,INFINITE);let mut code=1;GetExitCodeProcess(info.hProcess,&mut code);CloseHandle(info.hProcess);
        if code!=0 {return Err(invalid());}
    }Ok(())
}
pub fn worker()->Option<i32> {
 let args:Vec<_>=std::env::args_os().collect();if args.get(1)!=Some(&OsString::from("--archive")) {return None;}
 if args.len()!=7 {return Some(1);}let action=args[2].to_string_lossy();if !["zip","rar","extract"].contains(&action.as_ref()) {return Some(1);}
 let level=args[3].to_string_lossy().parse().unwrap_or(99);let split=args[4].to_string_lossy().parse().unwrap_or(99);
 let plan=Plan {input:PathBuf::from(&args[5]),output:PathBuf::from(&args[6]),extract:action=="extract",format:usize::from(action=="rar"),level,split};Some(if archive(&plan).is_ok() {0}else {1})
}
pub fn choose(owner:HWND)->Option<PathBuf> {
 use windows_sys::Win32::UI::Controls::Dialogs::*;
 unsafe {let mut name=vec![0u16;32768];let mut dialog:OPENFILENAMEW=zeroed();dialog.lStructSize=size_of::<OPENFILENAMEW>() as u32;dialog.hwndOwner=owner;dialog.lpstrFile=name.as_mut_ptr();dialog.nMaxFile=name.len() as u32;dialog.Flags=OFN_FILEMUSTEXIST|OFN_PATHMUSTEXIST|OFN_NOCHANGEDIR|OFN_EXPLORER;
 if GetOpenFileNameW(&mut dialog)==0 {return None;}let len=name.iter().position(|c|*c==0)?;Some(PathBuf::from(OsString::from_wide(&name[..len])))}
}
pub fn choose_output(owner:HWND,plan:&mut Plan,title:&str)->bool {
 use windows_sys::Win32::UI::Controls::Dialogs::*;
 unsafe {let mut name=vec![0u16;32768];let initial=wide(plan.output.file_name().unwrap_or_default());name[..initial.len()].copy_from_slice(&initial);
 let folder=wide(plan.output.parent().unwrap_or(Path::new(".")).as_os_str());let title=wide(OsStr::new(title));let filter=wide(OsStr::new(if plan.extract {"Folder\0*\0"}else {"ZIP\0*.zip\0RAR\0*.rar\0"}));
 let mut dialog:OPENFILENAMEW=zeroed();dialog.lStructSize=size_of::<OPENFILENAMEW>() as u32;dialog.hwndOwner=owner;dialog.lpstrFile=name.as_mut_ptr();dialog.nMaxFile=name.len() as u32;dialog.lpstrInitialDir=folder.as_ptr();dialog.lpstrTitle=title.as_ptr();dialog.lpstrFilter=filter.as_ptr();dialog.nFilterIndex=plan.format as u32+1;dialog.Flags=OFN_PATHMUSTEXIST|OFN_NOCHANGEDIR|OFN_EXPLORER;
 if GetSaveFileNameW(&mut dialog)==0 {return false;}let len=name.iter().position(|c|*c==0).unwrap_or(0);let mut output=PathBuf::from(OsString::from_wide(&name[..len]));
 if !plan.extract {plan.format=usize::from(dialog.nFilterIndex==2);output.set_extension(if plan.format==0 {"zip"}else {"rar"});}
 if let Ok(output)=unique(&output,plan.extract) {plan.output=output;true}else {false}}
}
#[cfg(test)]mod tests {
 use super::*;
 #[test]fn names_and_quotes_are_safe() {
  for path in [b"../x".as_slice(),b"C:/x",b"/root",b"folder/.. /x",b"CON.txt",b"a:stream"] {assert!(!safe_name(path));}
  assert!(safe_name("tinta ñ 空.txt".as_bytes()));assert_eq!(String::from_utf16(&quote(OsStr::new("a b\\"))).unwrap(),"\"a b\\\\\"");
 }
 #[test]fn extraction_rejects_a_traversal_entry_before_writing_outside_the_new_folder() {
  let root=std::env::current_dir().unwrap().join("target").join(format!("archive-unsafe-test-{}",std::process::id()));fs::create_dir_all(&root).unwrap();let name=b"../escape.txt";
  let mut local=vec![0u8;30];local[..4].copy_from_slice(&0x04034b50u32.to_le_bytes());local[4]=20;local[26..28].copy_from_slice(&(name.len() as u16).to_le_bytes());local.extend_from_slice(name);
  let offset=local.len() as u32;let mut central=vec![0u8;46];central[..4].copy_from_slice(&0x02014b50u32.to_le_bytes());central[4]=20;central[6]=20;central[28..30].copy_from_slice(&(name.len() as u16).to_le_bytes());central.extend_from_slice(name);
  let mut end=vec![0u8;22];end[..4].copy_from_slice(&0x06054b50u32.to_le_bytes());end[8]=1;end[10]=1;end[12..16].copy_from_slice(&(central.len() as u32).to_le_bytes());end[16..20].copy_from_slice(&offset.to_le_bytes());local.extend(central);local.extend(end);
  let input=root.join("unsafe.zip");fs::write(&input,local).unwrap();let plan=Plan::new(input.clone()).unwrap();assert!(archive(&plan).is_err());assert!(!plan.output.exists());
  let job=JobDir::new(&root).unwrap();let output=root.join("fallback");fs::create_dir(&output).unwrap();assert!(fallback_zip(&input,&output,true,1,&job).is_err());assert!(!root.join("escape.txt").exists());drop(job);fs::remove_dir_all(root).unwrap();
 }
 #[test]fn available_engines_create_split_archives_and_restore_unicode_files() {
  let root=std::env::current_dir().unwrap().join("target").join(format!("archive-parts-test-{}",std::process::id()));fs::create_dir_all(&root).unwrap();
  let input=root.join("tinta ñ 空.txt");fs::write(&input,b"Gota split test").unwrap();
  for format in 0..2 {
   if (format==0 && engines().seven.is_none()) || (format==1 && engines().rar.is_none()) {continue;}
   let output=root.join(if format==0 {"partes.zip"}else {"partes.rar"});let plan=Plan {input:input.clone(),output,extract:false,format,level:1,split:1};archive(&plan).unwrap();
   let first=fs::read_dir(&root).unwrap().map(|e|e.unwrap().path()).find(|p|p.is_file() && if format==0 {p.extension().is_some_and(|e|e=="001")}else {p.extension().is_some_and(|e|e=="rar")}).expect("Missing volume");
   let extraction=Plan::new(first).unwrap();archive(&extraction).unwrap();assert_eq!(fs::read(extraction.output.join(input.file_name().unwrap())).unwrap(),b"Gota split test");
  }fs::remove_dir_all(root).unwrap();
 }
 #[test]fn zip_engines_preserve_unicode_and_never_overwrite_existing_outputs() {
  let root=std::env::current_dir().unwrap().join("target").join(format!("archive-test-{}",std::process::id()));fs::create_dir_all(&root).unwrap();let input=root.join("tinta ñ — 空.txt");fs::write(&input,b"Gota zip test").unwrap();
  let plan=Plan::new(input.clone()).unwrap();archive(&plan).unwrap();assert!(archive(&plan).is_err());let extraction=Plan::new(plan.output.clone()).unwrap();archive(&extraction).unwrap();assert_eq!(fs::read(extraction.output.join(input.file_name().unwrap())).unwrap(),b"Gota zip test");
  let job=JobDir::new(&root).unwrap();let zip=root.join("fallback.zip");fallback_zip(&input,&zip,false,1,&job).unwrap();let destination=root.join("fallback");fs::create_dir(&destination).unwrap();let second=JobDir::new(&root).unwrap();fallback_zip(&zip,&destination,true,1,&second).unwrap();assert_eq!(fs::read(destination.join(input.file_name().unwrap())).unwrap(),b"Gota zip test");drop(job);drop(second);fs::remove_dir_all(root).unwrap();
 }
}
