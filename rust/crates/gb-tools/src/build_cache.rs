//! Best-effort, project-local memoization of completed build stages.
//! Keys describe their actual inputs, never an authored recipe field list.
use gb_game::{bake, lod, material::Coat};
use gb_core::{asset_io, file_access as fs};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{io::{self, Read as _, Write}, path::{Path, PathBuf}};

const QUOTA: u64 = 512 * 1024 * 1024;
const ENTRY: u64 = 256 * 1024 * 1024;
const HEADER: usize = 32;
const ENGINE: &str = env!("GB_ENGINE_DIGEST");

struct Key(Sha256);
impl Key {
    fn new(stage: &str) -> Self {
        let mut k = Self(Sha256::new());
        k.put(ENGINE.as_bytes());
        k.put(env!("GB_CACHE_BUILD").as_bytes());
        k.put(stage.as_bytes());
        k
    }
    fn put(&mut self, bytes: &[u8]) {
        self.0.update((bytes.len() as u64).to_le_bytes());
        self.0.update(bytes);
    }
    fn f32(&mut self, a: &[f32]) { self.put(&encode_f32(a)); }
    fn u32(&mut self, a: &[u32]) { self.put(&a.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<_>>()); }
    fn u16(&mut self, a: &[u16]) { self.put(&a.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<_>>()); }
    fn n(&mut self, x: usize) { self.put(&(x as u64).to_le_bytes()); }
    fn finish(self) -> String { format!("{:x}", self.0.finalize()) }
}
fn encode_f32(a: &[f32]) -> Vec<u8> { a.iter().flat_map(|x| x.to_le_bytes()).collect() }

/// Cache output is not an asset, only a disposable regular local file.
fn regular(p: &Path) -> bool { std::fs::symlink_metadata(p).is_ok_and(|m| m.is_file()) }
fn absent(p: &Path) -> bool { std::fs::symlink_metadata(p).is_err_and(|e| e.kind() == io::ErrorKind::NotFound) }
fn directory(p: &Path) -> bool { std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir()) }
fn dir() -> Option<PathBuf> {
    if std::env::var_os("GLOBBERATOR_CACHE").as_deref() == Some(std::ffi::OsStr::new("off")) { return None; }
    // Do not probe arbitrary paths or follow links for optional cache I/O.
    let root = if fs::scoped() { fs::project()? } else {
        std::env::var_os("GLOBBERATOR_PROJECT").map(PathBuf::from).or_else(|| std::env::current_dir().ok())?
    };
    let root = fs::canonicalize(root).ok()?;
    let hidden = root.join(".globberator");
    if !directory(&hidden) && !absent(&hidden) { return None; }
    fs::create_dir_all(&hidden).ok()?;
    if !directory(&hidden) {return None}
    let ignore=hidden.join(".gitignore");
    if absent(&ignore) && fs::write_new(&ignore,b"*\n").is_err() && !regular(&ignore) {return None}
    let dir = hidden.join("build-cache");
    if !directory(&dir) && !absent(&dir) { return None; }
    fs::create_dir_all(&dir).ok()?;
    directory(&dir).then_some(dir)
}
fn seal(key: &str, data: &[u8]) -> [u8;32] {
    let mut h=Sha256::new(); h.update(key.as_bytes()); h.update(data); h.finalize().into()
}
fn get<T>(dir: &Path, key: &str, decode: impl FnOnce(&[u8]) -> Option<T>) -> Option<T> {
    let p=dir.join(format!("{key}.bin"));
    let checked=std::fs::symlink_metadata(&p).ok()?;
    if !checked.is_file() { return None; }
    // Touch the same open file that supplied the verified bytes, not a path
    // that a competing writer may already have replaced or removed.
    #[cfg(not(windows))]
    let file=fs::open(&p).ok()?;
    #[cfg(windows)]
    let file={
        use std::os::windows::fs::OpenOptionsExt;
        // SetFileTime needs write-attributes access; read-only cache entries
        // can still be reused. Do not open a final-component reparse point.
        let mut opts=std::fs::OpenOptions::new();
        opts.read(true).write(true).custom_flags(0x00200000); // FILE_FLAG_OPEN_REPARSE_POINT
        let at=fs::path(&p,false).ok()?;
        if at != fs::path(&p,true).ok()? { return None; }
        opts.open(&p).or_else(|_|opts.write(false).open(&p)).ok()?
    };
    let actual=file.metadata().ok()?;
    if !actual.is_file() { return None; }
    #[cfg(unix)] {
        use std::os::unix::fs::MetadataExt;
        if checked.dev()!=actual.dev() || checked.ino()!=actual.ino() { return None; }
    }
    if !regular(&p) { return None; }
    asset_io::check_size(&p,actual.len(),ENTRY).ok()?;
    let mut bytes=Vec::new();
    bytes.try_reserve_exact(actual.len() as usize).ok()?;
    (&file).take(ENTRY+1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64>ENTRY { return None; }
    let (tag,payload)=bytes.split_at_checked(HEADER)?;
    if tag != seal(key,payload) { return None; }
    let value=decode(payload)?;
    // A verified, usable hit counts as recent use. A read-only cache or a
    // filesystem without timestamp support must still work.
    let _=file.set_modified(std::time::SystemTime::now());
    Some(value)
}
fn entry(p: &Path) -> bool {
    p.file_name().and_then(|n|n.to_str()).and_then(|n|n.strip_suffix(".bin"))
        .is_some_and(|n| n.len()==64 && n.bytes().all(|c| c.is_ascii_hexdigit()))
}

/// Hold a kernel-backed lock for quota enforcement and a single staging file.
/// Readers only see committed files; a stopped writer cannot retain the lock.
fn put(dir: &Path, key: &str, data: &[u8]) -> io::Result<()> {
    let size=(data.len() as u64).checked_add(HEADER as u64).ok_or_else(||io::Error::other("entry too large"))?;
    if size>ENTRY { return Err(io::Error::other("entry too large")); }
    let lock=dir.join("writer.lock");
    if !regular(&lock) && !absent(&lock) { return Err(io::Error::other("cache lock is not a regular file")); }
    fs::path(&lock,true)?;
    let lock=std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(lock)?;
    lock.try_lock().map_err(|_|io::Error::other("another cache writer"))?;
    let temp=dir.join("pending");
    if regular(&temp) { fs::remove_file(&temp)?; } else if !absent(&temp) { return Err(io::Error::other("cache staging path is not a regular file")); }
    let dest=dir.join(format!("{key}.bin"));
    if !regular(&dest) && !absent(&dest) { return Err(io::Error::other("cache entry is not a regular file")); }
    // Reclaim least recently used completed entries first. Count stale/corrupt entries too.
    // Evict before staging so even concurrent processes cannot exceed the quota.
    let mut entries=vec![];
    let mut total=0u64;
    for e in fs::read_dir(dir)? {
        let e=e?;
        if entry(&e.path()) && e.file_type()?.is_file() {
            let m=e.metadata()?; total=total.saturating_add(m.len());
            entries.push((m.modified()?,e.path(),m.len()));
        }
    }
    entries.sort();
    for (_,p,n) in entries {
        if total.saturating_add(size)<=QUOTA { break; }
        fs::remove_file(p)?; total=total.saturating_sub(n);
    }
    if total.saturating_add(size)>QUOTA { return Err(io::Error::other("cache full")); }
    let publish=(||{
        let file=fs::create_new(&temp)?;
        let mut w=asset_io::writer(file,&dest,ENTRY);
        w.write_all(&seal(key,data))?;
        w.write_all(data)?;
        w.flush()?;
        drop(w);
        fs::rename(&temp,&dest)
    })();
    if publish.is_err() && regular(&temp) { let _=fs::remove_file(&temp); }
    publish
}
fn status(out: &mut Value, state: &str, reason: &str) { *out=json!({"state":state,"reason":reason}); }
fn store(dir: &Path,key:&str,data:&[u8],out:&mut Value) {
    let replaced=regular(&dir.join(format!("{key}.bin")));
    if put(dir,key,data).is_ok() { status(out,"miss",if replaced {"stored, replacing an existing entry"} else {"new inputs stored"}); }
    else { status(out,"miss","not stored (unavailable, busy, full or entry too large)"); }
}

// Fixed-width, length-framed little endian vectors; validate lengths before
// allocating or indexing. JSON is used only for small existing report objects.
fn blob(out:&mut Vec<u8>,bytes:&[u8]) { out.extend((bytes.len() as u64).to_le_bytes()); out.extend(bytes); }
struct Read<'a>(&'a [u8]);
impl<'a> Read<'a> {
    fn n(&mut self)->Option<usize> { let (n,rest)=self.0.split_at_checked(8)?; self.0=rest; u64::from_le_bytes(n.try_into().ok()?).try_into().ok() }
    fn blob(&mut self)->Option<&'a [u8]> { let n=self.n()?; let (a,b)=self.0.split_at_checked(n)?; self.0=b; Some(a) }
    fn f32(&mut self,n:usize)->Option<Vec<f32>> {
        let b=self.blob()?; if b.len()!=n.checked_mul(4)? {return None}
        b.chunks_exact(4).map(|a| {let x=f32::from_le_bytes(a.try_into().ok()?);x.is_finite().then_some(x)}).collect()
    }
    fn u32(&mut self,n:usize)->Option<Vec<u32>> {
        let b=self.blob()?;if b.len()!=n.checked_mul(4)? {return None}
        Some(b.chunks_exact(4).map(|a|u32::from_le_bytes(a.try_into().unwrap())).collect())
    }
    fn u16(&mut self,n:usize)->Option<Vec<u16>> {
        let b=self.blob()?;if b.len()!=n.checked_mul(2)? {return None}
        Some(b.chunks_exact(2).map(|a|u16::from_le_bytes(a.try_into().unwrap())).collect())
    }
    fn value(&mut self)->Option<Value> { let b=self.blob()?; if b.len()>1024*1024 {return None} serde_json::from_slice(b).ok() }
}
fn lod_key(d:&lod::Dense,targets:&[usize],resolution:u32,padding:Option<u32>,cover:&[gb_rig::CoverPiece],hard_limit:bool)->String {
    let mut k=Key::new("lod-v1");
    k.f32(d.positions);k.f32(d.normals);k.u32(d.indices);k.u16(d.skin_index);k.f32(d.skin_weight);
    k.n(usize::from(d.locked.is_some()));
    if let Some(locked)=d.locked {k.put(&locked.iter().map(|b|u8::from(*b)).collect::<Vec<_>>());}
    k.n(d.shapes.len());for sh in &d.shapes {k.put(&sh.iter().flatten().flat_map(|x|x.to_le_bytes()).collect::<Vec<_>>());}
    k.u32(&d.rings.on);k.n(d.rings.sets.len());for set in &d.rings.sets {k.u16(set);}
    k.n(d.rings.rows.len());for r in &d.rings.rows {k.n(r.bone);k.n(r.nth);k.n(r.of);k.put(&r.apart.to_le_bytes());k.put(&r.around.to_le_bytes());}
    k.n(targets.len());for &t in targets {k.n(t);}
    k.n(resolution as usize);k.n(usize::from(padding.is_some()));if let Some(p)=padding {k.n(p as usize);}
    if !cover.is_empty() {
        k.n(usize::from(hard_limit));
        k.n(cover.len());
        for p in cover {
            k.n(p.vertices.start);k.n(p.vertices.end);k.n(p.indices.start);k.n(p.indices.end);
            for i in p.host {k.n(i);}
            for w in p.barycentric {k.put(&w.to_le_bytes());}
            for v in p.root {k.put(&v.to_le_bytes());}
            k.n(p.region as usize);
        }
    }
    k.finish()
}
fn encode_lods(lods:&[lod::Lod],atlas:&lod::Atlas)->Option<Vec<u8>> {
    let info=atlas.info.to_string();
    let size=lods.iter().try_fold(HEADER.checked_add(8)?.checked_add(info.len())?,|n,l| {
        // Two counts, nine framed arrays, and every actual serialized byte.
        n.checked_add(88)?.checked_add(l.positions.len().checked_add(l.normals.len())?
            .checked_add(l.uvs.len())?.checked_add(l.skin_weight.len())?
            .checked_add(l.indices.len())?.checked_add(l.source.len())?.checked_add(l.group.len())?.checked_mul(4)?)?
            .checked_add(l.skin_index.len().checked_mul(2)?)?.checked_add(l.rings.len())
    })?;
    if size>ENTRY as usize {return None}
    let mut out=Vec::with_capacity(size-HEADER);
    blob(&mut out,info.as_bytes());
    for l in lods {
        out.extend((l.source.len() as u64).to_le_bytes());out.extend((l.indices.len() as u64).to_le_bytes());
        for a in [&l.positions,&l.normals,&l.uvs,&l.skin_weight] {blob(&mut out,&encode_f32(a));}
        for a in [&l.indices,&l.source,&l.group] {blob(&mut out,&a.iter().flat_map(|x|x.to_le_bytes()).collect::<Vec<_>>());}
        blob(&mut out,&l.skin_index.iter().flat_map(|x|x.to_le_bytes()).collect::<Vec<_>>());
        blob(&mut out,&l.rings.iter().map(|b|u8::from(*b)).collect::<Vec<_>>());
    }
    Some(out)
}
fn decode_lods(data:&[u8],d:&lod::Dense,targets:&[usize],resolution:u32,padding:Option<u32>)->Option<(Vec<lod::Lod>,lod::Atlas)> {
    let mut r=Read(data);let info=r.value()?;
    let pad=padding.unwrap_or_else(||(resolution as f64/256.).round().max(2.) as u32);
    if !info.is_object() || info["resolution"]!=resolution || info["padding"]!=pad {return None}
    let mut lods=vec![];
    for _ in targets {
        let n=r.n()?;let ni=r.n()?;
        if n==0 || ni%3!=0 {return None}
        let positions=r.f32(n.checked_mul(3)?)?; let normals=r.f32(n.checked_mul(3)?)?;
        let uvs=r.f32(n.checked_mul(2)?)?;let skin_weight=r.f32(n.checked_mul(4)?)?;
        let indices=r.u32(ni)?;let source=r.u32(n)?;let group=r.u32(n)?;
        let skin_index=r.u16(n.checked_mul(4)?)?;
        let rs=r.blob()?;if rs.len()!=if d.rings.on.is_empty(){0}else{d.rings.rows.len()} || rs.iter().any(|b|*b>1) {return None}
        if indices.iter().any(|x|*x as usize>=n) || source.iter().any(|x|*x as usize>=d.positions.len()/3) ||
            group.iter().any(|x|*x as usize>=d.positions.len()/3) {return None}
        for (i,&v) in source.iter().enumerate() {
            let v=v as usize;
            if positions[3*i..3*i+3]!=d.positions[3*v..3*v+3] ||
                skin_index[4*i..4*i+4]!=d.skin_index[4*v..4*v+4] ||
                skin_weight[4*i..4*i+4]!=d.skin_weight[4*v..4*v+4] {return None}
        }
        lods.push(lod::Lod{positions,normals,uvs,indices,skin_index,skin_weight,source,group,tangents:vec![],rings:rs.iter().map(|b|*b!=0).collect()});
    }
    r.0.is_empty().then_some((lods,lod::Atlas{info,unwrap_ms:0}))
}
pub(crate) fn lods(d:&lod::Dense,targets:&[usize],resolution:u32,padding:Option<u32>,fresh:bool,out:&mut Value)->anyhow::Result<(Vec<lod::Lod>,lod::Atlas)> {
    cover_lods(d,targets,resolution,padding,fresh,out,&[],true)
}
pub(crate) fn cover_lods(d:&lod::Dense,targets:&[usize],resolution:u32,padding:Option<u32>,fresh:bool,out:&mut Value,cover:&[gb_rig::CoverPiece],hard_limit:bool)->anyhow::Result<(Vec<lod::Lod>,lod::Atlas)> {
    lod::validate_texture_size(resolution as usize)?;
    if let Some(p)=padding {lod::validate_padding(resolution as usize,p)?;}
    let Some(dir)=(!fresh).then(dir).flatten() else {status(out,"bypass","cache disabled, fresh rebuild, or unavailable");return lod::build_cover_lods_with_budget(d,targets,resolution,padding,cover,hard_limit)};
    let key=lod_key(d,targets,resolution,padding,cover,hard_limit);
    if let Some(v)=get(&dir,&key,|b|decode_lods(b,d,targets,resolution,padding)) {status(out,"hit","actual inputs match");return Ok(v)}
    let (l,a)=lod::build_cover_lods_with_budget(d,targets,resolution,padding,cover,hard_limit)?;
    if let Some(bytes)=encode_lods(&l,&a) {store(&dir,&key,&bytes,out);}
    else {status(out,"miss","entry too large");}
    Ok((l,a))
}

fn bake_key(d:&bake::DenseRef,low:&lod::Lod,size:usize,rays:usize,roughness:f64,coat:Option<&Coat>)->String {
    let mut k=Key::new("maps-v1");
    k.f32(d.positions);k.f32(d.normals);k.f32(d.colors);k.u32(d.indices);k.u32(d.surface);
    // Keep uncovered assets' cache identity exactly as before. Covered
    // assets change shading with the partition and LOD0 source mapping.
    if d.has_cover() {k.put(b"cover-host-v1");k.n(d.host);k.n(d.host_vertices);k.u32(&low.source);}
    k.f32(&low.positions);k.f32(&low.normals);k.f32(&low.uvs);k.u32(&low.indices);k.f32(&low.tangents);
    k.n(size);k.n(rays);k.put(&roughness.to_le_bytes());k.n(usize::from(coat.is_some()));
    if let Some(c)=coat {c.bake_identity(|bytes|k.put(bytes));}
    k.finish()
}
fn encode_maps(m:&bake::Maps,coat:Option<&Coat>)->Option<Vec<u8>> {
    let mut stats=m.stats.clone();stats.as_object_mut().unwrap().remove("timingsMs");
    let stats=stats.to_string();
    // Coat::resolve changes report annotations only. Keep the exact annotations;
    // the coat itself (including mask validation) was freshly built.
    let annot=coat.map(|c|c.report["layers"].as_array().unwrap().iter().map(|r|r["texelsAcross"].clone()).collect::<Vec<_>>());
    let annot=json!(annot).to_string();
    let size=HEADER.checked_add(40)?.checked_add(stats.len())?.checked_add(annot.len())?
        .checked_add(m.normal.len())?.checked_add(m.color.len())?.checked_add(m.orm.len())?;
    if size>ENTRY as usize {return None}
    let mut out=Vec::with_capacity(size-HEADER);
    blob(&mut out,stats.as_bytes());blob(&mut out,annot.as_bytes());
    for a in [&m.normal,&m.color,&m.orm] {blob(&mut out,a);}
    Some(out)
}
fn decode_maps(data:&[u8],size:usize,coat:Option<&mut Coat>)->Option<bake::Maps> {
    let mut r=Read(data);let mut stats=r.value()?;let annot=r.value()?;
    if !stats.is_object() || !["texels","coverage","primaryRayMisses","closestPointRecoveries","unmappedTexels","missRate","cage"].iter().all(|k|stats[*k].as_f64().is_some_and(f64::is_finite)) {return None}
    let n=size.checked_mul(size)?.checked_mul(4)?;
    let normal=r.blob()?;let color=r.blob()?;let orm=r.blob()?;
    if !r.0.is_empty() || [normal,color,orm].iter().any(|b|b.len()!=n) {return None}
    if let Some(c)=coat {
        let a=annot.as_array()?;let rows=c.report["layers"].as_array_mut()?;
        if rows.len()!=a.len() || a.iter().any(|v|!v.is_null()&&!v.as_f64().is_some_and(f64::is_finite)) {return None}
        for (row,v) in rows.iter_mut().zip(a) {if !v.is_null(){row["texelsAcross"]=v.clone();}}
    } else if !annot.is_null() {return None}
    stats["timingsMs"]=json!({"bvh":0,"ao":0,"bin":0,"rasterAndShade":0,"dilate":0,"pack":0});
    Some(bake::Maps{size,normal:normal.to_vec(),color:color.to_vec(),orm:orm.to_vec(),stats})
}
pub(crate) fn maps(d:&bake::DenseRef,low:&lod::Lod,size:usize,rays:usize,roughness:f64,mut coat:Option<&mut Coat>,fresh:bool,out:&mut Value)->anyhow::Result<bake::Maps> {
    lod::validate_texture_size(size)?;
    bake::validate_ao_work(d.positions.len()/3, rays)?;
    d.validate()?;
    let Some(dir)=(!fresh).then(dir).flatten() else {status(out,"bypass","cache disabled, fresh rebuild, or unavailable");return bake::bake_maps(d,low,size,rays,roughness,coat)};
    let key=bake_key(d,low,size,rays,roughness,coat.as_deref());
    if let Some(m)=get(&dir,&key,|b|decode_maps(b,size,coat.as_deref_mut())) {status(out,"hit","actual inputs match");return Ok(m)}
    let m=bake::bake_maps(d,low,size,rays,roughness,coat.as_deref_mut())?;
    // Avoid allocating oversized entries the store would reject.
    if let Some(bytes)=encode_maps(&m,coat.as_deref()) {store(&dir,&key,&bytes,out);}
    else {status(out,"miss","entry too large");}
    Ok(m)
}
