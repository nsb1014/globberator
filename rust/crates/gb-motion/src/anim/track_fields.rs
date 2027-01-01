//! Technical facts for the literal track channels and driver value-space moves.
use super::{bone_tracks, drivers};
use gb_core::field_fact::{FieldFact, FieldGroup};

// Scalar controls have the same key grammar in record::check_tracks.
macro_rules! body {
    ($name:literal, $fact:literal) => {
        FieldFact::new($name, concat!($fact, " Axial only; nonempty [[seconds,value],...] with finite values and strictly increasing nonnegative times within the clip. Eased; absent defaults to 0."))
    };
}
macro_rules! limb {
    ($name:literal, $fact:literal) => {
        FieldFact::new($name, concat!($fact, " Axial only; nonempty finite [[seconds,value],...] with strictly increasing nonnegative times within the clip; eased. Exact limb key overrides UID."))
    };
}

const TRACKS: &[FieldFact] = &[
    FieldFact::with_example("bone:NAME.rotation", "Add local Euler rotation in degrees (Ry * Rx * Rz). Nonempty [[seconds,x,y,z],...] or {keys,chain,delay,interpolation}; finite f32 values, strictly increasing times >=0. Default eased; joint authority applies; not scene root. Continuous rejects ambiguous 180-degree pairs and requires speed bound <179 degrees per baked step.", "[[0,0,0,0],[1,20,0,0]]"),
    FieldFact::with_example("bone:NAME.translation", "Add offsets in parent's local axes, recipe units. Nonempty [[seconds,x,y,z],...] or {keys,chain,delay,interpolation}, finite f32 values and increasing times >=0. Default eased; joint authority applies; not the scene root.", "[[0,0,0,0],[1,0,0.02,0]]"),
    FieldFact::with_example("bone:NAME.slide", "Axial only; signed recipe-unit offsets along the part's declared params.slide axis and within its range. Nonempty [[seconds,distance],...] with increasing times >=0 and finite f32 values; eased, no object options.", "[[0,0],[1,0.02]]"),
    FieldFact::with_example("bone:NAME.glide", "Axial only; recipe-unit offsets along/across a rig.glides surface, within its declared range. Name the limb's first bone, not its carrier. Nonempty increasing [[seconds,along],...] or [[seconds,along,across],...]; across defaults 0, t>=0; eased.", "[[0,0,0],[1,0.02,0.01]]"),
    FieldFact::with_example("shape:NAME", "Shape weight 0..1; exact name, or unsuffixed name if matching _L/_R shapes. Nonempty [[seconds,weight],...] or {keys,interpolation}; strictly increasing times >=0, default eased; combined weights clamp to 0..1.", "[[0,0],[0.2,1],[0.4,0]]"),
    FieldFact::with_example("driver:NAME", "Axial only; existing motion.drivers name (paired name or _L/_R). Nonempty [[seconds,value],...] strictly increasing times >=0, value 0..1; eased time curve, linear move interpolation in value space. Bare rows only.", "[[0,0],[1,1]]"),
    body!("body_pitch", "Hub pitch about X in degrees."),
    body!("body_roll", "Hub roll about Z in degrees."),
    body!("body_lift", "Vertical hub offset: unitless value times max(leg length, body height)."),
    body!("spine_arch", "Total spine arch angle in degrees, distributed along the spine."),
    body!("spine_bend", "Total lateral spine bend in degrees, distributed along the spine."),
    body!("spine_twist", "Trunk twist in degrees about its longitudinal axes, with last-head-bone compensation when present."),
    body!("tail_lift", "Total lift in degrees distributed across a tail-role limb's bones."),
    body!("crouch", "Hub lowering: unitless value times max(leg length, body height)."),
    body!("jump", "Hub rise: unitless value times max(0.6 * leg length, 0.8 * body height); grounded sole lift is 0.85 of that."),
    body!("head_pitch", "Head pitch in degrees spread over the forward spine."),
    body!("head_yaw", "Head yaw in degrees weighted toward the front; hub also turns by 0.25 of the angle."),
    body!("head_tilt", "Head tilt (roll) in degrees spread over the forward spine."),
    body!("mouth", "Unitless multiplier of jaw-role hinge angle; no global 0..1 cap."),
    body!("arms_up", "Unitless blend toward the raised arm endpoint (positive values; actual chain reach applies)."),
    body!("reach", "Unitless blend toward extended arm endpoint (positive values; actual chain reach applies)."),
    body!("grasp", "Unitless multiplier of grip-role hinge angle; no global 0..1 cap."),
    body!("finger_curl", "Unitless multiplier of digit-role hinge angle; no global 0..1 cap."),
    body!("hand_to_mouth", "Unitless blend of the first arm endpoint toward a mouth part with a jaw."),
    FieldFact::with_example("LIMB.hand", "Axial non-leg limbs only. Nonempty finite [[seconds,x,y,z],...]; t>=0, increasing within clip. Coordinates from limb root in whole-chain lengths, parent's axes: outward,+up,+forward. Eased; exact limb key overrides UID (all matching sides).", "[[0,0.4,0.1,0.7],[1,0.6,0.2,0.4]]"),
    limb!("LIMB.weight", "Hand target blend: effective value 0..1 (clamped), default 1; requires hand on the matching key or UID; not legs."),
    limb!("LIMB.swivel", "Turn bend plane around root-to-end line in degrees, positive takes a forward-pointing bend outward, mirrored by side; at least 3 joints. Default 0; the only scalar limb channel allowed on legs."),
    limb!("LIMB.hand_pitch", "Terminal rotation pitch in degrees (-X in preceding segment axes); non-leg limbs only, default 0."),
    limb!("LIMB.hand_yaw", "Terminal rotation yaw in degrees (Y, mirrored by side); non-leg limbs only, default 0."),
    limb!("LIMB.hand_roll", "Terminal rotation roll in degrees (-Z, mirrored by side); non-leg limbs only, default 0."),
];

const MOVES: &[FieldFact] = &[
    FieldFact::with_example("bone:NAME.rotation", "Move using [[value,x,y,z],...] degrees (Ry * Rx * Rz) or {keys,chain,delay}; finite f32, strictly increasing value keys 0..1, first displacement zero. Linear in driver value; no interpolation field.", "[[0,0,0,0],[1,20,0,0]]"),
    FieldFact::with_example("bone:NAME.translation", "Move using [[value,x,y,z],...] parent-local recipe-unit offsets or {keys,chain,delay}; finite f32, increasing driver values 0..1, first displacement zero. Linear in driver value; no interpolation field.", "[[0,0,0,0],[1,0,0.02,0]]"),
    FieldFact::new("bone:NAME.slide", "Move using nonempty [[value,distance],...] signed recipe-unit offsets along params.slide axis within its range; first offset zero, increasing driver keys 0..1. Linear in driver value; rows only."),
    FieldFact::new("bone:NAME.glide", "Move using nonempty [[value,along],...] or [[value,along,across],...] recipe-unit offsets within rig.glides range; across defaults 0. First offset zero; increasing driver keys 0..1, first limb bone, not carrier. Rows only."),
    FieldFact::with_example("row:UID.rotation", "Object {first,last} of [[value,x,y,z],...] degree keys; actual bones UID_1, UID_2,... with optional side suffix. Interpolate across pieces and union of key values; increasing value keys in 0..1, first displacement zero.", r#"{"first":[[0,0,0,0],[1,10,0,0]],"last":[[0,0,0,0],[1,30,0,0]]}"#),
    FieldFact::new("row:UID.translation", "Object {first,last} of [[value,x,y,z],...] recipe-unit keys for consecutive UID_n bones. Interpolate across pieces and union of key values; increasing value keys 0..1, first displacement zero."),
    FieldFact::new("row:UID.slide", "Object {first,last} of [[value,distance],...] recipe-unit slide keys for consecutive UID_n bones, within each declared slide range. Interpolate across pieces and union of key values; increasing value keys 0..1, first displacement zero."),
    FieldFact::new("row:UID.glide", "Object {first,last} of [[value,along],...] or [[value,along,across],...] recipe-unit keys within each declared glide range, all rows same width. Consecutive UID_n bones; interpolate across pieces and union of key values; increasing value keys 0..1, emitted moves start from zero displacement."),
    FieldFact::with_example("shape:NAME", "Nonempty [[value,weight],...] or {keys}, increasing driver value keys 0..1 and weights 0..1. Exact or paired shape resolution; may have nonzero weight at driver 0. Linear in value; no interpolation field.", "[[0,0],[1,1]]"),
    FieldFact::with_example("pose:LIMB", "Nonempty array of segment objects {aim,face,from,to} or null to leave a segment alone, no more entries than limb segments. Exact limb key or UID; directions change without changing lengths. Joint authority applies.", r#"[{"aim":[0,1,0],"from":0,"to":1},null]"#),
];

pub(super) fn groups() -> Vec<FieldGroup> {
    vec![
        FieldGroup::new("motion.clips.tracks", TRACKS),
        FieldGroup::new("motion.clips.tracks.bone:NAME.rotation", bone_tracks::BONE_OPTIONS),
        FieldGroup::new("motion.clips.tracks.bone:NAME.translation", bone_tracks::BONE_OPTIONS),
        FieldGroup::new("motion.clips.tracks.shape:NAME", bone_tracks::SHAPE_OPTIONS),
        FieldGroup::new("motion.drivers", drivers::DRIVER_FIELDS),
        FieldGroup::new("motion.drivers.moves", MOVES),
        FieldGroup::new("motion.drivers.moves.bone:NAME.rotation", bone_tracks::DRIVER_BONE_OPTIONS),
        FieldGroup::new("motion.drivers.moves.bone:NAME.translation", bone_tracks::DRIVER_BONE_OPTIONS),
        FieldGroup::new("motion.drivers.moves.shape:NAME", bone_tracks::DRIVER_SHAPE_OPTIONS),
        FieldGroup::new("motion.drivers.moves.row:UID.rotation", drivers::ROW_FIELDS),
        FieldGroup::new("motion.drivers.moves.row:UID.translation", drivers::ROW_FIELDS),
        FieldGroup::new("motion.drivers.moves.row:UID.slide", drivers::ROW_FIELDS),
        FieldGroup::new("motion.drivers.moves.row:UID.glide", drivers::ROW_FIELDS),
        FieldGroup::new("motion.drivers.moves.pose:LIMB", drivers::POSE_FIELDS),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::record;
    use std::collections::BTreeSet;

    #[test]
    fn track_facts_cover_scalar_parser_tables() {
        let body: BTreeSet<_> = TRACKS.iter().map(|f| f.key).filter(|k| !k.contains(':') && !k.contains('.')).collect();
        let limb: BTreeSet<_> = TRACKS.iter().filter_map(|f| f.key.strip_prefix("LIMB.")).collect();
        assert_eq!(body, record::BODY_TRACKS.iter().copied().collect::<BTreeSet<_>>());
        assert_eq!(limb, record::LIMB_CHANNELS.iter().copied().collect::<BTreeSet<_>>());
    }

    #[test]
    fn track_facts_cover_bone_parser_channels() {
        let lookup: BTreeSet<_> = TRACKS.iter().filter_map(|f| f.key.strip_prefix("bone:NAME.")).collect();
        let driver: BTreeSet<_> = MOVES.iter().filter_map(|f| f.key.strip_prefix("bone:NAME.")).collect();
        let rows: BTreeSet<_> = MOVES.iter().filter_map(|f| f.key.strip_prefix("row:UID.")).collect();
        let expected: BTreeSet<_> = bone_tracks::channel_names().collect();
        assert_eq!(lookup, expected);
        assert_eq!(driver, expected);
        assert_eq!(rows, expected);
    }

    #[test]
    fn driver_options_match_bone_and_shape_grammar_except_interpolation() {
        for (direct, driven) in [(bone_tracks::BONE_OPTIONS, bone_tracks::DRIVER_BONE_OPTIONS),
                                 (bone_tracks::SHAPE_OPTIONS, bone_tracks::DRIVER_SHAPE_OPTIONS)] {
            let expected: BTreeSet<_> = direct.iter().map(|f| f.key).filter(|k| *k != "interpolation").collect();
            assert_eq!(expected, driven.iter().map(|f| f.key).collect::<BTreeSet<_>>());
        }
    }

    #[test]
    fn track_fact_examples_are_json_and_paths_unique() {
        let mut paths = BTreeSet::new();
        for group in groups() {
            for field in group.fields {
                assert!(paths.insert(format!("{}.{}", group.parent, field.key)));
                if let Some(example) = field.example {
                    serde_json::from_str::<serde_json::Value>(example).unwrap();
                }
            }
        }
    }
}
