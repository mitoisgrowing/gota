use std::{collections::HashMap,mem::{size_of,zeroed},ptr::{null,null_mut},sync::mpsc,time::Duration};
use windows_sys::Win32::{Foundation::FILETIME,System::{Performance::*,ProcessStatus::*,SystemInformation::*,Threading::GetSystemTimes}};

#[derive(Clone,Copy,Debug,Default)]
pub struct Snapshot {
    pub total:u64,pub available:u64,pub standby:Option<u64>,pub commit:Option<(u64,u64)>,
    pub cpu:Option<f64>,pub gpu:Option<f64>,
}
impl Snapshot {
    pub fn ram_percent(&self)->Option<f64> {
        (self.total>0).then(|| 100.0*(1.0-self.available.min(self.total) as f64/self.total as f64))
    }
    pub fn advice(&self)->&'static str {
        if self.total==0 {return "Comprobando memoria";}
        let available=self.available as f64/self.total as f64;
        let commit=self.commit.is_some_and(|(used,limit)| limit>0 && used as f64/limit as f64>0.9);
        if commit {"Compromiso alto: revisa tus apps"}
        else if available<0.1 {"Poca RAM: revisa tus apps"}
        else if available<0.2 {"RAM ajustada: vigila el uso"}
        else {"RAM con margen"}
    }
}
fn cpu_delta(before:(u64,u64,u64),after:(u64,u64,u64))->Option<f64> {
    let total=after.1.checked_sub(before.1)?.checked_add(after.2.checked_sub(before.2)?)?;
    let idle=after.0.checked_sub(before.0)?;
    (total>0).then(|| 100.0*total.saturating_sub(idle) as f64/total as f64)
}
fn cpu_times()->Option<(u64,u64,u64)> {
    unsafe {
        let (mut idle,mut kernel,mut user):(FILETIME,FILETIME,FILETIME)=(zeroed(),zeroed(),zeroed());
        if GetSystemTimes(&mut idle,&mut kernel,&mut user)==0 {return None;}
        let value=|t:FILETIME| (t.dwHighDateTime as u64)<<32|t.dwLowDateTime as u64;
        Some((value(idle),value(kernel),value(user)))
    }
}
fn memory()->Snapshot {
    unsafe {
        let mut result=Snapshot::default();
        let mut status:MEMORYSTATUSEX=zeroed();status.dwLength=size_of::<MEMORYSTATUSEX>() as u32;
        if GlobalMemoryStatusEx(&mut status)!=0 {result.total=status.ullTotalPhys;result.available=status.ullAvailPhys;}
        let mut info:PERFORMANCE_INFORMATION=zeroed();
        if GetPerformanceInfo(&mut info,size_of::<PERFORMANCE_INFORMATION>() as u32)!=0 {
            result.commit=Some(((info.CommitTotal as u64).saturating_mul(info.PageSize as u64),
                                (info.CommitLimit as u64).saturating_mul(info.PageSize as u64)));
        }
        result
    }
}
fn busiest_engine(values:impl IntoIterator<Item=(String,f64)>)->Option<f64> {
    let mut engines=HashMap::<String,f64>::new();
    for (name,value) in values {
        if !value.is_finite() || value<0.0 {continue;}
        let Some((_,engine))=name.split_once("_luid_") else {continue;};
        let engine=engine.split("_engtype_").next().unwrap_or(engine);
        *engines.entry(engine.to_owned()).or_default()+=value;
    }
    engines.values().copied().reduce(f64::max).map(|v| v.clamp(0.0,100.0))
}
struct Counters {query:isize,standby:[isize;3],gpu:isize,buffer:Vec<u64>}
impl Counters {
    fn new()->Self {
        unsafe {
            let mut result=Self {query:0,standby:[0;3],gpu:0,buffer:Vec::new()};
            if PdhOpenQueryW(null(),0,&mut result.query)!=0 {result.query=0;return result;}
            let add=|path:&str| {
                let path:Vec<u16>=path.encode_utf16().chain(Some(0)).collect();let mut counter=0;
                if PdhAddEnglishCounterW(result.query,path.as_ptr(),0,&mut counter)==0 {counter} else {0}
            };
            result.standby=[add(r"\Memory\Standby Cache Core Bytes"),add(r"\Memory\Standby Cache Normal Priority Bytes"),add(r"\Memory\Standby Cache Reserve Bytes")];
            result.gpu=add(r"\GPU Engine(*)\Utilization Percentage");result
        }
    }
    fn value(counter:isize)->Option<f64> {
        if counter==0 {return None;}
        unsafe {
            let mut value:PDH_FMT_COUNTERVALUE=zeroed();
            if PdhGetFormattedCounterValue(counter,PDH_FMT_DOUBLE,null_mut(),&mut value)!=0 || value.CStatus>1 {return None;}
            let value=value.Anonymous.doubleValue;(value.is_finite() && value>=0.0).then_some(value)
        }
    }
    fn gpu(&mut self)->Option<f64> {
        if self.gpu==0 {return None;}
        unsafe {
            for _ in 0..2 {
                let (mut bytes,mut count)=(0,0);
                if PdhGetFormattedCounterArrayW(self.gpu,PDH_FMT_DOUBLE,&mut bytes,&mut count,null_mut())!=PDH_MORE_DATA || bytes==0 || bytes>8*1024*1024 {return None;}
                self.buffer.resize((bytes as usize).div_ceil(size_of::<u64>()),0);
                let items=self.buffer.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
                let status=PdhGetFormattedCounterArrayW(self.gpu,PDH_FMT_DOUBLE,&mut bytes,&mut count,items);
                if status==PDH_MORE_DATA {continue;}
                if status!=0 || count as usize*size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>()>self.buffer.len()*8 {return None;}
                let values=std::slice::from_raw_parts(items,count as usize).iter().filter_map(|item| {
                    if item.FmtValue.CStatus>1 || item.szName.is_null() {return None;}
                    let address=item.szName as usize;
                    let begin=self.buffer.as_ptr() as usize;let end=begin+self.buffer.len()*8;
                    if address<begin || address>=end || !address.is_multiple_of(2) {return None;}
                    let name=std::slice::from_raw_parts(item.szName,((end-address)/2).min(2048));
                    let n=name.iter().position(|&c|c==0)?;
                    Some((String::from_utf16_lossy(&name[..n]),item.FmtValue.Anonymous.doubleValue))
                });
                return busiest_engine(values);
            }
        }
        None
    }
    fn sample(&mut self)->Snapshot {
        let mut result=memory();
        if self.query!=0 && unsafe {PdhCollectQueryData(self.query)}==0 {
            result.standby=self.standby.iter().map(|&c| Self::value(c)).collect::<Option<Vec<_>>>()
                .and_then(|values| {let sum=values.iter().sum::<f64>();(sum.is_finite() && sum<=result.total as f64).then_some(sum as u64)});
            result.gpu=self.gpu();
        }
        result
    }
}
impl Drop for Counters {fn drop(&mut self) {if self.query!=0 {unsafe {PdhCloseQuery(self.query);}}}}

pub struct Session {pub receiver:mpsc::Receiver<Snapshot>,stop:mpsc::Sender<()>}
impl Session {
    pub fn start()->Self {
        let (tx,receiver)=mpsc::channel();let (stop,cancel)=mpsc::channel();
        std::thread::spawn(move || {
            let mut counters=Counters::new();let mut before=cpu_times();let mut ready=false;
            loop {
                let mut snapshot=counters.sample();let after=cpu_times();
                snapshot.cpu=if ready {before.zip(after).and_then(|(a,b)| cpu_delta(a,b))} else {None};before=after;
                if !ready {snapshot.gpu=None;ready=true;}
                if tx.send(snapshot).is_err() || cancel.recv_timeout(Duration::from_secs(1))!=Err(mpsc::RecvTimeoutError::Timeout) {break;}
            }
        });
        Self {receiver,stop}
    }
}
impl Drop for Session {fn drop(&mut self) {let _=self.stop.send(());}}

#[cfg(test)] mod tests {
    use super::*;
    #[test] fn cpu_accounts_for_kernel_including_idle() {
        assert_eq!(cpu_delta((100,200,100),(150,300,150)),Some(100.0*100.0/150.0));
        assert_eq!(cpu_delta((100,200,100),(100,200,100)),None);
        assert_eq!(cpu_delta((100,200,100),(0,0,0)),None);
    }
    #[test] fn gpu_groups_processes_per_engine_without_summing_independent_engines() {
        let values=[("pid_1_luid_A_phys_0_eng_0",30.0),("pid_2_luid_A_phys_0_eng_0",40.0),("pid_1_luid_A_phys_0_eng_1",50.0)];
        assert_eq!(busiest_engine(values.map(|(n,v)|(n.to_owned(),v))),Some(70.0));
        assert_eq!(busiest_engine([]),None);
        let aliases=[("pid_1_luid_A_phys_0_eng_0_engtype_3D#1",10.0),("pid_2_luid_A_phys_0_eng_0_engtype_3D",20.0)];
        assert_eq!(busiest_engine(aliases.map(|(n,v)|(n.to_owned(),v))),Some(30.0));
    }
    #[test] fn reusable_cache_does_not_make_available_memory_look_bigger() {
        let mut s=Snapshot {total:100,available:60,standby:Some(50),..Default::default()};
        assert_eq!(s.ram_percent(),Some(40.0));assert_eq!(s.advice(),"RAM con margen");
        s.available=15;assert_eq!(s.advice(),"RAM ajustada: vigila el uso");
        s.available=5;assert!(s.advice().contains("revisa"));
        s.available=60;s.commit=Some((95,100));assert!(s.advice().contains("revisa"));
    }
    #[test] #[ignore="Requires Windows performance providers"] fn live_sample() {
        let session=Session::start();let first=session.receiver.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(first.cpu.is_none() && first.gpu.is_none());
        let sample=session.receiver.recv_timeout(Duration::from_secs(5)).unwrap();
        eprintln!("{sample:?}");assert!(sample.total>0 && sample.available<=sample.total);
        assert!(sample.cpu.is_some_and(|v|(0.0..=100.0).contains(&v)));
    }
}
