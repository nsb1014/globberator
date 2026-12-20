//! Anatomical identity and transforms resolved by the layout used for meshing.

use anyhow::{ensure, Result};
use gb_core::identity::{InstanceId, Side};
use gb_parts::{BoneSpec, DirectMesh};
use serde::Serialize;
use std::collections::{BTreeSet, HashSet};

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedAnatomy {
    pub version: u32,
    pub instances: Vec<Instance>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Instance {
    pub id: InstanceId,
    pub kind: &'static str,
    pub host: Option<InstanceId>,
    pub socket: Option<String>,
    pub transform_parent: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attachment: Option<Attachment>,
    pub features: Vec<Feature>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub direct_skin_supports: Vec<String>,
}

#[derive(Clone, Serialize, PartialEq)]
pub struct Attachment {
    /// Seated surface point before the part root inset, in recipe units.
    pub point: gb_core::math::V3,
    pub normal: gb_core::math::V3,
    pub tangent: gb_core::math::V3,
}

#[derive(Clone, Serialize)]
pub struct Feature {
    pub key: String,
    pub bone: String,
}

impl ResolvedAnatomy {
    pub(crate) fn new(body_bones: &[BoneSpec]) -> Self {
        let body = Instance {
            id: Self::body(),
            kind: "body",
            host: None,
            socket: None,
            transform_parent: None,
            attachment: None,
            direct_skin_supports: vec![],
            features: body_bones
                .iter()
                .map(|b| Feature {
                    key: b.name.clone(),
                    bone: b.name.clone(),
                })
                .collect(),
        };
        Self {
            version: 1,
            instances: vec![body],
        }
    }

    pub(crate) fn body() -> InstanceId {
        InstanceId {
            uid: "@body".into(),
            side: Side::Center,
        }
    }

    pub(crate) fn host(&self, uid: &str, side: Side) -> Result<InstanceId> {
        [side, Side::Center, Side::Left]
            .iter()
            .find_map(|s| {
                self.instances
                    .iter()
                    .find(|i| i.id.uid == uid && i.id.side == *s)
            })
            .map(|i| i.id.clone())
            .ok_or_else(|| anyhow::anyhow!("rig.unknownHost {uid}"))
    }

    pub(crate) fn record(
        &mut self,
        uid: &str,
        side: Side,
        kind: &'static str,
        host: Option<&str>,
        socket: Option<String>,
        parent: &str,
        bones: &[BoneSpec],
    ) -> Result<()> {
        let host = match host {
            Some(uid) => self.host(uid, side)?,
            None => Self::body(),
        };
        let prefix = format!("{uid}_");
        let features = bones
            .iter()
            .map(|b| {
                let local = b.name.strip_suffix(side.suffix()).unwrap_or(&b.name);
                let key = if local == uid {
                    "root"
                } else {
                    local.strip_prefix(&prefix).unwrap_or(local)
                };
                Feature {
                    key: key.into(),
                    bone: b.name.clone(),
                }
            })
            .collect();
        self.instances.push(Instance {
            id: InstanceId {
                uid: uid.into(),
                side,
            },
            kind,
            host: Some(host),
            socket,
            transform_parent: Some(parent.into()),
            attachment: None,
            direct_skin_supports: vec![],
            features,
        });
        Ok(())
    }

    pub(crate) fn set_direct_skin_supports(&mut self, meshes: &[DirectMesh]) {
        let supports: BTreeSet<_> = meshes
            .iter()
            .flat_map(|mesh| mesh.weights.iter().flatten())
            .filter(|(_, weight)| *weight > 0.)
            .map(|(bone, _)| bone.clone())
            .collect();
        self.instances.last_mut().unwrap().direct_skin_supports = supports.into_iter().collect();
    }

    pub(crate) fn set_attachment(
        &mut self,
        point: gb_core::math::V3,
        normal: gb_core::math::V3,
        tangent: gb_core::math::V3,
    ) {
        self.instances.last_mut().unwrap().attachment = Some(Attachment {
            point,
            normal,
            tangent,
        });
    }

    /// Reorder instances so each follows the instance that binds its
    /// transform parent and its host, otherwise keeping their order: a part
    /// seated on an authored joint's socket is recorded before that joint's
    /// tree.
    pub(crate) fn parents_first(&mut self) {
        let mut out: Vec<Instance> = Vec::with_capacity(self.instances.len());
        let mut bound: HashSet<String> = HashSet::new();
        let mut emitted: Vec<InstanceId> = vec![];
        let mut pending = std::mem::take(&mut self.instances);
        // Bones no instance binds (the trunk before its own record) count as bound.
        let owned: HashSet<String> = pending.iter().flat_map(|i| i.features.iter().map(|f| f.bone.clone())).collect();
        while !pending.is_empty() {
            let before = pending.len();
            let mut rest = vec![];
            for i in pending {
                let parent_ok = i.transform_parent.as_ref().is_none_or(|p| bound.contains(p) || !owned.contains(p));
                let host_ok = i.host.as_ref().is_none_or(|h| emitted.contains(h));
                if parent_ok && host_ok {
                    bound.extend(i.features.iter().map(|f| f.bone.clone()));
                    emitted.push(i.id.clone());
                    out.push(i);
                } else { rest.push(i); }
            }
            if rest.len() == before { out.extend(rest); break; } // left for validate to report
            pending = rest;
        }
        self.instances = out;
    }

    pub(crate) fn validate(&self, bones: &[BoneSpec]) -> Result<()> {
        let names: HashSet<_> = bones.iter().map(|b| b.name.as_str()).collect();
        let mut emitted = HashSet::new();
        let mut bound = HashSet::new();
        let mut aliases = HashSet::new();
        for i in &self.instances {
            ensure!(
                emitted.insert(&i.id),
                "rig.ambiguous: {} {:?}",
                i.id.uid,
                i.id.side
            );
            let alias = format!("{}{}", i.id.uid, i.id.side.suffix());
            ensure!(
                aliases.insert(alias.clone()),
                "rig.ambiguous: instance alias {alias}"
            );
            if let Some(host) = &i.host {
                ensure!(
                    host != &i.id && emitted.contains(host),
                    "rig.invalidParent: {}",
                    i.id.uid
                );
            }
            if let Some(parent) = &i.transform_parent {
                ensure!(
                    bound.contains(parent.as_str()),
                    "rig.unknownParent: {parent}"
                );
            }
            for bone in &i.direct_skin_supports {
                ensure!(
                    names.contains(bone.as_str()),
                    "rig.unknownSkinSupport: {bone}"
                );
            }
            let mut features = HashSet::new();
            for f in &i.features {
                ensure!(
                    names.contains(f.bone.as_str())
                        && features.insert(&f.key)
                        && bound.insert(f.bone.as_str()),
                    "rig.ambiguousFeature: {} {:?} {}",
                    i.id.uid,
                    i.id.side,
                    f.key
                );
            }
        }
        for i in &self.instances {
            if i.id.side != Side::Center {
                ensure!(
                    !aliases.contains(&i.id.uid),
                    "rig.ambiguous: {} is both a paired UID and an instance alias",
                    i.id.uid
                );
            }
        }
        ensure!(bound.len() == bones.len(), "rig.unmappedBones");
        Ok(())
    }
}
