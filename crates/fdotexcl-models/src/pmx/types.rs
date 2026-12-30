// Copyright 2026 Zyklone
// SPDX-License-Identifier: Apache-2.0

use glam::{DVec3, DVec4};
use std::path::PathBuf;

/// Decoded PMX source data. Geometry and skin weights are in the common Model;
/// rigid bodies and joints are in Model::bodies and Model::constraints.
/// All lists retain file order, including empty and transparent materials.
#[derive(Clone, Debug)]
pub struct Pmx {
    pub header: Header,
    pub name: String,
    pub english: String,
    pub comment: String,
    pub comment_english: String,
    /// One entry for each Model::vertices entry.
    pub vertices: Vec<VertexExtra>,
    pub textures: Vec<TextureEntry>,
    /// One entry for each Model::parts entry.
    pub materials: Vec<Material>,
    /// One entry for each Model::names entry.
    pub bones: Vec<Bone>,
    pub morphs: Vec<Morph>,
    pub display_frames: Vec<DisplayFrame>,
    /// Empty for PMX 2.0.
    pub soft_bodies: Vec<SoftBody>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Version {
    V20,
    V21,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encoding {
    Utf16Le,
    Utf8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IndexSizes {
    pub vertex: usize,
    pub texture: usize,
    pub material: usize,
    pub bone: usize,
    pub morph: usize,
    pub body: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header {
    pub version: Version,
    pub encoding: Encoding,
    pub additional_uvs: usize,
    pub indices: IndexSizes,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Deform {
    Bdef1,
    Bdef2,
    Bdef4,
    Sdef { c: DVec3, r0: DVec3, r1: DVec3 },
    Qdef,
}

#[derive(Clone, Debug, PartialEq)]
pub struct VertexExtra {
    pub additional_uvs: Vec<DVec4>,
    pub deform: Deform,
    pub edge_scale: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TextureEntry {
    /// Original TextBuf, including its original path separators.
    pub path: String,
    pub resolved: PathBuf,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum SphereMode {
    Disabled = 0,
    Multiply = 1,
    Add = 2,
    SubTexture = 3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Toon {
    /// Index into Pmx::textures, or NONE.
    Texture(usize),
    /// Zero-based index: 0 means toon01.bmp, 9 means toon10.bmp.
    Shared(u8),
}

/// PMX drawing flags. Unknown/reserved 2.0 bits are rejected by the decoder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DrawFlags(pub u8);
impl DrawFlags {
    pub const DOUBLE_SIDED: u8 = 0x01;
    pub const GROUND_SHADOW: u8 = 0x02;
    pub const SHADOW_MAP: u8 = 0x04;
    pub const SELF_SHADOW: u8 = 0x08;
    pub const EDGE: u8 = 0x10;
    pub const VERTEX_COLOR: u8 = 0x20;
    pub const POINT: u8 = 0x40;
    pub const LINE: u8 = 0x80;

    pub fn contains(self, bits: u8) -> bool {
        self.0 & bits == bits
    }

    /// Point takes precedence over Line, as specified by PMX 2.1.
    pub fn primitive(self) -> Primitive {
        if self.contains(Self::POINT) {
            Primitive::Points
        } else if self.contains(Self::LINE) {
            Primitive::Lines
        } else {
            Primitive::Triangles
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Primitive {
    Triangles,
    Lines,
    Points,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Material {
    pub name: String,
    pub english: String,
    pub diffuse: DVec4,
    pub specular: DVec3,
    pub specular_power: f64,
    pub ambient: DVec3,
    pub flags: DrawFlags,
    pub edge_color: DVec4,
    /// Also used as the point size in Points mode.
    pub edge_size: f64,
    /// Index into Pmx::textures, or NONE.
    pub texture: usize,
    pub sphere_texture: usize,
    pub sphere_mode: SphereMode,
    pub toon: Toon,
    pub memo: String,
    /// Number of index-buffer entries, always a multiple of three.
    pub index_count: usize,
}

/// Bone flags use the original PMX bit assignments.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BoneFlags(pub u16);
impl BoneFlags {
    pub const TAIL_BONE: u16 = 0x0001;
    pub const ROTATABLE: u16 = 0x0002;
    pub const TRANSLATABLE: u16 = 0x0004;
    pub const VISIBLE: u16 = 0x0008;
    pub const ENABLED: u16 = 0x0010;
    pub const IK: u16 = 0x0020;
    pub const LOCAL_INHERIT: u16 = 0x0080;
    pub const INHERIT_ROTATION: u16 = 0x0100;
    pub const INHERIT_TRANSLATION: u16 = 0x0200;
    pub const FIXED_AXIS: u16 = 0x0400;
    pub const LOCAL_AXES: u16 = 0x0800;
    pub const AFTER_PHYSICS: u16 = 0x1000;
    pub const EXTERNAL_PARENT: u16 = 0x2000;

    pub fn contains(self, bits: u16) -> bool {
        self.0 & bits == bits
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum BoneTail {
    Offset(DVec3),
    Bone(usize),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Inherit {
    pub bone: usize,
    pub weight: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LocalAxes {
    pub x: DVec3,
    pub z: DVec3,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AngleLimits {
    pub min: DVec3,
    pub max: DVec3,
}

#[derive(Clone, Debug, PartialEq)]
pub struct IkLink {
    pub bone: usize,
    pub limits: Option<AngleLimits>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Ik {
    pub target: usize,
    pub iterations: i32,
    /// Radians per iteration.
    pub angle_limit: f64,
    pub links: Vec<IkLink>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Bone {
    pub name: String,
    pub english: String,
    pub position: DVec3,
    pub parent: usize,
    pub layer: i32,
    pub flags: BoneFlags,
    pub tail: BoneTail,
    pub inherit: Option<Inherit>,
    pub fixed_axis: Option<DVec3>,
    pub local_axes: Option<LocalAxes>,
    pub external_parent_key: Option<i32>,
    pub ik: Option<Ik>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MorphWeight {
    pub morph: usize,
    pub weight: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct VertexOffset {
    pub vertex: usize,
    pub offset: DVec3,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BoneOffset {
    pub bone: usize,
    pub translation: DVec3,
    /// Quaternion in x, y, z, w order, without normalization.
    pub rotation: DVec4,
}

#[derive(Clone, Debug, PartialEq)]
pub struct UvOffset {
    pub vertex: usize,
    pub offset: DVec4,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MaterialOperation {
    Multiply,
    Add,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MaterialOffset {
    /// NONE means all materials.
    pub material: usize,
    pub operation: MaterialOperation,
    pub diffuse: DVec4,
    pub specular: DVec3,
    pub specular_power: f64,
    pub ambient: DVec3,
    pub edge_color: DVec4,
    pub edge_size: f64,
    pub texture: DVec4,
    pub sphere: DVec4,
    pub toon: DVec4,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ImpulseOffset {
    pub body: usize,
    pub local: bool,
    pub velocity: DVec3,
    pub torque: DVec3,
}

/// UV channel 0 is the base UV; 1..=4 are additional UV channels.
/// Offsets are retained even when the vertex does not contain that channel.
#[derive(Clone, Debug, PartialEq)]
pub enum MorphOffsets {
    Group(Vec<MorphWeight>),
    Vertex(Vec<VertexOffset>),
    Bone(Vec<BoneOffset>),
    Uv { channel: u8, offsets: Vec<UvOffset> },
    Material(Vec<MaterialOffset>),
    Flip(Vec<MorphWeight>),
    Impulse(Vec<ImpulseOffset>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Morph {
    pub name: String,
    pub english: String,
    /// 0: system, 1: brow, 2: eye, 3: mouth, 4: other.
    pub panel: u8,
    pub offsets: MorphOffsets,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DisplayElement {
    Bone(usize),
    Morph(usize),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DisplayFrame {
    pub name: String,
    pub english: String,
    pub special: bool,
    pub elements: Vec<DisplayElement>,
}

/// Binary type codes from the specification's Joint data-layout table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum JointKind {
    Spring6Dof = 0,
    SixDof = 1,
    PointToPoint = 2,
    ConeTwist = 3,
    Slider = 4,
    Hinge = 5,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum SoftBodyShape {
    TriMesh = 0,
    Rope = 1,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum AeroModel {
    VPoint = 0,
    VTwoSided = 1,
    VOneSided = 2,
    FTwoSided = 3,
    FOneSided = 4,
}

/// Bullet configuration values in the exact order stored by PMX.
#[derive(Clone, Debug, PartialEq)]
pub struct SoftBodyConfig {
    pub vcf: f64,
    pub dp: f64,
    pub dg: f64,
    pub lf: f64,
    pub pr: f64,
    pub vc: f64,
    pub df: f64,
    pub mt: f64,
    pub chr: f64,
    pub khr: f64,
    pub shr: f64,
    pub ahr: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SoftBodyCluster {
    pub srhr_cl: f64,
    pub skhr_cl: f64,
    pub sshr_cl: f64,
    pub sr_splt_cl: f64,
    pub sk_splt_cl: f64,
    pub ss_splt_cl: f64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SoftBodyIterations {
    pub velocity: i32,
    pub position: i32,
    pub drift: i32,
    pub cluster: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SoftBodyMaterial {
    pub linear: f64,
    pub angular: f64,
    pub volume: f64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Anchor {
    pub body: usize,
    pub vertex: usize,
    pub near: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SoftBody {
    pub name: String,
    pub english: String,
    pub shape: SoftBodyShape,
    pub material: usize,
    pub group: u8,
    pub mask: u16,
    /// 0x01: bending links, 0x02: clusters, 0x04: randomize constraints.
    pub flags: u8,
    pub bending_link_distance: i32,
    pub cluster_count: i32,
    pub mass: f64,
    pub margin: f64,
    pub aero_model: AeroModel,
    pub config: SoftBodyConfig,
    pub cluster: SoftBodyCluster,
    pub iterations: SoftBodyIterations,
    pub stiffness: SoftBodyMaterial,
    pub anchors: Vec<Anchor>,
    pub pins: Vec<usize>,
}
