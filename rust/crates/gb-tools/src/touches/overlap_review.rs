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
        let rest = shown.pose(index,None)?;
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
                    let pose = shown.pose(index, Some((&c.name,t)))?;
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
    }
    for (clip, result) in &mut output {
        result["events"]=json!(group(recipe,events.remove(clip).unwrap_or_default()));
        result["heightM"]=json!(height);
    }
    Ok(output)
}
