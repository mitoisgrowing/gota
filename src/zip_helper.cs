using System;
using System.IO;
using System.IO.Compression;
using System.Text;
[assembly: System.Runtime.Versioning.TargetFramework(".NETFramework,Version=v4.8")]
static class GotaZip {
 static bool Safe(string name) {
  if (String.IsNullOrEmpty(name) || name[0]=='/' || name[0]=='\\' || name.IndexOf(':')>=0) return false;
  foreach(char c in name) if(c<32) return false;
  foreach(string p in name.Replace('\\','/').Split('/')) {
   if(p.Length==0) continue;
   if(p==".." || p.EndsWith(".") || p.EndsWith(" ")) return false;
   string b=p.Split('.')[0].ToUpperInvariant();
   if(b=="CON" || b=="PRN" || b=="AUX" || b=="NUL" || (b.Length==4 && (b.StartsWith("COM") || b.StartsWith("LPT")) && b[3]>='1' && b[3]<='9')) return false;
  }return true;
 }
 static void Add(ZipArchive zip,string source,string name,CompressionLevel level,int depth,ref int count) {
  if(depth>128 || ++count>100000) throw new IOException("Archive limit");
  if((File.GetAttributes(source)&FileAttributes.ReparsePoint)!=0) throw new IOException("Links are not archived");
  if(Directory.Exists(source)) {
   zip.CreateEntry(name.TrimEnd('/')+"/");
   foreach(string child in Directory.EnumerateFileSystemEntries(source)) Add(zip,child,name.TrimEnd('/')+"/"+Path.GetFileName(child),level,depth+1,ref count);
  } else {
   ZipArchiveEntry entry=zip.CreateEntry(name,level);
   DateTime time=File.GetLastWriteTime(source);if(time.Year>=1980 && time.Year<2108) entry.LastWriteTime=time;
   using(Stream output=entry.Open()) using(FileStream input=new FileStream(source,FileMode.Open,FileAccess.Read,FileShare.Read,65536,FileOptions.SequentialScan)) input.CopyTo(output,65536);
  }
 }
 static int Main(string[] args) {
  try {
   if(args.Length!=4) return 1;string action=args[0],input=Path.GetFullPath(args[1]),output=Path.GetFullPath(args[2]);
   if(action=="zip") {
    // shortcut: the framework has two compression speeds; install 7-Zip for three distinct levels.
    CompressionLevel level=args[3]=="0"?CompressionLevel.Fastest:CompressionLevel.Optimal;
    using(FileStream stream=new FileStream(output,FileMode.CreateNew,FileAccess.Write,FileShare.None,65536,FileOptions.SequentialScan))
    using(ZipArchive zip=new ZipArchive(stream,ZipArchiveMode.Create,false,Encoding.UTF8)) {int count=0;Add(zip,input,Path.GetFileName(input.TrimEnd('\\','/')),level,0,ref count);}
   } else if(action=="extract") {
    string prefix=output.TrimEnd('\\','/')+Path.DirectorySeparatorChar;
    using(FileStream stream=new FileStream(input,FileMode.Open,FileAccess.Read,FileShare.Read,65536,FileOptions.SequentialScan))
    using(ZipArchive zip=new ZipArchive(stream,ZipArchiveMode.Read,false,Encoding.GetEncoding(437))) {
     if(zip.Entries.Count>100000) throw new IOException("Archive limit");
     foreach(ZipArchiveEntry entry in zip.Entries) {
      if(!Safe(entry.FullName) || ((entry.ExternalAttributes>>16)&0xf000)==0xa000 || (entry.ExternalAttributes&0x400)!=0) throw new IOException("Unsafe path");
      string target=Path.GetFullPath(Path.Combine(prefix,entry.FullName.Replace('/',Path.DirectorySeparatorChar)));
      if(!target.StartsWith(prefix,StringComparison.OrdinalIgnoreCase)) throw new IOException("Unsafe path");
      if(entry.FullName.EndsWith("/") || entry.FullName.EndsWith("\\")) {Directory.CreateDirectory(target);continue;}
      Directory.CreateDirectory(Path.GetDirectoryName(target));
      using(Stream source=entry.Open()) using(FileStream dest=new FileStream(target,FileMode.CreateNew,FileAccess.Write,FileShare.None,65536,FileOptions.SequentialScan)) source.CopyTo(dest,65536);
      File.SetLastWriteTimeUtc(target,entry.LastWriteTime.UtcDateTime);
     }
    }
   } else return 1;return 0;
  } catch {return 2;}
 }
}
