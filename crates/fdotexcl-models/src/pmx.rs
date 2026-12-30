// Copyright 2026 Zyklone
// SPDX-License-Identifier: Apache-2.0

//! PMX 2.0/2.1 source records, before animation, rendering or simulation.
//! Use crate::load or crate::parse; format-specific data is in Model::pmx.

mod types;
pub use types::*;

use crate::{Body, Joint, Model, NONE, Part, Texture, Vertex, binary::Reader};
use anyhow::{Context, Result, bail, ensure};
use glam::{DVec2, DVec4};
use serde_json::json;
use std::path::Path;

impl Reader<'_> {
    fn pmx_text(&mut self, h: &Header) -> Result<String> {
        let len = self.count(4 << 20)?;
        self.string(len, h.encoding == Encoding::Utf16Le)
    }

    fn index(&mut self, size: usize) -> Result<usize> {
        let i = match size {
            1 => self.u8()? as i8 as i32,
            2 => self.u16()? as i16 as i32,
            4 => self.i32()?,
            _ => bail!("无效的 PMX 索引宽度"),
        };
        ensure!(i >= -1, "无效的 PMX 索引 {i}");
        Ok(i as usize)
    }

    fn vertex_index(&mut self, size: usize, count: usize) -> Result<usize> {
        let i = match size {
            1 => self.u8()? as usize,
            2 => self.u16()? as usize,
            4 => {
                let i = self.i32()?;
                ensure!(i >= 0, "无效的 PMX 顶点索引 {i}");
                i as usize
            }
            _ => bail!("无效的 PMX 顶点索引宽度"),
        };
        reference(i, count, false)?;
        Ok(i)
    }

    fn pmx_bool(&mut self) -> Result<bool> {
        match self.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            n => bail!("无效的 PMX 布尔标志 {n}"),
        }
    }

    fn vec4(&mut self) -> Result<DVec4> {
        Ok(DVec4::new(
            self.float()?,
            self.float()?,
            self.float()?,
            self.float()?,
        ))
    }

    /// Bound allocations and loops by both policy limits and remaining input.
    fn records(&mut self, max: usize, minimum_size: usize) -> Result<usize> {
        let n = self.count(max)?;
        ensure!(n <= self.0.len() / minimum_size, "PMX 数据截断");
        Ok(n)
    }

    fn nonnegative(&mut self) -> Result<i32> {
        let n = self.i32()?;
        ensure!(n >= 0, "PMX 参数不能为负数 {n}");
        Ok(n)
    }
}

fn reference(i: usize, count: usize, optional: bool) -> Result<()> {
    ensure!(
        (optional && i == NONE) || i < count,
        "PMX 索引越界 {i} / {count}"
    );
    Ok(())
}

fn header(r: &mut Reader) -> Result<Header> {
    ensure!(r.take(4)? == b"PMX ", "需要 PMX 2.0 或 2.1 模型");
    let version = match r.u32()? {
        n if n == 2.0_f32.to_bits() => Version::V20,
        n if n == 2.1_f32.to_bits() => Version::V21,
        _ => bail!("需要 PMX 2.0 或 2.1 模型"),
    };
    ensure!(r.u8()? == 8, "PMX 文件头长度必须为 8");
    let data = r.take(8)?;
    ensure!(
        data[0] <= 1 && data[1] <= 4 && data[2..].iter().all(|n| matches!(n, 1 | 2 | 4)),
        "PMX 文件头无效"
    );
    Ok(Header {
        version,
        encoding: if data[0] == 0 {
            Encoding::Utf16Le
        } else {
            Encoding::Utf8
        },
        additional_uvs: data[1] as usize,
        indices: IndexSizes {
            vertex: data[2] as usize,
            texture: data[3] as usize,
            material: data[4] as usize,
            bone: data[5] as usize,
            morph: data[6] as usize,
            body: data[7] as usize,
        },
    })
}

fn vertices(r: &mut Reader, h: &Header, m: &mut Model) -> Result<Vec<VertexExtra>> {
    let mut extras = Vec::new();
    let n = r.records(600_000, 37 + h.additional_uvs * 16 + h.indices.bone)?;
    for _ in 0..n {
        let pos = r.vec3()?;
        let normal = r.vec3()?;
        let uv = DVec2::new(r.float()?, r.float()?);
        let additional_uvs = (0..h.additional_uvs)
            .map(|_| r.vec4())
            .collect::<Result<_>>()?;
        let kind = r.u8()?;
        ensure!(
            kind <= if h.version == Version::V21 { 4 } else { 3 },
            "当前 PMX 版本不支持蒙皮类型 {kind}"
        );
        let slots = match kind {
            0 => 1,
            1 | 3 => 2,
            _ => 4,
        };
        let mut joints = [NONE; 4];
        for i in &mut joints[..slots] {
            *i = r.index(h.indices.bone)?;
        }
        let mut weights = [0.; 4];
        match slots {
            1 => weights[0] = 1.,
            2 => {
                weights[0] = r.float()?;
                weights[1] = (1. - weights[0]) as f32 as f64;
            }
            _ => {
                for w in &mut weights {
                    *w = r.float()?;
                }
            }
        }
        let deform = match kind {
            0 => Deform::Bdef1,
            1 => Deform::Bdef2,
            2 => Deform::Bdef4,
            3 => Deform::Sdef {
                c: r.vec3()?,
                r0: r.vec3()?,
                r1: r.vec3()?,
            },
            _ => Deform::Qdef,
        };
        let edge_scale = r.float()?;
        m.vertices.push(Vertex {
            pos,
            normal,
            uv,
            joints,
            weights,
        });
        extras.push(VertexExtra {
            additional_uvs,
            deform,
            edge_scale,
        });
    }
    Ok(extras)
}

fn textures(r: &mut Reader, h: &Header, path: &Path) -> Result<Vec<TextureEntry>> {
    let base = path.parent().context("PMX 路径缺少父目录")?;
    let mut result = Vec::new();
    for _ in 0..r.records(65_536, 4)? {
        let path = r.pmx_text(h)?;
        let normalized = path.replace('\\', "/");
        let rel = Path::new(&normalized);
        ensure!(
            rel.components().all(|s| matches!(
                s,
                std::path::Component::Normal(_) | std::path::Component::CurDir
            )),
            "贴图路径超出模型目录 {path}"
        );
        let resolved = base.join(rel);
        if resolved.exists() {
            ensure!(
                resolved.canonicalize()?.starts_with(base.canonicalize()?),
                "贴图路径超出模型目录"
            );
        }
        result.push(TextureEntry { path, resolved });
    }
    Ok(result)
}

fn materials(
    r: &mut Reader,
    h: &Header,
    textures: &[TextureEntry],
    faces: &[[usize; 3]],
    m: &mut Model,
) -> Result<Vec<Material>> {
    let mut result = Vec::new();
    let mut offset = 0;
    for material in 0..r.records(65_536, 8 + 65 + h.indices.texture * 2 + 3 + 8)? {
        let name = r.pmx_text(h)?;
        let english = r.pmx_text(h)?;
        let diffuse = r.vec4()?;
        let specular = r.vec3()?;
        let specular_power = r.float()?;
        let ambient = r.vec3()?;
        let flags = DrawFlags(r.u8()?);
        ensure!(
            h.version == Version::V21 || flags.0 & 0xe0 == 0,
            "PMX 2.0 不支持顶点色或点/线材质"
        );
        let edge_color = r.vec4()?;
        let edge_size = r.float()?;
        let texture = r.index(h.indices.texture)?;
        let sphere_texture = r.index(h.indices.texture)?;
        reference(texture, textures.len(), true)?;
        reference(sphere_texture, textures.len(), true)?;
        let sphere_mode = match r.u8()? {
            0 => SphereMode::Disabled,
            1 => SphereMode::Multiply,
            2 => SphereMode::Add,
            3 => SphereMode::SubTexture,
            n => bail!("无效的 Sphere 模式 {n}"),
        };
        let toon = if r.pmx_bool()? {
            let i = r.u8()?;
            ensure!(i <= 9, "共享 Toon 索引越界 {i}");
            Toon::Shared(i)
        } else {
            let i = r.index(h.indices.texture)?;
            reference(i, textures.len(), true)?;
            Toon::Texture(i)
        };
        let memo = r.pmx_text(h)?;
        let index_count = r.count(faces.len() * 3)?;
        ensure!(
            index_count % 3 == 0 && offset + index_count / 3 <= faces.len(),
            "PMX 材质范围无效"
        );
        let label = if name.is_empty() { &english } else { &name };
        if !memo.trim().is_empty() {
            m.notice.push_str(&format!(
                "[PMX · 材质 {} · {label}]\n{memo}\n\n",
                material + 1
            ));
        }
        m.parts.push(Part {
            name: label.clone(),
            triangles: faces[offset..offset + index_count / 3].to_vec(),
            texture: textures
                .get(texture)
                .map_or(Texture::White, |t| Texture::File(t.resolved.clone())),
            rgba: diffuse.to_array(),
            double: flags.contains(DrawFlags::DOUBLE_SIDED),
            visibility: "auto".into(),
        });
        offset += index_count / 3;
        result.push(Material {
            name,
            english,
            diffuse,
            specular,
            specular_power,
            ambient,
            flags,
            edge_color,
            edge_size,
            texture,
            sphere_texture,
            sphere_mode,
            toon,
            memo,
            index_count,
        });
    }
    ensure!(offset == faces.len(), "PMX 材质缺失");
    Ok(result)
}

fn bones(r: &mut Reader, h: &Header, m: &mut Model) -> Result<Vec<Bone>> {
    let mut result = Vec::new();
    let count = r.records(
        65_536,
        8 + 12 + h.indices.bone + 4 + 2 + h.indices.bone.min(12),
    )?;
    for _ in 0..count {
        let name = r.pmx_text(h)?;
        let english = r.pmx_text(h)?;
        let position = r.vec3()?;
        let parent = r.index(h.indices.bone)?;
        reference(parent, count, true).context("PMX 父骨无效")?;
        let layer = r.i32()?;
        let flags = BoneFlags(r.u16()?);
        ensure!(flags.0 & !0x3fbf == 0, "无效的 PMX 骨骼标志");
        let tail = if flags.contains(BoneFlags::TAIL_BONE) {
            let i = r.index(h.indices.bone)?;
            reference(i, count, true)?;
            BoneTail::Bone(i)
        } else {
            BoneTail::Offset(r.vec3()?)
        };
        let inherit = if flags.0 & 0x300 != 0 {
            let bone = r.index(h.indices.bone)?;
            reference(bone, count, true)?;
            Some(Inherit {
                bone,
                weight: r.float()?,
            })
        } else {
            None
        };
        let fixed_axis = if flags.contains(BoneFlags::FIXED_AXIS) {
            Some(r.vec3()?)
        } else {
            None
        };
        let local_axes = if flags.contains(BoneFlags::LOCAL_AXES) {
            Some(LocalAxes {
                x: r.vec3()?,
                z: r.vec3()?,
            })
        } else {
            None
        };
        let external_parent_key = if flags.contains(BoneFlags::EXTERNAL_PARENT) {
            Some(r.i32()?)
        } else {
            None
        };
        let ik = if flags.contains(BoneFlags::IK) {
            let target = r.index(h.indices.bone)?;
            reference(target, count, true)?;
            let iterations = r.nonnegative()?;
            let angle_limit = r.float()?;
            let mut links = Vec::new();
            for _ in 0..r.records(65_536, h.indices.bone + 1)? {
                let bone = r.index(h.indices.bone)?;
                reference(bone, count, true)?;
                let limits = if r.pmx_bool()? {
                    Some(AngleLimits {
                        min: r.vec3()?,
                        max: r.vec3()?,
                    })
                } else {
                    None
                };
                links.push(IkLink { bone, limits });
            }
            Some(Ik {
                target,
                iterations,
                angle_limit,
                links,
            })
        } else {
            None
        };
        m.names.push(name.clone());
        m.pivots.push(position);
        m.parents.push(parent);
        result.push(Bone {
            name,
            english,
            position,
            parent,
            layer,
            flags,
            tail,
            inherit,
            fixed_axis,
            local_axes,
            external_parent_key,
            ik,
        });
    }
    for v in &m.vertices {
        for &i in &v.joints {
            reference(i, count, true).context("PMX 蒙皮骨骼越界")?;
        }
    }
    // Validate the parent forest iteratively, so hostile or deep chains cannot
    // cause recursion or leave downstream traversal stuck in a cycle.
    let mut states = vec![0_u8; count];
    for start in 0..count {
        let mut i = start;
        while i != NONE && states[i] == 0 {
            states[i] = 1;
            i = m.parents[i];
        }
        ensure!(i == NONE || states[i] == 2, "PMX 骨骼父级存在循环");
        let mut i = start;
        while i != NONE && states[i] == 1 {
            states[i] = 2;
            i = m.parents[i];
        }
    }
    Ok(result)
}

fn morphs(r: &mut Reader, h: &Header, m: &Model) -> Result<Vec<Morph>> {
    let mut result = Vec::new();
    let count = r.records(65_536, 14)?;
    let i = h.indices;
    let sizes = [
        i.morph + 4,
        i.vertex + 12,
        i.bone + 28,
        i.vertex + 16,
        i.vertex + 16,
        i.vertex + 16,
        i.vertex + 16,
        i.vertex + 16,
        i.material + 113,
        i.morph + 4,
        i.body + 25,
    ];
    for _ in 0..count {
        let name = r.pmx_text(h)?;
        let english = r.pmx_text(h)?;
        let panel = r.u8()?;
        ensure!(panel <= 4, "无效的 PMX Morph 面板");
        let kind = r.u8()?;
        ensure!(
            kind <= if h.version == Version::V21 { 10 } else { 8 },
            "当前 PMX 版本不支持 Morph 类型 {kind}"
        );
        let n = r.records(3_600_000, sizes[kind as usize])?;
        let offsets = match kind {
            0 | 9 => {
                let mut offsets = Vec::new();
                for _ in 0..n {
                    let morph = r.index(i.morph)?;
                    reference(morph, count, false)?;
                    offsets.push(MorphWeight {
                        morph,
                        weight: r.float()?,
                    });
                }
                if kind == 0 {
                    MorphOffsets::Group(offsets)
                } else {
                    MorphOffsets::Flip(offsets)
                }
            }
            1 => {
                let mut offsets = Vec::new();
                for _ in 0..n {
                    offsets.push(VertexOffset {
                        vertex: r.vertex_index(i.vertex, m.vertices.len())?,
                        offset: r.vec3()?,
                    });
                }
                MorphOffsets::Vertex(offsets)
            }
            2 => {
                let mut offsets = Vec::new();
                for _ in 0..n {
                    let bone = r.index(i.bone)?;
                    reference(bone, m.names.len(), true)?;
                    offsets.push(BoneOffset {
                        bone,
                        translation: r.vec3()?,
                        rotation: r.vec4()?,
                    });
                }
                MorphOffsets::Bone(offsets)
            }
            3..=7 => {
                let mut offsets = Vec::new();
                for _ in 0..n {
                    offsets.push(UvOffset {
                        vertex: r.vertex_index(i.vertex, m.vertices.len())?,
                        offset: r.vec4()?,
                    });
                }
                MorphOffsets::Uv {
                    channel: kind - 3,
                    offsets,
                }
            }
            8 => {
                let mut offsets = Vec::new();
                for _ in 0..n {
                    let material = r.index(i.material)?;
                    reference(material, m.parts.len(), true)?;
                    let operation = if r.pmx_bool()? {
                        MaterialOperation::Add
                    } else {
                        MaterialOperation::Multiply
                    };
                    offsets.push(MaterialOffset {
                        material,
                        operation,
                        diffuse: r.vec4()?,
                        specular: r.vec3()?,
                        specular_power: r.float()?,
                        ambient: r.vec3()?,
                        edge_color: r.vec4()?,
                        edge_size: r.float()?,
                        texture: r.vec4()?,
                        sphere: r.vec4()?,
                        toon: r.vec4()?,
                    });
                }
                MorphOffsets::Material(offsets)
            }
            10 => {
                let mut offsets = Vec::new();
                for _ in 0..n {
                    offsets.push(ImpulseOffset {
                        body: r.index(i.body)?,
                        local: r.pmx_bool()?,
                        velocity: r.vec3()?,
                        torque: r.vec3()?,
                    });
                }
                MorphOffsets::Impulse(offsets)
            }
            _ => unreachable!(),
        };
        result.push(Morph {
            name,
            english,
            panel,
            offsets,
        });
    }
    for morph in &result {
        if let MorphOffsets::Group(offsets) = &morph.offsets {
            for offset in offsets {
                ensure!(
                    !matches!(result[offset.morph].offsets, MorphOffsets::Group(_)),
                    "PMX 不允许 Group Morph 嵌套 Group Morph"
                );
            }
        }
    }
    Ok(result)
}

fn display_frames(
    r: &mut Reader,
    h: &Header,
    bones: usize,
    morphs: usize,
) -> Result<Vec<DisplayFrame>> {
    let mut result = Vec::new();
    for _ in 0..r.records(65_536, 13)? {
        let name = r.pmx_text(h)?;
        let english = r.pmx_text(h)?;
        let special = r.pmx_bool()?;
        let mut elements = Vec::new();
        for _ in 0..r.records(65_536, 1 + h.indices.bone.min(h.indices.morph))? {
            elements.push(if r.pmx_bool()? {
                let i = r.index(h.indices.morph)?;
                reference(i, morphs, false)?;
                DisplayElement::Morph(i)
            } else {
                let i = r.index(h.indices.bone)?;
                reference(i, bones, false)?;
                DisplayElement::Bone(i)
            });
        }
        result.push(DisplayFrame {
            name,
            english,
            special,
            elements,
        });
    }
    Ok(result)
}

fn bodies(r: &mut Reader, h: &Header, bones: usize) -> Result<Vec<Body>> {
    let mut result = Vec::new();
    for _ in 0..r.records(65_536, 8 + h.indices.bone + 61)? {
        let name = r.pmx_text(h)?;
        let english = r.pmx_text(h)?;
        let bone = r.index(h.indices.bone)?;
        reference(bone, bones, true)?;
        let group = r.u8()?;
        let mask = r.u16()?;
        let shape = r.u8()?;
        let size = r.vec3()?;
        let center = r.vec3()?;
        let rotation = r.vec3()?;
        let mass = r.float()?;
        let damping = r.float()?;
        let angular = r.float()?;
        let restitution = r.float()?;
        let friction = r.float()?;
        let mode = r.u8()?;
        ensure!(group <= 15 && shape <= 2 && mode <= 2, "无效的 PMX 刚体");
        result.push(Body {
            name,
            english,
            bone,
            group,
            mask,
            shape,
            size,
            center,
            rotation,
            mass,
            damping,
            angular,
            restitution,
            friction,
            mode,
        });
    }
    Ok(result)
}

fn joints(r: &mut Reader, h: &Header, bodies: usize) -> Result<Vec<Joint>> {
    let mut result = Vec::new();
    for _ in 0..r.records(65_536, 105 + h.indices.body * 2)? {
        let name = r.pmx_text(h)?;
        let english = r.pmx_text(h)?;
        let code = r.u8()?;
        ensure!(
            h.version == Version::V21 || code == 0,
            "PMX 2.0 仅支持 Spring6Dof Joint"
        );
        let kind = match code {
            0 => JointKind::Spring6Dof,
            1 => JointKind::SixDof,
            2 => JointKind::PointToPoint,
            3 => JointKind::ConeTwist,
            4 => JointKind::Slider,
            5 => JointKind::Hinge,
            _ => bail!("无效的 PMX Joint 类型 {code}"),
        };
        let a = r.index(h.indices.body)?;
        let b = r.index(h.indices.body)?;
        reference(a, bodies, true)?;
        reference(b, bodies, true)?;
        let pivot = r.vec3()?;
        let rotation = r.vec3()?;
        let linear_min = r.vec3()?;
        let linear_max = r.vec3()?;
        let angular_min = r.vec3()?;
        let angular_max = r.vec3()?;
        let linear_spring = r.vec3()?;
        let angular_spring = r.vec3()?;
        let travel = linear_min.abs().max(linear_max.abs()).max_element();
        let angle = angular_min.abs().max(angular_max.abs()).max_element();
        let spring = if kind == JointKind::Spring6Dof {
            0.2 * linear_spring.length() + angular_spring.length()
        } else {
            0.
        };
        result.push(Joint {
            name,
            english,
            kind,
            a,
            b,
            pivot,
            rotation,
            linear_min,
            linear_max,
            angular_min,
            angular_max,
            linear_spring,
            angular_spring,
            travel,
            angle,
            spring,
        });
    }
    Ok(result)
}

fn soft_bodies(r: &mut Reader, h: &Header, m: &Model) -> Result<Vec<SoftBody>> {
    if h.version == Version::V20 {
        return Ok(Vec::new());
    }
    let mut result = Vec::new();
    for _ in 0..r.records(65_536, 141 + h.indices.material)? {
        let name = r.pmx_text(h)?;
        let english = r.pmx_text(h)?;
        let shape = match r.u8()? {
            0 => SoftBodyShape::TriMesh,
            1 => SoftBodyShape::Rope,
            n => bail!("无效的 PMX SoftBody 形状 {n}"),
        };
        let material = r.index(h.indices.material)?;
        reference(material, m.parts.len(), false)?;
        let group = r.u8()?;
        let mask = r.u16()?;
        let flags = r.u8()?;
        ensure!(group <= 15 && flags & !7 == 0, "无效的 PMX SoftBody 标志");
        let bending_link_distance = r.nonnegative()?;
        let cluster_count = r.nonnegative()?;
        let mass = r.float()?;
        let margin = r.float()?;
        let aero_model = match r.i32()? {
            0 => AeroModel::VPoint,
            1 => AeroModel::VTwoSided,
            2 => AeroModel::VOneSided,
            3 => AeroModel::FTwoSided,
            4 => AeroModel::FOneSided,
            n => bail!("无效的 PMX AeroModel {n}"),
        };
        let config = SoftBodyConfig {
            vcf: r.float()?,
            dp: r.float()?,
            dg: r.float()?,
            lf: r.float()?,
            pr: r.float()?,
            vc: r.float()?,
            df: r.float()?,
            mt: r.float()?,
            chr: r.float()?,
            khr: r.float()?,
            shr: r.float()?,
            ahr: r.float()?,
        };
        let cluster = SoftBodyCluster {
            srhr_cl: r.float()?,
            skhr_cl: r.float()?,
            sshr_cl: r.float()?,
            sr_splt_cl: r.float()?,
            sk_splt_cl: r.float()?,
            ss_splt_cl: r.float()?,
        };
        let iterations = SoftBodyIterations {
            velocity: r.nonnegative()?,
            position: r.nonnegative()?,
            drift: r.nonnegative()?,
            cluster: r.nonnegative()?,
        };
        let stiffness = SoftBodyMaterial {
            linear: r.float()?,
            angular: r.float()?,
            volume: r.float()?,
        };
        let mut anchors = Vec::new();
        for _ in 0..r.records(600_000, h.indices.body + h.indices.vertex + 1)? {
            let body = r.index(h.indices.body)?;
            reference(body, m.bodies.len(), false)?;
            anchors.push(Anchor {
                body,
                vertex: r.vertex_index(h.indices.vertex, m.vertices.len())?,
                near: r.pmx_bool()?,
            });
        }
        let mut pins = Vec::new();
        for _ in 0..r.records(600_000, h.indices.vertex)? {
            pins.push(r.vertex_index(h.indices.vertex, m.vertices.len())?);
        }
        result.push(SoftBody {
            name,
            english,
            shape,
            material,
            group,
            mask,
            flags,
            bending_link_distance,
            cluster_count,
            mass,
            margin,
            aero_model,
            config,
            cluster,
            iterations,
            stiffness,
            anchors,
            pins,
        });
    }
    Ok(result)
}

pub(super) fn parse(path: &Path, bytes: &[u8]) -> Result<Model> {
    let mut r = Reader(bytes);
    let header = header(&mut r)?;
    let name = r.pmx_text(&header)?;
    let english = r.pmx_text(&header)?;
    let comment = r.pmx_text(&header)?;
    let comment_english = r.pmx_text(&header)?;
    let mut m = Model::default();
    for (label, text) in [
        ("模型说明", &comment),
        ("模型说明（英文）", &comment_english),
    ] {
        if !text.trim().is_empty() {
            m.notice.push_str(&format!("[PMX · {label}]\n{text}\n\n"));
        }
    }
    let vertices = vertices(&mut r, &header, &mut m).context("PMX 顶点")?;
    let n = r.records(3_600_000, header.indices.vertex)?;
    ensure!(n % 3 == 0, "PMX 面索引数量必须为 3 的倍数");
    let mut faces = Vec::with_capacity(n / 3);
    for _ in 0..n / 3 {
        faces.push([
            r.vertex_index(header.indices.vertex, m.vertices.len())?,
            r.vertex_index(header.indices.vertex, m.vertices.len())?,
            r.vertex_index(header.indices.vertex, m.vertices.len())?,
        ]);
    }
    let textures = textures(&mut r, &header, path).context("PMX 贴图")?;
    let materials = materials(&mut r, &header, &textures, &faces, &mut m).context("PMX 材质")?;
    let bones = bones(&mut r, &header, &mut m).context("PMX 骨骼")?;
    let morphs = morphs(&mut r, &header, &m).context("PMX Morph")?;
    let display_frames =
        display_frames(&mut r, &header, bones.len(), morphs.len()).context("PMX 显示枠")?;
    m.bodies = bodies(&mut r, &header, bones.len()).context("PMX 刚体")?;
    m.constraints = joints(&mut r, &header, m.bodies.len()).context("PMX Joint")?;
    let soft_bodies = soft_bodies(&mut r, &header, &m).context("PMX SoftBody")?;
    for morph in &morphs {
        if let MorphOffsets::Impulse(offsets) = &morph.offsets {
            for offset in offsets {
                reference(offset.body, m.bodies.len(), false)?;
            }
        }
    }
    ensure!(r.0.is_empty(), "PMX 文件存在多余的尾部数据");
    let mut kinds = [0_usize; 5];
    for vertex in &vertices {
        kinds[match vertex.deform {
            Deform::Bdef1 => 0,
            Deform::Bdef2 => 1,
            Deform::Bdef4 => 2,
            Deform::Sdef { .. } => 3,
            Deform::Qdef => 4,
        }] += 1;
    }
    m.info = json!({
        "title": name, "english": english, "credit": comment, "credit_en": comment_english,
        "alt": bones.iter().map(|b| &b.english).collect::<Vec<_>>(),
        "deforms": { "BDEF1": kinds[0], "BDEF2": kinds[1], "BDEF4": kinds[2],
            "SDEF": kinds[3], "QDEF": kinds[4] }
    });
    m.pmx = Some(Pmx {
        header,
        name,
        english,
        comment,
        comment_english,
        vertices,
        textures,
        materials,
        bones,
        morphs,
        display_frames,
        soft_bodies,
    });
    Ok(m)
}
