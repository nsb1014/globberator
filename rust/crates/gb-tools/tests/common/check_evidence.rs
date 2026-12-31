//! Read exact measurements from the full saved report, not the concise reply.
use serde_json::Value;
use std::path::Path;

#[allow(dead_code)]
pub fn read_check(root: &Path, reply: &Value) -> Value {
    let path = root.join(reply["report"].as_str().expect("check must return a report path"));
    let mut saved: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    if saved["gates"].is_object() {
        // Keep the actual saved rows, adapting only the nested schema for
        // existing measurement assertions. No measurement is reconstructed.
        let gates = saved["gates"].clone();
        saved["pass"] = gates["pass"].clone();
        saved["gates"] = gates["gates"].clone();
        saved["behavior"] = gates["behavior"].clone();
        saved["deformedContacts"] = saved["game"]["deformedContacts"].clone();
        saved["connectionCoverage"] = saved["connections"]["coverage"].clone();
    }
    assert_eq!(saved["pass"], reply["pass"], "saved/printed outcome disagrees: {}", path.display());
    saved["report"] = reply["report"].clone();
    saved["glb"] = reply["glb"].clone();
    saved
}
