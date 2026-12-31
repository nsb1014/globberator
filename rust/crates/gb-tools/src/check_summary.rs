//! Console projection only. The saved reports remain the measurement authority.
//! Do not turn a diagnostic into a gate or make an unmeasured check pass.
use gb_core::json as j;
use serde_json::{json, Map, Value};
use std::collections::BTreeSet;

fn num(v: &Value, k: &str) -> f64 { v[k].as_f64().unwrap_or(0.).abs() }
fn ratio(value: f64, limit: f64) -> f64 { if limit > 0. { value / limit } else { value } }
fn text(v: &Value) -> String {
    v.as_str().map(str::to_owned).unwrap_or_else(|| if v.is_null() { "unknown".into() } else { v.to_string() })
}
fn describe(v: &Value, keys: &[&str]) -> String {
    keys.iter().filter(|&&k| !v[k].is_null() && v[k].as_str()!=Some(""))
        .map(|&k| format!("{k} {}",text(&v[k]))).collect::<Vec<_>>().join(", ")
}
fn place(r: &Value) -> String {
    let mut s=describe(r,&["clip","between","foot","bone","chain","joint","piece","name","layer","link","region","source","path","mesh","lod","time","peakTime","interval"]);
    let nested=describe(&r["detail"],&["foot","bone","mesh","lod","time","peakTime","slideTime","sinkTime"]);
    if !nested.is_empty(){if !s.is_empty(){s.push_str(", ");}s.push_str(&nested);}
    let affected=j::arr(r,"affectedChains");
    if !affected.is_empty(){
        // Keep one exact worst witness per affected chain. Do not truncate
        // later chain measurements at the generic howBad text limit.
        let names=affected.iter().map(|a|{
            let mut label=a["chain"].as_str().unwrap_or("unknown ownership").to_owned();
            if a["depth"].is_number(){label.push_str(&format!(": {} m",text(&a["depth"])));}
            if a["worstKey"].is_number(){label.push_str(&format!(" at key {} s",text(&a["worstKey"])));}
            else if a["worstTime"].is_number(){label.push_str(&format!(" at {} s",text(&a["worstTime"])));}
            label
        }).collect::<Vec<_>>();
        if !s.is_empty(){s.push_str(", ");}
        s.push_str(&format!("affected chains {}",names.join(", ")));
    }
    if s.is_empty() {"export".into()} else {s}
}
fn detail(r: &Value) -> String {
    let keys=["depth","depthUnits","depthOfHeight","slide","sink","drift","driftUnits","thirdDepthM","value","units","maxExcess","excessUnits","tolerance","areaRatio","stretchRatio","volume","folded","gap","loopGap","orientationGapDegrees","peakBendDeg","limitsDeg","count"];
    let mut numbers=describe(r,&keys);
    let nested=describe(&r["detail"],&keys);
    if !nested.is_empty(){if !numbers.is_empty(){numbers.push_str(", ");}numbers.push_str(&nested);}
    let why=["look","reason","note","detail","error"].iter().find_map(|k|r[*k].as_str()).unwrap_or("");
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

struct Issue { level:u8, score:f64, gate:Option<String>, row:Value }
#[derive(Default)]
struct Review { rows:Vec<Issue>, seen:BTreeSet<String> }
impl Review {
    fn add(&mut self, severity:&str, score:f64, gate:Option<&str>, what:&str, where_:String, how:String, next:String) {
        let bounded=|s:String,n:usize| if s.chars().count()>n {format!("{}… (see report)",s.chars().take(n).collect::<String>())}else{s};
        let level=match severity{"error"=>0,"warning"=>1,_=>2};
        let row=json!({"severity":severity,"what":what,
            "where":if where_.is_empty(){"export".into()}else{where_},
            "howBad":if how.is_empty(){"Measured failure; see the saved report.".into()}else{bounded(how,450)},
            "fix":bounded(next,300)});
        if self.seen.insert(row.to_string()) {
            self.rows.push(Issue{level,score,gate:gate.map(str::to_owned),row});
        }
    }
    fn observation(&mut self,r:&Value,gate:Option<&str>,severity:&str) {
        let what=r["code"].as_str().or_else(||r["kind"].as_str()).or_else(||r["source"].as_str()).or(gate).unwrap_or("Review finding");
        self.add(severity,magnitude(r),gate,what,place(r),detail(r),fix(r));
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
                        let at=format!("{clip}, {foot}, slide at {} s, sink at {} s",text(&r["slideTime"]),text(&r["sinkTime"]));
                        let s=ratio(num(r,"slide"),num(&d["tolerance"],"slide")).max(ratio(num(r,"sink"),num(&d["tolerance"],"sink")));
                        let how=if r["measured"]==false {format!("support unmeasured; missing markers {}",text(&r["missingMarkers"]))}
                            else{format!("slide {} m (limit {}), sink {} m (limit {})",text(&r["slide"]),text(&d["tolerance"]["slide"]),text(&r["sink"]),text(&d["tolerance"]["sink"]))};
                        let next=if r["measured"]==false{"Restore the required support markers and recheck."}else{"Adjust the planted foot path or pose at the shown time; recheck ground contact."};
                        self.add(severity,s,Some(name),"planted foot contact",at,how,next.into());
                    }
                }
                for r in j::arr(&d["wholeMeshGround"],"clips").iter().filter(|r|r["pass"]==false){
                    self.add(if r["assumed"]==true{"warning"}else{"error"},ratio(num(r,"thirdDepthM"),num(&d["wholeMeshGround"],"limitM")),Some(name),
                        "skin below floor",place(r),if r["error"].is_string(){text(&r["error"])}else{format!("{} m below floor (limit {} m, {} vertices below)",text(&r["thirdDepthM"]),text(&d["wholeMeshGround"]["limitM"]),text(&r["belowVertices"]))},
                        r["fix"].as_str().unwrap_or("Review the ground contact at this pose; adjust the body/limb height or declared ground intent.").into());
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
                            describe(r,&["loopGap","orientationGapDegrees","axisScaleGap","shapeGap"]),"Match the clip's first and last pose and shape weights, or declare it a one-shot.".into());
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
                        self.add("error",num(r,"surfaceGapM").max(num(r,"capturedTargetGap")),Some(name),"hold not reached",describe(r,&["clip","id","limb","bone","to"]),describe(r,&["surfaceGapM","capturedTargetGap","error","reason"]),"Adjust the hold target or limb pose within the actual reach.".into());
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
        self.rows.sort_by(|a,b|a.level.cmp(&b.level).then(b.score.total_cmp(&a.score)));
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
    json!({"same":c["same"],"newlyFailing":c["gates"]["newlyFailing"],"stillFailing":c["gates"]["stillFailing"],
        "fixed":c["gates"]["fixed"],"newFindings":j::arr(&c["flags"],"new").len(),"worseFindings":j::arr(&c["flags"],"worse").len(),
        "clearedFindings":j::arr(&c["flags"],"cleared").len(),"skeletonChanged":c["skeletonChanged"]})
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert!(location.contains("left: 0.0255 m at key 0.4 s"));
        assert!(location.contains("right: 0.0113 m at key 0.6 s"));
        assert!(location.contains("unknown ownership: 0.001 m at key 0.2 s"));
        assert!(!location.contains("keys"));
        assert_eq!(hit,old);
        hit["kind"]=json!("betweenKeyCrossing");
        hit["affectedChains"]=json!([{"chain":"right","depth":0.014,"worstTime":0.55,"samples":1}]);
        assert!(place(&hit).contains("right: 0.014 m at 0.55 s"));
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
        assert!(rows[0]["howBad"].as_str().unwrap().contains("sink 0.08"));
        assert_eq!(rows[1]["severity"],"unmeasured");
        assert!(rows[1]["howBad"].as_str().unwrap().contains("missing markers"));
        assert!(!shown.to_string().contains("fore_R"));
    }
}
