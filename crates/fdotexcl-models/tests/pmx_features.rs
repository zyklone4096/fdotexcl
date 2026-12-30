// Copyright 2026 Zyklone
// SPDX-License-Identifier: Apache-2.0

use fdotexcl_models::{NONE, parse, pmx::*};
use glam::{DVec3, DVec4};
use std::collections::BTreeMap;

/// Independent binary fixtures, written in the order of the PMX specification.
/// No production serializer is used, so assertions check the wire layout too.
struct Fixture {
    bytes: Vec<u8>,
    marks: BTreeMap<&'static str, usize>,
    widths: [usize; 6],
    wide: bool,
}
impl Fixture {
    fn mark(&mut self, name: &'static str) {
        self.marks.insert(name, self.bytes.len());
    }
    fn byte(&mut self, n: u8) {
        self.bytes.push(n);
    }
    fn int(&mut self, n: i32) {
        self.bytes.extend(n.to_le_bytes());
    }
    fn floats(&mut self, values: &[f32]) {
        for &v in values {
            self.bytes.extend(v.to_le_bytes());
        }
    }
    fn index(&mut self, kind: usize, n: i32) {
        self.bytes.extend(&n.to_le_bytes()[..self.widths[kind]]);
    }
    fn text(&mut self, text: &str) {
        let b: Vec<u8> = if self.wide {
            text.encode_utf16().flat_map(u16::to_le_bytes).collect()
        } else {
            text.as_bytes().to_vec()
        };
        self.int(b.len() as i32);
        self.bytes.extend(b);
    }
    fn patch(&self, name: &str, data: &[u8]) -> Vec<u8> {
        let mut bytes = self.bytes.clone();
        let p = self.marks[name];
        bytes[p..p + data.len()].copy_from_slice(data);
        bytes
    }
}

fn fixture(v21: bool, wide: bool, widths: [usize; 6], count: usize, uvs: u8) -> Fixture {
    let mut f = Fixture {
        bytes: b"PMX ".to_vec(),
        marks: BTreeMap::new(),
        widths,
        wide,
    };
    f.floats(&[if v21 { 2.1 } else { 2.0 }]);
    f.byte(8);
    f.byte(if wide { 0 } else { 1 });
    f.byte(uvs);
    for w in widths {
        f.byte(w as u8);
    }
    for s in ["模型😀\0", "example", "作者与使用条件", "English notice"] {
        f.text(s);
    }
    f.mark("vertex_count");
    f.int(count as i32);
    for v in 0..count {
        f.floats(&[v as f32, 2., 3., 0., 1., 0., 0.25, 0.75]);
        for channel in 0..uvs {
            f.floats(&[channel as f32, 1., 2., 3.]);
        }
        let kind = v as u8 % if v21 { 5 } else { 4 };
        if v == 0 {
            f.mark("skin_kind");
        }
        f.byte(kind);
        let slots = match kind {
            0 => 1,
            1 | 3 => 2,
            _ => 4,
        };
        if v == 0 {
            f.mark("skin_bone");
        }
        for i in 0..slots {
            f.index(3, if i < 2 { i } else { -1 });
        }
        match slots {
            1 => (),
            2 => f.floats(&[0.25]),
            _ => f.floats(&[0.1, 0.2, 0.3, 0.6]),
        }
        if kind == 3 {
            f.floats(&[1., 2., 3., 4., 5., 6., 7., 8., 9.]);
        }
        f.floats(&[1.5]);
    }
    f.mark("face_count");
    f.int(9);
    f.mark("face_index");
    for i in [0, 1, count as i32 - 1, 1, 1, 1, 0, 1, 0] {
        f.index(0, i);
    }
    f.int(2);
    f.text("tex\\diffuse.png");
    f.text("sphere.spa");
    f.int(3);
    for material in 0..3 {
        f.text(if material == 0 { "" } else { "材质" });
        f.text("material");
        f.floats(&[1., 0.5, 0.25, if material == 0 { 0. } else { 1. }]);
        f.floats(&[2., 3., 4., 5., 6., 7., 8.]);
        let flags = if v21 {
            [0xdf, 0x20, 0x81][material]
        } else {
            0x1f
        };
        if material == 0 {
            f.mark("draw_flags");
        }
        f.byte(flags);
        f.floats(&[9., 10., 11., 12., 13.]);
        if material == 0 {
            f.mark("texture");
        }
        f.index(1, if material == 1 { -1 } else { 0 });
        if material == 0 {
            f.mark("sphere_texture");
        }
        f.index(1, if material == 1 { -1 } else { 1 });
        if material == 0 {
            f.mark("sphere_mode");
        }
        f.byte([3, 0, 1][material]);
        if material == 0 {
            f.mark("toon_shared");
            f.byte(1);
            f.mark("toon_index");
            f.byte(9);
        } else {
            f.byte(0);
            if material == 1 {
                f.mark("toon_texture");
            }
            f.index(1, if material == 1 { -1 } else { 0 });
        }
        f.text("材质备注");
        if material == 0 {
            f.mark("material_count");
        }
        f.int([3, 0, 6][material]);
    }
    f.int(2);
    for bone in 0..2 {
        f.text("骨骼😀");
        f.text("bone");
        f.floats(&[bone as f32, 1., 2.]);
        if bone == 0 {
            f.mark("bone_parent");
        }
        f.index(3, if bone == 0 { -1 } else { 0 });
        f.int(3);
        f.bytes
            .extend(if bone == 0 { 0x3fbf_u16 } else { 0 }.to_le_bytes());
        if bone == 0 {
            f.mark("bone_tail");
            f.index(3, 1);
            f.mark("bone_inherit");
            f.index(3, 1);
            f.floats(&[0.5]);
            f.floats(&[1., 0., 0., 1., 0., 0., 0., 0., 1.]);
            f.int(-42);
            f.mark("ik_target");
            f.index(3, 1);
            f.int(64);
            f.floats(&[0.5]);
            f.int(2);
            f.index(3, 1);
            f.mark("ik_limit_flag");
            f.byte(1);
            f.floats(&[-1., -2., -3., 1., 2., 3.]);
            f.index(3, 0);
            f.byte(0);
        } else {
            f.floats(&[0., 1., 0.]);
        }
    }
    f.int(if v21 { 11 } else { 9 });
    for kind in 0..if v21 { 11 } else { 9 } {
        f.text("表情");
        f.text("morph");
        if kind == 0 {
            f.mark("morph_panel");
        }
        f.byte(4);
        if kind == 0 {
            f.mark("morph_kind");
        }
        f.byte(kind);
        f.int(1);
        match kind {
            0 | 9 => {
                if kind == 0 {
                    f.mark("morph_ref");
                }
                f.index(4, if v21 { 9 } else { 1 });
                f.floats(&[0.75]);
            }
            1 => {
                f.mark("morph_vertex");
                f.index(0, count as i32 - 1);
                f.floats(&[1., 2., 3.]);
            }
            2 => {
                f.mark("morph_bone");
                f.index(3, 1);
                f.floats(&[4., 5., 6., 0., 0., 1., 0.]);
            }
            3..=7 => {
                f.index(0, count as i32 - 1);
                f.floats(&[kind as f32, 2., 3., 4.]);
            }
            8 => {
                f.index(2, -1);
                f.mark("material_operation");
                f.byte(1);
                f.floats(&(1..=28).map(|v| v as f32).collect::<Vec<_>>());
            }
            10 => {
                f.mark("impulse_body");
                f.index(5, 1);
                f.mark("impulse_local");
                f.byte(1);
                f.floats(&[1., 2., 3., 4., 5., 6.]);
            }
            _ => unreachable!(),
        }
    }
    f.int(1);
    f.text("表情枠");
    f.text("expressions");
    f.mark("frame_special");
    f.byte(1);
    f.int(2);
    f.mark("frame_kind");
    f.byte(0);
    f.mark("frame_bone");
    f.index(3, 1);
    f.byte(1);
    f.mark("frame_morph");
    f.index(4, 1);
    f.int(2);
    for body in 0..2 {
        f.text("剛体");
        f.text("rigid body");
        if body == 0 {
            f.mark("body_bone");
        }
        f.index(3, if body == 0 { -1 } else { 1 });
        if body == 0 {
            f.mark("body_group");
        }
        f.byte(15);
        f.bytes.extend(0x8123_u16.to_le_bytes());
        if body == 0 {
            f.mark("body_shape");
        }
        f.byte(2);
        if body == 0 {
            f.mark("body_values");
        }
        f.floats(&[
            1., 2., 3., 4., 5., 6., 0.1, 0.2, 0.3, 7., 0.1, 0.2, 0.3, 0.4,
        ]);
        if body == 0 {
            f.mark("body_mode");
        }
        f.byte(2);
    }
    f.int(if v21 { 6 } else { 1 });
    for kind in 0..if v21 { 6 } else { 1 } {
        f.text("接続");
        f.text("joint");
        if kind == 0 {
            f.mark("joint_kind");
        }
        f.byte(kind);
        if kind == 0 {
            f.mark("joint_body");
        }
        f.index(5, if kind == 4 { -1 } else { 0 });
        f.index(5, if kind == 5 { 0 } else { 1 });
        f.floats(&(1..=24).map(|v| v as f32).collect::<Vec<_>>());
    }
    if v21 {
        f.mark("soft_count");
        f.int(2);
        for soft in 0..2 {
            f.text("");
            f.text("");
            if soft == 0 {
                f.mark("soft_shape");
            }
            f.byte(soft);
            if soft == 0 {
                f.mark("soft_material");
            }
            f.index(2, if soft == 0 { 0 } else { 2 });
            if soft == 0 {
                f.mark("soft_group");
            }
            f.byte(15);
            f.bytes.extend(0x1234_u16.to_le_bytes());
            if soft == 0 {
                f.mark("soft_flags");
            }
            f.byte(7);
            f.int(2);
            f.int(3);
            f.floats(&[4., 0.05]);
            if soft == 0 {
                f.mark("soft_aero");
            }
            f.int(4);
            f.floats(&(1..=18).map(|v| v as f32).collect::<Vec<_>>());
            for n in 19..=22 {
                f.int(n);
            }
            f.floats(&[23., 24., 25.]);
            f.int(1);
            if soft == 0 {
                f.mark("anchor_body");
            }
            f.index(5, 1);
            if soft == 0 {
                f.mark("anchor_vertex");
            }
            f.index(0, count as i32 - 1);
            if soft == 0 {
                f.mark("anchor_near");
            }
            f.byte(1);
            f.int(2);
            f.index(0, 0);
            if soft == 0 {
                f.mark("pin_vertex");
            }
            f.index(0, count as i32 - 1);
        }
    }
    f
}

#[test]
fn preserves_complete_pmx_records_across_encodings_and_index_widths() {
    for wide in [false, true] {
        for widths in [
            [1; 6],
            [2; 6],
            [4; 6],
            [1, 2, 4, 1, 2, 4],
            [2, 1, 2, 4, 1, 2],
        ] {
            let f = fixture(true, wide, widths, 5, 4);
            let model = parse("avatar.pmx", &f.bytes).unwrap();
            let p = model.pmx.as_ref().unwrap();
            assert_eq!(p.header.version, Version::V21);
            assert_eq!(
                p.header.encoding,
                if wide {
                    Encoding::Utf16Le
                } else {
                    Encoding::Utf8
                }
            );
            assert_eq!(p.name, "模型😀\0");
            assert!(model.notice.contains("作者与使用条件"));
            assert_eq!(p.vertices.len(), model.vertices.len());
            assert_eq!(p.vertices[0].additional_uvs[3], DVec4::new(3., 1., 2., 3.));
            assert_eq!(p.vertices[0].edge_scale, 1.5);
            assert_eq!(p.vertices[0].deform, Deform::Bdef1);
            assert_eq!(p.vertices[1].deform, Deform::Bdef2);
            assert_eq!(model.vertices[1].weights, [0.25, 0.75, 0., 0.]);
            assert_eq!(p.vertices[2].deform, Deform::Bdef4);
            assert!(model.vertices[2].weights.iter().sum::<f64>() > 1.19);
            assert_eq!(model.vertices[2].joints, [0, 1, NONE, NONE]);
            assert_eq!(
                p.vertices[3].deform,
                Deform::Sdef {
                    c: DVec3::new(1., 2., 3.),
                    r0: DVec3::new(4., 5., 6.),
                    r1: DVec3::new(7., 8., 9.),
                }
            );
            assert_eq!(p.vertices[4].deform, Deform::Qdef);
            assert_eq!(model.info["deforms"]["QDEF"], 1);
            assert_eq!(p.textures[0].path, "tex\\diffuse.png");
            assert!(p.textures[0].resolved.ends_with("tex/diffuse.png"));
            assert_eq!(model.parts.len(), 3);
            assert_eq!(model.parts[0].name, "material");
            assert_eq!(p.materials[0].name, "");
            assert_eq!(model.parts[0].rgba[3], 0.);
            assert_eq!(model.parts[0].triangles, [[0, 1, 4]]);
            assert!(model.parts[1].triangles.is_empty());
            assert_eq!(model.parts[2].triangles, [[1, 1, 1], [0, 1, 0]]);
            let mat = &p.materials[0];
            assert_eq!(mat.specular, DVec3::new(2., 3., 4.));
            assert_eq!(mat.specular_power, 5.);
            assert_eq!(mat.ambient, DVec3::new(6., 7., 8.));
            assert_eq!(mat.edge_color, DVec4::new(9., 10., 11., 12.));
            assert_eq!(mat.edge_size, 13.);
            assert_eq!(mat.sphere_texture, 1);
            assert_eq!(mat.sphere_mode, SphereMode::SubTexture);
            assert_eq!(mat.flags.primitive(), Primitive::Points);
            assert!(p.materials[1].flags.contains(DrawFlags::VERTEX_COLOR));
            assert_eq!(p.materials[2].flags.primitive(), Primitive::Lines);
            assert_eq!(mat.toon, Toon::Shared(9));
            assert_eq!(p.materials[1].toon, Toon::Texture(NONE));
            assert_eq!(p.materials[2].toon, Toon::Texture(0));
            let bone = &p.bones[0];
            assert_eq!(bone.parent, NONE);
            assert_eq!(bone.layer, 3);
            assert_eq!(bone.tail, BoneTail::Bone(1));
            assert_eq!(
                bone.inherit,
                Some(Inherit {
                    bone: 1,
                    weight: 0.5
                })
            );
            assert_eq!(bone.fixed_axis, Some(DVec3::X));
            assert_eq!(
                bone.local_axes,
                Some(LocalAxes {
                    x: DVec3::X,
                    z: DVec3::Z
                })
            );
            assert_eq!(bone.external_parent_key, Some(-42));
            let ik = bone.ik.as_ref().unwrap();
            assert_eq!((ik.target, ik.iterations, ik.angle_limit), (1, 64, 0.5));
            assert_eq!(
                ik.links[0].limits,
                Some(AngleLimits {
                    min: DVec3::new(-1., -2., -3.),
                    max: DVec3::new(1., 2., 3.),
                })
            );
            assert!(ik.links[1].limits.is_none());
            assert_eq!(p.bones[1].tail, BoneTail::Offset(DVec3::Y));
            assert_eq!(p.morphs.len(), 11);
            assert_eq!(
                p.morphs[0].offsets,
                MorphOffsets::Group(vec![MorphWeight {
                    morph: 9,
                    weight: 0.75
                }])
            );
            assert_eq!(
                p.morphs[1].offsets,
                MorphOffsets::Vertex(vec![VertexOffset {
                    vertex: 4,
                    offset: DVec3::new(1., 2., 3.),
                }])
            );
            assert_eq!(
                p.morphs[2].offsets,
                MorphOffsets::Bone(vec![BoneOffset {
                    bone: 1,
                    translation: DVec3::new(4., 5., 6.),
                    rotation: DVec4::new(0., 0., 1., 0.),
                }])
            );
            for channel in 0..5 {
                assert_eq!(
                    p.morphs[3 + channel].offsets,
                    MorphOffsets::Uv {
                        channel: channel as u8,
                        offsets: vec![UvOffset {
                            vertex: 4,
                            offset: DVec4::new((channel + 3) as f64, 2., 3., 4.),
                        }],
                    }
                );
            }
            let MorphOffsets::Material(offsets) = &p.morphs[8].offsets else {
                panic!()
            };
            assert_eq!(
                offsets[0],
                MaterialOffset {
                    material: NONE,
                    operation: MaterialOperation::Add,
                    diffuse: DVec4::new(1., 2., 3., 4.),
                    specular: DVec3::new(5., 6., 7.),
                    specular_power: 8.,
                    ambient: DVec3::new(9., 10., 11.),
                    edge_color: DVec4::new(12., 13., 14., 15.),
                    edge_size: 16.,
                    texture: DVec4::new(17., 18., 19., 20.),
                    sphere: DVec4::new(21., 22., 23., 24.),
                    toon: DVec4::new(25., 26., 27., 28.),
                }
            );
            assert_eq!(
                p.morphs[9].offsets,
                MorphOffsets::Flip(vec![MorphWeight {
                    morph: 9,
                    weight: 0.75
                }])
            );
            assert_eq!(
                p.morphs[10].offsets,
                MorphOffsets::Impulse(vec![ImpulseOffset {
                    body: 1,
                    local: true,
                    velocity: DVec3::new(1., 2., 3.),
                    torque: DVec3::new(4., 5., 6.),
                }])
            );
            assert!(p.display_frames[0].special);
            assert_eq!(
                p.display_frames[0].elements,
                [DisplayElement::Bone(1), DisplayElement::Morph(1)]
            );
            assert_eq!(model.bodies[0].name, "剛体");
            assert_eq!(model.bodies[0].bone, NONE);
            assert_eq!(model.bodies[0].mask, 0x8123);
            assert_eq!(model.bodies[0].mass, 7.);
            assert_eq!(model.constraints.len(), 6);
            for (j, kind) in model.constraints.iter().zip([
                JointKind::Spring6Dof,
                JointKind::SixDof,
                JointKind::PointToPoint,
                JointKind::ConeTwist,
                JointKind::Slider,
                JointKind::Hinge,
            ]) {
                assert_eq!(j.kind, kind);
                assert_eq!(j.linear_spring, DVec3::new(19., 20., 21.));
                assert_eq!(j.angular_spring, DVec3::new(22., 23., 24.));
                if kind != JointKind::Spring6Dof {
                    assert_eq!(j.spring, 0.);
                }
            }
            assert_eq!(model.constraints[4].a, NONE);
            assert_eq!(model.constraints[5].a, model.constraints[5].b);
            assert_eq!(p.soft_bodies.len(), 2);
            let soft = &p.soft_bodies[0];
            assert_eq!(soft.shape, SoftBodyShape::TriMesh);
            assert_eq!(p.soft_bodies[1].shape, SoftBodyShape::Rope);
            assert_eq!(soft.material, 0);
            assert_eq!((soft.group, soft.mask, soft.flags), (15, 0x1234, 7));
            assert_eq!((soft.bending_link_distance, soft.cluster_count), (2, 3));
            assert_eq!(soft.mass, 4.);
            assert_eq!(soft.aero_model, AeroModel::FOneSided);
            assert_eq!(soft.config.vcf, 1.);
            assert_eq!(soft.config.ahr, 12.);
            assert_eq!(soft.cluster.srhr_cl, 13.);
            assert_eq!(soft.cluster.ss_splt_cl, 18.);
            assert_eq!(
                soft.iterations,
                SoftBodyIterations {
                    velocity: 19,
                    position: 20,
                    drift: 21,
                    cluster: 22
                }
            );
            assert_eq!(
                soft.stiffness,
                SoftBodyMaterial {
                    linear: 23.,
                    angular: 24.,
                    volume: 25.
                }
            );
            assert_eq!(
                soft.anchors,
                [Anchor {
                    body: 1,
                    vertex: 4,
                    near: true
                }]
            );
            assert_eq!(soft.pins, [0, 4]);
        }
    }
}

#[test]
fn pmx20_and_uv_morphs_without_stored_uv_channels_are_supported() {
    let f = fixture(false, true, [2, 1, 4, 2, 1, 4], 4, 0);
    let model = parse("avatar.pmx", &f.bytes).unwrap();
    let p = model.pmx.unwrap();
    assert_eq!(p.header.version, Version::V20);
    assert!(p.vertices.iter().all(|v| v.additional_uvs.is_empty()));
    assert_eq!(p.morphs.len(), 9);
    assert!(matches!(
        p.morphs[7].offsets,
        MorphOffsets::Uv { channel: 4, .. }
    ));
    assert!(p.soft_bodies.is_empty());
    assert_eq!(model.constraints.len(), 1);
    assert_eq!(p.materials[0].flags.primitive(), Primitive::Triangles);
}

#[test]
fn vertex_indices_are_unsigned_at_eight_and_sixteen_bits() {
    for (width, count) in [(1, 256), (2, 32769)] {
        let f = fixture(true, false, [width, 1, 1, 1, 1, 1], count, 0);
        let model = parse("avatar.pmx", &f.bytes).unwrap();
        assert_eq!(model.parts[0].triangles[0][2], count - 1);
        let p = model.pmx.unwrap();
        let MorphOffsets::Vertex(offsets) = &p.morphs[1].offsets else {
            panic!()
        };
        assert_eq!(offsets[0].vertex, count - 1);
        assert_eq!(p.soft_bodies[0].pins[1], count - 1);
    }
}

#[test]
fn rejects_invalid_flags_indices_and_counts_in_every_section() {
    let f = fixture(true, false, [1; 6], 5, 4);
    for (name, value) in [
        ("skin_kind", 5),
        ("skin_bone", 2),
        ("face_index", 5),
        ("texture", 2),
        ("sphere_texture", 2),
        ("sphere_mode", 4),
        ("toon_shared", 7),
        ("toon_index", 10),
        ("toon_texture", 2),
        ("bone_parent", 2),
        ("bone_tail", 2),
        ("bone_inherit", 2),
        ("ik_target", 2),
        ("ik_limit_flag", 2),
        ("morph_panel", 5),
        ("morph_kind", 11),
        ("morph_ref", 11),
        ("morph_vertex", 5),
        ("morph_bone", 2),
        ("material_operation", 2),
        ("impulse_body", 2),
        ("impulse_local", 2),
        ("frame_special", 2),
        ("frame_kind", 2),
        ("frame_bone", 2),
        ("frame_morph", 11),
        ("body_bone", 2),
        ("body_group", 16),
        ("body_shape", 3),
        ("body_mode", 3),
        ("joint_kind", 6),
        ("joint_body", 2),
        ("soft_shape", 2),
        ("soft_material", 3),
        ("soft_group", 16),
        ("soft_flags", 8),
        ("soft_aero", 5),
        ("anchor_body", 2),
        ("anchor_vertex", 5),
        ("anchor_near", 2),
        ("pin_vertex", 5),
    ] {
        assert!(
            parse("bad.pmx", &f.patch(name, &[value])).is_err(),
            "accepted invalid {name}"
        );
    }
    for name in ["vertex_count", "face_count", "material_count", "soft_count"] {
        assert!(
            parse("bad.pmx", &f.patch(name, &(-1_i32).to_le_bytes())).is_err(),
            "accepted negative {name}"
        );
    }
    assert!(
        parse("bad.pmx", &f.patch("bone_parent", &[1])).is_err(),
        "accepted cyclic parents"
    );
    assert!(
        parse("bad.pmx", &f.patch("morph_ref", &[0])).is_err(),
        "accepted nested group morph"
    );
    let mut bytes = f.bytes.clone();
    bytes.extend([0; 4]);
    assert!(parse("bad.pmx", &bytes).is_err(), "accepted trailing data");
}

#[test]
fn rejects_unsupported_versions_headers_and_version_specific_features() {
    let f = fixture(false, false, [1; 6], 4, 4);
    for version in [1_f32, 2.001, 2.099, 2.2, f32::NAN, f32::INFINITY] {
        let mut bytes = f.bytes.clone();
        bytes[4..8].copy_from_slice(&version.to_le_bytes());
        assert!(parse("bad.pmx", &bytes).is_err());
    }
    for (position, value) in [(8, 7), (8, 9), (9, 2), (10, 5), (11, 3), (16, 0)] {
        let mut bytes = f.bytes.clone();
        bytes[position] = value;
        assert!(parse("bad.pmx", &bytes).is_err());
    }
    for (name, value) in [
        ("skin_kind", 4),
        ("draw_flags", 0x20),
        ("draw_flags", 0x40),
        ("draw_flags", 0x80),
        ("morph_kind", 9),
        ("morph_kind", 10),
        ("joint_kind", 1),
    ] {
        assert!(
            parse("bad.pmx", &f.patch(name, &[value])).is_err(),
            "accepted 2.1 feature {name} in 2.0"
        );
    }
}

#[test]
fn rejects_every_truncated_prefix_including_pmx21_soft_body_tail() {
    for v21 in [false, true] {
        let f = fixture(v21, false, [1; 6], 5, 0);
        assert!(parse("ok.pmx", &f.bytes).is_ok());
        for end in 0..f.bytes.len() {
            assert!(
                parse("bad.pmx", &f.bytes[..end]).is_err(),
                "accepted prefix of {end} bytes"
            );
        }
    }
}

#[test]
fn accepts_empty_models_and_minimal_soft_bodies() {
    for v21 in [false, true] {
        let mut bytes = b"PMX ".to_vec();
        bytes.extend(if v21 { 2.1_f32 } else { 2_f32 }.to_le_bytes());
        bytes.extend([8, 1, 0, 1, 1, 1, 1, 1, 1]);
        // Four empty TextBufs, then nine (2.0) or ten (2.1) empty sections.
        bytes.extend(vec![0; 16 + if v21 { 40 } else { 36 }]);
        let model = parse("empty.pmx", &bytes).unwrap();
        assert!(model.vertices.is_empty());
        assert!(model.parts.is_empty());
        assert!(model.pmx.unwrap().soft_bodies.is_empty());
    }
    for widths in [[1; 6], [2; 6], [4; 6]] {
        let f = fixture(true, false, widths, 5, 0);
        let mut bytes = f.bytes[..f.marks["soft_count"]].to_vec();
        bytes.extend(1_i32.to_le_bytes());
        // Empty names, zero parameters, no anchors or pins; material index 0.
        bytes.extend(vec![0; 141 + widths[2]]);
        let p = parse("minimal.pmx", &bytes).unwrap().pmx.unwrap();
        assert_eq!(p.soft_bodies.len(), 1);
        assert!(p.soft_bodies[0].anchors.is_empty());
        assert!(p.soft_bodies[0].pins.is_empty());
    }
}

#[test]
fn validates_signed_indices_and_numeric_payloads() {
    for width in [1, 2, 4] {
        let f = fixture(true, false, [width; 6], 5, 0);
        let minus_two = (-2_i32).to_le_bytes();
        assert!(parse("bad.pmx", &f.patch("skin_bone", &minus_two[..width])).is_err());
        assert!(
            parse(
                "bad.pmx",
                &f.patch("face_index", &(-1_i32).to_le_bytes()[..width])
            )
            .is_err()
        );
        let none = parse(
            "none.pmx",
            &f.patch("skin_bone", &(-1_i32).to_le_bytes()[..width]),
        )
        .unwrap();
        assert_eq!(none.vertices[0].joints[0], NONE);
        for value in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert!(parse("bad.pmx", &f.patch("body_values", &value.to_le_bytes())).is_err());
        }
    }
    let f = fixture(true, false, [4; 6], 5, 0);
    assert!(
        parse(
            "bad.pmx",
            &f.patch("face_index", &0x80000000_u32.to_le_bytes())
        )
        .is_err()
    );
    for code in 0..=4 {
        let p = parse(
            "aero.pmx",
            &f.patch("soft_aero", &(code as i32).to_le_bytes()),
        )
        .unwrap()
        .pmx
        .unwrap();
        assert_eq!(p.soft_bodies[0].aero_model as i32, code);
    }
    for code in 0..=3 {
        let p = parse("sphere.pmx", &f.patch("sphere_mode", &[code]))
            .unwrap()
            .pmx
            .unwrap();
        assert_eq!(p.materials[0].sphere_mode as u8, code);
    }
    let p = parse("multiply.pmx", &f.patch("material_operation", &[0]))
        .unwrap()
        .pmx
        .unwrap();
    let MorphOffsets::Material(offsets) = &p.morphs[8].offsets else {
        panic!()
    };
    assert_eq!(offsets[0].operation, MaterialOperation::Multiply);
}
