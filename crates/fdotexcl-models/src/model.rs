// Copyright 2026 Zyklone
// SPDX-License-Identifier: Apache-2.0

use crate::Spring;
use glam::{DVec2, DVec3};
use serde_json::Value;
use std::{collections::BTreeMap, path::PathBuf, sync::Arc};

/// Missing bone index (PMX -1), also used for the parent of a root node.
pub const NONE: usize = usize::MAX;

/// Geometry in the source model's coordinate system. VRM node transforms
/// and skin bind matrices have already been applied.
#[derive(Clone, Debug, Default)]
pub struct Model {
    pub vertices: Vec<Vertex>,
    pub parts: Vec<Part>,
    /// Bone names (PMX) or node names (VRM). Parents and pivots use the same indices.
    pub names: Vec<String>,
    /// Parent indices, with [`NONE`] for roots.
    pub parents: Vec<usize>,
    pub pivots: Vec<DVec3>,
    /// VRM human bone names mapped to node indices.
    pub humanoid: BTreeMap<String, usize>,
    /// Source metadata. If optional VRM physics failed to parse,
    /// `physics_warning` contains the error and the spring list is empty.
    pub info: Value,
    /// Authorship, license terms and other notices supplied by the model.
    pub notice: String,
    pub bodies: Vec<Body>,
    pub constraints: Vec<Joint>,
    pub springs: Vec<Spring>,
    /// Original PMX fields that supplement the common geometry and skeleton.
    /// Vertex, material and bone indices match `vertices`, `parts` and `names`.
    pub pmx: Option<crate::pmx::Pmx>,
    /// Decoded VRM source data, including expressions, morphs and materials.
    pub vrm: Option<crate::vrm::Vrm>,
}

#[derive(Clone, Debug)]
pub struct Part {
    pub name: String,
    /// Indices into [`Model::vertices`].
    /// PMX point/line materials retain their original triples too; consult
    /// `Model::pmx.materials` drawing flags before choosing a primitive type.
    pub triangles: Vec<[usize; 3]>,
    pub texture: Texture,
    pub rgba: [f64; 4],
    /// Whether the material is double-sided.
    pub double: bool,
    /// Lowercase VRM first-person annotation, or `auto` by default.
    pub visibility: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Texture {
    /// Absolute PMX texture path. The file may be missing.
    File(PathBuf),
    /// Encoded image data shared by VRM primitives.
    Embedded(Arc<[u8]>),
    /// No base color texture.
    White,
}

#[derive(Clone, Debug, Default)]
pub struct Vertex {
    pub pos: DVec3,
    pub normal: DVec3,
    pub uv: DVec2,
    /// Bone indices corresponding to the weights. Unused PMX slots contain [`NONE`].
    pub joints: [usize; 4],
    pub weights: [f64; 4],
}

/// PMX rigid body.
#[derive(Clone, Debug)]
pub struct Body {
    pub name: String,
    pub english: String,
    /// Associated bone or [`NONE`].
    pub bone: usize,
    pub group: u8,
    pub mask: u16,
    pub shape: u8,
    pub size: DVec3,
    pub center: DVec3,
    pub rotation: DVec3,
    pub mass: f64,
    pub damping: f64,
    pub angular: f64,
    pub restitution: f64,
    pub friction: f64,
    pub mode: u8,
}

/// PMX constraint between indices `a` and `b` in [`Model::bodies`].
#[derive(Clone, Debug)]
pub struct Joint {
    pub name: String,
    pub english: String,
    pub kind: crate::pmx::JointKind,
    pub a: usize,
    pub b: usize,
    pub pivot: DVec3,
    pub rotation: DVec3,
    pub angular_min: DVec3,
    pub angular_max: DVec3,
    pub linear_min: DVec3,
    pub linear_max: DVec3,
    pub linear_spring: DVec3,
    /// Raw per-axis angular spring constants (or type-specific parameters).
    pub angular_spring: DVec3,
    /// Convenience summaries; raw limits above remain authoritative.
    pub angle: f64,
    pub travel: f64,
    /// Convenience spring magnitude for Spring6Dof; zero for other kinds.
    pub spring: f64,
}
