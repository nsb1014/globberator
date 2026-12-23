//! `motion.clips.NAME.drift`: small irregular motion. Each entry becomes an
//! ordinary track before anything reads the clip, so whatever a track can
//! drive can drift, and feet, springs, ops and holds treat it as they would
//! any other. A loop closes, and the same recipe always drifts the same way.
use super::m3::smooth;
use anyhow::{bail, ensure, Context, Result};
use gb_core::json as j;
use serde_json::{json, Map, Value};
use std::borrow::Cow;

const FIELDS: [&str; 4] = ["by", "every", "seed", "chain"];
/// Keys a second. Dense, as a track eases to a stop at every key.
const RATE: f64 = 120.0;

/// A number from -1 to 1 for each seed and place.
fn chance(seed: u64, i: u64) -> f64 {
    let mut x = seed ^ i.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 31;
    (x >> 11) as f64 / (1u64 << 52) as f64 - 1.0
}

fn seed(parts: &[&str], n: u64) -> u64 {
    parts.iter().flat_map(|p| p.bytes().chain([0])).fold(0xcbf2_9ce4_8422_2325 ^ n.wrapping_mul(0x0100_0000_01b3), |h, b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3))
}

/// A smooth wander through chance values, `cells` of them over 0 to 1. It
/// repeats when it is `closed`.
fn wander(seed: u64, at: f64, cells: usize, closed: bool) -> f64 {
    let x = at * cells as f64 + 0.5 * (chance(seed, u64::MAX) + 1.0);
    let (i, t) = (x.floor(), x - x.floor());
    let v = |k: i64| { let n = i as i64 + k; chance(seed, if closed { n.rem_euclid(cells as i64) } else { n + 8 } as u64) };
    let w = [(1.0 - t).powi(3), 3.0 * t.powi(3) - 6.0 * t * t + 4.0, -3.0 * t.powi(3) + 3.0 * t * t + 3.0 * t + 1.0, t.powi(3)];
    (0..4).map(|k| w[k] * v(k as i64 - 1)).sum::<f64>() / 6.0
}

/// Rows of `[t, value, ...]` for one track. `shared` is what a chain does together.
fn rows(own: u64, shared: Option<(u64, f64)>, by: &[f64], cells: usize, steps: usize, length: f64, looped: bool, positive: bool) -> Vec<Vec<f64>> {
    let columns: Vec<Vec<f64>> = by.iter().enumerate().map(|(c, most)| {
        let mut v: Vec<f64> = (0..=steps).map(|i| {
            let at = i as f64 / steps as f64;
            let alone = wander(own.wrapping_add(c as u64 * 7919), at, cells, looped);
            shared.map_or(alone, |(s, late)| 0.75 * wander(s.wrapping_add(c as u64 * 7919), if looped { (at - late).rem_euclid(1.0) } else { at - late }, cells, looped) + 0.4 * alone)
        }).collect();
        if looped { v[steps] = v[0]; }
        // About its middle, and as far as it says at the most.
        let mean = v[..steps].iter().sum::<f64>() / steps as f64;
        let peak = v.iter().map(|x| (x - mean).abs()).fold(1e-12, f64::max);
        v.iter().enumerate().map(|(i, x)| {
            let x = (x - mean) / peak;
            // An action leaves from its first pose and comes back to its last.
            let ends = if looped { 1.0 } else { let k = (i.min(steps - i) as f64 * cells as f64 / steps as f64).min(1.0); smooth(k) };
            most * ends * if positive { 0.5 * (x + 1.0) } else { x }
        }).collect()
    }).collect();
    (0..=steps).map(|i| std::iter::once(length * i as f64 / steps as f64).chain(columns.iter().map(|c| c[i])).collect()).collect()
}

/// A track's own keys read at `t`, eased as every track is.
fn read(keys: &[Vec<f64>], t: f64) -> Vec<f64> {
    let i = keys.partition_point(|k| k[0] < t);
    if i == 0 { return keys[0].clone(); }
    let a = &keys[i - 1];
    keys.get(i).map_or(a.clone(), |b| { let s = smooth((t - a[0]) / (b[0] - a[0])); a.iter().zip(b).map(|(x, y)| x + (y - x) * s).collect() })
}

/// The clip with its drift written out as tracks. Its own tracks must have been
/// checked: what is wrong with them can't be seen in the result.
pub fn laid<'a>(clip: &str, spec: &'a Value) -> Result<Cow<'a, Value>> {
    let Some(all) = spec.get("drift") else { return Ok(Cow::Borrowed(spec)) };
    let root = format!("motion.clips.{clip}.drift");
    let all = all.as_object().with_context(|| format!("{root}: expected {{\"TRACK\": {{\"by\": ..., \"every\": ...}}}}"))?;
    let phase = spec.get("base").is_some();
    let (field, length, looped) = if phase { ("overlay", 1.0, true) } else {
        ("tracks", spec["length"].as_f64().filter(|l| l.is_finite() && *l > 0.0).with_context(|| format!("{root}: a clip that drifts needs a length"))?, spec["loop"] == true)
    };
    let steps = if phase { 480 } else { (length * RATE).ceil().clamp(24.0, 20_000.0) as usize };
    let mut out = spec.clone();
    out.as_object_mut().unwrap().remove("drift");
    if out.get(field).is_none() { out[field] = Value::Object(Map::new()); }
    let tracks = out[field].as_object_mut().unwrap();
    for (name, d) in all {
        let at = || format!("{root}.{name}");
        for k in d.as_object().with_context(|| format!("{}: expected {{by, every, seed, chain}}", at()))?.keys() { ensure!(FIELDS.contains(&k.as_str()), "{}: unknown field {k:?} (valid: {})", at(), FIELDS.join(", ")); }
        let by: Vec<f64> = match &d["by"] { Value::Number(n) => n.as_f64().into_iter().collect(), v => serde_json::from_value(v.clone()).unwrap_or_default() };
        let bone = name.strip_prefix("bone:").and_then(|n| n.rsplit_once('.'));
        let wide = match bone { Some((_, "rotation" | "translation")) => 3, _ if name.ends_with(".hand") => 3, _ => 1 };
        ensure!(by.len() == wide && by.iter().all(|x| x.is_finite()), "{}: by is the most it moves{}", at(), if wide == 3 { ", [x, y, z]" } else { ", one number" });
        let every = d["every"].as_f64().filter(|e| e.is_finite() && *e > 0.0).with_context(|| format!("{}: every is about how long it takes to change its mind, in {}", at(), if phase { "shares of the cycle" } else { "seconds" }))?;
        ensure!(every <= 0.5 * length + 1e-9, "{}: every {every} is too long for a clip of {length}; use at most half of it", at());
        ensure!(every * 8.0 >= length / steps as f64 * 64.0, "{}: every {every} is too short to see", at());
        let cells = (length / every).round().max(2.0) as usize;
        let own = d.get("seed").map_or(Ok(0), |s| s.as_u64().with_context(|| format!("{}: seed is a whole number", at())))?;
        // How far on a shape, a driver or a hand's weight is has a floor of 0.
        let positive = ["shape:", "driver:"].iter().any(|p| name.starts_with(p)) || name.ends_with(".weight");
        let mut names = vec![name.clone()];
        if let Some(chain) = d.get("chain") {
            let Some((_, channel)) = bone else { bail!("{}: chain is for bone tracks", at()) };
            for b in chain.as_array().with_context(|| format!("{}: chain is a list of bones", at()))? { names.push(format!("bone:{}.{channel}", b.as_str().with_context(|| format!("{}: chain is a list of bones", at()))?)); }
        }
        // Nothing to add, so the tracks stay exactly as written.
        if by.iter().all(|x| *x == 0.0) { continue; }
        let together = seed(&[clip, name, "chain"], own);
        for (k, track) in names.iter().enumerate() {
            let shared = (names.len() > 1).then(|| (together, 0.2 * k as f64 / cells as f64));
            let mut rows = rows(seed(&[clip, track], own), shared, &by, cells, steps, length, looped, positive);
            if let Some(had) = tracks.get(track) {
                let keys: Vec<Vec<f64>> = serde_json::from_value(had.clone()).ok().filter(|k: &Vec<Vec<f64>>| !k.is_empty() && k.iter().all(|r| r.len() == by.len() + 1) && k.windows(2).all(|w| w[0][0] < w[1][0]))
                    .with_context(|| format!("{}: {track} already moves by something other than plain keys; let another bone drift", at()))?;
                // Each of its own keys stays a key, however close to the next.
                let mut times: Vec<f64> = rows.iter().chain(&keys).map(|r| r[0]).collect();
                times.sort_by(f64::total_cmp);
                times.dedup();
                rows = times.into_iter().map(|t| { let mut r = read(&rows, t); r[0] = t; r }).collect();
                let end = |v: f64| if positive { v.min(1.0) } else { v };
                for r in &mut rows { let t = r[0]; for (x, h) in r.iter_mut().zip(read(&keys, t)).skip(1) { *x = end(*x + h); } }
            }
            tracks.insert(track.clone(), json!(rows));
        }
    }
    Ok(Cow::Owned(out))
}

/// What drifts in a clip, for its report.
pub fn report(spec: &Value) -> Option<Value> {
    spec.get("drift").and_then(Value::as_object).map(|d| json!(d.iter().map(|(k, v)| (k.clone(), json!({"by": v["by"], "every": v["every"], "chain": j::arr(v, "chain").len() + 1}))).collect::<Map<_, _>>()))
}
