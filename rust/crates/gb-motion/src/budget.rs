//! Bounded aggregate motion planning. Estimates use the same selected clip
//! durations and source dependencies as recording, without allocating frames.
use anyhow::{ensure, Context, Result};
use gb_rig::Asset;
use serde_json::{json,Value};
use gb_core::diagnostic::{Diagnostic,pointer};

const MAX_KEYS: u64 = 4_000_000;
const MAX_BYTES: u64 = 768 * 1024 * 1024;
const MAX_COPY_DEPTH: usize = 128;

// Count dense bone rotation/translation/scale storage (40 bytes), a small
// per-bone allowance, and per-key serde report/travel plus clock overhead.
// Include shape weights, glide positions and settle pressure independently.
// This is a conservative working-set estimate, not a serialized file length.
#[derive(Clone, Copy)]
pub(crate) struct Cost { bytes_per_key: u64 }
impl Cost {
    pub(crate) fn new(asset: &Asset) -> Result<Self> {
        let bones=asset.bones.len() as u64;
        let shapes=asset.shapes.len().max(asset.layout.shapes.len()) as u64;
        let glides=asset.layout.glides.len() as u64;
        let pads=asset.layout.pads.len() as u64;
        Self::layout(bones, shapes, glides, pads)
    }
    fn layout(bones:u64,shapes:u64,glides:u64,pads:u64)->Result<Self> {
        let bytes_per_key= bones.checked_mul(48)
            .and_then(|n|n.checked_add(shapes.checked_mul(4)?))
            .and_then(|n|n.checked_add(glides.checked_mul(36)?))
            .and_then(|n|n.checked_add(pads.checked_mul(4)?))
            .and_then(|n|n.checked_add(192))
            .context("motion.clips: sample working-set estimate overflow")?;
        Ok(Self{bytes_per_key})
    }
    pub(crate) fn footprint(self, name:&str, duration:f64, keys:u64, marks:u64, dependencies:u64)->Result<Footprint>{
        ensure!(duration.is_finite()&&duration>0.,"motion.clips.{name}: clip duration must be finite and positive");
        let bytes=keys.checked_mul(self.bytes_per_key)
            .and_then(|n|n.checked_add(4096))
            .and_then(|n|n.checked_add(marks.checked_mul(128)?))
            .with_context(||format!("motion.clips.{name}: sample working-set estimate overflow"))?;
        let row=Footprint{duration,keys,marks,bytes,dependencies};
        let mut sum=Budget::default();
        sum.add(name,row)?;
        Ok(row)
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Footprint {
    pub(crate) duration:f64,
    pub(crate) keys:u64,
    pub(crate) marks:u64,
    bytes:u64,
    dependencies:u64,
}
impl Footprint {
    pub(crate) fn peak(self)->Result<u64>{
        self.bytes.checked_add(self.dependencies).context("motion.clips: dependency working-set estimate overflow")
    }
}

#[derive(Default)]
pub(crate) struct Budget { keys:u64, bytes:u64, dependencies:u64 }
impl Budget {
    pub(crate) fn add(&mut self,name:&str,row:Footprint)->Result<()>{
        self.keys=self.keys.checked_add(row.keys).context("motion.clips: aggregate key estimate overflow")?;
        self.bytes=self.bytes.checked_add(row.bytes).context("motion.clips: aggregate sample working-set estimate overflow")?;
        self.dependencies=self.dependencies.max(row.dependencies);
        let total=self.bytes.checked_add(self.dependencies).context("motion.clips: aggregate dependency working-set estimate overflow")?;
        if self.keys>MAX_KEYS || total>MAX_BYTES {
            return Err(Diagnostic::error("motion.aggregateBudget",name,format!("/motion/clips/{}",pointer(name)),
                "aggregate selected motion estimates exceed the resource limit",Some(json!({"keys":self.keys,"bytes":total})),
                json!({"type":"object","properties":{"keys":{"maximum":MAX_KEYS},"bytes":{"maximum":MAX_BYTES}}})).into());
        }
        Ok(())
    }
}

pub(crate) fn count(n:f64,name:&str)->Result<u64>{
    ensure!(n.is_finite()&&n>=0.&&n<=MAX_KEYS as f64,Diagnostic::error("motion.keyBudget",name,format!("/motion/clips/{}",pointer(name)),"estimated key count outside budget",Some(json!(n)),json!({"type":"number","minimum":0,"maximum":MAX_KEYS})));
    Ok(n.ceil() as u64)
}

pub(crate) fn direct_keys(name:&str,duration:f64,fps:f64,raw:&Value)->Result<u64>{
    // Sliding loop holds may require 64 subdivisions; plain direct clips
    // have the same rounded clock and two-frame minimum as record().
    let minimum=if raw["loop"]==true && raw["ops"].as_array().is_some_and(|v|!v.is_empty()){
        crate::anim::record::MIN_CYCLE_KEYS as f64
    }else{2.};
    count((duration*fps).round().max(minimum)+1.,name)
}

pub(crate) fn marks(raw:&Value,keys:u64)->Result<u64>{
    // Typed marks can occur between sampled keys. Firm hold boundaries are
    // sampled on the clock, so count each distinct clock key at most once.
    let ops=raw["ops"].as_array().map_or(0,Vec::len) as u64;
    if ops==0 {return Ok(0);}
    keys.checked_add(ops.checked_mul(2).context("motion.clips: marker estimate overflow")?)
        .context("motion.clips: marker estimate overflow")
}

pub(crate) fn blend(cost:Cost,name:&str,duration:f64,fps:f64,a:Footprint,b:Footprint,raw:&Value)->Result<Footprint>{
    let marks=a.marks.checked_add(b.marks)
        .and_then(|n|n.checked_add(raw["phasePairs"].as_array().map_or(0,Vec::len) as u64))
        .and_then(|n|n.checked_add(2))
        .context("motion.clips: blend marker estimate overflow")?;
    // Blend clock = grid union both source clocks and aligned markers.
    let keys=count((duration*fps).ceil().max(2.)+1.+a.keys as f64+b.keys as f64+marks as f64,name)?;
    // Both baked sources are live and cloned for the intent check.
    let dependencies=a.peak()?.checked_add(b.peak()?).and_then(|n|n.checked_mul(2))
        .context("motion.clips: blend source working-set estimate overflow")?;
    cost.footprint(name,duration,keys,marks,dependencies)
}

pub(crate) fn check_depth(recipe:&gb_core::Recipe,names:&[String])->Result<()>{
    let specs=&recipe.get("motion")["clips"];
    for name in names {
        let mut current=name.as_str();
        let mut depth=0;
        while let Some(next)=crate::reuse::source(&specs[current]){
            depth+=1;
            ensure!(depth<=MAX_COPY_DEPTH,"motion.clips.{name}.copy: dependency depth {depth} exceeds {MAX_COPY_DEPTH}; flatten the copy chain");
            current=next;
        }
    }
    Ok(())
}

/// Recheck the actual completed clock and generated channels before cloning
/// or postprocessing the complete set; do not allocate sample data here.
pub(crate) fn actual(asset:&Asset,clips:&[crate::Clip])->Result<()>{
    let mut acc=Budget::default();
    for c in clips {
        let bones=asset.bones.len().max(c.tracks.len().div_ceil(3)) as u64;
        let cost=Cost::layout(bones,asset.shapes.len().max(c.shapes.len()) as u64,
            asset.layout.glides.len().max(c.glides.len()) as u64,
            asset.layout.pads.len().max(c.settle_pressure.len()) as u64)?;
        let keys=c.times.len() as u64;
        let markers=gb_core::json::arr(&c.report,"events").len() as u64;
        let row=cost.footprint(&c.name,c.duration,keys,markers,0)?;
        acc.add(&c.name,row)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn many_one_minute_clips_are_counted_without_sample_allocation() {
        let cost=Cost::layout(12,8,0,0).unwrap();
        let keys=direct_keys("minute",60.,30.,&serde_json::json!({})).unwrap();
        assert_eq!(keys,1801);
        let row=cost.footprint("minute",60.,keys,0,0).unwrap();
        let mut b=Budget::default();
        for _ in 0..200 {b.add("minute",row).unwrap();}
        let err=(200..5000).find_map(|_|b.add("minute",row).err()).unwrap();
        let d=err.downcast_ref::<Diagnostic>().unwrap();
        assert_eq!((d.code,d.path.as_str()),("motion.aggregateBudget","/motion/clips/minute"));
        let r=d.received.as_ref().unwrap(); assert!(r["keys"].as_u64().unwrap()>4_000_000 || r["bytes"].as_u64().unwrap()>768*1024*1024);
        assert_eq!(d.allowed["properties"]["keys"]["maximum"],4_000_000);
        assert_eq!(d.allowed["properties"]["bytes"]["maximum"],768*1024*1024);
    }
    #[test]
    fn copy_and_blend_source_clocks_are_budgeted(){
        let cost=Cost::layout(12,4,0,0).unwrap();
        let source=cost.footprint("source",2.,61,5,0).unwrap();
        let even=crate::reuse::Copy::read("copy",&serde_json::json!({"copy":"source","length":3.})).unwrap();
        assert_eq!(even.budget_keys(source,30.,"copy").unwrap(),(61,5));
        let curved=crate::reuse::Copy::read("curve",&serde_json::json!({"copy":"source","timing":[[0.,0.],[1.,6.]]})).unwrap();
        let (keys,marks)=curved.budget_keys(source,30.,"curve").unwrap();
        assert!(keys>61&&marks>=15);
        let blended=blend(cost,"blend",2.,30.,source,source,&serde_json::json!({})).unwrap();
        assert!(blended.keys>=61*3&&blended.peak().unwrap()>source.peak().unwrap()*2);
    }
    #[test]
    fn endpoints_and_shape_slots_are_counted_and_overflow_refused(){
        let raw=serde_json::json!({"loop":true,"ops":[{}]});
        assert_eq!(direct_keys("short",0.1,30.,&raw).unwrap(),65);
        assert_eq!(direct_keys("still",0.1,30.,&serde_json::json!({})).unwrap(),4);
        assert!(Cost::layout(u64::MAX,0,0,0).is_err());
        let shapes=Cost::layout(1,1000,0,0).unwrap();
        let e=shapes.footprint("many shapes",60.,200_000,0,0).unwrap_err(); let d=e.downcast_ref::<Diagnostic>().unwrap();
        assert_eq!((d.code,d.path.as_str()),("motion.aggregateBudget","/motion/clips/many shapes"));
        assert_eq!(d.received.as_ref().unwrap()["keys"],200_000);
        assert!(d.received.as_ref().unwrap()["bytes"].as_u64().unwrap()>768*1024*1024);
    }
}
