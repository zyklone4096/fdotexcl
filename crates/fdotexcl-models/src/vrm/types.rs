// Copyright 2026 Zyklone
// SPDX-License-Identifier: Apache-2.0

use glam::{DMat4, DVec2, DVec3};
use serde_json::Value;
use std::sync::Arc;

/// VRM data before retargeting. Indices refer to the original glTF arrays
/// unless a field explicitly refers to Model. Reading does not evaluate
/// expressions, constraints, gaze or spring simulation.
#[derive(Clone, Debug)]
pub struct Vrm {
    pub version: Version,
    /// Original JSON, including metadata, extensions, extras and legacy
    /// humanoid tuning. Unknown and draft extensions are retained here.
    pub document: Value,
    pub local_transforms: Vec<DMat4>,
    pub world_transforms: Vec<DMat4>,
    /// One entry per Model::parts entry, including repeated mesh instances.
    pub primitives: Vec<Primitive>,
    pub expressions: Vec<Expression>,
    pub first_person: FirstPerson,
    pub look_at: Option<LookAt>,
    pub materials: Vec<Material>,
    /// All encoded images, including thumbnails and non-base-color textures.
    pub images: Vec<Arc<[u8]>>,
    pub textures: Vec<TextureInfo>,
    pub thumbnail: Option<usize>,
    pub node_constraints: Vec<NodeConstraint>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Version {
    V0,
    V1,
}

#[derive(Clone, Debug)]
pub struct Primitive {
    pub node: usize,
    pub mesh: usize,
    pub primitive: usize,
    pub material: Option<usize>,
    /// Original vertex index for every output vertex, in Model order. With
    /// missing NORMAL, vertices repeat to provide glTF's required flat shading.
    pub source_vertices: Vec<usize>,
    pub vertex_offset: usize,
    /// Deltas are in model space after applying the same bind transform as
    /// the base geometry. Morph normals are unnormalized vector deltas.
    pub morph_targets: Vec<MorphTarget>,
    /// Node weights override mesh weights; absent weights are zero. These
    /// weights have not been applied to Model::vertices (the base geometry).
    pub morph_weights: Vec<f64>,
    /// Bind-transformed base normals before normalization. Normalize after
    /// adding morph normal deltas; Model::vertices stores normalized normals.
    pub base_normals: Vec<DVec3>,
    /// Original vertex colors (white if absent), parallel to source_vertices.
    pub colors: Vec<[f64; 4]>,
    /// All original UV channels, before material texture transforms.
    pub tex_coords: std::collections::BTreeMap<usize, Vec<DVec2>>,
    /// Visible triangles for a first-person camera, in Model vertex indices.
    /// Includes the result of the first-person `auto` head-bone exclusion.
    pub first_person_triangles: Vec<[usize; 3]>,
}

#[derive(Clone, Debug)]
pub struct MorphTarget {
    pub name: String,
    pub positions: Vec<DVec3>,
    pub normals: Vec<DVec3>,
}

#[derive(Clone, Debug)]
pub struct Expression {
    pub name: String,
    /// Normalized VRM 1 preset, or None for custom expressions.
    pub preset: Option<String>,
    pub is_binary: bool,
    pub override_blink: Override,
    pub override_look_at: Override,
    pub override_mouth: Override,
    pub morph_target_binds: Vec<MorphTargetBind>,
    pub material_color_binds: Vec<MaterialColorBind>,
    pub texture_transform_binds: Vec<TextureTransformBind>,
    /// VRM 0 material animations retain their shader property names and
    /// arbitrary target lengths; these are not always VRM 1 color binds.
    pub legacy_material_binds: Vec<LegacyMaterialBind>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Override {
    None,
    Block,
    Blend,
}

#[derive(Clone, Debug)]
pub struct MorphTargetBind {
    /// A VRM 0 mesh bind expands to every node instantiating that mesh.
    pub node: usize,
    pub index: usize,
    /// VRM 0 percentages are converted to the VRM 1 weight scale.
    pub weight: f64,
}

#[derive(Clone, Debug)]
pub struct MaterialColorBind {
    pub material: usize,
    /// color, emissionColor, shadeColor, matcapColor, rimColor, outlineColor.
    pub kind: String,
    pub target: [f64; 4],
}

#[derive(Clone, Debug)]
pub struct TextureTransformBind {
    pub material: usize,
    pub scale: DVec2,
    pub offset: DVec2,
}

#[derive(Clone, Debug)]
pub struct LegacyMaterialBind {
    pub material_name: String,
    /// All materials sharing the name, in source order.
    pub materials: Vec<usize>,
    pub property: String,
    pub target: Vec<f64>,
}

#[derive(Clone, Debug)]
pub struct FirstPerson {
    pub bone: Option<usize>,
    /// Local offset; legacy Unity vectors are converted to glTF axes.
    pub offset: DVec3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LookAtType {
    Bone,
    Expression,
}

#[derive(Clone, Debug)]
pub struct LookAt {
    pub kind: LookAtType,
    pub offset: DVec3,
    pub horizontal_inner: RangeMap,
    pub horizontal_outer: RangeMap,
    pub vertical_down: RangeMap,
    pub vertical_up: RangeMap,
}

#[derive(Clone, Debug)]
pub struct RangeMap {
    pub input_max_value: f64,
    pub output_scale: f64,
    /// VRM 0 curve keys: time, value, in tangent, out tangent.
    pub curve: Vec<[f64; 4]>,
}

#[derive(Clone, Debug)]
pub struct TextureInfo {
    pub image: usize,
    /// Sampler defaults are glTF defaults; missing filters stay None.
    pub mag_filter: Option<u64>,
    pub min_filter: Option<u64>,
    pub wrap_s: u64,
    pub wrap_t: u64,
}

#[derive(Clone, Debug)]
pub struct TextureBinding {
    pub texture: usize,
    pub tex_coord: usize,
    pub scale: DVec2,
    pub offset: DVec2,
    pub rotation: f64,
}

#[derive(Clone, Debug)]
pub struct Material {
    pub name: String,
    pub base_color: [f64; 4],
    pub base_color_texture: Option<TextureBinding>,
    pub metallic: f64,
    pub roughness: f64,
    pub metallic_roughness_texture: Option<TextureBinding>,
    pub normal_texture: Option<TextureBinding>,
    pub normal_scale: f64,
    pub occlusion_texture: Option<TextureBinding>,
    pub occlusion_strength: f64,
    pub emissive: [f64; 3],
    pub emissive_strength: f64,
    pub emissive_texture: Option<TextureBinding>,
    pub alpha_mode: String,
    pub alpha_cutoff: f64,
    pub double_sided: bool,
    pub unlit: bool,
    pub mtoon: Option<Mtoon>,
    /// Original VRM 0 materialProperties entry, with all shader parameters.
    pub legacy: Option<Value>,
}

#[derive(Clone, Debug)]
pub struct Mtoon {
    pub transparent_with_z_write: bool,
    pub render_queue_offset: i64,
    pub shade_color: [f64; 3],
    pub shade_multiply_texture: Option<TextureBinding>,
    pub shading_shift: f64,
    pub shading_shift_texture: Option<TextureBinding>,
    pub shading_shift_texture_scale: f64,
    pub shading_toony: f64,
    pub gi_equalization: f64,
    pub matcap: [f64; 3],
    pub matcap_texture: Option<TextureBinding>,
    pub rim_color: [f64; 3],
    pub rim_multiply_texture: Option<TextureBinding>,
    pub rim_lighting_mix: f64,
    pub rim_fresnel_power: f64,
    pub rim_lift: f64,
    pub outline_width_mode: String,
    pub outline_width: f64,
    pub outline_width_multiply_texture: Option<TextureBinding>,
    pub outline_color: [f64; 3],
    pub outline_lighting_mix: f64,
    pub uv_animation_mask_texture: Option<TextureBinding>,
    pub uv_animation_scroll: DVec2,
    pub uv_animation_rotation: f64,
}

#[derive(Clone, Debug)]
pub struct NodeConstraint {
    pub node: usize,
    pub source: usize,
    pub weight: f64,
    pub kind: ConstraintKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConstraintKind {
    Roll(String),
    Aim(String),
    Rotation,
}
