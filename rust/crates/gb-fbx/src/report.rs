//! Original FBX metadata extraction and exhaustive unsupported-feature reporting.
//!
//! Nothing in an FBX scene is dropped silently: every unsupported element,
//! missing texture, extra UV/color set, or deformer limitation is listed by name.
use serde_json::{json, Map, Value};

pub(crate) fn axis_name(axis: ufbx::CoordinateAxis) -> &'static str {
    match axis {
        ufbx::CoordinateAxis::PositiveX => "+X",
        ufbx::CoordinateAxis::NegativeX => "-X",
        ufbx::CoordinateAxis::PositiveY => "+Y",
        ufbx::CoordinateAxis::NegativeY => "-Y",
        ufbx::CoordinateAxis::PositiveZ => "+Z",
        ufbx::CoordinateAxis::NegativeZ => "-Z",
        ufbx::CoordinateAxis::Unknown => "unknown",
    }
}

pub(crate) fn inherit_mode_name(mode: ufbx::InheritMode) -> &'static str {
    match mode {
        ufbx::InheritMode::Normal => "Normal",
        ufbx::InheritMode::IgnoreParentScale => "IgnoreParentScale",
        ufbx::InheritMode::ComponentwiseScale => "ComponentwiseScale",
    }
}

pub(crate) fn elem_name(e: &ufbx::Element, fallback: &str) -> String {
    let s = e.name.as_ref();
    if s.is_empty() {
        format!("{fallback}#{}", e.element_id)
    } else {
        s.to_string()
    }
}

fn non_zero_vec3(props: &ufbx::Props, key: &str, default: [f64; 3]) -> Option<[f64; 3]> {
    let p = props.find_prop(key)?;
    let v = [p.value_vec4.x, p.value_vec4.y, p.value_vec4.z];
    let eps = 1e-7;
    if (v[0] - default[0]).abs() > eps
        || (v[1] - default[1]).abs() > eps
        || (v[2] - default[2]).abs() > eps
    {
        Some(v)
    } else {
        None
    }
}

/// Extract original FBX pivot, pre/post rotation, geometric transform, and inherit mode
/// metadata for nodes that have non-default values, so later editing/export steps can
/// preserve them even though pivots/pre-rotations are baked for viewing.
pub(crate) fn collect_node_metadata(scene: &ufbx::Scene) -> Vec<Value> {
    let mut out = Vec::new();
    for node in &scene.nodes {
        if node.is_root {
            continue;
        }
        let props = &node.element.props;
        let mut entry = Map::new();
        for (key, field, def) in [
            ("PreRotation", "preRotationDeg", [0.0, 0.0, 0.0]),
            ("PostRotation", "postRotationDeg", [0.0, 0.0, 0.0]),
            ("RotationPivot", "rotationPivot", [0.0, 0.0, 0.0]),
            ("ScalingPivot", "scalingPivot", [0.0, 0.0, 0.0]),
            ("RotationOffset", "rotationOffset", [0.0, 0.0, 0.0]),
            ("ScalingOffset", "scalingOffset", [0.0, 0.0, 0.0]),
            ("GeometricTranslation", "geometricTranslation", [0.0, 0.0, 0.0]),
            ("GeometricRotation", "geometricRotationDeg", [0.0, 0.0, 0.0]),
            ("GeometricScaling", "geometricScaling", [1.0, 1.0, 1.0]),
        ] {
            if let Some(v) = non_zero_vec3(props, key, def) {
                entry.insert(field.into(), json!(v));
            }
        }
        if node.original_inherit_mode != ufbx::InheritMode::Normal {
            entry.insert(
                "originalInheritMode".into(),
                json!(inherit_mode_name(node.original_inherit_mode)),
            );
        }
        if !entry.is_empty() {
            entry.insert("node".into(), json!(elem_name(&node.element, "node")));
            out.push(Value::Object(entry));
        }
    }
    out
}

/// Push a structured unsupported-feature record.
pub(crate) fn push_unsupported(
    list: &mut Vec<Value>,
    kind: &str,
    name: impl Into<String>,
    reason: impl Into<String>,
) {
    list.push(json!({
        "kind": kind,
        "name": name.into(),
        "reason": reason.into(),
    }));
}

/// Collect scene-level FBX element types that are not converted into GLB.
pub(crate) fn collect_scene_unsupported(scene: &ufbx::Scene, out: &mut Vec<Value>) {
    for l in &scene.lights {
        push_unsupported(out, "light", elem_name(&l.element, "light"), "lights are not imported into GLB");
    }
    for c in &scene.cameras {
        push_unsupported(out, "camera", elem_name(&c.element, "camera"), "cameras are not imported into GLB");
    }
    for n in &scene.nurbs_curves {
        push_unsupported(out, "nurbsCurve", elem_name(&n.element, "nurbsCurve"), "NURBS curves are not imported into GLB");
    }
    for n in &scene.nurbs_surfaces {
        push_unsupported(out, "nurbsSurface", elem_name(&n.element, "nurbsSurface"), "NURBS surfaces are not imported into GLB");
    }
    for n in &scene.nurbs_trim_surfaces {
        push_unsupported(out, "nurbsTrimSurface", elem_name(&n.element, "nurbsTrimSurface"), "NURBS trim surfaces are not imported into GLB");
    }
    for n in &scene.nurbs_trim_boundaries {
        push_unsupported(out, "nurbsTrimBoundary", elem_name(&n.element, "nurbsTrimBoundary"), "NURBS trim boundaries are not imported into GLB");
    }
    for l in &scene.line_curves {
        push_unsupported(out, "lineCurve", elem_name(&l.element, "lineCurve"), "line curves are not imported into GLB");
    }
    for p in &scene.procedural_geometries {
        push_unsupported(out, "proceduralGeometry", elem_name(&p.element, "proceduralGeometry"), "procedural geometry is not imported into GLB");
    }
    for c in &scene.constraints {
        push_unsupported(out, "constraint", elem_name(&c.element, "constraint"), "rig constraints are not evaluated or exported to GLB");
    }
    for c in &scene.cache_deformers {
        push_unsupported(out, "cacheDeformer", elem_name(&c.element, "cacheDeformer"), "point/vertex cache deformers are not imported into GLB");
    }
    for c in &scene.cache_files {
        push_unsupported(out, "cacheFile", elem_name(&c.element, "cacheFile"), "external cache files are not read");
    }
    for a in &scene.audio_layers {
        push_unsupported(out, "audioLayer", elem_name(&a.element, "audioLayer"), "audio layers are not imported into GLB");
    }
    for a in &scene.audio_clips {
        push_unsupported(out, "audioClip", elem_name(&a.element, "audioClip"), "audio clips are not imported into GLB");
    }
    for g in &scene.lod_groups {
        push_unsupported(out, "lodGroup", elem_name(&g.element, "lodGroup"), "FBX LOD groups are not converted into glTF LODs");
    }
    for s in &scene.stereo_cameras {
        push_unsupported(out, "stereoCamera", elem_name(&s.element, "stereoCamera"), "stereo cameras are not imported into GLB");
    }
    for s in &scene.camera_switchers {
        push_unsupported(out, "cameraSwitcher", elem_name(&s.element, "cameraSwitcher"), "camera switchers are not imported into GLB");
    }
    for m in &scene.markers {
        push_unsupported(out, "marker", elem_name(&m.element, "marker"), "FBX markers are not imported into GLB");
    }
    for c in &scene.characters {
        push_unsupported(out, "character", elem_name(&c.element, "character"), "FBX character definitions are not imported into GLB");
    }
    for u in &scene.unknowns {
        push_unsupported(out, "unknownElement", elem_name(&u.element, "unknown"), "unknown FBX element type is not imported into GLB");
    }
}
