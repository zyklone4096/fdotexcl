// Copyright 2026 Zyklone
// SPDX-License-Identifier: Apache-2.0

//! Decode VRM spring joints before retargeting. Points here are in the
//! original glTF model space, including the collider node's TRS.
use crate::NONE;
use anyhow::{Context, Result, ensure};
use glam::{DMat4, DVec3};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

/// A VRM capsule in model space. For a sphere, the endpoints coincide.
#[derive(Clone, Debug)]
pub struct Collider {
    pub bone: usize,
    pub start: DVec3,
    pub end: DVec3,
    pub radius: f64,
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
fn collider(bone: usize, shape: &Value, world: &[DMat4], v1: bool) -> Result<Collider> {
    let m = world[bone];
    let pos = xyz(&shape["offset"], DVec3::ZERO, v1)?;
    let tail = xyz(&shape["tail"], pos, v1)?;
    let scale = (0..3)
        .map(|i| m.col(i).truncate().length())
        .fold(0., f64::max);
    let c = Collider {
        bone,
        start: m.transform_point3(pos),
        end: m.transform_point3(tail),
        radius: shape["radius"].as_f64().unwrap_or(0.) * scale,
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
    if springs.is_empty() {
        return Ok(vec![]);
    }
    let n = world.len();
    let node = |v: &Value| id(v, n);
    let point = |i: usize| world[i].w_axis.truncate();
    let mut colliders = Vec::new();
    let mut groups = Vec::new();
    for c in array(&data["colliders"]) {
        let shape = &c["shape"];
        let shape = if shape["capsule"].is_object() {
            &shape["capsule"]
        } else {
            &shape["sphere"]
        };
        colliders.push(collider(node(&c["node"])?, shape, world, v1)?);
    }
    for g in array(&data["colliderGroups"]) {
        let mut ids = Vec::new();
        for c in array(&g["colliders"]) {
            if v1 {
                ids.push(id(c, colliders.len())?);
            } else {
                ids.push(colliders.len());
                colliders.push(collider(node(&g["node"])?, c, world, false)?);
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
            None | Some(-1) => None,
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
            let gravity = xyz(&params["gravityDir"], -DVec3::Y, v1)?.normalize_or_zero()
                * params["gravityPower"]
                    .as_f64()
                    .unwrap_or(0.)
                    .clamp(0., 100.);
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
                stiffness: params["stiffness"]
                    .as_f64()
                    .or_else(|| params["stiffiness"].as_f64())
                    .unwrap_or(1.)
                    .clamp(0., 100.),
                drag: params["dragForce"].as_f64().unwrap_or(0.5).clamp(0., 1.),
                radius: params["hitRadius"].as_f64().unwrap_or(0.).clamp(0., 1.),
                colliders: contacts.clone(),
            });
            Ok(())
        };
        if v1 {
            // Parameters belong to the head of a pair. A terminal node
            // supplies a position only, never an extra simulated segment.
            for pair in array(&s["joints"]).windows(2) {
                let k = node(&pair[0]["node"])?;
                let end = node(&pair[1]["node"])?;
                if !seen[k] && k != end {
                    seen[k] = true;
                    add(k, point(end), &pair[0])?;
                }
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
