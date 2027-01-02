//! MCP server over stdio (JSON-RPC 2.0, one message per line). Tools mirror
//! the CLI commands; results are JSON text, and renders attach their contact
//! sheet as an image so the agent sees it directly.
use gb_tools::actions::{complete, to_argv, tools};
use gb_tools::preview::b64;
use serde_json::{json, Value};
use std::io::{self, BufRead, Read, Write};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;

const PROTOCOL: &str = "2025-06-18";
const REQUEST_BYTES: usize = 1_048_576;
const PREVIEW_BYTES: usize = 16_777_216;

fn tool_error(e: &anyhow::Error) -> Value {
    json!({"content": [{"type": "text", "text": crate::error_json(e).to_string()}], "isError": true})
}

fn panic_result(name: &str) -> Value {
    // The original panic hook still reports to stderr. Do not include its payload
    // in the protocol or imply that unwinding rolls back earlier side effects.
    if let Some(message) = gb_core::file_access::denied() {
        return tool_error(&anyhow::anyhow!(message));
    }
    tool_error(&anyhow::anyhow!(
        "Tool {name} stopped unexpectedly. See server error output. The MCP session is still accepting requests. Check any output files before retrying; this call may have written partial results."
    ))
}

#[cfg(test)]
fn call(name: &str, args: &Value) -> Value {
    guarded_call(name, args, &Value::Null, PREVIEW_BYTES)
}

fn guarded_call(name: &str, args: &Value, id: &Value, budget: usize) -> Value {
    guard(name, || call_inner(name, args, id, budget))
}

fn guard(name: &str, run: impl FnOnce() -> Value) -> Value {
    match catch_unwind(AssertUnwindSafe(run)) {
        Ok(result) => result,
        Err(_) => panic_result(name),
    }
}

fn picture_paths<'a>(name: &str, v: &'a Value) -> Vec<&'a str> {
    let sheet = v["contactSheet"].as_str().or(v["files"]["sheet"].as_str().filter(|_| v["sheet"].is_null()));
    let compared = ["comparisonSheet", "standard"].map(|k| v["files"][k].as_str());
    let rig_sheets = ["sheet", "claySheet", "weightSheet", "articulationSheet"].map(|key| v[key].as_str());
    // Animated render has a bounded inline picture plan. Its full strips
    // remain files, including those explicitly omitted when no view fits.
    // Do not silently replace a bounded plan with oversized strip payloads.
    let strip_limit = if (name == "render" && sheet.is_some()) || (matches!(name,"render"|"try") && v.get("previewCoverage").is_some()) { 0 } else { 4 };
    [sheet].into_iter().chain(compared).chain(rig_sheets).flatten()
        .chain(v["strips"].as_array().into_iter().flatten().take(strip_limit).filter_map(Value::as_str))
        .chain(v["ops"].as_array().into_iter().flatten().take(4).filter_map(|op| op["sheet"].as_str()))
        .chain(v["section"]["image"].as_str())
        .chain(v["samples"].as_array().into_iter().flatten().filter_map(|row| row["renders"].as_str()).take(6))
        .collect()
}

fn call_inner(name: &str, args: &Value, id: &Value, budget: usize) -> Value {
    gb_core::file_access::begin_call();
    let result = complete(name, args).and_then(|_| to_argv(name, args)).and_then(|argv| {
        gb_tools::actions::check_mcp_paths(name, args)?;
        gb_tools::cmd::dispatch(&argv)
    });
    let result = match gb_core::file_access::denied() { Some(message) => Err(anyhow::anyhow!(message)), None => result };
    match result {
        Ok(v) if name == "help" => json!({"content": [{"type": "text", "text": v[name]}], "isError": false}),
        Ok(v) if name == "validate" && crate::validation_failed(&v) =>
            json!({"content": [{"type": "text", "text": gb_tools::jsfmt::pretty(&v)}], "isError": true}),
        Ok(v) if name=="rom" => inline_rom_pictures(&v,id,budget),
        Ok(v) => {
            let text = gb_tools::jsfmt::pretty(&v);
            inline_pictures(text, &picture_paths(name, &v), id, budget)
        }
        Err(e) => tool_error(&e),
    }
}

#[derive(Default)]
struct Count(usize);
impl Write for Count {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0 = self.0.checked_add(bytes.len()).ok_or_else(|| io::Error::other("JSON size overflow"))?;
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> { Ok(()) }
}
fn wire_len(v: &Value) -> usize {
    let mut counter = Count::default();
    if serde_json::to_writer(&mut counter, v).is_err() { usize::MAX } else { counter.0 }
}

// Authorize and open only once. Scope resolution is still the existing
// application guard, not a guarantee against concurrent path replacement.
struct Picture<'a> {
    path: &'a str,
    file: std::fs::File,
    size: usize,
}
impl<'a> Picture<'a> {
    fn open(path: &'a str) -> Option<Self> {
        let mut file = gb_core::file_access::open(Path::new(path)).ok()?;
        let meta = file.metadata().ok()?;
        if !meta.is_file() { return None; }
        let size = usize::try_from(meta.len()).ok()?;
        let mut sig = [0; 8];
        file.read_exact(&mut sig).ok()?;
        if sig != *b"\x89PNG\r\n\x1a\n" || size < sig.len() { return None; }
        Some(Self { path, file, size })
    }

    fn cost(&self, image_overhead: usize) -> usize {
        self.size.div_ceil(3).saturating_mul(4).saturating_add(image_overhead)
    }

    fn read(mut self) -> Option<Value> {
        // Never buffer an exported file beyond the size we already budgeted,
        // even if it grows after open. At most one excess byte is probed.
        if self.size as u64 > gb_core::asset_io::DATA_BYTES { return None; }
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(self.size).ok()?;
        bytes.resize(self.size, 0);
        bytes[..8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
        self.file.read_exact(&mut bytes[8..]).ok()?;
        if self.file.read(&mut [0]).ok()? != 0 { return None; }
        let mut item = json!({"type": "image", "data": "", "mimeType": "image/png"});
        item["data"] = Value::String(b64(&bytes));
        Some(item)
    }
}

fn omitted_notice(paths: impl Iterator<Item = impl AsRef<str>>, budget: usize) -> Value {
    let paths: Vec<_> = paths.map(|p| p.as_ref().to_owned()).collect();
    let mut text = format!("Not shown inline ({}-byte preview limit). Open these picture files in the project (or configured read folder):", if budget == PREVIEW_BYTES { "16,777,216".to_owned() } else { budget.to_string() });
    for p in paths { text.push('\n'); text.push_str(&p); }
    json!({"type": "text", "text": text})
}

fn inline_pictures(text: String, paths: &[&str], id: &Value, budget: usize) -> Value {
    let mut base = json!({"content": [{"type": "text", "text": ""}], "isError": false});
    base["content"][0]["text"] = Value::String(text);
    let envelope = wire_len(&json!({"jsonrpc":"2.0","id":id,"result":null})).saturating_sub(4);
    let baseline = wire_len(&base).saturating_add(envelope);
    let image_overhead = wire_len(&json!({"type":"image","data":"","mimeType":"image/png"})) + 1;
    let pics: Vec<_> = paths.iter().filter_map(|p| Picture::open(p)).collect();
    // Compute attachment allowance from actual source sizes. Include JSON
    // escaped notices and commas, without ever serializing image payloads twice.
    let all_cost = pics.iter().fold(baseline, |n,p| n.saturating_add(p.cost(image_overhead)));
    let mut plan = vec![all_cost <= budget; pics.len()];
    if all_cost > budget {
        let mut used = baseline;
        for (i,pic) in pics.iter().enumerate() {
            plan[i] = true;
            let notice = omitted_notice(pics.iter().enumerate().filter(|(j,_)| !plan[*j]).map(|(_,p)| p.path), budget);
            let extra = if plan.iter().all(|b| *b) { 0 } else { wire_len(&notice) + 1 };
            let cost = pic.cost(image_overhead);
            if used.saturating_add(cost).saturating_add(extra) <= budget {
                used += cost;
            } else {
                plan[i] = false;
            }
        }
    }
    let names: Vec<_> = pics.iter().map(|p| p.path).collect();
    let mut selected = Vec::new();
    let mut used = baseline;
    for (i,pic) in pics.into_iter().enumerate() {
        if plan[i] {
            if let Some(item) = pic.read() {
                let cost = item["data"].as_str().map_or(usize::MAX, |s| s.len().saturating_add(image_overhead));
                used = used.saturating_add(cost);
                selected.push((i, item, cost));
                continue;
            }
            plan[i] = false;
        }
    }
    // Changed/missing data can invalidate a planned attachment. Reaccount
    // notices and remove complete images from the end if required.
    let notice = loop {
        if plan.iter().all(|b| *b) { break None; }
        let notice = omitted_notice(names.iter().enumerate().filter(|(j,_)| !plan[*j]).map(|(_,p)| *p), budget);
        if used.saturating_add(wire_len(&notice)+1) <= budget { break Some(notice); }
        let Some((i,_,cost)) = selected.pop() else { break Some(notice); };
        used = used.saturating_sub(cost);
        plan[i] = false;
    };
    let content = base["content"].as_array_mut().unwrap();
    content.extend(selected.into_iter().map(|(_,v,_)| v));
    if let Some(notice) = notice { content.push(notice); }
    base
}

// ROM owns up to eight saved joint sheets, with the same four-image inline
// cap as generic strips. Coverage is measured from attachments actually sent,
// including the capped remainder and files that fail or change after opening.
fn inline_rom_pictures(v:&Value,id:&Value,budget:usize)->Value {
    const ROM_INLINE_LIMIT:usize=4;
    let paths:Vec<&str>=v["strips"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let names:Vec<&str>=paths.iter().enumerate().map(|(i,p)|
        v["joints"][i]["bone"].as_str().unwrap_or(p)).collect();
    let envelope=wire_len(&json!({"jsonrpc":"2.0","id":id,"result":null})).saturating_sub(4);
    let image_overhead=wire_len(&json!({"type":"image","data":"","mimeType":"image/png"}))+1;
    let response=|plan:&[bool]| {
        let mut summary=v.clone();
        let attached=plan.iter().filter(|&&b|b).count();
        summary["previewCoverage"]=json!({"requestedJoints":paths.len(),"attachedJoints":attached,
            "omittedJoints":paths.len()-attached,"attachmentLimit":ROM_INLINE_LIMIT,"budgetBytes":budget});
        summary["previewOmittedJoints"]=json!(names.iter().zip(plan).filter_map(|(&n,&shown)|(!shown).then_some(n)).collect::<Vec<_>>());
        summary["previewOmittedStrips"]=json!(paths.iter().zip(plan).filter_map(|(&p,&shown)|(!shown).then_some(p)).collect::<Vec<_>>());
        json!({"content":[{"type":"text","text":gb_tools::jsfmt::pretty(&summary)}],"isError":false})
    };
    let pics:Vec<_>=paths.iter().take(ROM_INLINE_LIMIT).map(|p|Picture::open(p)).collect();
    let mut plan=vec![false;paths.len()];
    let mut used=0usize;
    for (i,pic) in pics.iter().enumerate() {
        let Some(pic)=pic else {continue;};
        plan[i]=true;
        let base=wire_len(&response(&plan)).saturating_add(envelope);
        let cost=pic.cost(image_overhead);
        if base.saturating_add(used).saturating_add(cost)<=budget {used=used.saturating_add(cost);}
        else {plan[i]=false;}
    }
    // Read each selected image exactly once. Reaccount the measured coverage
    // and actual payload size after read failures or concurrent changes.
    used=0;
    let mut selected=vec![];
    for (i,pic) in pics.into_iter().enumerate() {
        if !plan[i] {continue;}
        if let Some(item)=pic.and_then(|p|p.read()) {
            let cost=item["data"].as_str().map_or(usize::MAX,|s|s.len().saturating_add(image_overhead));
            used=used.saturating_add(cost);
            selected.push((i,item,cost));
        }else {plan[i]=false;}
    }
    let mut result=loop {
        let base=response(&plan);
        if wire_len(&base).saturating_add(envelope).saturating_add(used)<=budget {break base;}
        let Some((i,_,cost))=selected.pop() else {break base;}; // never discard the text
        used=used.saturating_sub(cost);
        plan[i]=false;
    };
    result["content"].as_array_mut().unwrap().extend(selected.into_iter().map(|(_,item,_)|item));
    result
}

fn rpc_error(code: i64, message: impl AsRef<str>) -> Value {
    json!({"jsonrpc":"2.0","id": null,"error":{"code":code,"message":message.as_ref()}})
}

pub fn handle(msg: &Value) -> Option<Value> {
    if !msg.is_object() {
        return Some(rpc_error(-32600, "Expected one JSON-RPC object per line; MCP batches are not supported."));
    }
    let id = msg.get("id").cloned();
    let method = msg["method"].as_str().unwrap_or("");
    let result = match method {
        "initialize" => json!({
            "protocolVersion": msg["params"]["protocolVersion"].as_str().unwrap_or(PROTOCOL),
            "capabilities": {"tools": {"listChanged": false}},
            "serverInfo": {"name": "globberator", "version": env!("CARGO_PKG_VERSION")},
            "instructions": format!("Globberator is a code-first 3D engine for fast edit-to-picture feedback. try, render and rom return color pictures directly in the reply: recipe, GLB, clip or joint range (attachment limits apply). find discovers tools and fields; help COMMAND gives arguments and sections (results for report meanings); describe with field gives exact recipe facts. Optional skills: skills with an exact name reads one.\n{}", gb_tools::skills::mcp_descriptions()),
        }),
        "ping" => json!({}),
        "tools/list" => json!({"tools": tools()}),
        "tools/call" => guarded_call(msg["params"]["name"].as_str().unwrap_or(""), &msg["params"]["arguments"], id.as_ref().unwrap_or(&Value::Null), PREVIEW_BYTES),
        _ if id.is_none() => return None, // notifications
        _ => return Some(json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": format!("method not found: {method}")}})),
    };
    id.map(|id| {
        let mut reply = json!({"jsonrpc": "2.0", "id": id, "result": null});
        reply["result"] = result;
        reply
    })
}

enum Frame { Bytes(Vec<u8>), TooLong }

// Stdio's newline delimiter is independent of UTF-8 validity. On overflow
// drain exactly this frame, retaining at most the requested limit plus a CR.
fn next_frame(input: &mut impl BufRead, limit: usize) -> io::Result<Option<Frame>> {
    let mut line = Vec::new();
    let mut overflow = false;
    let mut saw_data = false;
    loop {
        let chunk = input.fill_buf()?;
        if chunk.is_empty() {
            if !saw_data { return Ok(None); }
            return Ok(Some(if overflow || line.len() > limit { Frame::TooLong } else { Frame::Bytes(line) }));
        }
        saw_data = true;
        let end = chunk.iter().position(|&b| b == b'\n');
        let n = end.unwrap_or(chunk.len());
        if !overflow {
            if n > limit.saturating_add(1).saturating_sub(line.len()) {
                overflow = true;
                line = Vec::new();
            } else {
                line.extend_from_slice(&chunk[..n]);
            }
        }
        input.consume(n + usize::from(end.is_some()));
        if end.is_some() {
            if line.last() == Some(&b'\r') { line.pop(); }
            return Ok(Some(if overflow || line.len() > limit { Frame::TooLong } else { Frame::Bytes(line) }));
        }
    }
}

fn serve_io(input: &mut impl BufRead, out: &mut impl Write, limit: usize) -> anyhow::Result<()> {
    while let Some(frame) = next_frame(input, limit)? {
        let reply = match frame {
            Frame::TooLong => Some(rpc_error(-32000, format!("MCP request exceeds {} bytes. Send one smaller request; pass recipes and edit lists as project file paths.", if limit == REQUEST_BYTES { "1,048,576".to_owned() } else { limit.to_string() }))),
            Frame::Bytes(line) => match std::str::from_utf8(&line) {
                Err(_) => Some(rpc_error(-32700, "Invalid UTF-8 in MCP request. Send one UTF-8 JSON object per line.")),
                Ok(line) if line.trim().is_empty() => None,
                Ok(line) => match serde_json::from_str::<Value>(line) {
                    Ok(msg) => handle(&msg),
                    Err(e) => Some(rpc_error(-32700, format!("Invalid JSON in MCP request at line {}, column {}. Send one JSON object per line.", e.line(), e.column()))),
                }
            }
        };
        if let Some(r) = reply {
            serde_json::to_writer(&mut *out, &r)?;
            out.write_all(b"\n")?;
            out.flush()?;
        }
    }
    Ok(())
}

pub fn serve() -> anyhow::Result<()> {
    let stdin = std::io::stdin();
    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    serve_io(&mut stdin.lock(), &mut out, REQUEST_BYTES)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn framing_errors_drain_the_line_and_recover() {
        let ping = br#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#;
        let mut input = Vec::new();
        for _ in 0..2 {
            input.extend_from_slice(ping);
            input.extend_from_slice(b"\r\n");
        }
        input.extend_from_slice(b"\xff\n[{}]\n{\n");
        input.extend_from_slice(&vec![b'x'; 3*ping.len()]);
        input.extend_from_slice(b"\n");
        input.extend_from_slice(ping);
        input.extend_from_slice(b"\n");
        input.extend_from_slice(br#"{"method":"notifications/initialized"}"#);
        input.extend_from_slice(b"\n");
        input.extend_from_slice(ping); // EOF-terminated frame
        let mut out = Vec::new();
        // Tiny chunks force the delimiter and invalid frames to cross read boundaries.
        serve_io(&mut io::BufReader::with_capacity(3, input.as_slice()), &mut out, ping.len()).unwrap();
        let rows: Vec<Value> = std::str::from_utf8(&out).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
        assert_eq!(rows.len(), 8);
        for (idx, code) in [(2,-32700),(3,-32600),(4,-32700),(5,-32000)] {
            assert_eq!(rows[idx]["error"]["code"], code);
            assert!(rows[idx]["id"].is_null());
        }
        for idx in [0,1,6,7] { assert_eq!(rows[idx]["result"], json!({})); }
        let mut one = b"123456789\n12345678\r\n".as_slice();
        assert!(matches!(next_frame(&mut one, 8).unwrap(), Some(Frame::TooLong)));
        assert!(matches!(next_frame(&mut one, 8).unwrap(), Some(Frame::Bytes(v)) if v == b"12345678"));
    }

    // A genuine 1x1 PNG, with an optional valid ancillary chunk to control
    // each base64 remainder and exercise exact escaped path accounting.
    fn tiny_png(n: usize) -> Vec<u8> {
        let hex = "89504e470d0a1a0a0000000d49484452000000010000000108060000001f15c4890000000d49444154789c6360606060000000050001a5f645400000000049454e44ae426082";
        let mut b: Vec<_> = (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i+2],16).unwrap()).collect();
        let iend = b.split_off(b.len()-12);
        let chunk = [b"tEXtk\0".as_slice(), &vec![b'x';n]].concat();
        b.extend_from_slice(&((chunk.len()-4) as u32).to_be_bytes());
        b.extend_from_slice(&chunk);
        let mut crc = !0u32;
        for x in chunk { crc ^= u32::from(x); for _ in 0..8 { crc = (crc >> 1) ^ (0xedb88320 & 0u32.wrapping_sub(crc & 1)); } }
        b.extend_from_slice(&(!crc).to_be_bytes());
        b.extend_from_slice(&iend);
        b
    }

    #[test]
    fn actual_eight_joint_rom_reports_which_saved_sheets_fit_inline() {
        let root=gb_core::file_access::ScratchDir::new(&std::env::temp_dir()).unwrap();
        let source=root.path().join("recipe.json");
        let out=root.path().join("rom");
        let names:Vec<_>=(0..8).map(|i|format!("joint_{i}")).collect();
        let spine:Vec<_>=(0..8).map(|i|json!({"id":format!("r{i}"),"y":0.4,"z":(i as f64-3.5)*0.12,"w":0.16,"h":0.15})).collect();
        let bones:Vec<_>=names.iter().enumerate().map(|(i,n)|json!({"name":n,"station":format!("r{i}")})).collect();
        let constraints:serde_json::Map<_,_>=names.iter().map(|n|(n.clone(),json!({"type":"fixed"}))).collect();
        let raw=json!({"format":"globberator.recipe","name":"rom-eight","spine":spine,
            "body":{"part":"spine_body"},"clay":{"voxel":0.04},
            "rig":{"spine":bones,"constraints":constraints}});
        std::fs::write(&source,serde_json::to_vec(&raw).unwrap()).unwrap();
        let args=json!({"recipe":source,"out":out,"joints":names.join(","),"views":"side"});
        let id=json!("eight-joints");
        let full=guarded_call("rom",&args,&id,usize::MAX);
        assert_eq!(full["isError"],false,"{full}");
        let text=|r:&Value| -> Value {serde_json::from_str(r["content"][0]["text"].as_str().unwrap()).unwrap()};
        let images=|r:&Value|r["content"].as_array().unwrap().iter().filter(|c|c["type"]=="image").count();
        let summary=text(&full);
        assert_eq!(images(&full),4);
        assert_eq!(summary["previewCoverage"]["requestedJoints"],8);
        assert_eq!(summary["previewCoverage"]["attachedJoints"],4);
        assert_eq!(summary["previewCoverage"]["attachmentLimit"],4);
        assert_eq!(summary["previewOmittedJoints"],json!(&names[4..]));
        assert_eq!(summary["joints"].as_array().unwrap().len(),8);
        let strips=summary["strips"].as_array().unwrap();
        assert_eq!(strips.len(),8);
        for path in strips {assert!(std::path::Path::new(path.as_str().unwrap()).is_file());}
        assert!(std::path::Path::new(summary["report"].as_str().unwrap()).is_file());
        let budget=wire_len(&json!({"jsonrpc":"2.0","id":id,"result":full}))/2;
        let partial=inline_rom_pictures(&summary,&id,budget);
        let shown=images(&partial);
        assert!(shown>0&&shown<4,"actual joint sheets should be further omitted at half wire size");
        assert!(wire_len(&json!({"jsonrpc":"2.0","id":id,"result":partial}))<=budget);
        let limited=text(&partial);
        assert_eq!(limited["previewCoverage"]["attachedJoints"],shown);
        assert_eq!(limited["previewCoverage"]["omittedJoints"],8-shown);
        let omitted=limited["previewOmittedJoints"].as_array().unwrap();
        let files=limited["previewOmittedStrips"].as_array().unwrap();
        assert_eq!(omitted.len(),8-shown);
        assert_eq!(files.len(),omitted.len());
        for (name,path) in omitted.iter().zip(files) {
            let i=names.iter().position(|n|name.as_str()==Some(n.as_str())).unwrap();
            assert_eq!(path,&strips[i]);
            assert!(std::path::Path::new(path.as_str().unwrap()).is_file());
        }
        // Missing attachment files also count as omitted (not silently skipped).
        // Alter only the test reply path, never the actual saved sheet.
        let mut missing=summary.clone();
        missing["strips"][3]=json!(root.path().join("unavailable.png"));
        let missing=inline_rom_pictures(&missing,&id,usize::MAX);
        let v=text(&missing);
        assert_eq!(images(&missing),3);
        assert_eq!(v["previewOmittedJoints"],json!(&names[3..]));
        assert_eq!(v["previewCoverage"]["attachedJoints"],3);
    }

    #[test]
    fn render_composite_does_not_duplicate_individual_strips() {
        let result=json!({"contactSheet":"sheet.png","strips":["a.png","b.png","c.png","d.png","e.png"],
            "previewOmittedStrips":["e.png"]});
        assert_eq!(picture_paths("render",&result),vec!["sheet.png"]);
        assert_eq!(picture_paths("rom",&result),vec!["sheet.png","a.png","b.png","c.png","d.png"]);
        let no_sheet=json!({"contactSheet":null,"strips":["large.png"],"previewOmittedStrips":["large.png"],
            "previewCoverage":{"views":[],"framesPerView":24}});
        assert!(picture_paths("render",&no_sheet).is_empty());
    }

    #[test]
    fn picture_budget_preserves_full_text_and_whole_images() {
        let root = gb_core::file_access::ScratchDir::new(&std::env::temp_dir()).unwrap();
        let files: Vec<_> = ["big.png","small-Ω.png","other.png"].into_iter().map(|n| root.path().join(n)).collect();
        for (i,(p,n)) in files.iter().zip([2001,0,0]).enumerate() {
            let bytes = tiny_png(n+i);
            std::fs::write(p, bytes).unwrap();
        }
        let paths: Vec<_> = files.iter().map(|p| p.to_str().unwrap()).collect();
        let id = json!("request Ω \"quoted\"");
        let text = "{\"fold\":\"Ω\",\"report\":\"all\ntext\"}".to_owned();
        let response_len = |r: &Value| wire_len(&json!({"id":id,"jsonrpc":"2.0","result":r}));
        let full = inline_pictures(text.clone(), &paths, &id, usize::MAX);
        let full_size = response_len(&full);
        assert_eq!(full["content"].as_array().unwrap().len(), 4);
        assert_eq!(inline_pictures(text.clone(), &paths, &id, full_size), full);
        let one_over = inline_pictures(text.clone(), &paths, &id, full_size - 1);
        assert!(response_len(&one_over) < full_size);
        assert!(one_over["content"].as_array().unwrap().iter().any(|c| c["type"]=="text" && c["text"].as_str().unwrap().contains("Not shown inline")));
        let limited = inline_pictures(text.clone(), &paths, &id, 1100);
        let c = limited["content"].as_array().unwrap();
        assert!(response_len(&limited) <= 1100);
        assert_eq!(c[0]["text"],text);
        assert_eq!(c.iter().filter(|v| v["type"]=="image").count(),2);
        assert_eq!(c[1], full["content"][2]); assert_eq!(c[2], full["content"][3]);
        assert!(c[3]["text"].as_str().unwrap().contains(paths[0]));
        assert!(!c[3]["text"].as_str().unwrap().contains(paths[1]));
        let over = inline_pictures("full text".repeat(1500), &paths, &id, 20);
        assert_eq!(over["content"][0]["text"], "full text".repeat(1500));
        assert_eq!(over["content"].as_array().unwrap().len(),2);
        for path in paths { assert!(over["content"][1]["text"].as_str().unwrap().contains(path)); }
        assert_eq!(over["isError"],false);
    }

    #[test]
    fn picture_growth_after_open_is_not_an_unbounded_read() {
        let root = gb_core::file_access::ScratchDir::new(&std::env::temp_dir()).unwrap();
        let path = root.path().join("growth.png");
        let bytes = tiny_png(1);
        std::fs::write(&path, &bytes).unwrap();
        let pic = Picture::open(path.to_str().unwrap()).unwrap();
        assert_eq!(pic.size, bytes.len());
        std::fs::OpenOptions::new().append(true).open(&path).unwrap().write_all(b"extra").unwrap();
        assert!(pic.read().is_none());
    }

    #[test]
    fn scoped_recovery_child() {
        let Some(dir) = std::env::var_os("GB_TEST_MCP_RECOVERY_CHILD") else { return; };
        let dir = std::path::PathBuf::from(dir);
        gb_core::file_access::initialize_mcp(&["--project".into(),dir.display().to_string()]).unwrap();
        let args = json!({"recipe":"recipe.json","size":"128x96","views":"side","out":"picture"});
        let expected = call("render", &args);
        assert_eq!(expected["isError"],false,"{expected}");
        let first = guard("render", || {
            gb_core::file_access::begin_call();
            panic!("test before drawing");
        });
        assert_eq!(first["isError"],true);
        assert_eq!(first["content"].as_array().unwrap().len(),1);
        assert_eq!(first["content"][0]["type"],"text");
        let crash:Value=serde_json::from_str(first["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(crash,json!({"error":"Tool render stopped unexpectedly. See server error output. The MCP session is still accepting requests. Check any output files before retrying; this call may have written partial results."}));
        let actual = call("render", &args);
        assert_eq!(actual,expected);
        let refused = guard("render", || {
            gb_core::file_access::begin_call();
            assert!(gb_core::file_access::path(dir.parent().unwrap(),false).is_err());
            panic!("test after file refusal");
        });
        assert_eq!(refused["isError"],true);
        assert_eq!(refused["content"].as_array().unwrap().len(),1);
        assert_eq!(refused["content"][0]["type"],"text");
        let refusal:Value=serde_json::from_str(refused["content"][0]["text"].as_str().unwrap()).unwrap();
        let diagnostic=&refusal["diagnostic"];
        assert_eq!((diagnostic["code"].as_str(),diagnostic["path"].as_str()),(Some("file.scopeRefusal"),Some("/fileAccess")));
        assert_eq!(diagnostic["received"]["path"],json!(dir.parent().unwrap()));
        assert_eq!(diagnostic["received"]["access"],"read");
        assert_eq!(call("render", &args),expected);
    }

    #[test]
    fn scoped_unwind_recovers_same_tool_and_preserves_access_refusal() {
        let root = gb_core::file_access::ScratchDir::new(&std::env::temp_dir()).unwrap();
        std::fs::write(root.path().join("recipe.json"),crate::bodies::walker("recovery").to_string()).unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact","mcp::tests::scoped_recovery_child"])
            .env("GB_TEST_MCP_RECOVERY_CHILD",root.path())
            .status().unwrap();
        assert!(status.success());
    }

    // Tiny independently serialized animated, skinned triangle. No external
    // model, codec fixture, Blender, generated recipe or source-file mutation.
    fn fbx_roundtrip_glb() -> Vec<u8> {
        let mut bin=vec![];
        let mut views=vec![];
        let mut accessors=vec![];
        let floats=|a:&[f32]|a.iter().flat_map(|v|v.to_le_bytes()).collect::<Vec<_>>();
        let shorts=|a:&[u16]|a.iter().flat_map(|v|v.to_le_bytes()).collect::<Vec<_>>();
        let mut add=|data:Vec<u8>,component:u32,count:usize,kind:&str| {
            while bin.len()%4!=0 {bin.push(0);}
            let off=bin.len();
            views.push(json!({"buffer":0,"byteOffset":off,"byteLength":data.len()}));
            bin.extend(data);
            let a=accessors.len();
            accessors.push(json!({"bufferView":views.len()-1,"componentType":component,"count":count,"type":kind}));
            a
        };
        let p=add(floats(&[0.,0.,0., 1.,0.,0., 0.,1.,0.]),5126,3,"VEC3");
        let n=add(floats(&[0.,0.,1., 0.,0.,1., 0.,0.,1.]),5126,3,"VEC3");
        let uv=add(floats(&[0.,0., 1.,0., 0.,1.]),5126,3,"VEC2");
        let j=add(shorts(&[0;12]),5123,3,"VEC4");
        let w=add(floats(&[1.,0.,0.,0., 1.,0.,0.,0., 1.,0.,0.,0.]),5126,3,"VEC4");
        let ix=add(shorts(&[0,1,2]),5123,3,"SCALAR");
        let ibm=add(floats(&[1.,0.,0.,0., 0.,1.,0.,0., 0.,0.,1.,0., 0.,0.,0.,1.]),5126,1,"MAT4");
        let time=add(floats(&[0.,1.]),5126,2,"SCALAR");
        let move_keys=add(floats(&[0.,0.,0., 0.25,0.,0.]),5126,2,"VEC3");
        drop(add);
        accessors[p]["min"]=json!([0.,0.,0.]);accessors[p]["max"]=json!([1.,1.,0.]);
        accessors[time]["min"]=json!([0.]);accessors[time]["max"]=json!([1.]);
        while bin.len()%4!=0 {bin.push(0);}
        let root=json!({"asset":{"version":"2.0"},"scene":0,"scenes":[{"nodes":[0,1]}],
            "nodes":[{"name":"Triangle","mesh":0,"skin":0},{"name":"Joint"}],
            "meshes":[{"name":"Triangle","primitives":[{"attributes":{"POSITION":p,"NORMAL":n,"TEXCOORD_0":uv,"JOINTS_0":j,"WEIGHTS_0":w},"indices":ix,"material":0}]}],
            "materials":[{"name":"Red","pbrMetallicRoughness":{"baseColorFactor":[1.,0.,0.,1.],"metallicFactor":0.,"roughnessFactor":0.8}}],
            "skins":[{"skeleton":1,"joints":[1],"inverseBindMatrices":ibm}],
            "animations":[{"name":"move","samplers":[{"input":time,"output":move_keys,"interpolation":"LINEAR"}],"channels":[{"sampler":0,"target":{"node":1,"path":"translation"}}]}],
            "buffers":[{"byteLength":bin.len()}],"bufferViews":views,"accessors":accessors});
        let mut j=serde_json::to_vec(&root).unwrap();while j.len()%4!=0 {j.push(b' ');}
        let mut glb=b"glTF".to_vec();
        glb.extend(2u32.to_le_bytes());glb.extend(((12+8+j.len()+8+bin.len()) as u32).to_le_bytes());
        glb.extend((j.len() as u32).to_le_bytes());glb.extend(b"JSON");glb.extend(j);
        glb.extend((bin.len() as u32).to_le_bytes());glb.extend(b"BIN\0");glb.extend(bin);
        glb
    }

    #[test]
    fn fbx_conversion_cli_mcp_roundtrip_and_no_overwrite() {
        let dir=gb_core::file_access::ScratchDir::new(&std::env::temp_dir()).unwrap();
        let at=|name:&str|dir.path().join(name);
        let input=at("source.glb");
        let bytes=fbx_roundtrip_glb();
        std::fs::write(&input,&bytes).unwrap();
        let cli_out=at("cli.fbx");
        let mcp_out=at("mcp.fbx");
        let cli=|src:&std::path::Path,out:&std::path::Path|gb_tools::cmd::dispatch(&["glb".into(),"convert".into(),src.display().to_string(),"--out".into(),out.display().to_string()]);
        let a=cli(&input,&cli_out).unwrap();
        let reply=call("glb",&json!({"action":"convert","file":input,"out":mcp_out}));
        assert_eq!(reply["isError"],false,"{reply}");
        let b:Value=serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(a["summary"],b["summary"]);
        assert_eq!(a["clips"],json!(["move"]));
        assert_eq!(b["clips"],a["clips"]);
        assert_eq!(b["frameRate"],24.0); // first source-aligned supported rate for keys at 0 and 1 s
        for out in [&cli_out,&mcp_out] {
            assert!(std::fs::metadata(out).unwrap().len()>0);
            let detail:Value=serde_json::from_slice(&std::fs::read(out.with_extension("report.json")).unwrap()).unwrap();
            assert_eq!(detail["clips"],json!(["move"]));
            assert_eq!(detail["frameRate"],24.0);
        }
        let round=at("round.glb");
        let imported=cli(&mcp_out,&round).unwrap();
        assert!(imported["clips"].as_array().unwrap().iter().any(|c|c["name"]=="move"),"{imported}");
        assert_eq!(&std::fs::read(&round).unwrap()[..4],b"glTF");
        let previous=std::fs::read(&cli_out).unwrap();
        assert!(cli(&input,&cli_out).is_err());
        assert_eq!(std::fs::read(&cli_out).unwrap(),previous);
        let blocked=at("blocked.fbx");
        std::fs::write(blocked.with_extension("report.json"),b"existing").unwrap();
        assert!(cli(&input,&blocked).is_err());
        assert!(!blocked.exists());
        assert_eq!(std::fs::read(blocked.with_extension("report.json")).unwrap(),b"existing");
        let wrong=at("wrong.glb");
        assert!(cli(&input,&wrong).is_err());
        assert!(!wrong.exists());
        let wrong=at("texture.fbx");
        let reply=call("glb",&json!({"action":"convert","file":input,"out":wrong,"textures":dir.path()}));
        assert_eq!(reply["isError"],true,"{reply}");
        assert!(!wrong.exists());
        let malformed=at("malformed.glb");
        std::fs::write(&malformed,b"not a GLB").unwrap();
        let out=at("malformed.fbx");
        assert!(cli(&malformed,&out).is_err());
        assert!(!out.exists()&&!out.with_extension("report.json").exists());
        assert_eq!(std::fs::read(&input).unwrap(),bytes);
    }

    #[test]
    fn protocol() {
        let init = handle(&json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18"}})).unwrap();
        assert_eq!(init["result"]["serverInfo"]["name"], "globberator");
        let instructions=init["result"]["instructions"].as_str().unwrap();
        assert!(instructions.contains("try, render and rom return color pictures directly in the reply"),"{instructions}");
        assert!(handle(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"})).is_none());
        let list = handle(&json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"})).unwrap();
        for name in ["try","render","rom"] {
            let description=list["result"]["tools"].as_array().unwrap().iter().find(|t|t["name"]==name).unwrap()["description"].as_str().unwrap();
            assert!(description.contains("Returns color pictures"),"{name}: {description}");
            if name!="rom" {assert!(description.contains("whole clip"),"{name}: {description}");}
        }
        assert!(list["result"]["tools"].as_array().unwrap().iter().any(|t| t["name"] == "validate"));
        assert!(!list["result"]["tools"].as_array().unwrap().iter().any(|t| t["name"]=="check" || t["name"]=="inspect"));
        for (tool,args,code) in [("check",json!({"glb":"not-opened.glb"}),"command.retired"),
            ("inspect",json!({"recipe":"not-opened.json","out":"d"}),"command.retired"),
            ("keep",json!({"check":"d"}),"argument.retired"),
            ("kept",json!({"recipe":"r","override":true}),"argument.retired")] {
            let refused = call(tool,&args);
            assert_eq!(refused["isError"],true);
            let e:Value=serde_json::from_str(refused["content"][0]["text"].as_str().unwrap()).unwrap();
            assert_eq!(e["diagnostic"]["code"],code);
        }
        assert!(call("guide", &json!({"topic": "start"}))["isError"].as_bool().unwrap());
        assert!(call("help", &json!({"command": "motion fit"}))["content"][0]["text"].as_str().unwrap().contains("--observations"));
        let err = handle(&json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "describe", "arguments": {"part": "no_such_part"}}})).unwrap();
        assert_eq!(err["result"]["isError"], true);
        assert_eq!(handle(&json!({"jsonrpc": "2.0", "id": 4, "method": "bogus"})).unwrap()["error"]["code"], -32601);
    }
    #[test]
    fn opt_in_show_returns_an_actual_picture_and_invalid_options_write_nothing() {
        let dir = gb_core::file_access::ScratchDir::new(&std::env::temp_dir()).unwrap();
        let path = dir.path().join("source.json");
        let mut recipe = crate::bodies::walker("overlay");
        recipe["clay"]["voxel"] = json!(0.04);
        std::fs::write(&path, recipe.to_string()).unwrap();
        for (tool, mode, sheet_key) in [("try", "pieces", "sheet"), ("render", "floor", "contactSheet")] {
            let out = dir.path().join(tool);
            let args = json!({"recipe":path,"out":out,"size":"320x240","show":mode});
            let answer = call(tool, &args);
            assert_eq!(answer["isError"], false, "{answer}");
            let content = answer["content"].as_array().unwrap();
            let report: Value = serde_json::from_str(content[0]["text"].as_str().unwrap()).unwrap();
            assert_eq!(report["show"]["metric"], mode, "{report}");
            assert!(std::path::Path::new(report[sheet_key].as_str().unwrap()).is_file(), "{report}");
            assert!(content.iter().any(|c| c["type"] == "image" && c["mimeType"]=="image/png"), "{tool} did not return its picture");
        }
        let answer=call("try",&json!({"recipe":path,"out":dir.path().join("series"),"size":"240x160",
            "show":"stretch","clip":"walk","frames":2,"views":"side,front","fine":true}));
        assert_eq!(answer["isError"],false,"{answer}");
        let report:Value=serde_json::from_str(answer["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(report["show"]["sampling"]["sampledCount"],2);
        assert_eq!(report["previewCoverage"]["views"],json!(["side","front"]));
        assert_eq!(report["files"].as_array().unwrap().len(),6);
        assert!(report["files"].as_array().unwrap().iter().all(|p|std::path::Path::new(p.as_str().unwrap()).is_file()));
        assert_eq!(answer["content"].as_array().unwrap().iter().filter(|c|c["type"]=="image").count(),1);
        let no_file = dir.path().join("not-opened.json");
        for (tool, mut args) in [
            ("try", json!({"show":"overlap","between":"one"})),
            ("render", json!({"show":"floor","time":1})),
            ("try", json!({"show":"stretch","compare":true})),
            ("render", json!({"show":"pieces","wire":true})),
            ("try",json!({"show":"stretch","clip":"walk","time":0.2,"frames":2})),
            ("render",json!({"show":"pieces","clip":"walk","frames":2}))] {
            let out = dir.path().join("refused");
            args["recipe"] = json!(no_file);
            args["out"] = json!(out);
            let answer = call(tool, &args);
            assert_eq!(answer["isError"], true, "{answer}");
            assert!(!out.exists(), "{answer}");
            assert!(!answer["content"][0]["text"].as_str().unwrap().contains("not-opened.json"), "{answer}");
        }
    }

    #[test]
    fn validate_cli_mcp_routes_are_read_only() {
        let dir = gb_core::file_access::ScratchDir::new(&std::env::temp_dir()).unwrap();
        let path = dir.path().join("malformed.glb");
        let bytes = b"not a GLB";
        std::fs::write(&path, bytes).unwrap();
        let args = json!({"glb":path, "clips":"idle"});
        let cli = gb_tools::cmd::dispatch(&to_argv("validate", &args)).unwrap();
        let mcp = call("validate", &args);
        assert_eq!(mcp["isError"], true, "{mcp}");
        let result: Value = serde_json::from_str(mcp["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(result["validation"], cli["validation"]);
        assert_eq!(result["valid"], false, "{result}");
        assert_eq!(result["requiredClipsReadable"], false, "{result}");
        assert!(result["validation"]["errors"].as_u64().is_some_and(|n| n>0), "{result}");
        assert_eq!(std::fs::read(&path).unwrap().as_slice(), bytes);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn held_fluid_is_refused_by_mcp() {
        let args = json!({"action":"swing","recipe":"not-opened.json","clip":"idle",
            "held":"hinge","medium":"water","density":0});
        let result = call("motion", &args);
        assert_eq!(result["isError"], true);
        let e: Value = serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(e["diagnostic"]["code"], "swing.heldFluid");
        assert_eq!(e["diagnostic"]["path"], "--held");
        assert_eq!(e["diagnostic"]["received"], json!(["hinge"]));
        assert_eq!(e["diagnostic"]["allowed"], json!({"maxItems":0,"when":{"--medium":true}}));
    }
    /// The table that makes the tools is tested beside it. This asks the server.
    #[test]
    fn a_problem_leads_to_help_and_an_explicit_call_that_work() {
        let list = handle(&json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"})).unwrap();
        for command in gb_tools::actions::commands() { assert!(command == "mcp" || list["result"]["tools"].as_array().unwrap().iter().any(|t| t["name"] == command), "no tool for {command}"); }
        let read = |v: &Value| v["content"][0]["text"].as_str().unwrap().to_string();
        let found: Value = serde_json::from_str(&read(&call("find", &json!({"query": "is the creature balanced"})))).unwrap();
        let chosen = &found["found"][0];
        assert_eq!(chosen["action"], "rig mass", "{found}");
        assert_eq!(chosen["call"], json!({"tool":"help","arguments":{"command":"rig mass"}}), "{found}");
        assert_eq!(chosen["run"], "globberator help rig mass", "{found}");
        assert_eq!(chosen["syntax"], "globberator rig mass RECIPE", "{found}");
        let help = call("help", &chosen["call"]["arguments"]);
        assert_eq!(help["isError"], false, "{help}");
        assert!(read(&help).contains("--columns N"), "{help}");
        // The actual operation has explicit caller-provided input.
        let path = std::env::temp_dir().join(format!("gb-mcp-find-{}.json", std::process::id()));
        std::fs::write(&path, crate::bodies::walker("found").to_string()).unwrap();
        let args = json!({"action":"mass","recipe":path,"columns":60});
        let answer = call("rig", &args);
        assert!(answer["isError"] == false && read(&answer).contains("\"kg\""), "{answer}");
        std::fs::remove_file(path).unwrap();
        assert!(read(&call("help", &json!({"command": "motion mend"}))).contains("--bone BONE"));
        for (tool, args, code) in [("motion", json!({"action": "mend", "recipe": "r"}), "argument.missing"), ("motion", json!({"action": "fly"}), "command.unknownAction"), ("kept", json!({"recipe": "r", "id": "1", "override": true}), "argument.retired"),
            ("kept", json!({"recipe": ["r", "--override"], "id": "1", "note": "x"}), "argument.invalidValue"), ("kept", json!({"recipe": "r", "id": "1", "note": "--override"}), "argument.invalidValue"), ("rig", json!({"action": "mass", "recipe": "r", "columns": "many"}), "argument.invalidValue")] {
            let answer = call(tool, &args);
            assert_eq!(answer["isError"],true);
            let e:Value=serde_json::from_str(&read(&answer)).unwrap();
            assert_eq!(e["diagnostic"]["code"],code,"{answer}");
        }
    }
    fn to_argv(name: &str, args: &Value) -> Vec<String> { super::to_argv(name, args).unwrap() }
    #[test]
    fn sculpting_and_a_seat_come_back_as_pictures() {
        let dir = std::env::temp_dir().join(format!("gb-mcp-look-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut recipe = crate::bodies::walker("look");
        recipe["clay"]["voxel"] = json!(0.03);
        recipe["parts"] = json!([{"uid": "horn", "part": "prims", "surface": "independent", "mount": {"bind": ["r0", "r1", 0.5], "theta": 90, "depth": 0.7}, "mirror": false,
            "params": {"shapes": [{"type": "cone", "a": [0, 0, 0], "b": [0, 0.3, 0], "r": [0.06, 0.03]}]}}]);
        recipe["sculpt"] = json!({"ops": [{"id": "dent", "op": "inflate", "frame": {"station": "r0"}, "mask": {"sphere": [0, 0, 0]}, "radius": 0.3, "falloff": 0.1, "strength": 0.03}]});
        let path = dir.join("look.json");
        std::fs::write(&path, recipe.to_string()).unwrap();
        for (tool, args) in [("sculpt", json!({"action": "preview", "recipe": path, "out": dir.join("sculpt")})), ("mount", json!({"recipe": path, "parts": "horn", "out": dir.join("mount")}))] {
            let answer = call(tool, &args);
            assert_eq!(answer["isError"], false, "{answer}");
            assert!(answer["content"].as_array().unwrap().iter().any(|c| c["type"] == "image"), "{tool} showed no picture");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
    /// Real calls: what each new argument asks for is what comes back.
    #[test]
    fn a_component_is_sampled_and_found_and_a_touch_takes_its_sizes() {
        let dir = std::env::temp_dir().join(format!("gb-mcp-component-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let at = |n: &str| dir.join(n).display().to_string();
        let ok = |tool: &str, args: Value| -> (Value, usize) {
            let answer = call(tool, &args);
            assert_eq!(answer["isError"], false, "{tool} {args}: {answer}");
            let content = answer["content"].as_array().unwrap();
            (serde_json::from_str(content[0]["text"].as_str().unwrap()).unwrap(), content.iter().filter(|c| c["type"] == "image").count())
        };
        let mut plain = gb_tools::ops::new_recipe("plain", "blank").unwrap();
        plain["clay"]["voxel"] = json!(0.03);
        let mut stalked = plain.clone();
        stalked["skeleton"] = json!({"joints": [
            {"id": "stalk", "parent": "chest", "station": "r1", "at": [0, 0.12, 0], "radius": 0.05},
            {"id": "stalk_tip", "parent": "stalk", "at": [0, 0.2, 0], "radius": 0.04, "socket": "bud"}]});
        std::fs::write(at("from.json"), stalked.to_string()).unwrap();
        std::fs::write(at("to.json"), plain.to_string()).unwrap();
        std::fs::create_dir_all(dir.join(".globberator/presets")).unwrap();
        ok("preset", json!({"action": "derive", "kind": "component", "id": "stalk", "recipe": at("from.json"), "out": at("stalk.json")}));
        let mut component: Value = serde_json::from_slice(&std::fs::read(at("stalk.json")).unwrap()).unwrap();
        component["summary"] = json!("a stalk with a bud");
        component["inputs"] = json!({"tall": {"targets": ["/joints/1/at/1"], "units": "recipe", "range": [0.15, 0.25], "value": 0.2}});
        std::fs::write(at("stalk.json"), component.to_string()).unwrap();
        let project = dir.display().to_string();
        let (sampled, pictures) = ok("preset", json!({"action": "sample", "recipe": at("to.json"), "preset": at("stalk.json"), "uid": "horn", "lods": "1500,600,300", "renders": at("looks"), "views": "side",
            "out": at(".globberator/presets/component-stalk.json")}));
        assert_eq!((sampled["samples"].as_array().unwrap().len(), pictures), (3, 3), "{sampled}");
        assert_eq!(sampled["inputs"]["tall"]["range"], json!([0.15, 0.25]), "{sampled}");
        let points=sampled["samples"].as_array().unwrap();
        assert_eq!(points.iter().map(|r|r["value"].clone()).collect::<Vec<_>>(),json!([0.15,0.2,0.25]).as_array().unwrap().clone(),"{sampled}");
        assert!(points.iter().all(|r|r["built"]==true) && sampled["inputs"]["tall"].get("tested").is_none(),"{sampled}");
        for (extra, found) in [(json!({"socket": "bud", "fits": "tall=0.2"}), true), (json!({"socket": "claw"}), false), (json!({"fits": "tall=0.4"}), false)] {
            let mut args = json!({"action": "search", "term": "stalk", "project": project});
            args.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
            assert_eq!(ok("preset", args.clone()).0.to_string().contains("component-stalk.json"), found, "{args}");
        }
        // Clay and seat sizes reach the measurement.
        let mut walker = crate::bodies::walker("sizes");
        walker["clay"]["voxel"] = json!(0.03);
        std::fs::write(at("walker.json"), walker.to_string()).unwrap();
        let listed = ok("motion",json!({"action":"touch","recipe":at("walker.json"),"list":true,"voxel":0.04})).0;
        assert!(listed["lods"][0]["parts"].as_array().unwrap().contains(&json!("body")),"{listed}");
        let incompatible = call("motion",&json!({"action":"touch","recipe":at("walker.json"),"list":true,"between":["fore_L,body"]}));
        assert_eq!(incompatible["isError"],true,"{incompatible}");
        let d:Value=serde_json::from_str(incompatible["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(d["diagnostic"]["code"],"touch.listOptions");
        assert_eq!(d["diagnostic"]["path"],"--list");
        assert_eq!(d["diagnostic"]["received"]["--between"],json!(["fore_L,body"]));
        let broad=ok("motion",json!({"action":"touch","recipe":at("walker.json"),"clips":"walk","voxel":0.04})).0;
        let shown=broad["pairs"].as_array().unwrap().len();
        assert!(shown<=12 && broad["pairCount"].as_u64().unwrap()>=shown as u64 && broad["shownPairs"]==shown,"{broad}");
        assert!(broad.get("reviewCounts").is_none() && broad["reviewOutput"].as_str().unwrap().contains("--out DIR"),"{broad}");
        if let Some(estimates)=broad["estimates"].as_array(){assert!(estimates.len()<=12,"{broad}");}
        let measured = |args: Value| { let mut a = json!({"action": "touch", "recipe": at("walker.json"), "clips": "walk", "between": ["fore_L,body"]}); a.as_object_mut().unwrap().extend(args.as_object().unwrap().clone()); ok("motion", a).0 };
        let (small, large) = (measured(json!({"voxel": 0.04, "seat": 0.01})), measured(json!({"voxel": 0.04, "seat": 0.3})));
        assert_ne!(small["pairs"][0]["seatReachM"], large["pairs"][0]["seatReachM"], "{small}");
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn paired_preview_matches_cli_and_rejects_invalid_tip() {
        let mut recipe=crate::bodies::walker("paired");
        recipe["clay"]["voxel"]=json!(0.016);
        let path=std::env::temp_dir().join(format!("paired-{}.json",std::process::id()));
        std::fs::write(&path,serde_json::to_vec(&recipe).unwrap()).unwrap();
        let args=json!({"action":"resolve","recipe":path});
        let graph=gb_tools::cmd::dispatch(&to_argv("rig",&args)).unwrap();
        let u=recipe["limbs"][0]["radii"].as_array().unwrap().last().unwrap().as_f64().unwrap();
        let tip=json!({"part":"prims","params":{"shapes":[{"type":"cone","a":([0.0,0.2,0.0].map(|x|x*u)),"b":([0.0,-0.9,0.25].map(|x|x*u)),"r":([1.0,1.25].map(|x|x*u))}],
            "contacts":{"heel":([0.0,-2.0,-0.35].map(|x|x*u)),"toe":([0.0,-2.0,0.85].map(|x|x*u))}}});
        let tip_path=path.with_extension("tip.json");
        std::fs::write(&tip_path,tip.to_string()).unwrap();
        for (arg,valid) in [(json!(&tip_path),true),(json!("hand_pincer"),false),(json!("hoof"),false)] {
            let args=json!({"action":"resolve","recipe":path,"limb":"fore","tip":arg,"revision":graph["revision"]});
            let cli=gb_tools::cmd::dispatch(&to_argv("rig",&args));
            let mcp=call("rig",&args);
            assert_eq!(mcp["isError"],!valid);
            let text=mcp["content"][0]["text"].as_str().unwrap();
            if valid {assert_eq!(text,gb_tools::jsfmt::pretty(&cli.unwrap()));}
            else {
                let error: Value = serde_json::from_str(text).unwrap();
                assert_eq!(error, crate::error_json(&cli.unwrap_err()));
                assert_eq!(error["diagnostic"]["code"], "rig.unknownTip");
                assert_eq!(error["diagnostic"]["path"], "/limbs/0/tip/part");
                assert_eq!(error["diagnostic"]["received"], arg);
                assert_eq!(error["diagnostic"]["allowed"]["const"], "prims");
            }
        }
        std::fs::remove_file(tip_path).unwrap();
        let ops = path.with_extension("ops.json");
        let out = path.with_extension("candidate.json");
        let args = json!({"action":"resolve","recipe":path,"revision":graph["revision"],"ops":ops,"out":out});
        for (part, valid) in [(json!("hand_pincer"), false), (json!({"part":"hoof"}),false), (tip, true)] {
            let edits = json!([{"op":"swapTip","uid":"fore","tip":part}]);
            std::fs::write(&ops, edits.to_string()).unwrap();
            let result = call("rig", &args);
            assert_eq!(result["isError"], !valid, "{result}");
            assert_eq!(out.exists(), valid);
            if valid {
                let candidate: Value = serde_json::from_slice(&std::fs::read(&out).unwrap()).unwrap();
                assert_eq!(candidate["limbs"][0]["tip"], gb_tools::jsfmt::normalize(part));
                std::fs::remove_file(&out).unwrap();
            }
        }
        std::fs::remove_file(ops).unwrap();
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn new_defaults_to_the_same_blank_as_the_cli() {
        let dir = std::env::temp_dir().join(format!("gb-mcp-new-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (a, b, c) = (dir.join("a.json"), dir.join("b.json"), dir.join("c.json"));
        let default = call("new", &json!({"out": a}));
        let explicit = call("new", &json!({"out": b, "template": "blank"}));
        assert_eq!(default["isError"], false);
        assert_eq!(std::fs::read(&a).unwrap(), std::fs::read(&b).unwrap());
        let cli = gb_tools::cmd::dispatch(&["new".into(), "--out".into(), c.display().to_string()]).unwrap();
        assert_eq!(std::fs::read(&a).unwrap(), std::fs::read(&c).unwrap());
        let text: Value = serde_json::from_str(default["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!((text["template"].clone(), text["defaulted"].clone()), (json!("blank"), json!(true)));
        assert_eq!(text["note"], cli["note"]);
        let text: Value = serde_json::from_str(explicit["content"][0]["text"].as_str().unwrap()).unwrap();
        assert!(text.get("defaulted").is_none());
        let removed_out = dir.join("removed_quad.json");
        let removed = call("new", &json!({"out": removed_out, "template": "quadruped"}));
        assert_eq!(removed["isError"], true, "{removed}");
        let err_text = removed["content"][0]["text"].as_str().unwrap();
        let e:Value=serde_json::from_str(err_text).unwrap();
        assert_eq!(e["diagnostic"]["code"],"recipe.removedTemplate");
        assert_eq!(e["diagnostic"]["received"],"quadruped");
        assert_eq!(e["diagnostic"]["allowed"]["enum"],json!(["blank"]));
        assert!(!removed_out.exists(), "removed quadruped starter must not write output");
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn argv_mapping() {
        assert_eq!(to_argv("preview",&json!({"glb":"a.glb","out":"v.html"})),["preview","a.glb","--out","v.html"]);
        assert_eq!(to_argv("anatomy",&json!({"action":"validate","recipe":"r","views":"top"})),["anatomy","validate","r","--views","top"]);
        assert_eq!(to_argv("reference",&json!({"action":"measure","spec":"m"})),["reference","measure","--spec","m"]);
        assert_eq!(to_argv("reference",&json!({"action":"lock","manifest":"m.json","recipe":"r.json","out":"l.json"})),["reference","lock","m.json","--recipe","r.json","--out","l.json"]);
        assert_eq!(to_argv("reference",&json!({"action":"compare","recipe":"r.json","lock":"l.json","out":"d"})),["reference","compare","r.json","--lock","l.json","--out","d"]);
        assert_eq!(to_argv("rig",&json!({"action":"edit","recipe":"r","mode":"pivot","mirror":true,"delta":"0,0,1"})),["rig","edit","r","--mode","pivot","--mirror","--delta","0,0,1"]);
        assert_eq!(to_argv("rig",&json!({"action":"optimize","recipe":"r","preserve_shape":true})),["rig","optimize","r","--preserve-shape"]);
        assert_eq!(to_argv("preset",&json!({"action":"derive","kind":"clip","id":"spin","recipe":"r"})),["preset","derive","clip","spin","--recipe","r"]);
        assert_eq!(to_argv("preset",&json!({"action":"apply","preset":"p","recipe":"r","out":"o"})),["preset","apply","r","p","--out","o"]);
        assert_eq!(to_argv("preset",&json!({"action":"update","recipe":"r","uid":"horn","out":"o"})),["preset","update","r","--uid","horn","--out","o"]);
        assert_eq!(to_argv("preset",&json!({"action":"apply","preset":"p","recipe":"r","inputs":{"length":0.1}})),["preset","apply","r","p","--inputs","{\"length\":0.1}"]);
        assert_eq!(to_argv("reference",&json!({"action":"promote","name":"v1","dir":"out"})),["reference","promote","v1","--dir","out"]);
        assert_eq!(super::to_argv("inspect",&json!({"recipe":"r","out":"o"})).unwrap_err().downcast_ref::<gb_core::diagnostic::Diagnostic>().unwrap().code,"command.retired");
        assert_eq!(to_argv("render",&json!({"recipe":"r","show":"overlap","between":"arm,body","out":"o"})),["render","r","--show","overlap","--between","arm,body","--out","o"]);
        assert_eq!(to_argv("study",&json!({"recipe":"r","spec":"s","out":"o","draft":true})),["study","r","--spec","s","--out","o","--draft"]);
        assert_eq!(to_argv("optimize",&json!({"recipe":"r","spec":"s","out":"o"})),["optimize","r","--spec","s","--out","o"]);
        assert_eq!(to_argv("surface", &json!({"recipe": "r.json", "x": 0, "y": 1.5, "z": -0.2})), ["surface", "r.json", "0", "1.5", "-0.2"]);
        assert_eq!(to_argv("keep",&json!({"recipe":"r.json","note":"saved"})),["keep","r.json","--note","saved"]);
        assert_eq!(to_argv("kept", &json!({"recipe": "r.json", "deliver": "out", "no_video": true})), ["kept", "r.json", "--deliver", "out", "--no-video"]);
        assert_eq!(to_argv("build", &json!({"recipe": "r", "out": "o", "no_anim": true, "dense": false})), ["build", "r", "--out", "o", "--no-anim"]);
    }
    #[test]
    fn a_file_or_a_part_comes_before_the_options() {
        assert_eq!(to_argv("import", &json!({"file": "a.obj", "out": "s.json", "keep": true})), ["import", "a.obj", "--out", "s.json", "--keep"]);
        assert_eq!(to_argv("mount", &json!({"recipe": "r.json", "parts": "a,b", "out": "d"})), ["mount", "review", "r.json", "a,b", "--out", "d"]);
        assert_eq!(to_argv("motion", &json!({"action": "deform", "glb": "a.glb", "diagnose": "d", "recipe": "r.json"})), ["motion", "deform", "a.glb", "--diagnose", "d", "--recipe", "r.json"]);
        assert_eq!(to_argv("motion", &json!({"action": "audit", "glb": "a.glb"})), ["motion", "audit", "a.glb"]);
    }
    #[test]
    fn a_touch_measures_the_file_and_takes_what_is_meant_from_the_recipe() {
        let argv = |a: Value| to_argv("motion", &a);
        assert_eq!(argv(json!({"action": "touch", "glb": "a.glb", "recipe": "r.json"})), ["motion", "touch", "a.glb", "--recipe", "r.json"]);
        assert_eq!(argv(json!({"action": "touch", "recipe": "r.json", "between": ["a,b", "c,d"]})), ["motion", "touch", "r.json", "--between", "a,b", "--between", "c,d"]);
        assert_eq!(argv(json!({"action": "clear", "recipe": "r.json", "clip": "walk", "between": ["a,b"], "most": 10})), ["motion", "clear", "r.json", "--clip", "walk", "--between", "a,b", "--most", "10"]);
        assert_eq!(argv(json!({"action": "mend", "recipe": "r.json", "clip": "fold", "bone": "hind_1_L"})), ["motion", "mend", "r.json", "--clip", "fold", "--bone", "hind_1_L"]);
        assert_eq!(argv(json!({"action": "mend", "recipe": "r.json", "bone": "hind_0_L", "clip": "fold", "form": true})), ["motion", "mend", "r.json", "--bone", "hind_0_L", "--clip", "fold", "--form"]);
        for action in ["plan", "list"] { assert_eq!(argv(json!({"action": action, "recipe": "r.json"})), ["motion", action, "r.json"]); }
    }
    #[test]
    fn base64() { assert_eq!(b64(b"Man"), "TWFu"); assert_eq!(b64(b"Ma"), "TWE="); assert_eq!(b64(b"M"), "TQ=="); }
}
