//! Console projection only. The saved reports remain the measurement authority.
//! Do not turn a diagnostic into a gate or make an unmeasured check pass.
use gb_core::json as j;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};

fn num(v: &Value, k: &str) -> f64 { v[k].as_f64().unwrap_or(0.).abs() }
fn ratio(value: f64, limit: f64) -> f64 { if limit > 0. { value / limit } else { value } }
fn short(x:f64)->String {
    let n=gb_core::round_sig(x,3);
    if n.is_finite(){n.to_string()}else{x.to_string()}
}
fn text(v: &Value) -> String {
    if let Some(s)=v.as_str(){return s.into();}
    if v.is_null(){return "unknown".into();}
    if let Some(x)=v.as_f64().filter(|_| !v.is_i64() && !v.is_u64()){return short(x);}
    v.to_string()
}
fn describe(v: &Value, keys: &[&str]) -> String {
    keys.iter().filter(|&&k| !v[k].is_null() && v[k].as_str()!=Some(""))
        .map(|&k| format!("{k} {}",text(&v[k]))).collect::<Vec<_>>().join(", ")
}
// Convert only measurements whose reader declares metres. Dense recipe-unit
// overlap depths, raw shape weights, angular/linear rates, and ratios stay in
// their own units; the saved evidence and ranking still use the raw numbers.
fn quantity(v:&Value, units:Option<&str>)->Option<String>{
    if v.is_null(){return None;}
    if let Some(x)=v.as_f64(){
        if units==Some("m"){return Some(format!("{} mm",short(x*1000.)));}
        return Some(match units{Some(u)=>format!("{} {u}",text(v)),None=>text(v)});
    }
    Some(text(v))
}
fn metres(v:&Value)->Option<String>{v.as_f64().map(|x|format!("{} mm",short(x*1000.)))}
fn measure(r:&Value,k:&str)->Option<String>{
    let units=match k {
        "slide"|"sink"|"thirdDepthM"|"surfaceGapM"|"loopGap"|"shapeGap"=>Some("m"),
        "depth" if r["metric"]=="exported touch maximum"=>Some("m"),
        "depth"=>r["depthUnits"].as_str(),
        "drift"=>r["driftUnits"].as_str(),
        "value"=>r["valueUnits"].as_str().or_else(||r["units"].as_str()),
        "maxExcess"|"tolerance"=>r["excessUnits"].as_str().or_else(||(r["driftUnits"]=="m").then_some("m")),
        "orientationGapDegrees"|"peakBendDeg"=>Some("deg"),
        _=>None,
    };
    quantity(&r[k],units).map(|v|format!("{k} {v}"))
}
fn measures(r:&Value,keys:&[&str])->String{
    keys.iter().filter_map(|k|measure(r,k)).collect::<Vec<_>>().join(", ")
}
fn chain_place(a:&Value)->String {
    let mut label=a["chain"].as_str().unwrap_or("unknown ownership").to_owned();
    if let Some(depth)=metres(&a["depth"]){label.push_str(&format!(": {depth}"));}
    if a["worstKey"].is_number(){label.push_str(&format!(" at key {} s",text(&a["worstKey"])));}
    else if a["worstTime"].is_number(){label.push_str(&format!(" at {} s",text(&a["worstTime"])));}
    label
}
fn place_with(r: &Value, chains:bool) -> String {
    let mut s=describe(r,&["clip","between","foot","bone","chain","joint","piece","name","layer","link","region","source","path","mesh","lod","time","peakTime","worstKey","worstTime","interval"]);
    let nested=describe(&r["detail"],&["foot","bone","mesh","lod","time","peakTime","slideTime","sinkTime"]);
    if !nested.is_empty(){if !s.is_empty(){s.push_str(", ");}s.push_str(&nested);}
    if chains {
        let affected=j::arr(r,"affectedChains");
        if !affected.is_empty(){
            let names=affected.iter().map(chain_place).collect::<Vec<_>>();
            if !s.is_empty(){s.push_str(", ");}
            s.push_str(&format!("affected chains {}",names.join(", ")));
        }
    }
    if s.is_empty() {"export".into()} else {s}
}
fn place(r:&Value)->String{place_with(r,true)}
fn detail(r: &Value) -> String {
    let keys=["depth","depthOfHeight","slide","sink","drift","thirdDepthM","value","maxExcess","tolerance","areaRatio","stretchRatio","volume","folded","gap","loopGap","orientationGapDegrees","peakBendDeg","limitsDeg","count"];
    let mut numbers=measures(r,&keys);
    let nested=measures(&r["detail"],&keys);
    if !nested.is_empty(){if !numbers.is_empty(){numbers.push_str(", ");}numbers.push_str(&nested);}
    // Exported-overlap look is just another rendering of the pair, depth,
    // time and LOD already here. Keep any other authored reason or correction.
    let why=["look","reason","note","detail","error"].iter()
        .filter(|&&k|k!="look"||r["source"]!="clipping"||r["metric"]!="exported touch maximum")
        .find_map(|k|r[*k].as_str()).or_else(||r["detail"]["error"].as_str()).unwrap_or("");
    match (numbers.is_empty(),why.is_empty()) {
        (false,false)=>format!("{numbers}; {why}"),
        (false,true)=>numbers,
        (true,false)=>why.into(),
        (true,true)=>"See measured details in report.".into(),
    }
}
fn fix(r: &Value) -> String {
    if let Some(s)=r["fix"].as_str().or_else(||r["next"].as_str()) { return s.into(); }
    let code=r["code"].as_str().unwrap_or("");
    match r["source"].as_str().or_else(||r["kind"].as_str()).unwrap_or("") {
        "clipping" | "collision" => "Adjust the named parts or pose; use motion touch to see the intersection before changing it.",
        "deformation" | "compression" | "stretch" | "fold" => "Review the named skin and pose with motion deform; adjust weighting, geometry or joint movement.",
        "rom" => "Review this joint with rom; adjust its geometry, weights or declared range.",
        "buried" => "Review the named piece at rest and in motion; move it out if it should be visible.",
        "material" => "Increase the detail's size or texture resolution if it needs to show.",
        "object" => "Review this object's skin weights and attachment.",
        "slide" | "glide" | "layer" | "link" | "soft" => "Inspect the named attachment or motion at the shown time; revise its geometry or movement.",
        "ground" | "slip" | "planted feet neither slide nor sink" => "Review the planted support at the stated time; adjust the pose/contact path.",
        "keyPenetration" | "betweenKeyCrossing" | "skin stays above the floor" => "Raise or retime the named affected chain at the shown time; check nearby keys and ground intent.",
        "doubledRoot" => "Review exported root travel and local pose displacement; remove duplicate travel.",
        "reversedAxis" | "jointLimit" => "Revise the joint's actual movement or declared axis/range.",
        "loop closure" => "Match endpoints if the clip should loop; otherwise mark it as a one-shot.",
        "detachedPieces" => "Review the named detached geometry and fix attachments that are not intentional.",
        "clipName" => "Give the clip a unique name in the exported file.",
        _ if code=="motion.frozenTrunk" => "Review the explicitly flexible body during the planted action; author the intended trunk movement or correct the flexibility declaration.",
        _ if code=="motion.tailExcursion" => "Review the trailing chain excursion and adjust its authored movement or secondary dynamics.",
        _ if code.contains("Seam") => "Review motion across the loop boundary and match the pose and its rate of change.",
        _ if code.contains("joint") => "Review the named joint's actual channel and declared authority, then correct and export again.",
        _ if code.starts_with("reference.") => "Inspect the named reference comparison before changing the measured region or reference declaration.",
        _ => "Review the named finding and its saved measurement before editing.",
    }.into()
}
fn magnitude(r:&Value)->f64 {
    // Severity precedes magnitude. Prefer a measured excess relative to its
    // threshold or body size; no new acceptance threshold is applied here.
    let mut m=num(r,"depthOfHeight").max(num(r,"reachOfHeight"));
    for k in ["depth","drift","gap","volume","folded","stretchRatio","value","maxExcess","thirdDepthM","peakBendDeg"] {m=m.max(num(r,k));}
    if let Some(a)=r["areaRatio"].as_f64(){m=m.max((1.-a).max(0.));}
    if r["tolerance"].is_number(){m=m.max(ratio(num(r,"maxExcess").max(num(r,"drift")),num(r,"tolerance")));}
    if r["detail"].is_object(){m=m.max(magnitude(&r["detail"]));}
    m
}
fn sev(r:&Value)->&str { if r["blocking"]==true || r["severity"]=="error" {"error"} else {"warning"} }

// Only these known repeated measurements get grouped. Do not group merely
// because two rendered rows have the same message, or compare seam units.
struct Group {
    key:String,
    worst:f64,
    clip:String,
    clips:BTreeSet<String>,
    bones:BTreeSet<String>,
    lods:BTreeSet<u64>,
    chains:BTreeMap<Option<String>,(u8,Option<u64>,Value)>,
}
fn level(s:&str)->u8{match s{"error"=>0,"warning"=>1,_=>2}}
fn pair(r:&Value)->Option<[&str;2]>{
    let a=r["between"].as_array()?;
    if a.len()!=2{return None;}
    let mut p=[a[0].as_str()?,a[1].as_str()?];p.sort_unstable();Some(p)
}
fn pair_kind(r:&Value)->Value{
    // Same named part pair can have distinct bone pairs within one region,
    // different measurement units, or different authored contact limits.
    json!([r["code"],r["kind"],r["metric"],r["betweenBones"],r["declaration"],
        r["touchLimitM"],r["depthUnits"],r["units"],r["depthInterpretation"],r["issue"],r["path"],r["fix"],r["next"]])
}
impl Group {
    fn of(r:&Value,gate:Option<&str>,severity:&str)->Option<Self>{
        let nested=&r["detail"];
        let clip=r["clip"].as_str().or_else(||nested["clip"].as_str()).filter(|c|!c.is_empty())?;
        let raw=if nested["thirdDepthM"].is_number(){nested}else{r};
        let affected=j::arr(raw,"affectedChains");
        let floor=raw["thirdDepthM"].is_number() &&
            (gate==Some("planted feet neither slide nor sink")||r["kind"]=="skin stays above the floor");
        let audit=matches!(r["kind"].as_str(),Some("keyPenetration"|"betweenKeyCrossing"))
            && r["interval"].is_array() && r["lod"].is_number() && r["depth"].is_number();
        let seam=matches!(r["code"].as_str(),Some("motion.velocitySeam"|"motion.angularVelocitySeam"))
            && r["bone"].is_string() && r["value"].is_number();
        let overlap=r["source"]=="clipping" && r["kind"]=="collision" && r["depth"].is_number() && pair(r).is_some();
        let key=if floor || audit {
            if raw["lod"].as_u64().is_none(){return None;}
            let identity=if affected.is_empty(){json!([raw["chain"],raw["bone"]])}else{Value::Null};
            // The whole-skin metric is already one peak per clip/LOD. Audit
            // rows are occurrences, not clips: distinct intervals stay apart.
            // The floor gate generates its fix with the peak time in it;
            // keep that fix on the winning row, not as a grouping identity.
            let custom_fix=raw["fix"].as_str().filter(|s| !(floor && s.starts_with("Raise the body or change the pose there. If ")));
            json!([if floor{"whole floor"}else{"audit floor"},gate,clip,r["kind"],
                raw["grounded"],raw["assumed"],raw["groundTimes"],raw["region"],raw["foot"],
                raw["interval"],raw["depthUnits"],identity,custom_fix,raw["next"]])
        }else if seam {
            json!(["seam",gate,clip,r["code"],r["units"],r["fix"],r["next"]])
        }else if overlap {
            json!(["pair",gate,pair(r),pair_kind(r)])
        }else{return None;};
        let worst=if floor{num(raw,"thirdDepthM")}else if seam{num(r,"value")}else{num(r,"depth")};
        let mut g=Self{key:key.to_string(),worst,clip:clip.into(),clips:BTreeSet::from([clip.into()]),
            bones:BTreeSet::new(),lods:BTreeSet::new(),chains:BTreeMap::new()};
        if let Some(l)=raw["lod"].as_u64(){g.lods.insert(l);}
        if seam {g.bones.insert(r["bone"].as_str()?.into());}
        for a in affected {g.chain(level(severity),raw["lod"].as_u64(),a.clone());}
        if overlap {
            // The overlap check already retains group witnesses. Mention
            // additional levels only of this exact pair/problem/intent,
            // not a different child part grouped with the same parent.
            for w in j::arr(r,"witnesses") {
                if pair(w)==pair(r) && pair_kind(w)==pair_kind(r) && crate::gates::ordinary_clip_warning(w) {
                    if let Some(l)=w["lod"].as_u64(){g.lods.insert(l);}
                }
            }
        }
        Some(g)
    }
    fn chain(&mut self,severity:u8,lod:Option<u64>,a:Value){
        let name=a["chain"].as_str().map(str::to_owned);
        let time=|v:&Value|v["worstKey"].as_f64().or_else(||v["worstTime"].as_f64()).unwrap_or(f64::INFINITY);
        let worse=self.chains.get(&name).is_none_or(|(lev,old_lod,old)|
            severity.cmp(lev).then(num(old,"depth").total_cmp(&num(&a,"depth")))
                .then(time(&a).total_cmp(&time(old))).then(lod.cmp(old_lod)).is_lt());
        if worse{self.chains.insert(name,(severity,lod,a));}
    }
    fn absorb(&mut self,other:Group){
        self.clips.extend(other.clips);self.bones.extend(other.bones);self.lods.extend(other.lods);
        for (_, (severity,lod,a)) in other.chains{self.chain(severity,lod,a);}
    }
    fn annotate(self,row:&mut Value,severity:u8){
        let mut at=text(&row["where"]);
        if self.lods.len()>1 {
            let names=self.lods.iter().map(|l|format!("LOD{l}")).collect::<Vec<_>>();
            at.push_str(&format!(", affected levels {}",names.join(", ")));
        }
        if self.clips.len()>1 {
            let others=self.clips.iter().filter(|c|c.as_str()!=self.clip.as_str()).map(String::as_str).collect::<Vec<_>>();
            let names=others.iter().take(4).copied().collect::<Vec<_>>().join(", ");
            if others.len()<=4 && names.chars().count()<=100 {
                at.push_str(&format!(", {} other affected clip{}: {names}",others.len(),if others.len()==1{""}else{"s"}));
            }else{at.push_str(&format!(", {} other affected clips (see report)",others.len()));}
        }
        if self.bones.len()>1 {
            let n=self.bones.len()-1;at.push_str(&format!(", {n} other affected bone{}",if n==1{""}else{"s"}));
        }
        if !self.chains.is_empty(){
            let mut chains=self.chains.values().collect::<Vec<_>>();
            chains.sort_by(|(la,_,a),(lb,_,b)|la.cmp(lb).then(num(b,"depth").total_cmp(&num(a,"depth"))));
            let names=chains.into_iter().map(|(lev,lod,a)|{
                let mut s=chain_place(a);
                if self.lods.len()>1 {if let Some(l)=lod{s.push_str(&format!(" (LOD{l})"));}}
                if *lev!=severity{s.push_str(if *lev==0{" (error)"}else if *lev==1{" (warning)"}else{" (unmeasured)"});}
                s
            }).collect::<Vec<_>>();
            at.push_str(&format!(", affected chains {}",names.join(", ")));
        }
        row["where"]=json!(at);
    }
}
struct Issue { level:u8, score:f64, gate:Option<String>, row:Value, group:Option<Group> }
#[derive(Default)]
struct Review { rows:Vec<Issue>, seen:BTreeSet<String> }
impl Review {
    fn add(&mut self, severity:&str, score:f64, gate:Option<&str>, what:&str, where_:String, how:String, next:String) {
        self.add_grouped(severity,score,gate,what,where_,how,next,None);
    }
    fn add_grouped(&mut self, severity:&str, score:f64, gate:Option<&str>, what:&str, where_:String, how:String, next:String, group:Option<Group>) {
        let bounded=|s:String,n:usize| if s.chars().count()>n {format!("{}… (see report)",s.chars().take(n).collect::<String>())}else{s};
        let row=json!({"severity":severity,"what":what,
            "where":if where_.is_empty(){"export".into()}else{where_},
            "howBad":if how.is_empty(){"Measured failure; see the saved report.".into()}else{bounded(how,450)},
            "fix":bounded(next,300)});
        // Grouped candidates carry exact (unrounded) measurements and metadata.
        // Merge them after gate fallback, rather than dropping a chain or LOD
        // just because its displayed row rounds to the same text.
        if group.is_some() || self.seen.insert(row.to_string()) {
            self.rows.push(Issue{level:level(severity),score,gate:gate.map(str::to_owned),row,group});
        }
    }
    fn observation(&mut self,r:&Value,gate:Option<&str>,severity:&str) {
        let what=r["code"].as_str().or_else(||r["kind"].as_str()).or_else(||r["source"].as_str()).or(gate).unwrap_or("Review finding");
        let group=Group::of(r,gate,severity);
        self.add_grouped(severity,magnitude(r),gate,what,place_with(r,group.is_none()),detail(r),fix(r),group);
    }
    fn compact(&mut self){
        // Same-problem grouping precedes the existing worst-finding cap, so
        // duplicates do not crowd out a separate problem or failed gate.
        let mut kept:Vec<Issue>=vec![];
        let mut by_key:BTreeMap<String,usize>=BTreeMap::new();
        for mut issue in self.rows.drain(..){
            let Some(g)=issue.group.as_ref() else {kept.push(issue);continue;};
            let key=g.key.clone();
            if let Some(&i)=by_key.get(&key){
                let best=&mut kept[i];
                let depth=issue.group.as_ref().unwrap().worst.total_cmp(&best.group.as_ref().unwrap().worst);
                if issue.level<best.level || (issue.level==best.level &&
                    (depth.is_gt() || (depth.is_eq() && issue.row.to_string()<best.row.to_string()))) {
                    std::mem::swap(best,&mut issue);
                }
                best.group.as_mut().unwrap().absorb(issue.group.take().unwrap());
            }else{by_key.insert(key,kept.len());kept.push(issue);}
        }
        for issue in &mut kept{
            if let Some(g)=issue.group.take(){g.annotate(&mut issue.row,issue.level);}
        }
        self.rows=kept;
    }
    fn gates(&mut self,gates:&Value) {
        for g in gates.as_array().into_iter().flatten() {
            let name=g["gate"].as_str().unwrap_or("check");
            let d=&g["detail"];
            let before=self.rows.len();
            // These are actual failing rows only; do not echo the corresponding
            // matrix of passed clips, feet, pieces or poses.
            if name=="planted feet neither slide nor sink" {
                for (clip,feet) in d["clips"].as_object().into_iter().flatten(){
                    for (foot,r) in feet.as_object().into_iter().flatten().filter(|(_,r)|r["pass"]==false){
                        let severity=if r["blocking"]==false{"warning"}else{"error"};
                        let mut at=format!("{clip}, {foot}");
                        let mut measured=vec![];
                        for (k,t) in [("slide","slideTime"),("sink","sinkTime")]{
                            if let Some(v)=metres(&r[k]) {
                                if r[t].is_number(){at.push_str(&format!(", {k} at {} s",text(&r[t])));}
                                let limit=metres(&d["tolerance"][k]).map(|v|format!(" (limit {v})")).unwrap_or_default();
                                measured.push(format!("{k} {v}{limit}"));
                            }
                        }
                        let s=ratio(num(r,"slide"),num(&d["tolerance"],"slide")).max(ratio(num(r,"sink"),num(&d["tolerance"],"sink")));
                        let how=if r["measured"]==false {format!("support unmeasured; missing markers {}",text(&r["missingMarkers"]))}
                            else if measured.is_empty(){r["note"].as_str().unwrap_or("See measured details in report.").into()}
                            else{measured.join(", ")};
                        let next=if r["measured"]==false{"Restore the required support markers and recheck."}else{"Adjust the planted foot path or pose at the shown time; recheck ground contact."};
                        self.add(severity,s,Some(name),"planted foot contact",at,how,next.into());
                    }
                }
                for r in j::arr(&d["wholeMeshGround"],"clips").iter().filter(|r|r["pass"]==false){
                    let severity=if r["assumed"]==true{"warning"}else{"error"};
                    let group=Group::of(r,Some(name),severity);
                    let how=if r["error"].is_string(){text(&r["error"])}else{
                        let mut how=metres(&r["thirdDepthM"]).map(|v|format!("{v} below floor")).unwrap_or_default();
                        if let Some(limit)=metres(&d["wholeMeshGround"]["limitM"]){how.push_str(&format!(" (limit {limit})"));}
                        if r["belowVertices"].is_number(){how.push_str(&format!(", {} vertices below",text(&r["belowVertices"])));}
                        how
                    };
                    self.add_grouped(severity,ratio(num(r,"thirdDepthM"),num(&d["wholeMeshGround"],"limitM")),Some(name),
                        "skin below floor",place_with(r,group.is_none()),how,
                        r["fix"].as_str().unwrap_or("Review the ground contact at this pose; adjust the body/limb height or declared ground intent.").into(),group);
                }
                for (clip,r) in d["supportClassification"].as_object().into_iter().flatten().filter(|(_,r)|r["status"]=="unmeasured"){
                    self.add("unmeasured",0.,Some(name),"support coverage",clip.clone(),r["note"].as_str().unwrap_or("support contact timing or markers unavailable").into(),"Identify the actual support markers and review contact." .into());
                }
            }
            if g["pass"]!=false {continue;}
            match name {
                "valid GLB" => {
                    let messages=j::arr(d,"messages");
                    let msg=messages.iter().find(|m|m.as_str().is_some_and(|s|s.to_ascii_lowercase().starts_with("error"))).or(messages.first());
                    self.add("error",num(d,"errors"),Some(name),name,"exported GLB".into(),
                        format!("{} errors; {}",text(&d["errors"]),msg.map(text).unwrap_or_else(||text(&d["imports"]))),"Correct the reported export error and export again.".into());
                    for r in j::arr(d,"findings"){self.observation(r,Some(name),"error");}
                }
                "clips exist and loop endpoints match" => {
                    for k in ["missing","unplayable"] {
                        for clip in j::arr(d,k){self.add("error",1.,Some(name),"required clip unavailable",text(clip),k.into(),"Author/export the requested playable clip.".into());}
                    }
                    for (clip,r) in d["clips"].as_object().into_iter().flatten().filter(|(_,r)|r["pass"]==false){
                        let score=ratio(num(r,"loopGap").max(num(r,"shapeGap")),num(d,"tolerance"))
                            .max(ratio(num(r,"orientationGapDegrees"),num(d,"orientationToleranceDegrees"))).max(ratio(num(r,"axisScaleGap"),num(d,"axisScaleTolerance")));
                        self.add("error",score,Some(name),"loop seam",format!("{clip}: {}",describe(r,&["loopGapBone","orientationGapBone","axisScaleGapBone","shapeGapShape"])),
                            measures(r,&["loopGap","orientationGapDegrees","axisScaleGap","shapeGap"]),"Match the clip's first and last pose and shape weights, or declare it a one-shot.".into());
                    }
                    for r in j::arr(d,"jointLimits"){self.observation(r,Some(name),"error");}
                    if d["jointLimitReason"].is_string(){self.add("error",1.,Some(name),"joint motion contract","exported rig".into(),text(&d["jointLimitReason"]),"Correct the declared joint contract or actual local channels; rebuild.".into());}
                }
                "no detached or missing geometry" => {
                    for r in j::arr(d,"lods").iter().filter(|r|r["triangles"]==0 || !j::arr(r,"detachedPieces").is_empty() || !j::arr(r,"brokenObjects").is_empty() || !j::arr(r,"missingObjects").is_empty()){
                        let count=j::arr(r,"detachedPieces").len()+j::arr(r,"brokenObjects").len()+j::arr(r,"missingObjects").len();
                        self.add("error",count as f64,Some(name),"detached or missing geometry",place(r),format!("{} detached pieces; {}",j::arr(r,"detachedPieces").len(),describe(r,&["triangles","detached","brokenObjects","missingObjects"])),"Review the named geometry in this LOD; fix its attachment or missing surface.".into());
                    }
                    for part in j::arr(d,"missingParts"){self.add("error",1.,Some(name),"missing part ownership",text(part),"no owned vertices at LOD0".into(),"Review the part geometry and its skin binding.".into());}
                }
                "declared deformations stay in their limits" => {
                    for r in j::arr(d,"rules").iter().filter(|r|r["pass"]==false){
                        self.observation(r,Some(name),"error");
                    }
                }
                "required anatomy" => {
                    for r in j::arr(d,"failed") {self.add("error",magnitude(r),Some(name),name,place(r),describe(r,&["actual","target","tolerance","status"]),"Compare the measured proportions with the authored required range; update the shape.".into());}
                }
                "holds" => {
                    for r in d.as_array().into_iter().flatten().filter(|r|r["reached"]==false){
                        self.add("error",num(r,"surfaceGapM").max(num(r,"capturedTargetGap")),Some(name),"hold not reached",describe(r,&["clip","id","limb","bone","to"]),measures(r,&["surfaceGapM","capturedTargetGap","error","reason"]),"Adjust the hold target or limb pose within the actual reach.".into());
                    }
                }
                "connections" | "membranes" => {
                    for r in d.as_array().into_iter().flatten().filter(|r|r["pass"]==false){
                        let faults=j::arr(r,"faults");
                        if faults.is_empty(){self.observation(r,Some(name),"error");}
                        for f in faults{
                            let mut row=f.clone(); if row.is_object(){row["name"]=r["name"].clone();row["path"]=r["path"].clone();}
                            self.observation(&row,Some(name),"error");
                        }
                    }
                }
                "deterministic build" => self.add("error",1.,Some(name),name,"two exports".into(),format!("files differ, bytes {}",text(&d["bytes"])),"Investigate non-deterministic build inputs before delivering.".into()),
                "sculpt" => self.add("error",num(d,"maxLeak"),Some(name),name,"sculpted surface".into(),describe(d,&["maxLeak","tolerance","faults"]),"Review the sculpt repair fault and affected surface.".into()),
                "reference" => self.add("error",1.,Some(name),name,"locked reference".into(),describe(g,&["failed","unevaluated"]),"Inspect the saved reference comparison and correct its failed measured requirement.".into()),
                _ => {}
            }
            // Never hide an unexpected or unlocalized hard gate.
            if !self.rows[before..].iter().any(|r|r.level==0){
                let how=describe(d,&["reason","error","status","faults"]);
                self.add("error",0.,Some(name),name,"export or recipe".into(),if how.is_empty(){"Failed; details are in the report.".into()}else{how},"Review the failed gate in the saved report; correct its input.".into());
            }
        }
    }
    fn finish(mut self, pass:Value, requested:&Value, checks:&Value, glb:Value, report:Value)->Value {
        self.compact();
        self.rows.sort_by(|a,b|a.level.cmp(&b.level).then(b.score.total_cmp(&a.score))
            .then_with(||a.row.to_string().cmp(&b.row.to_string())));
        let total=self.rows.len();
        let status=if pass==false{"failed"}else if total>0{"findings"}else if pass==true{"passed"}else if requested.as_array().is_none_or(Vec::is_empty){"no named diagnostics requested"}else if requested.as_array().into_iter().flatten().filter_map(Value::as_str).any(|n|checks[n]["result"]=="not run"){"requested checks incomplete"}else{"requested checks measured; full result incomplete"};
        let names=requested.as_array().into_iter().flatten().filter_map(Value::as_str);
        let shown:Map<String,Value>=names.filter_map(|n|{
            let result=checks[n]["result"].as_str().unwrap_or("not run");
            (total==0 || !matches!(result,"passed"|"not applicable")).then(||(n.to_owned(),json!(result)))
        }).collect();
        // Keep the worst findings and at least one row for *every* failed gate,
        // even if a large mesh has hundreds of failing samples. All original
        // rows stay in the report, including every affected chain.
        let mut gates=BTreeSet::new();
        let mut rows=vec![];
        for (i,r) in self.rows.into_iter().enumerate(){
            let first_gate=r.level==0 && r.gate.as_ref().is_some_and(|g|gates.insert(g.clone()));
            if i<12 || first_gate{rows.push(r.row);}
        }
        let count=rows.len();
        let mut v=json!({"pass":pass,"status":status,"checks":shown,"glb":glb,"report":report});
        if count>0 {v["findings"]=json!(rows);}
        if count<total {v["moreFindings"]=json!(total-count);}
        v
    }
}

pub(crate) fn recipe(report:&Value,build:&Value)->Value {
    let mut review=Review::default();
    review.gates(&report["gates"]["gates"]);
    let flags=if report["changes"].is_object() {
        j::arr(&report["changes"]["flags"],"new").iter().chain(j::arr(&report["changes"]["flags"],"worse")).collect::<Vec<_>>()
    } else {j::arr(report,"flags").iter().collect::<Vec<_>>()};
    for r in flags.into_iter().filter(|r|r["blocking"]==true || matches!(r["severity"].as_str(),Some("error"|"warning"))){
        review.observation(r,None,sev(r));
    }
    if !report["changes"].is_object(){
        for c in report["gates"]["behavior"]["clips"].as_object().into_iter().flat_map(|c|c.values()){
            for r in j::arr(c,"findings").iter().filter(|r|r["blocking"]==true||matches!(r["severity"].as_str(),Some("error"|"warning"))){
                review.observation(r,None,sev(r));
            }
        }
    }
    if j::arr(report,"requestedChecks").iter().any(|n|n=="clips"){
        let contract=&report["gates"]["behavior"]["jointLimitContract"];
        if matches!(contract["status"].as_str(),Some("partial"|"unmeasured")){
            review.add("unmeasured",0.,None,"joint motion coverage","exported rig".into(),contract["sourceMismatchReason"].as_str().or_else(||contract["reason"].as_str()).unwrap_or("some joint motion is not measured").into(),"Review the saved joint-contract coverage and actual local channels.".into());
        }
    }
    if j::arr(report,"requestedChecks").iter().any(|n|n=="ground"){
        for (clip,c) in report["gates"]["behavior"]["clips"].as_object().into_iter().flatten(){
            let ground=&c["ground"];
            if matches!(ground["status"].as_str(),Some("partial"|"unmeasured")){
                review.add("unmeasured",0.,None,"ground-contact coverage",clip.clone(),ground["reason"].as_str().or_else(||ground["supportNote"].as_str()).unwrap_or("some support contact is unmeasured").into(),"Review support marker coverage and the clip ground intent.".into());
            }
        }
        for r in j::arr(&report["game"],"deformedContacts").iter().filter(|r|r["state"]=="unavailable"){
            review.add("unmeasured",0.,None,"deformed contact",describe(r,&["limb","lod","clip"]),text(&r["reason"]),"Review the named contact marker and the skin at that detail level.".into());
        }
    }
    for r in j::arr(&report["reference"],"findings").iter().filter(|r|matches!(r["severity"].as_str(),Some("error"|"warning"))){
        review.observation(r,None,sev(r));
    }
    for r in j::arr(report,"notRun").iter().filter(|r|j::arr(report,"requestedChecks").contains(&r["check"])){
        review.add("unmeasured",0.,None,"requested measurement unavailable",place(r),detail(r),
            r["action"].as_str().unwrap_or("Review the missing measurement in the report.").into());
    }
    review.finish(report["gates"]["pass"].clone(),&report["requestedChecks"],&report["checks"],build["glb"].clone(),build["report"].clone())
}
pub(crate) fn file(report:&Value)->Value {
    let mut review=Review::default();
    review.gates(&report["gates"]);
    for r in j::arr(report,"findings"){review.observation(r,None,"warning");}
    if j::arr(report,"requestedChecks").iter().any(|n|n=="clips"){
        let contract=&report["jointLimitContract"];
        if !j::arr(report,"clips").is_empty() && matches!(contract["status"].as_str(),Some("unmeasured"|"partial")){
            review.add("unmeasured",0.,None,"joint motion coverage","exported rig".into(),contract["reason"].as_str().unwrap_or("some joint motion is not measured").into(),"Inspect the existing joint contract and actual exported channels.".into());
        }
        for r in j::arr(report,"unplayedClips"){review.add("warning",0.,None,"unplayable animation",place(r),text(&r["why"]),"Correct the animation data and export again.".into());}
    }
    review.finish(report["pass"].clone(),&report["requestedChecks"],&report["checks"],report["glb"].clone(),report["report"].clone())
}
pub(crate) fn changes(c:&Value)->Value {
    // The comparison was explicitly requested. Its exact rows are saved.
    let mut out=json!({"same":c["same"],"newlyFailing":c["gates"]["newlyFailing"],"stillFailing":c["gates"]["stillFailing"],
        "fixed":c["gates"]["fixed"],"newFindings":j::arr(&c["flags"],"new").len(),"worseFindings":j::arr(&c["flags"],"worse").len(),
        "clearedFindings":j::arr(&c["flags"],"cleared").len(),"skeletonChanged":c["skeletonChanged"]});
    if c["uncomparedChecks"].as_array().is_some_and(|a| !a.is_empty()) { out["uncomparedChecks"]=c["uncomparedChecks"].clone(); }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comparison_keeps_only_names_of_uncompared_checks() {
        assert!(changes(&json!({"same":true})).get("uncomparedChecks").is_none());
        assert!(changes(&json!({"same":true,"uncomparedChecks":[]})).get("uncomparedChecks").is_none());
        assert_eq!(changes(&json!({"same":true,"uncomparedChecks":["bend","rebuild"]}))["uncomparedChecks"],json!(["bend","rebuild"]));
    }

    #[test]
    fn clean_check_stdout_is_small_and_original_report_is_unchanged() {
        let r=json!({"gates":{"pass":null,"gates":[{"gate":"valid GLB","pass":true},
            {"gate":"planted feet neither slide nor sink","pass":true,"detail":{"clips":{}}}]},
            "requestedChecks":["ground"],"checks":{"ground":{"result":"passed","asks":"feet?","seconds":1.2},"stretch":{"result":"not run"}},
            "diagnostics":{"large":vec![1;4000]}});
        let old=r.clone();
        let shown=recipe(&r,&json!({"glb":"saved.glb","report":"saved.report.json"}));
        assert_eq!(r,old); assert_eq!(shown["pass"],Value::Null);
        assert_eq!(shown["checks"],json!({"ground":"passed"}));
        assert!(shown.get("findings").is_none());
        assert_eq!(shown["report"],"saved.report.json");
        assert!(shown.to_string().len()<300);
    }
    #[test]
    fn warnings_rank_worst_first_but_all_failed_gates_survive_the_limit() {
        let flags:Vec<_>=(0..60).map(|i|json!({"severity":"warning","blocking":false,"source":"clipping","kind":"collision",
            "clip":"walk","between":[format!("leg_{i}"),"body"],"depth":i as f64*0.001,"depthOfHeight":i as f64*0.01,
            "peakTime":0.5,"witnesses":[1,2,3]})).collect();
        let r=json!({"requestedChecks":["overlap","clips","rebuild"],"checks":{"overlap":{"result":"warnings"},
            "clips":{"result":"failed"},"rebuild":{"result":"failed"}},
            "gates":{"pass":false,"gates":[{"gate":"clips exist and loop endpoints match","pass":false,"detail":{"missing":["idle"]}},
                {"gate":"deterministic build","pass":false,"detail":{"bytes":[5,6]}}]},
            "flags":flags,"diagnostics":{"clipping":{"clips":{"walk":{"events":flags}}}}});
        let old=r.clone();let shown=recipe(&r,&json!({"report":"full.report.json"}));
        assert_eq!(r,old); assert_eq!(shown["pass"],false);
        let rows=j::arr(&shown,"findings"); assert!(rows.len()>=3 && rows.len()<=12);
        assert_eq!(rows[0]["severity"],"error");assert_eq!(rows[1]["severity"],"error");
        assert!(rows.iter().any(|r|r["what"]=="deterministic build"));
        assert!(rows.iter().any(|r|r["what"]=="required clip unavailable"));
        assert!(rows[2]["where"].as_str().unwrap().contains("leg_59"));
        assert!(rows[3]["where"].as_str().unwrap().contains("leg_58"));
        assert_eq!(shown["moreFindings"],62-rows.len());
        assert_eq!(j::arr(&r,"flags").len(),60);
        assert_eq!(r["diagnostics"]["clipping"]["clips"]["walk"]["events"],r["flags"]);
        assert!(rows.iter().all(|r|["what","where","howBad","fix"].iter().all(|k|r[*k].as_str().is_some_and(|s|!s.is_empty()))));
    }
    #[test]
    fn floor_chain_witnesses_keep_their_individual_depth_and_time() {
        let mut hit=json!({"kind":"keyPenetration","clip":"walk","chain":"left","depth":0.0255,
            "depthUnits":"m","worstKey":0.4,"affectedChains":[
                {"chain":"left","depth":0.0255,"worstKey":0.4,"keys":3},
                {"chain":"right","depth":0.0113,"worstKey":0.6,"keys":2},
                {"chain":null,"depth":0.001,"worstKey":0.2,"keys":1}]});
        let old=hit.clone();
        let location=place(&hit);
        assert!(location.contains("left: 25.5 mm at key 0.4 s"));
        assert!(location.contains("right: 11.3 mm at key 0.6 s"));
        assert!(location.contains("unknown ownership: 1 mm at key 0.2 s"));
        assert!(!location.contains("keys"));
        assert_eq!(hit,old);
        hit["kind"]=json!("betweenKeyCrossing");
        hit["affectedChains"]=json!([{"chain":"right","depth":0.014,"worstTime":0.55,"samples":1}]);
        assert!(place(&hit).contains("right: 14 mm at 0.55 s"));
    }
    #[test]
    fn whole_floor_lods_are_one_problem_per_clip_and_unknown_slide_is_omitted() {
        let row=|clip:&str,lod:u64,depth:f64,time:f64|json!({"clip":clip,"lod":lod,"mesh":format!("pet_LOD{lod}"),"grounded":true,
            "thirdDepthM":depth,"peakTime":time,"belowVertices":15,"pass":false});
        let raw=vec![row("walk",0,0.021,0.15),row("walk",1,0.023708602413535118,0.25),row("walk",2,0.014,0.35),row("idle",2,0.01,0.5)];
        let report=json!({"pass":false,"requestedChecks":["ground"],"checks":{"ground":{"result":"failed"}},
            "gates":[{"gate":"planted feet neither slide nor sink","pass":false,"detail":{
                "clips":{"walk":{"fore_L":{"pass":false,"slide":null,"sink":0.0135,"slideTime":0,"sinkTime":0.25}}},
                "tolerance":{"slide":0.02,"sink":0.003},
                "wholeMeshGround":{"limitM":0.003,"clips":raw}}}]});
        let old=report.clone();let shown=file(&report);
        let rows=j::arr(&shown,"findings");assert_eq!(rows.len(),3);
        let skin=rows.iter().filter(|r|r["what"]=="skin below floor").collect::<Vec<_>>();
        assert_eq!(skin.len(),2);
        let worst=skin[0];
        assert_eq!(worst["severity"],"error");
        let loc=worst["where"].as_str().unwrap();
        assert!(loc.contains("clip walk")&&loc.contains("lod 1")&&loc.contains("peakTime 0.25")&&loc.contains("LOD0, LOD1, LOD2"),"{worst}");
        assert!(worst["howBad"].as_str().unwrap().contains("23.7 mm below floor (limit 3 mm)"));
        let foot=rows.iter().find(|r|r["what"]=="planted foot contact").unwrap();
        assert!(!foot.to_string().contains("slide unknown")&&!foot["where"].as_str().unwrap().contains("slide at"));
        assert!(foot["howBad"].as_str().unwrap().contains("sink 13.5 mm"));
        assert_eq!(report,old);
        // Foreign clips without declared ground intent use nested advisory
        // findings from the same floor reader, not the hard gate rows.
        let foreign=json!({"findings":raw.iter().map(|r|json!({"kind":"skin stays above the floor","clip":r["clip"],
            "look":"may be intended","detail":r})).collect::<Vec<_>>()});
        let old=foreign.clone();let shown=file(&foreign);let rows=j::arr(&shown,"findings");
        assert_eq!(rows.len(),2);
        assert!(rows[0]["where"].as_str().unwrap().contains("LOD0, LOD1, LOD2"));
        assert!(rows[0]["howBad"].as_str().unwrap().contains("23.7 mm"));
        assert_eq!(foreign,old);
    }

    #[test]
    fn same_audit_occurrence_keeps_each_chains_actual_worst_witness() {
        let hit=|kind:&str,lod:u64,depth:f64,interval:[f64;2],chains:Value| json!({"kind":kind,"clip":"walk","lod":lod,
            "depth":depth,"depthUnits":"m","interval":interval,"worstKey":0.4,"affectedChains":chains});
        let report=json!({"findings":[
            hit("keyPenetration",0,0.0255,[0.2,0.6],json!([{"chain":"left","depth":0.0255,"worstKey":0.4},
                {"chain":"right","depth":0.0113,"worstKey":0.6}])),
            hit("keyPenetration",1,0.031,[0.2,0.6],json!([{"chain":"right","depth":0.031,"worstKey":0.5},
                {"chain":"left","depth":0.009,"worstKey":0.3},{"chain":null,"depth":0.002,"worstKey":0.2}])),
            hit("keyPenetration",2,0.005,[0.8,0.9],json!([{"chain":"left","depth":0.005,"worstKey":0.8}])),
            hit("betweenKeyCrossing",0,0.004,[0.2,0.6],json!([{"chain":"right","depth":0.004,"worstTime":0.4}]))]});
        let old=report.clone();let shown=file(&report);let rows=j::arr(&shown,"findings");
        assert_eq!(rows.len(),3);
        let loc=rows[0]["where"].as_str().unwrap();
        assert!(loc.contains("affected levels LOD0, LOD1"));
        assert!(loc.contains("left: 25.5 mm at key 0.4 s (LOD0)"));
        assert!(loc.contains("right: 31 mm at key 0.5 s (LOD1)"));
        assert!(loc.contains("unknown ownership: 2 mm at key 0.2 s (LOD1)"));
        assert!(rows.iter().any(|r|r["what"]=="betweenKeyCrossing"));
        assert_eq!(report,old);
    }

    #[test]
    fn seams_keep_worst_bone_per_clip_and_code_not_incompatible_units() {
        let seam=|clip:&str,code:&str,bone:&str,value:f64,units:&str|json!({"clip":clip,"code":code,"bone":bone,
            "severity":"warning","value":value,"units":units,"time":1.1});
        let linear="motion.velocitySeam";let angular="motion.angularVelocitySeam";
        let flags=vec![seam("walk",linear,"tail",0.17,"m/s"),seam("walk",linear,"pelvis",0.123456,"m/s"),
            seam("walk",linear,"head",0.24,"m/s"),seam("walk",linear,"pelvis",0.123456,"m/s"),
            seam("walk",angular,"chest",123.456,"deg/s"),seam("walk",angular,"tail",58.5,"deg/s"),
            seam("idle",linear,"tail",0.13,"m/s")];
        let report=json!({"flags":flags});let old=report.clone();let shown=recipe(&report,&json!({}));let rows=j::arr(&shown,"findings");
        assert_eq!(rows.len(),3);
        let walk=|code:&str|rows.iter().find(|r|r["what"]==code&&r["where"].as_str().unwrap().contains("clip walk")).unwrap();
        assert!(walk(linear)["where"].as_str().unwrap().contains("bone head"));
        assert!(walk(linear)["where"].as_str().unwrap().contains("2 other affected bones"));
        assert!(walk(linear)["howBad"].as_str().unwrap().contains("0.24 m/s"));
        assert!(walk(angular)["where"].as_str().unwrap().contains("bone chest"));
        assert!(walk(angular)["where"].as_str().unwrap().contains("1 other affected bone"));
        assert!(walk(angular)["howBad"].as_str().unwrap().contains("123 deg/s"));
        assert_eq!(report,old);
    }

    #[test]
    fn pairs_group_across_clips_but_not_distinct_parts_or_intent() {
        let hit=|clip:&str,parts:[&str;2],lod:u64,depth:f64,time:f64|json!({
            "source":"clipping","kind":"collision","metric":"exported touch maximum","severity":"warning",
            "clip":clip,"between":parts,"lod":lod,"depth":depth,"depthOfHeight":depth/0.1,"peakTime":time});
        let mut separate=hit("idle",["Hood","LidLowerR"],0,0.011,0.2);separate["touchLimitM"]=json!(0.002);
        let other=hit("idle",["Hood","LidUpperR"],1,0.014,0.2);
        let mut worst=hit("walk",["LidLowerR","Hood"],2,0.023708602413535118,0.4);
        worst["witnesses"]=json!([hit("walk",["Hood","LidLowerR"],1,0.018,0.3),hit("walk",["Hood","LidUpperR"],3,0.011,0.4)]);
        let flags=vec![hit("idle",["Hood","LidLowerR"],0,0.012,0.3),worst,other,separate];
        let report=json!({"flags":flags});let old=report.clone();let shown=recipe(&report,&json!({}));let rows=j::arr(&shown,"findings");
        assert_eq!(rows.len(),3);
        let first=&rows[0];let loc=first["where"].as_str().unwrap();
        assert!(loc.contains("clip walk")&&loc.contains("peakTime 0.4")&&loc.contains("LOD0, LOD1, LOD2"));
        assert!(!loc.contains("LOD3")&&!loc.contains("LidUpperR"));
        assert!(loc.contains("1 other affected clip: idle"));
        assert!(first["howBad"].as_str().unwrap().contains("depth 23.7 mm"));
        assert!(rows.iter().any(|r|r["where"].as_str().unwrap().contains("LidUpperR")));
        assert_eq!(report,old);
    }

    #[test]
    fn actual_ground_failure_and_unmeasured_support_are_both_visible() {
        let report=json!({"pass":false,"requestedChecks":["ground"],"checks":{"ground":{"result":"failed"}},"report":"file.check.json",
            "gates":[{"gate":"planted feet neither slide nor sink","pass":false,"detail":{
                "clips":{"walk":{"fore_L":{"pass":false,"slide":0.01,"sink":0.08,"slideTime":0.4,"sinkTime":0.5,"blocking":true},
                    "fore_R":{"pass":true,"slide":0.001,"sink":0.001}}},
                "tolerance":{"slide":0.02,"sink":0.02},
                "supportClassification":{"walk":{"status":"unmeasured","note":"missing markers"}}}}]});
        let old=report.clone();let shown=file(&report);
        assert_eq!(report,old);
        let rows=j::arr(&shown,"findings");assert_eq!(rows.len(),2);
        assert_eq!(rows[0]["severity"],"error");
        assert!(rows[0]["where"].as_str().unwrap().contains("fore_L"));
        assert!(rows[0]["howBad"].as_str().unwrap().contains("sink 80 mm"));
        assert_eq!(rows[1]["severity"],"unmeasured");
        assert!(rows[1]["howBad"].as_str().unwrap().contains("missing markers"));
        assert!(!shown.to_string().contains("fore_R"));
    }
}
