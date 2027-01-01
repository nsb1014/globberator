//! Commands over recipes and assets. Every command returns JSON, so the CLI
//! and the MCP server share one implementation.
pub mod pipeline;
pub mod validate;
pub mod import;
pub mod try_edit;
pub mod keep;
pub mod delta;
pub mod jsfmt;
pub mod ops;
mod fields;
pub mod spine_report;
pub mod render;
pub mod show;
mod show_overlap;
mod show_floor_pieces;
pub mod gates;
pub mod skills;
pub mod actions;
pub mod check_file;
mod check_output;
mod check_summary;
pub mod checks;
pub mod behavior;
pub mod cmd;
mod portable_name;
pub mod diag;
pub mod playable;
pub mod rig_edit;
pub mod rig_inspect;
pub mod rig_optimize;
pub mod rig_pose;
pub mod rom;
pub mod project;
pub mod presets;
pub mod updates;
pub mod inspect;
pub mod playback;
pub mod optimize;

#[cfg(test)]
#[path = "../tests/common/bodies.rs"]
mod bodies;

pub use pipeline::{build_asset, BuildOptions, BuildResult};
pub mod anatomy;
pub mod silhouette;
mod strain;
mod deformations;

pub mod study;
mod study_plot;
pub mod rig_fit;
pub mod reference_overlay;

pub mod resolve;
pub mod topology;
pub mod reach;
pub mod landmark_fit;
pub mod bvh;
mod capture_observations;
pub mod c3d;
pub mod glb_observations;
pub mod membranes;
pub mod connections;
pub mod objects;
pub mod sculpt;
pub mod reference;
pub mod lod_review;
pub mod motion_audit;
mod support_markers;
pub mod mount_review;
pub mod motion_diagnose;
pub mod touches;
pub mod paths;
pub mod components;
pub mod preview;
mod seams;
pub mod environment;
pub mod glb_edit;
mod glb_convert;

mod build_cache;
