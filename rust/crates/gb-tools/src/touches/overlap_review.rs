//! The ordinary overlap check measures newly buried skin on the exported file.
//! It shares the contact geometry and intent of motion touch. The lower detail
//! levels are looked at only at peaks on the first, not over their whole clips.
use super::*;
use gb_motion::touch::ReviewRest;

#[derive(Default)]
struct Event {
    peak: Option<(f64, Reading)>,
    first: Option<f64>,
    last: f64,
    share: f64,
    broad: f64,
    separate: f64,
    at_end: bool,
}
impl Event {
    fn add(&mut self, t: f64, reading: Reading, interval: f64, end: bool, detached: bool) {
        let broad = reading.affected_share >= 0.10;
        let separate = detached && reading.affected_share >= 0.005;
        self.share = self.share.max(reading.affected_share);
        if broad { self.broad += interval; }
        if separate { self.separate += interval; }
        self.at_end |= end && (broad || separate);
        self.first.get_or_insert(t);
        self.last = t;
        if self.peak.as_ref().is_none_or(|(_, r)| reading.touch_limit.is_some().cmp(&r.touch_limit.is_some())
            .then(reading.depth.total_cmp(&r.depth)).is_gt()) {
            self.peak = Some((t, reading));
        }
    }
}

// Attached small parts should not multiply a single head-into-body finding.
// Keep actual pairs and their witnesses, never use grouping to change a reading.
fn group_side(recipe: &Recipe, name: &str) -> String {
    let stem = name.strip_suffix("_L").or_else(|| name.strip_suffix("_R")).unwrap_or(name);
    recipe.parts().iter().find(|p| p["uid"] == stem)
        .and_then(|p| j::s(p,"on")).unwrap_or(name).to_owned()
}

fn group(recipe: &Recipe, events: Vec<Value>) -> Vec<Value> {
    let mut groups: BTreeMap<[String; 2], Vec<Value>> = BTreeMap::new();
    for event in events {
        let mut key = [0, 1].map(|i| group_side(recipe, event["between"][i].as_str().unwrap()));
        key.sort();
        groups.entry(key).or_default().push(event);
    }
    groups.into_iter().map(|(key, mut rows)| {
        rows.sort_by(|a,b| crate::gates::ordinary_clip_warning(b).cmp(&crate::gates::ordinary_clip_warning(a))
            .then(b["depthOfHeight"].as_f64().unwrap().total_cmp(&a["depthOfHeight"].as_f64().unwrap())));
        let mut event = rows[0].clone();
        event["group"] = json!(key);
        event["witnesses"] = json!(rows);
        event
    }).collect()
}

// Use the same last applicable row as motion touch. Match the actual
// witnesses, not the entire region, so a bone/skin hold cannot excuse another
// contact elsewhere in that region.
fn allowed(said: &Said<'_>, l: &Level, clip: &str, t: f64, unit: f64, spots: [Spot;2]) -> Option<f64> {
    said.iter().rev().find(|(m, pairs)| m.on(clip,t) && pairs.iter().any(|s| {
        s[0].has(l,spots[0].face) && s[1].has(l,spots[1].face)
            || s[1].has(l,spots[0].face) && s[0].has(l,spots[1].face)
    })).map(|(m,_)| m.depth * unit)
}

pub(crate) fn run(path: &Path, recipe: &Recipe, clips: &[gb_motion::Clip], voxel: f64) -> Result<BTreeMap<String, Value>> {
    let (shown, _) = Shown::load(path, &Args::default())?;
    run_shown(&shown, recipe, clips, voxel, None)
}

/// Keep the already loaded levels for the pictures. No second overlap scan.
pub(crate) struct Inspection {
    shown: Shown,
    levels: Vec<Level>,
    color_groups: BTreeMap<String,String>,
    pub rows: BTreeMap<String, Value>,
}

pub(crate) fn inspect(glb: &[u8], recipe: &Recipe, clips: &[gb_motion::Clip], voxel: f64) -> Result<Inspection> {
    let shown = Shown::from_file(GlbAsset::load(glb)?)?;
    let mut levels=vec![];
    let rows=run_shown(&shown,recipe,clips,voxel,Some(&mut levels))?;
    // The same attached-part grouping used for reporting supplies visual
    // context (for example the separate snout of a named head).
    let color_groups=levels.iter().flat_map(|l|l.parts.iter().chain(l.groups.iter().map(|g|&g.0)))
        .map(|name|(name.clone(),group_side(recipe,name))).collect();
    Ok(Inspection { shown, levels, color_groups, rows })
}

fn run_shown(shown: &Shown, recipe: &Recipe, clips: &[gb_motion::Clip], voxel:f64,
    mut retain:Option<&mut Vec<Level>>) -> Result<BTreeMap<String,Value>> {
    let clip_names: Vec<_> = clips.iter().map(|c| c.name.clone()).collect();
    let (mut meant, _) = held(recipe, &clip_names);
    meant.extend(Meant::read(recipe)?);
    let mut output: BTreeMap<String, Value> = clips.iter().map(|c| (c.name.clone(), json!({"events": [], "coverage": []}))).collect();
    let mut peaks: BTreeMap<String, Vec<f64>> = BTreeMap::new();
    let mut events: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    let mut height = 0.;
    for index in 0..shown.levels() {
        let l = shown.level(index)?;
        if index == 0 { height = l.mesh.height(); }
        let enough = 1e-3 * height;
        let floor = voxel.min(0.01 * height);
        // No first-level problem means no lower-level poses are requested.
        if index > 0 && peaks.values().all(Vec::is_empty) {
            for c in clips {
                output.get_mut(&c.name).unwrap()["coverage"].as_array_mut().unwrap().push(json!({"lod":index,
                    "mesh":l.digest,"triangles":l.part.len(),"times":[],
                    "scope":"LOD0 overlap peaks only; none found","unmeasuredPairs":[]}));
            }
            if let Some(levels)=retain.as_deref_mut() {levels.push(l);}
            continue;
        }
        let patches = Patches::default();
        let sides: Vec<Side> = l.groups.iter().map(|g| Side { name: g.0.clone(), parts: g.1.clone(), bones: vec![] }).collect();
        let mut said: Said = vec![];
        let mut unclear = vec![];
        for m in &meant {
            let mut valid = vec![];
            for s in pairs(&l,&m.between[0],&m.between[1]).with_context(|| format!("{}/between",m.path))? {
                // Same applicability contract as named touch: overlapping
                // non-identical sides cannot define which pair is meant.
                let same = s[0].same(&s[1]);
                let shared = !same && (0..l.part.len()).any(|f| s[0].has(&l,f) && s[1].has(&l,f));
                let missing = s.iter().any(|side| !(0..l.part.len()).any(|f| side.has(&l,f)));
                if shared || missing { unclear.push((m,json!({"between":[s[0].name,s[1].name],"path":m.path,
                    "why":if shared {"the named sides share skin"} else {"a named side has no skin at this level"}}))); }
                else { valid.push(s); }
            }
            if !valid.is_empty() { said.push((m,valid)); }
        }
        let mut todo = vec![];
        for x in 0..sides.len() { for y in x..sides.len() { todo.push([sides[x].clone(), sides[y].clone()]); } }
        let (made, missed): (Vec<_>,Vec<_>) = todo.into_par_iter().map(|sides| {
            let pair = pair_up(&l,&patches,&sides,None);
            (sides,pair)
        }).partition(|(_, pair)| pair.is_ok());
        let built: Vec<_> = made.into_iter().map(|(s,p)| (s,p.ok().unwrap())).collect();
        let unmeasured: Vec<_> = missed.into_iter().map(|(s,p)| json!({"between":[s[0].name,s[1].name],"why":p.err().unwrap()})).collect();
        let rest = shown.geometry_pose(index,None)?;
        if built.len()>2 { rest.cross_all(&l.mesh); }
        let rest: Vec<ReviewRest> = built.par_iter().map(|(_,p)| p.review_rest(&l.mesh,&rest,enough)).collect();
        for c in clips {
            let (d, keys, _) = shown.times(&c.name)?;
            let looped = c.report["loop"] == true;
            let mut times: Vec<f64> = if index==0 { keys.into_iter().chain([0.,d]).collect() }
                else { peaks.get(&c.name).cloned().unwrap_or_default() };
            times.retain(|t| *t >= 0. && *t <= d && (!looped || *t < d - 1e-6));
            times.sort_by(f64::total_cmp);
            times.dedup_by(|a,b| (*a-*b).abs()<1e-6);
            let mut tracked: Vec<Event> = built.iter().map(|_| Event::default()).collect();
            for (chunk, ts) in times.chunks(32).enumerate() {
                let seen: Vec<Vec<_>> = ts.par_iter().map(|&t| {
                    let pose = shown.geometry_pose(index, Some((&c.name,t)))?;
                    if built.len()>2 { pose.cross_all(&l.mesh); }
                    let limit = |spots| allowed(&said,&l,&c.name,t,shown.unit,spots);
                    Ok(built.iter().enumerate().filter_map(|(i,(_,pair))| {
                        let reading=pair.measure_review(&l.mesh,&pose,enough,floor,&rest[i],if said.is_empty() { None } else { Some(&limit) });
                        (reading.depth >= floor.max(enough) || reading.touch_limit.is_some()).then_some((i,reading))
                    }).collect())
                }).collect::<Result<_>>()?;
                for (n,row) in seen.into_iter().enumerate() {
                    let i=chunk*32+n;
                    let t=times[i];
                    // Sampled interval estimates on the full key list only.
                    // Lower tiers are sparse, so never invent persistence.
                    let span=if index == 0 { times.get(i+1).copied().unwrap_or(d)-t } else { 0. };
                    let end=!looped && (d-t).abs()<1e-6;
                    for (k,reading) in row {
                        tracked[k].add(t,reading,span,end,!built[k].1.one_skin());
                    }
                }
            }
            for (k,e) in tracked.into_iter().enumerate() {
                let Some((t,reading))=e.peak else { continue };
                if index==0 { peaks.entry(c.name.clone()).or_default().push(t); }
                let names=&built[k].0;
                let places=reading.spots.map(|s| [0,1].map(|n| place(&l,s[n],reading.points[n],&names[n].name)));
                let bone=|n:usize| places.as_ref().and_then(|p| p[n]["bones"][0][0].as_str()).unwrap_or(&names[n].name).to_owned();
                let mut row=json!({"kind":"collision","metric":"exported touch maximum",
                    "between":[names[0].name,names[1].name],"bone":bone(0),"into":bone(1),
                    "lod":index,"mesh":l.digest,"peakTime":t,"from":e.first,"to":e.last,"depth":reading.depth,
                    "depthOfHeight":reading.depth/height,"affectedSurfaceShare":e.share,
                    "broadSampleSeconds":e.broad,"broadSampleShare":e.broad/d.max(1e-9),
                    "separatedSampleSeconds":e.separate,"separatedSampleShare":e.separate/d.max(1e-9),
                    "places":places,"out":reading.out,"crosses":reading.crosses,"estimate":reading.doubt});
                if let Some(limit) = reading.touch_limit { row["touchLimitM"]=json!(limit); row["beyondTouchM"]=json!(reading.depth-limit); }
                if e.at_end { row["atEnd"]=json!(true); }
                events.entry(c.name.clone()).or_default().push(row);
            }
            output.get_mut(&c.name).unwrap()["coverage"].as_array_mut().unwrap().push(json!({"lod":index,
                "mesh":l.digest,"triangles":l.part.len(),"times":times,
                "scope":if index==0 {"exported keys, endpoint when one-shot"} else {"LOD0 overlap peaks only; no persistence inferred"},
                "unmeasuredPairs":unmeasured,"unmeasuredIntent":unclear.iter().filter(|(m,_)| m.clips.is_empty() || m.clips.contains(&c.name)).map(|(_,v)|v).collect::<Vec<_>>() }));
        }
        if let Some(levels)=retain.as_deref_mut() {levels.push(l);}
    }
    for (clip, result) in &mut output {
        result["events"]=json!(group(recipe,events.remove(clip).unwrap_or_default()));
        result["heightM"]=json!(height);
    }
    Ok(output)
}

/// The same result assembly used by check and inspect. No new measurements.
pub(crate) fn combined_rows(clips: &[gb_motion::Clip], dense: &Value, mut actual: BTreeMap<String,Value>) -> Vec<Value> {
    clips.iter().map(|c| {
        let mut row=dense["clips"][&c.name].clone();
        let mut measured=actual.remove(&c.name).unwrap();
        row["events"].as_array_mut().unwrap().append(measured["events"].as_array_mut().unwrap());
        row["declaredFrames"]=row["frames"].take();
        row["declaredIntervals"]=row["sampleIntervals"].take();
        row["frames"]=json!(measured["coverage"][0]["times"].as_array().map_or(0,Vec::len));
        row["exportedReview"]=measured;
        row.as_object_mut().unwrap().retain(|k,_| !["joint","fused","collision","sampleIntervals"].contains(&k.as_str()));
        row
    }).collect()
}

/// Render input for the exact representative level and time. No new contact
/// measurement, and no invented sample cloud. The two saved spots identify
/// the actual witness triangles and their posed barycentric positions.
pub(crate) struct Picture {
    pub mesh: RenderMesh,
    pub colors: Vec<usize>,
    pub points: Vec<V3>,
    pub probes: [Option<usize>;2],
    pub out: Option<V3>,
}

impl Inspection {
    pub(crate) fn picture(&self,event:&Value) -> Result<Picture> {
        let index=event["lod"].as_u64().context("overlap witness level")? as usize;
        let l=self.levels.get(index).context("overlap witness level was not measured")?;
        ensure!(l.index==index && event["mesh"]==l.digest,"overlap witness mesh identity changed");
        let clip=event["clip"].as_str().context("overlap witness clip")?;
        let time=event["peakTime"].as_f64().context("overlap witness time")?;
        let From::File(g)=&self.shown.from else {bail!("overlap witness is not an exported mesh")};
        let scene=g.scene(index,Some(clip),time,false)?;
        let (positions,normals,indices)=one(&scene.meshes);
        ensure!(indices==l.mesh.indices && positions.len()==l.mesh.rest.len(),"overlap witness topology changed");
        let mut colors=vec![];
        for m in &scene.meshes {
            if m.colors.len()==m.positions.len() {colors.extend(&m.colors);}
            else {colors.extend([0.62,0.60,0.56].repeat(m.positions.len()/3));}
        }
        let mesh=RenderMesh {positions,normals,indices,colors,..Default::default()};
        let names=[0,1].map(|k|event["between"][k].as_str().unwrap_or(""));
        let side=|k:usize| -> Result<Side> {sides(l,names[k])?.into_iter().next().context("overlap witness side")};
        let sides=[side(0)?,side(1)?];
        let grouping=|name:&str|self.color_groups.get(name).map(String::as_str).unwrap_or("");
        let grouped=names.map(grouping);
        let bones=[event["bone"].as_str(),event["into"].as_str()].map(|n|n.and_then(|n|l.names.iter().position(|b|b==n)));
        let mut probes=[None,None];
        let mut points=vec![];
        let mut spots=[None,None];
        for k in 0..2 {
            let place=&event["places"][k];
            let Some(face)=place["triangle"].as_u64().map(|v|v as usize).filter(|&f|f<l.part.len()) else {continue};
            let Some(share)=j::v3(&place["share"]) else {continue};
            if !share.iter().all(|x|x.is_finite() && *x>=-1e-5 && *x<=1.00001) || (share.iter().sum::<f64>()-1.).abs()>1e-4 {continue}
            let spot=Spot{face,share};
            let at=l.mesh.at(&mesh.positions,spot);
            // The recorded point and its actual barycentric position should
            // agree up to place()'s display rounding. If not, omit that mark.
            if j::v3(&place["at"]).is_none_or(|q|len(sub(q,at))>1e-4) {continue}
            spots[k]=Some(spot);
            points.push(at);
            let corner=(0..3).max_by(|&a,&b|share[a].total_cmp(&share[b])).unwrap();
            probes[k]=Some(mesh.indices[3*face+corner] as usize);
        }
        let same=sides[0].same(&sides[1]);
        let mut colors=vec![2;mesh.positions.len()/3];
        for (v,c) in colors.iter_mut().enumerate() {
            let bone=lead(&l.joints[v],&l.weights[v]);
            // Actual measured regions have first claim. Also color their
            // named bones (skull and snout can be different regions).
            let a=sides[0].parts.contains(&l.own[v]) || sides[0].bones.contains(&(bone as u32));
            let b=sides[1].parts.contains(&l.own[v]) || sides[1].bones.contains(&(bone as u32));
            let g=grouping(&l.parts[l.own[v] as usize]);
            *c=if !same && a!=b {if a {0}else{1}}
                else if !same && grouped[0]!=grouped[1] && !g.is_empty() && g==grouped[0] {0}
                else if !same && grouped[0]!=grouped[1] && !g.is_empty() && g==grouped[1] {1}
                else if bones[0]!=bones[1] && Some(bone)==bones[0] {0}
                else if bones[0]!=bones[1] && Some(bone)==bones[1] {1}
                else {2};
        }
        // When both witnesses are on the very same region/bone, name the
        // actual two triangle patches, rather than pretend there are two parts.
        // One bone's skin folding into itself has no second part to color.
        // Split that skin between the two places, by which is nearer at rest.
        if let (true,[Some(a),Some(b)])=(same,spots) {
            if bones[0]==bones[1] {
                let near=[a,b].map(|s|l.mesh.at(&l.mesh.rest,s));
                for (v,c) in colors.iter_mut().enumerate() {
                    if Some(lead(&l.joints[v],&l.weights[v]))!=bones[0] || !sides[0].parts.contains(&l.own[v]) {continue}
                    let p=[0,1,2].map(|i|l.mesh.rest[3*v+i] as f64);
                    *c=(len(sub(p,near[1]))<len(sub(p,near[0]))) as usize;
                }
            }
            for (k,s) in [a,b].into_iter().enumerate() {
                for &v in &mesh.indices[s.face*3..s.face*3+3] {colors[v as usize]=k;}
            }
        }
        Ok(Picture {mesh,colors,points,probes,out:j::v3(&event["out"]).filter(|d|len(*d)>1e-9)})
    }
}
