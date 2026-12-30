// Copyright 2026 Zyklone
// SPDX-License-Identifier: Apache-2.0

//! Decode VRM spring joints before retargeting. Points here are in the
//! original glTF model space, including the collider node's TRS.
use crate::NONE;
use anyhow::{Context, Result, ensure};
use glam::{DMat3, DMat4, DQuat, DVec3};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

/// A VRM collider in model space. For a sphere, the endpoints coincide.
#[derive(Clone, Debug)]
pub struct Collider {
    pub bone: usize,
    pub start: DVec3,
    pub end: DVec3,
    pub radius: f64,
    pub kind: ColliderKind,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ColliderKind {
    Sphere {
        inside: bool,
    },
    Capsule {
        inside: bool,
    },
    /// `start` is a point on the plane; `radius` and `end` are unused.
    Plane {
        normal: DVec3,
    },
}

/// Spring joint limits. Angles are radians; rotation is relative to the
/// default Head-to-Tail orientation in the joint's local coordinate system.
#[derive(Clone, Debug, PartialEq)]
pub enum SpringLimit {
    Cone {
        angle: f64,
        rotation: DQuat,
    },
    Hinge {
        angle: f64,
        rotation: DQuat,
    },
    Spherical {
        pitch: f64,
        yaw: f64,
        rotation: DQuat,
    },
}

/// One simulated VRM segment from the pivot of `bone` to `tip` in model space.
#[derive(Clone, Debug)]
pub struct Spring {
    pub bone: usize,
    pub tip: DVec3,
    pub stiffness: f64,
    pub drag: f64,
    pub gravity: DVec3,
    pub radius: f64,
    pub center: Option<usize>,
    pub colliders: Arc<[Collider]>,
    /// Index of the source spring or bone group.
    pub chain: usize,
    /// First chain sharing the same center and collider set.
    pub family: usize,
    pub limit: Option<SpringLimit>,
}

fn nonnegative(v: &Value, default: f64) -> Result<f64> {
    let n = if v.is_null() {
        default
    } else {
        v.as_f64().context("无效的 VRM 物理数值")?
    };
    ensure!(n.is_finite() && n >= 0., "VRM 物理参数必须非负且有限");
    Ok(n)
}

fn limit(v: &Value) -> Result<Option<SpringLimit>> {
    if v.is_null() {
        return Ok(None);
    }
    ensure!(
        v["specVersion"].is_null() || v["specVersion"] == "1.0",
        "不支持的弹簧限制版本"
    );
    let l = &v["limit"];
    let kinds: Vec<_> = ["cone", "hinge", "spherical"]
        .into_iter()
        .filter(|k| !l[*k].is_null())
        .collect();
    ensure!(kinds.len() == 1, "弹簧限制必须指定一种类型");
    let key = kinds[0];
    let p = &l[key];
    let rotation = if p["rotation"].is_null() {
        DQuat::IDENTITY
    } else {
        let a = p["rotation"].as_array().context("无效的弹簧限制旋转")?;
        ensure!(a.len() == 4, "无效的弹簧限制旋转长度");
        let mut q = [0.; 4];
        for (i, v) in a.iter().enumerate() {
            q[i] = v.as_f64().context("无效的弹簧限制旋转")?;
        }
        let q = DQuat::from_array(q);
        ensure!(
            q.is_finite() && q.length_squared() > 1e-20,
            "无效的弹簧限制旋转"
        );
        q.normalize()
    };
    let angle = |name: &str, max: f64| -> Result<f64> {
        ensure!(!p[name].is_null(), "弹簧限制缺少角度");
        Ok(nonnegative(&p[name], 0.)?.min(max))
    };
    use std::f64::consts::{FRAC_PI_2, PI};
    Ok(Some(match key {
        "cone" => SpringLimit::Cone {
            angle: angle("angle", PI)?,
            rotation,
        },
        "hinge" => SpringLimit::Hinge {
            angle: angle("angle", PI)?,
            rotation,
        },
        _ => SpringLimit::Spherical {
            pitch: angle("pitch", PI)?,
            yaw: angle("yaw", FRAC_PI_2)?,
            rotation,
        },
    }))
}

fn array(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}
fn id(v: &Value, count: usize) -> Result<usize> {
    let i = v.as_u64().context("缺少 VRM 弹簧骨骼索引")? as usize;
    ensure!(i < count, "VRM 弹簧骨骼或碰撞组索引越界");
    Ok(i)
}
fn xyz(v: &Value, default: DVec3, v1: bool) -> Result<DVec3> {
    if v.is_null() {
        return Ok(default);
    }
    let number = |x: &Value| x.as_f64().context("无效的 VRM 物理向量");
    // VRM 0.x wrote Unity vectors directly. The mesh here still uses its
    // original glTF axes, without UniVRM migration's additional Y half-turn.
    if v1 {
        Ok(DVec3::new(number(&v[0])?, number(&v[1])?, number(&v[2])?))
    } else {
        Ok(DVec3::new(
            number(&v["x"])?,
            number(&v["y"])?,
            -number(&v["z"])?,
        ))
    }
}
fn collider(bone: usize, shape: &Value, world: &[DMat4], v1: bool, kind: &str) -> Result<Collider> {
    let m = world[bone];
    let pos = xyz(&shape["offset"], DVec3::ZERO, v1)?;
    let tail = if kind == "capsule" {
        xyz(&shape["tail"], DVec3::ZERO, v1)?
    } else {
        pos
    };
    let scale = (0..3)
        .map(|i| m.col(i).truncate().length())
        .fold(0., f64::max);
    let c = Collider {
        bone,
        start: m.transform_point3(pos),
        end: m.transform_point3(tail),
        radius: nonnegative(&shape["radius"], 0.)? * scale,
        kind: match kind {
            "plane" => {
                let normal = DMat3::from_mat4(m).inverse().transpose()
                    * xyz(&shape["normal"], DVec3::Z, true)?;
                ensure!(
                    normal.is_finite() && normal.length_squared() > 1e-20,
                    "无效的 VRM 碰撞平面法线"
                );
                ColliderKind::Plane {
                    normal: normal.normalize(),
                }
            }
            "capsule" => ColliderKind::Capsule {
                inside: shape["inside"] == true,
            },
            _ => ColliderKind::Sphere {
                inside: shape["inside"] == true,
            },
        },
    };
    ensure!(
        c.start.is_finite() && c.end.is_finite() && c.radius.is_finite(),
        "VRM 碰撞体异常"
    );
    Ok(c)
}

pub(super) fn load(
    doc: &Value,
    world: &[DMat4],
    parents: &[usize],
    v1: bool,
) -> Result<Vec<Spring>> {
    let ext = &doc["extensions"];
    let data = if v1 {
        &ext["VRMC_springBone"]
    } else {
        &ext["VRM"]["secondaryAnimation"]
    };
    let springs = array(&data[if v1 { "springs" } else { "boneGroups" }]);
    if v1 {
        ensure!(
            data["specVersion"].is_null() || data["specVersion"] == "1.0",
            "不支持的弹簧版本"
        );
    }
    if springs.is_empty() {
        return Ok(vec![]);
    }
    let n = world.len();
    let node = |v: &Value| id(v, n);
    let point = |i: usize| world[i].w_axis.truncate();
    let mut colliders = Vec::new();
    let mut groups = Vec::new();
    for c in array(&data["colliders"]) {
        let extended = &c["extensions"]["VRMC_springBone_extended_collider"];
        let shape = if extended.is_null() {
            &c["shape"]
        } else {
            ensure!(
                extended["specVersion"].is_null()
                    || extended["specVersion"] == "1.0"
                    || extended["specVersion"] == "1.0-draft",
                "不支持的扩展碰撞体版本"
            );
            &extended["shape"]
        };
        let kinds: Vec<_> = ["capsule", "sphere", "plane"]
            .into_iter()
            .filter(|k| shape[*k].is_object())
            .collect();
        ensure!(
            kinds.len() == 1 && (kinds[0] != "plane" || !extended.is_null()),
            "无效的 VRM 碰撞体形状"
        );
        colliders.push(collider(
            node(&c["node"])?,
            &shape[kinds[0]],
            world,
            v1,
            kinds[0],
        )?);
    }
    for g in array(&data["colliderGroups"]) {
        let mut ids = Vec::new();
        for c in array(&g["colliders"]) {
            if v1 {
                ids.push(id(c, colliders.len())?);
            } else {
                ids.push(colliders.len());
                colliders.push(collider(node(&g["node"])?, c, world, false, "sphere")?);
            }
        }
        groups.push(ids);
    }
    let mut result = Vec::new();
    let mut seen = vec![false; n];
    let mut references = 0;
    let mut families = BTreeMap::new();
    for (chain, s) in springs.iter().enumerate() {
        let center = match s["center"].as_i64() {
            None if s["center"].is_null() => None,
            Some(-1) if !v1 => None,
            _ => Some(node(&s["center"])?),
        };
        let mut ids = BTreeSet::new();
        for g in array(&s["colliderGroups"]) {
            let list = &groups[id(g, groups.len())?];
            references += list.len();
            ensure!(references <= 262144, "VRM 碰撞组引用过多");
            ids.extend(list.iter().copied());
        }
        let contacts: Arc<[Collider]> = ids.iter().map(|&i| colliders[i].clone()).collect();
        let family = *families.entry((center, ids)).or_insert(chain);
        let mut add = |bone: usize, tip: DVec3, params: &Value| -> Result<()> {
            let gravity = xyz(&params["gravityDir"], -DVec3::Y, v1)?
                * nonnegative(&params["gravityPower"], 0.)?;
            let drag = nonnegative(&params["dragForce"], 0.5)?;
            ensure!(drag <= 1., "VRM dragForce 超出范围");
            ensure!(
                point(bone).is_finite() && tip.is_finite() && gravity.is_finite(),
                "无效的 VRM 弹簧骨骼"
            );
            result.push(Spring {
                bone,
                tip,
                center,
                chain,
                family,
                gravity,
                stiffness: nonnegative(&params[if v1 { "stiffness" } else { "stiffiness" }], 1.)?,
                drag,
                radius: nonnegative(&params["hitRadius"], 0.)?,
                colliders: contacts.clone(),
                limit: if v1 {
                    limit(&params["extensions"]["VRMC_springBone_limit"])?
                } else {
                    None
                },
            });
            Ok(())
        };
        if v1 {
            let joints = array(&s["joints"])
                .iter()
                .map(|j| node(&j["node"]))
                .collect::<Result<Vec<_>>>()?;
            ensure!(!joints.is_empty(), "VRM 弹簧链不能为空");
            if let Some(center) = center {
                let mut k = joints[0];
                while k != center && k != NONE {
                    k = parents[k];
                }
                ensure!(k == center, "VRM 弹簧中心必须是首关节或其祖先");
            }
            // Parameters belong to the head of a pair. A terminal node
            // supplies a position only, never an extra simulated segment.
            for (i, pair) in joints.windows(2).enumerate() {
                let [k, end] = [pair[0], pair[1]];
                ensure!(k != end && !seen[k], "重复的 VRM 弹簧关节");
                let mut ancestor = parents[end];
                while ancestor != k && ancestor != NONE {
                    ancestor = parents[ancestor];
                }
                ensure!(ancestor == k, "VRM 弹簧尾节点必须是头节点的后代");
                seen[k] = true;
                add(k, point(end), &s["joints"][i])?;
            }
        } else {
            // Traverse iteratively, keeping sibling chains independent.
            let mut stack = array(&s["bones"])
                .iter()
                .map(node)
                .collect::<Result<Vec<_>>>()?;
            while let Some(k) = stack.pop() {
                if seen[k] {
                    continue;
                }
                seen[k] = true;
                let children = array(&doc["nodes"][k]["children"]);
                for child in children {
                    stack.push(node(child)?);
                }
                let tip = if let Some(first) = children.first() {
                    point(node(first)?)
                } else {
                    let axis = if parents[k] == NONE {
                        -DVec3::Y
                    } else {
                        point(k) - point(parents[k])
                    };
                    point(k) + axis.try_normalize().unwrap_or(-DVec3::Y) * 0.07
                };
                add(k, tip, s)?;
            }
        }
    }
    Ok(result)
}
