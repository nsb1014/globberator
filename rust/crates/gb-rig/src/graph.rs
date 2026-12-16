//! Anatomical identity and transforms resolved by the layout used for meshing.

use anyhow::{ensure, Result};
use gb_core::identity::{InstanceId, Side};
use gb_parts::BoneSpec;
use serde::Serialize;
use std::collections::HashSet;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedAnatomy {
    pub version: u32,
    pub instances: Vec<Instance>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Instance {
    pub id: InstanceId,
    pub kind: &'static str,
    pub host: Option<InstanceId>,
    pub socket: Option<String>,
    pub transform_parent: Option<String>,
    pub features: Vec<Feature>,
}

#[derive(Serialize)]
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
            features,
        });
        Ok(())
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
