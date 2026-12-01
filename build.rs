fn main() {
    println!("cargo:rerun-if-changed=src/zip_helper.cs");
    let output=std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("gota-zip.exe");
    let compiler=std::path::PathBuf::from(std::env::var_os("WINDIR").unwrap()).join("Microsoft.NET/Framework64/v4.0.30319/csc.exe");
    use std::os::windows::process::CommandExt;
    let status=std::process::Command::new(compiler).creation_flags(0x08000000)
        .args(["/nologo","/target:winexe","/optimize+","/r:System.IO.Compression.dll"])
        .arg(format!("/out:{}",output.display())).arg(std::env::current_dir().unwrap().join("src").join("zip_helper.cs")).status().expect("Cannot start the built-in C# compiler");
    assert!(status.success(),"Cannot build the ZIP fallback");
    println!("cargo:rerun-if-changed=gota.rc");
    println!("cargo:rerun-if-changed=gota.ico");
    embed_resource::compile("gota.rc", embed_resource::NONE).manifest_optional().unwrap();
}
