//! Evidence-only comparison, selected only by GB_OVERLAP_REVIEW_ONLY=1.
//! Ordinary touch and check defaults are unchanged.
use super::*;

#[derive(Default)]
struct Event {
    peak: Option<(f64, Reading)>,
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
        if self.peak.as_ref().is_none_or(|(_, r)| reading.depth > r.depth) {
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

pub(crate) fn run(path: &Path, recipe: &Recipe, clips: &[gb_motion::Clip], voxel: f64) -> Result<BTreeMap<String, Value>> {
    let (shown, _) = Shown::load(path, &Args::default())?;
    let mut output: BTreeMap<String, Value> = clips.iter().map(|c| (c.name.clone(), json!({"events": [], "coverage": []}))).collect();
    let mut peaks: BTreeMap<String, Vec<f64>> = BTreeMap::new();
    let mut events: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    let mut height = 0.;
    for index in 0..shown.levels() {
        let l = shown.level(index)?;
        if index == 0 { height = l.mesh.height(); }
        let enough = 1e-3 * height;
        let floor = voxel.min(0.01 * height);
        let patches = Patches::default();
        let sides: Vec<Side> = l.groups.iter().map(|g| Side { name: g.0.clone(), parts: g.1.clone(), bones: vec![] }).collect();
        let mut todo = vec![];
        for x in 0..sides.len() { for y in x..sides.len() { todo.push([sides[x].clone(), sides[y].clone()]); } }
        let (made, missed): (Vec<_>,Vec<_>) = todo.into_par_iter().map(|sides| {
            let pair = pair_up(&l,&patches,&sides,None);
            (sides,pair)
        }).partition(|(_, pair)| pair.is_ok());
        let built: Vec<_> = made.into_iter().map(|(s,p)| (s,p.ok().unwrap())).collect();
        let unmeasured: Vec<_> = missed.into_iter().map(|(s,p)| json!({"between":[s[0].name,s[1].name],"why":p.err().unwrap()})).collect();
        for c in clips {
            let (d, keys, extra) = shown.times(&c.name)?;
            let looped = c.report["loop"] == true;
            let mut times: Vec<f64> = keys.iter().copied().chain([0.,d]).collect();
            if index == 0 {
                times.extend(keys.windows(2).map(|w| 0.5*(w[0]+w[1])));
                times.extend(extra);
            } else {
                times.extend(peaks.get(&c.name).into_iter().flatten().copied());
            }
            times.retain(|t| *t >= 0. && *t <= d && (!looped || *t < d - 1e-6));
            times.sort_by(f64::total_cmp);
            times.dedup_by(|a,b| (*a-*b).abs()<1e-6);
            let mut tracked: Vec<Event> = built.iter().map(|_| Event::default()).collect();
            for (chunk, ts) in times.chunks(32).enumerate() {
                let seen: Vec<Vec<_>> = ts.par_iter().map(|&t| {
                    let pose = shown.pose(index, Some((&c.name,t)))?;
                    if built.len()>2 { pose.cross_all(&l.mesh); }
                    Ok(built.iter().enumerate().filter_map(|(i,(_,pair))| {
                        let reading=pair.measure_review(&l.mesh,&pose,enough,floor);
                        (reading.depth >= floor.max(enough)).then_some((i,reading))
                    }).collect())
                }).collect::<Result<_>>()?;
                for (n,row) in seen.into_iter().enumerate() {
                    let i=chunk*32+n;
                    let t=times[i];
                    // Sampled interval estimates on the full grid only.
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
                    "lod":index,"mesh":l.digest,"peakTime":t,"depth":reading.depth,
                    "depthOfHeight":reading.depth/height,"affectedSurfaceShare":e.share,
                    "broadSampleSeconds":e.broad,"broadSampleShare":e.broad/d.max(1e-9),
                    "separatedSampleSeconds":e.separate,"separatedSampleShare":e.separate/d.max(1e-9),
                    "places":places,"out":reading.out,"crosses":reading.crosses,"estimate":reading.doubt});
                if e.at_end { row["atEnd"]=json!(true); }
                events.entry(c.name.clone()).or_default().push(row);
            }
            output.get_mut(&c.name).unwrap()["coverage"].as_array_mut().unwrap().push(json!({"lod":index,
                "mesh":l.digest,"triangles":l.part.len(),"times":times,
                "scope":if index==0 {"keys, middles, events, endpoint when one-shot"} else {"keys and LOD0 overlap peaks only; no persistence inferred"},
                "unmeasuredPairs":unmeasured}));
        }
    }
    for (clip, result) in &mut output {
        result["events"]=json!(group(recipe,events.remove(clip).unwrap_or_default()));
        result["heightM"]=json!(height);
    }
    Ok(output)
}

/// Render the exact measured GLB witness, not a new scan. Only for review runs,
/// excluded from paired check timings.
pub(crate) fn pictures(path: &Path, clipping: &Value, dir: &Path) -> Result<()> {
    let (shown, _) = Shown::load(path, &Args::default())?;
    let mut index = 0;
    for (clip, result) in clipping["clips"].as_object().into_iter().flatten() {
        for e in j::arr(result, "events").iter().filter(|e| e["metric"] == "exported touch maximum") {
            let Some(lod) = e["lod"].as_u64() else { continue };
            if e["places"].is_null() { continue; }
            let l = shown.level(lod as usize)?;
            ensure!(e["mesh"] == l.digest, "review picture mesh differs from measured GLB");
            let names = [0,1].map(|k| e["between"][k].as_str().unwrap().to_owned());
            let found = Found { names, clip: clip.clone(), level: lod as usize,
                peak:e["peakTime"].as_f64().unwrap(), wrong: None,
                row:json!({"worst":{"places":e["places"],"out":e["out"],"depthM":e["depth"]},"spans":[]})};
            index += 1;
            draw(&shown,&l,&found)?.save(&dir.join(format!("review-{index:03}.png")))?;
        }
    }
    Ok(())
}
