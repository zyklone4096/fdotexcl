// Copyright 2026 Zyklone
// SPDX-License-Identifier: Apache-2.0

use fdotexcl_models::{ColliderKind, SpringLimit, Texture, parse, vrm::*};
use glam::{DQuat, DVec2, DVec3};
use serde_json::{Value, json};

struct Fixture {
    doc: Value,
    data: Vec<u8>,
}

impl Fixture {
    fn new(v1: bool) -> Self {
        let ext = if v1 {
            json!({"VRMC_vrm": {"specVersion":"1.0",
            "meta":{"name":"Avatar", "authors":["Author"], "licenseUrl":"https://vrm.dev/licenses/1.0/"},
            "humanoid":{"humanBones":{"hips":{"node":0},"head":{"node":1}}}}})
        } else {
            json!({"VRM":{"specVersion":"0.0",
            "humanoid":{"humanBones":[{"bone":"hips","node":0},{"bone":"head","node":1}]}}})
        };
        let mut f = Self {
            doc: json!({
                "asset":{"version":"2.0"}, "extensions":ext,
                "nodes":[{"name":"hips","children":[1,2]},
                    {"name":"head","translation":[0,1,0],"children":[3]},
                    {"name":"mesh","translation":[2,0,0],"mesh":0},
                    {"name":"tip","translation":[0,1,0]}],
                "accessors":[], "bufferViews":[],
                "meshes":[{"primitives":[{"attributes":{}}]}]
            }),
            data: Vec::new(),
        };
        let positions = f.floats("VEC3", &[99., 99., 99., 0., 0., 0., 1., 0., 0., 0., 1., 0.]);
        let normals = f.floats("VEC3", &[0., 0., 1., 0., 0., 1., 0., 0., 1., 0., 0., 1.]);
        let indices = f.access("SCALAR", 5123, 3, &[3, 0, 1, 0, 2, 0]);
        f.doc["meshes"][0]["primitives"][0] =
            json!({"indices":indices,"attributes":{"POSITION":positions,"NORMAL":normals}});
        f
    }

    fn view(&mut self, bytes: &[u8]) -> usize {
        self.data.resize(self.data.len().next_multiple_of(4), 0);
        let offset = self.data.len();
        self.data.extend(bytes);
        let views = self.doc["bufferViews"].as_array_mut().unwrap();
        let id = views.len();
        views.push(json!({"buffer":0,"byteOffset":offset,"byteLength":bytes.len()}));
        id
    }

    fn accessor(&mut self, value: Value) -> usize {
        let accessors = self.doc["accessors"].as_array_mut().unwrap();
        let i = accessors.len();
        accessors.push(value);
        i
    }

    fn access(&mut self, ty: &str, kind: usize, count: usize, bytes: &[u8]) -> usize {
        let view = self.view(bytes);
        self.accessor(json!({"bufferView":view,"type":ty,"componentType":kind,"count":count}))
    }

    fn floats(&mut self, ty: &str, values: &[f32]) -> usize {
        let width = match ty {
            "SCALAR" => 1,
            "VEC2" => 2,
            "VEC3" => 3,
            "VEC4" => 4,
            "MAT4" => 16,
            _ => unreachable!(),
        };
        self.access(
            ty,
            5126,
            values.len() / width,
            &values
                .iter()
                .flat_map(|v| v.to_le_bytes())
                .collect::<Vec<_>>(),
        )
    }

    fn sparse(&mut self) -> usize {
        let indices = self.view(&[2]);
        let values = self.view(
            &[0., 0., 2.]
                .into_iter()
                .flat_map(f32::to_le_bytes)
                .collect::<Vec<_>>(),
        );
        self.accessor(json!({"componentType":5126,"type":"VEC3","count":4,
            "sparse":{"count":1,"indices":{"bufferView":indices,"componentType":5121,"byteOffset":0},"values":{"bufferView":values,"byteOffset":0}}}))
    }

    fn morph(&mut self) -> usize {
        let morph = self.sparse();
        self.doc["meshes"][0]["primitives"][0]["targets"] = json!([{"POSITION":morph}]);
        self.doc["meshes"][0]["extras"]["targetNames"] = json!(["Smile"]);
        morph
    }

    fn texture(&mut self) {
        let view = self.view(b"encoded-image");
        self.doc["images"] = json!([{"bufferView":view,"mimeType":"image/png"}]);
        self.doc["textures"] = json!([{"source":0,"sampler":0}]);
        self.doc["samplers"] = json!([{"wrapS":33071,"minFilter":9987}]);
        let uv = self.access(
            "VEC2",
            5123,
            4,
            &[0, 0, 0, 0, 0, 0, 0, 0, 255, 255, 0, 0, 0, 0, 255, 255],
        );
        self.doc["accessors"][uv]["normalized"] = json!(true);
        self.doc["meshes"][0]["primitives"][0]["attributes"]["TEXCOORD_1"] = json!(uv);
    }

    fn bytes(&self) -> Vec<u8> {
        let mut doc = self.doc.clone();
        doc["buffers"] = json!([{"byteLength":self.data.len()}]);
        let mut j = serde_json::to_vec(&doc).unwrap();
        j.resize(j.len().next_multiple_of(4), b' ');
        let mut bin = self.data.clone();
        bin.resize(bin.len().next_multiple_of(4), 0);
        let mut b = b"glTF".to_vec();
        b.extend(2_u32.to_le_bytes());
        b.extend(((28 + j.len() + bin.len()) as u32).to_le_bytes());
        for (tag, chunk) in [(b"JSON", j), (b"BIN\0", bin)] {
            b.extend((chunk.len() as u32).to_le_bytes());
            b.extend(tag);
            b.extend(chunk);
        }
        b
    }
}

#[test]
fn sparse_morphs_keep_compacted_indices_instance_transforms_and_node_weights() {
    let mut f = Fixture::new(true);
    f.morph();
    f.doc["meshes"][0]["weights"] = json!([0.1]);
    f.doc["nodes"][2]["weights"] = json!([0.75]);
    f.doc["nodes"][2]["scale"] = json!([2, 3, 4]);
    f.doc["nodes"]
        .as_array_mut()
        .unwrap()
        .push(json!({"mesh":0,"translation":[7,0,0]}));
    let m = parse("m.vrm", &f.bytes()).unwrap();
    let v = m.vrm.unwrap();
    assert_eq!(v.version, Version::V1);
    assert_eq!(v.primitives.len(), 2);
    let p = &v.primitives[0];
    assert_eq!(p.source_vertices, [1, 2, 3]);
    assert_eq!(p.morph_weights, [0.75]);
    assert_eq!(p.morph_targets[0].name, "Smile");
    assert_eq!(
        p.morph_targets[0].positions,
        [DVec3::ZERO, DVec3::new(0., 0., 8.), DVec3::ZERO]
    );
    assert_eq!(v.primitives[1].morph_weights, [0.1]);
    assert_eq!(v.primitives[1].vertex_offset, 3);
    assert_eq!(m.parts[0].triangles, [[2, 0, 1]]);
    assert_eq!(
        v.world_transforms[2].w_axis.truncate(),
        DVec3::new(2., 0., 0.)
    );
}

#[test]
fn vrm1_expressions_preserve_presets_custom_names_overrides_and_all_bind_types() {
    let mut f = Fixture::new(true);
    f.morph();
    f.doc["materials"] = json!([{"name":"face"}]);
    f.doc["extensions"]["VRMC_vrm"]["expressions"] = json!({
        "preset":{"happy":{"isBinary":true,"overrideBlink":"block","overrideLookAt":"blend",
            "morphTargetBinds":[{"node":2,"index":0,"weight":0.6}],
            "materialColorBinds":[{"material":0,"type":"color","targetValue":[1,0,0,0.5]}],
            "textureTransformBinds":[{"material":0,"offset":[0.2,0.3]}]}},
        "custom":{"happy":{"overrideMouth":"blend"}}
    });
    let m = parse("m.vrm", &f.bytes()).unwrap();
    let v = m.vrm.unwrap();
    assert_eq!(v.expressions.len(), 2);
    let e = &v.expressions[0];
    assert_eq!(e.preset.as_deref(), Some("happy"));
    assert!(e.is_binary);
    assert_eq!(e.override_blink, Override::Block);
    assert_eq!(e.override_look_at, Override::Blend);
    assert_eq!(e.morph_target_binds[0].node, 2);
    assert_eq!(e.morph_target_binds[0].weight, 0.6);
    assert_eq!(e.material_color_binds[0].target, [1., 0., 0., 0.5]);
    assert_eq!(e.texture_transform_binds[0].scale, DVec2::ONE);
    assert_eq!(v.expressions[1].preset, None);
    assert_eq!(v.expressions[1].override_mouth, Override::Blend);
}

#[test]
fn legacy_expressions_expand_mesh_instances_and_preserve_arbitrary_material_properties() {
    let mut f = Fixture::new(false);
    f.morph();
    f.doc["nodes"]
        .as_array_mut()
        .unwrap()
        .push(json!({"mesh":0}));
    f.doc["materials"] = json!([{"name":"face"},{"name":"face"}]);
    f.doc["extensions"]["VRM"]["blendShapeMaster"] = json!({"blendShapeGroups":[{
        "name":"grin","presetName":"joy","isBinary":true,
        "binds":[{"mesh":0,"index":0,"weight":65}],
        "materialValues":[{"materialName":"face","propertyName":"_MainTex_ST","targetValue":[2,3,4,5]}]
    }]});
    let m = parse("m.vrm", &f.bytes()).unwrap();
    let v = m.vrm.unwrap();
    let e = &v.expressions[0];
    assert_eq!(e.name, "grin");
    assert_eq!(e.preset.as_deref(), Some("happy"));
    assert_eq!(e.morph_target_binds.len(), 2);
    assert_eq!(e.morph_target_binds[0].weight, 0.65);
    assert_eq!(e.morph_target_binds[1].node, 4);
    assert_eq!(e.legacy_material_binds[0].materials, [0, 1]);
    assert_eq!(e.legacy_material_binds[0].target, [2., 3., 4., 5.]);
}

#[test]
fn materials_keep_mtoon_defaults_all_images_sampler_and_transformed_uv_channels() {
    let mut f = Fixture::new(true);
    f.texture();
    f.doc["extensions"]["VRMC_vrm"]["meta"]["thumbnailImage"] = json!(0);
    f.doc["materials"] = json!([{"name":"Toon","alphaMode":"MASK","alphaCutoff":0.3,"doubleSided":true,
        "pbrMetallicRoughness":{"baseColorFactor":[0.2,0.4,0.6,0.8],"baseColorTexture":{"index":0,
            "extensions":{"KHR_texture_transform":{"texCoord":1,"scale":[2,3],"offset":[0.25,0.5]}}}},
        "normalTexture":{"index":0,"texCoord":1,"scale":0.2},
        "emissiveFactor":[1,2,3],"emissiveTexture":{"index":0,"texCoord":1},
        "extensions":{"KHR_materials_unlit":{},"KHR_materials_emissive_strength":{"emissiveStrength":4},
            "VRMC_materials_mtoon":{"specVersion":"1.0","transparentWithZWrite":true,
                "outlineWidthMode":"worldCoordinates","outlineWidthFactor":0.01,
                "uvAnimationScrollXSpeedFactor":0.1,"uvAnimationRotationSpeedFactor":0.5,
                "shadeMultiplyTexture":{"index":0,"texCoord":1},"shadingShiftTexture":{"index":0,"texCoord":1,"scale":0.7}}}}]);
    f.doc["meshes"][0]["primitives"][0]["material"] = json!(0);
    let m = parse("m.vrm", &f.bytes()).unwrap();
    let v = m.vrm.as_ref().unwrap();
    assert_eq!(v.thumbnail, Some(0));
    assert_eq!(&*v.images[0], b"encoded-image");
    assert_eq!(v.textures[0].wrap_s, 33071);
    assert_eq!(v.textures[0].wrap_t, 10497);
    assert_eq!(v.textures[0].min_filter, Some(9987));
    assert_eq!(v.materials[0].alpha_mode, "MASK");
    assert_eq!(v.materials[0].normal_scale, 0.2);
    assert_eq!(v.materials[0].emissive_strength, 4.);
    let t = v.materials[0].mtoon.as_ref().unwrap();
    assert!(t.transparent_with_z_write);
    assert_eq!(t.shading_toony, 0.9);
    assert_eq!(t.matcap, [1.; 3]);
    assert_eq!(t.shading_shift_texture_scale, 0.7);
    assert_eq!(t.uv_animation_rotation, 0.5);
    assert_eq!(m.parts[0].rgba, [0.2, 0.4, 0.6, 0.8]);
    assert_eq!(m.vertices[1].uv, DVec2::new(2.25, 0.5));
    assert_eq!(v.primitives[0].tex_coords[&1][1], DVec2::X);
    assert!(matches!(&m.parts[0].texture, Texture::Embedded(b) if &**b == b"encoded-image"));
}

#[test]
fn legacy_materials_override_gltf_fallback_and_keep_all_shader_parameters() {
    let mut f = Fixture::new(false);
    f.texture();
    f.doc["meshes"][0]["primitives"][0]["attributes"]["TEXCOORD_0"] =
        f.doc["meshes"][0]["primitives"][0]["attributes"]["TEXCOORD_1"].clone();
    f.doc["materials"] = json!([{"name":"face"}]);
    f.doc["extensions"]["VRM"]["meta"] = json!({"texture":0});
    f.doc["extensions"]["VRM"]["materialProperties"] = json!([{"name":"face","shader":"VRM/MToon",
        "floatProperties":{"_CullMode":0,"_BlendMode":1,"_Cutoff":0.3,"_OutlineWidth":0.1},
        "vectorProperties":{"_Color":[0.1,0.2,0.3,0.4],"_MainTex":[0.25,0.5,2,3]},
        "textureProperties":{"_MainTex":0},"keywordMap":{"MTOON_OUTLINE_WIDTH_WORLD":true}}]);
    f.doc["meshes"][0]["primitives"][0]["material"] = json!(0);
    let m = parse("m.vrm", &f.bytes()).unwrap();
    assert!(m.parts[0].double);
    assert_eq!(m.parts[0].rgba, [0.1, 0.2, 0.3, 0.4]);
    assert_eq!(m.vertices[1].uv, DVec2::new(2.25, 0.5));
    let v = m.vrm.unwrap();
    assert_eq!(v.thumbnail, Some(0));
    assert_eq!(v.materials[0].alpha_mode, "MASK");
    assert_eq!(
        v.materials[0].legacy.as_ref().unwrap()["floatProperties"]["_OutlineWidth"],
        0.1
    );
}

#[test]
fn look_at_reads_zero_input_ranges_and_legacy_curve_keys_without_losing_axes() {
    let mut f = Fixture::new(true);
    f.doc["extensions"]["VRMC_vrm"]["lookAt"] = json!({"type":"expression","offsetFromHeadBone":[0,0.06,0.1],
        "rangeMapHorizontalInner":{"inputMaxValue":0,"outputScale":0.7}});
    let v = parse("m.vrm", &f.bytes()).unwrap().vrm.unwrap();
    let l = v.look_at.unwrap();
    assert_eq!(l.kind, LookAtType::Expression);
    assert_eq!(l.horizontal_inner.input_max_value, 0.);
    assert_eq!(l.horizontal_inner.output_scale, 0.7);
    assert_eq!(v.first_person.offset, DVec3::new(0., 0.06, 0.1));
    let mut f = Fixture::new(false);
    f.doc["extensions"]["VRM"]["firstPerson"] = json!({"firstPersonBone":-1,
        "firstPersonBoneOffset":{"x":0,"y":0.06,"z":0.1},"lookAtTypeName":"Bone",
        "lookAtVerticalUp":{"xRange":45,"yRange":20,"curve":[0,0,1,1,1,1,1,1]}});
    let v = parse("m.vrm", &f.bytes()).unwrap().vrm.unwrap();
    assert_eq!(v.first_person.bone, Some(1));
    assert_eq!(v.first_person.offset.z, -0.1);
    assert_eq!(
        v.look_at.unwrap().vertical_up.curve,
        [[0., 0., 1., 1.], [1.; 4]]
    );
}

#[test]
fn node_constraints_read_all_types_and_default_weights() {
    let mut f = Fixture::new(true);
    for (node, kind) in [
        (1, json!({"roll":{"source":0,"rollAxis":"Y","weight":0.3}})),
        (2, json!({"aim":{"source":1,"aimAxis":"NegativeZ"}})),
        (3, json!({"rotation":{"source":2}})),
    ] {
        f.doc["nodes"][node]["extensions"]["VRMC_node_constraint"] =
            json!({"specVersion":"1.0","constraint":kind});
    }
    let v = parse("m.vrm", &f.bytes()).unwrap().vrm.unwrap();
    assert_eq!(v.node_constraints[0].kind, ConstraintKind::Roll("Y".into()));
    assert_eq!(v.node_constraints[0].weight, 0.3);
    assert_eq!(
        v.node_constraints[1].kind,
        ConstraintKind::Aim("NegativeZ".into())
    );
    assert_eq!(v.node_constraints[2].kind, ConstraintKind::Rotation);
    assert_eq!(v.node_constraints[2].weight, 1.);
}

#[test]
fn first_person_auto_excludes_rigid_head_descendants_and_skinned_head_weights() {
    let mut f = Fixture::new(true);
    f.doc["nodes"][0]["children"] = json!([1]);
    f.doc["nodes"][1]["children"] = json!([2, 3]);
    let m = parse("m.vrm", &f.bytes()).unwrap();
    assert!(
        m.vrm.unwrap().primitives[0]
            .first_person_triangles
            .is_empty()
    );
    let mut f = Fixture::new(true);
    f.doc["skins"] = json!([{"joints":[0,1]}]);
    f.doc["nodes"][2]["skin"] = json!(0);
    let joints = f.access(
        "VEC4",
        5121,
        4,
        &[0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0],
    );
    let weights = f.floats(
        "VEC4",
        &[
            1., 0., 0., 0., 1., 0., 0., 0., 1., 0., 0., 0., 1., 0., 0., 0.,
        ],
    );
    f.doc["meshes"][0]["primitives"][0]["attributes"]["JOINTS_0"] = json!(joints);
    f.doc["meshes"][0]["primitives"][0]["attributes"]["WEIGHTS_0"] = json!(weights);
    f.morph();
    let m = parse("m.vrm", &f.bytes()).unwrap();
    let v = m.vrm.unwrap();
    assert!(v.primitives[0].first_person_triangles.is_empty());
    assert_eq!(m.vertices[1].pos, DVec3::new(1., 1., 0.));
    assert_eq!(
        v.primitives[0].morph_targets[0].positions[1],
        DVec3::new(0., 0., 2.)
    );
    f.doc["extensions"]["VRMC_vrm"]["firstPerson"] =
        json!({"meshAnnotations":[{"node":2,"type":"both"}]});
    let m = parse("m.vrm", &f.bytes()).unwrap();
    assert_eq!(
        m.vrm.unwrap().primitives[0].first_person_triangles,
        m.parts[0].triangles
    );
}

#[test]
fn missing_normals_and_normalized_rgb_colors_are_supported() {
    let mut f = Fixture::new(true);
    f.doc["meshes"][0]["primitives"][0]["attributes"]
        .as_object_mut()
        .unwrap()
        .remove("NORMAL");
    let color = f.access("VEC3", 5121, 4, &[0, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0, 255]);
    f.doc["accessors"][color]["normalized"] = json!(true);
    f.doc["meshes"][0]["primitives"][0]["attributes"]["COLOR_0"] = json!(color);
    let m = parse("m.vrm", &f.bytes()).unwrap();
    assert!(m.vertices.iter().all(|v| v.normal == DVec3::Z));
    assert_eq!(
        m.vrm.unwrap().primitives[0].colors,
        [[0., 0., 1., 1.], [1., 0., 0., 1.], [0., 1., 0., 1.]]
    );
}

#[test]
fn spring_extensions_decode_inside_colliders_planes_and_joint_limits() {
    let mut f = Fixture::new(true);
    f.doc["extensions"]["VRMC_springBone"] = json!({"specVersion":"1.0",
        "colliders":[
            {"node":0,"shape":{"sphere":{}},"extensions":{"VRMC_springBone_extended_collider":{
                "specVersion":"1.0","shape":{"capsule":{"offset":[0,1,0],"radius":2,"inside":true}}}}},
            {"node":0,"shape":{"sphere":{}},"extensions":{"VRMC_springBone_extended_collider":{
                "specVersion":"1.0","shape":{"plane":{"offset":[0,2,0],"normal":[0,1,0]}}}}}],
        "colliderGroups":[{"colliders":[0,1]}],
        "springs":[{"joints":[{"node":1,"stiffness":150,"hitRadius":3,"gravityPower":200,
            "extensions":{"VRMC_springBone_limit":{"specVersion":"1.0","limit":{"spherical":{"pitch":4,"yaw":4}}}}},
            {"node":3,"extensions":{"VRMC_springBone_limit":{"limit":{"unknown":{}}}}}],"colliderGroups":[0]}]});
    let m = parse("m.vrm", &f.bytes()).unwrap();
    assert!(m.info["physics_warning"].is_null(), "{}", m.info);
    let s = &m.springs[0];
    assert_eq!(s.stiffness, 150.);
    assert_eq!(s.radius, 3.);
    assert_eq!(s.gravity, DVec3::new(0., -200., 0.));
    assert_eq!(s.colliders[0].kind, ColliderKind::Capsule { inside: true });
    assert_eq!(s.colliders[0].end, DVec3::ZERO);
    assert_eq!(
        s.colliders[1].kind,
        ColliderKind::Plane { normal: DVec3::Y }
    );
    assert_eq!(
        s.limit,
        Some(SpringLimit::Spherical {
            pitch: std::f64::consts::PI,
            yaw: std::f64::consts::FRAC_PI_2,
            rotation: DQuat::IDENTITY
        })
    );
}

#[test]
fn invalid_references_and_sparse_layouts_return_errors() {
    let mut base = Fixture::new(true);
    let morph = base.morph();
    for (label, path, value) in [
        ("material", "/meshes/0/primitives/0/material", json!(99)),
        ("attribute count", "/accessors/1/count", json!(3)),
        ("sparse count", "/accessors/3/sparse/count", json!(5)),
        (
            "sparse kind",
            "/accessors/3/sparse/indices/componentType",
            json!(5122),
        ),
        (
            "sparse values",
            "/accessors/3/sparse/values/byteOffset",
            json!(99999),
        ),
        (
            "sparse index offset",
            "/accessors/3/sparse/indices/byteOffset",
            json!(99999),
        ),
        ("morph weights", "/nodes/2/weights", json!([1, 2])),
        ("version", "/extensions/VRMC_vrm/specVersion", json!("2.0")),
    ] {
        assert_eq!(morph, 3);
        let mut f = Fixture {
            doc: base.doc.clone(),
            data: base.data.clone(),
        };
        // Some properties are intentionally missing in the base fixture.
        match path {
            "/meshes/0/primitives/0/material" => {
                f.doc["meshes"][0]["primitives"][0]["material"] = value
            }
            "/nodes/2/weights" => f.doc["nodes"][2]["weights"] = value,
            _ => *f.doc.pointer_mut(path).unwrap() = value,
        }
        assert!(parse("m.vrm", &f.bytes()).is_err(), "{label}");
    }
    let sparse = &base.doc["accessors"][morph]["sparse"];
    let view = sparse["indices"]["bufferView"].as_u64().unwrap() as usize;
    let offset = base.doc["bufferViews"][view]["byteOffset"]
        .as_u64()
        .unwrap() as usize;
    base.data[offset] = 4;
    assert!(parse("m.vrm", &base.bytes()).is_err());
}

#[test]
fn expression_and_constraint_errors_are_not_silently_dropped() {
    for bad in [
        json!({"morphTargetBinds":[{"node":2,"index":99,"weight":1}]}),
        json!({"materialColorBinds":[{"material":99,"type":"color","targetValue":[1,1,1,1]}]}),
        json!({"overrideBlink":"invalid"}),
    ] {
        let mut f = Fixture::new(true);
        f.doc["extensions"]["VRMC_vrm"]["expressions"] = json!({"custom":{"bad":bad}});
        assert!(parse("m.vrm", &f.bytes()).is_err());
    }
    for (a, b) in [(1, 1), (1, 99), (1, 2)] {
        let mut f = Fixture::new(true);
        f.doc["nodes"][a]["extensions"]["VRMC_node_constraint"] =
            json!({"constraint":{"rotation":{"source":b}}});
        if b == 2 {
            f.doc["nodes"][b]["extensions"]["VRMC_node_constraint"] =
                json!({"constraint":{"rotation":{"source":a}}});
        }
        assert!(parse("m.vrm", &f.bytes()).is_err());
    }
}

#[test]
fn malformed_optional_physics_reports_warning_and_retains_source() {
    let mut f = Fixture::new(true);
    for joints in [
        json!([{"node":1},{"node":2}]),
        json!([{"node":1},{"node":99}]),
        json!([{"node":1,"stiffness":-1},{"node":3}]),
    ] {
        f.doc["extensions"]["VRMC_springBone"] = json!({"springs":[{"joints":joints}]});
        let m = parse("m.vrm", &f.bytes()).unwrap();
        assert!(m.springs.is_empty());
        assert!(m.info["physics_warning"].is_string());
        assert!(m.vrm.unwrap().document["extensions"]["VRMC_springBone"].is_object());
    }
}

#[test]
fn unknown_glb_chunks_are_skipped_and_every_truncated_prefix_is_rejected() {
    let f = Fixture::new(true);
    let mut b = f.bytes();
    b.extend(4_u32.to_le_bytes());
    b.extend(b"TEST");
    b.extend([0; 4]);
    let n = b.len() as u32;
    b[8..12].copy_from_slice(&n.to_le_bytes());
    assert!(parse("m.vrm", &b).is_ok());
    for n in 0..b.len() {
        assert!(parse("m.vrm", &b[..n]).is_err(), "prefix {n}");
    }
}

#[test]
fn sparse_overlays_interleaved_base_data_with_every_unsigned_index_width() {
    for (kind, indices) in [
        (5121, vec![2]),
        (5123, vec![2, 0]),
        (5125, vec![2, 0, 0, 0]),
    ] {
        let mut f = Fixture::new(true);
        let values = [
            9_f32, 9., 9., -1., 0., 0., 0., -1., 1., 0., 0., -1., 0., 1., 0., -1.,
        ]
        .into_iter()
        .flat_map(f32::to_le_bytes)
        .collect::<Vec<_>>();
        let base = f.view(&values);
        f.doc["bufferViews"][base]["byteStride"] = json!(16);
        let ix = f.view(&indices);
        let values = f.view(
            &[3_f32, 0., 0.]
                .into_iter()
                .flat_map(f32::to_le_bytes)
                .collect::<Vec<_>>(),
        );
        let pos = f.accessor(json!({"bufferView":base,"componentType":5126,"type":"VEC3","count":4,
            "sparse":{"count":1,"indices":{"bufferView":ix,"componentType":kind},"values":{"bufferView":values}}}));
        f.doc["meshes"][0]["primitives"][0]["attributes"]["POSITION"] = json!(pos);
        let m = parse("m.vrm", &f.bytes()).unwrap();
        assert_eq!(m.vertices[0].pos, DVec3::new(2., 0., 0.));
        assert_eq!(m.vertices[1].pos, DVec3::new(5., 0., 0.));
        assert_eq!(m.vertices[2].pos, DVec3::new(2., 1., 0.));
        let offset = f.doc["bufferViews"][ix]["byteOffset"].as_u64().unwrap() as usize;
        f.data[offset] = 1;
        f.doc["accessors"][pos]["sparse"]["count"] = json!(2);
        // A replacement count exceeding the index/value views must fail.
        assert!(parse("m.vrm", &f.bytes()).is_err());
    }
}

#[test]
fn missing_normals_split_shared_vertices_for_flat_shading() {
    let mut f = Fixture::new(true);
    let positions = f.floats("VEC3", &[0., 0., 0., 1., 0., 0., 0., 1., 0., 0., 0., 1.]);
    let indices = f.access("SCALAR", 5121, 6, &[0, 1, 2, 0, 3, 1]);
    f.doc["meshes"][0]["primitives"][0] =
        json!({"attributes":{"POSITION":positions},"indices":indices});
    let m = parse("m.vrm", &f.bytes()).unwrap();
    assert_eq!(m.vertices.len(), 6);
    assert!(m.vertices[..3].iter().all(|v| v.normal == DVec3::Z));
    assert!(m.vertices[3..].iter().all(|v| v.normal == DVec3::Y));
    assert_eq!(
        m.vrm.unwrap().primitives[0].source_vertices,
        [0, 1, 2, 0, 3, 1]
    );
}

#[test]
fn morph_normals_preserve_unnormalized_bind_values() {
    let mut f = Fixture::new(true);
    let target = f.morph();
    f.doc["meshes"][0]["primitives"][0]["targets"][0]["NORMAL"] = json!(target);
    f.doc["nodes"][2]["scale"] = json!([2, 3, 4]);
    let m = parse("m.vrm", &f.bytes()).unwrap();
    let v = m.vrm.unwrap();
    assert_eq!(v.primitives[0].base_normals[1], DVec3::new(0., 0., 0.25));
    assert_eq!(
        v.primitives[0].morph_targets[0].normals[1],
        DVec3::new(0., 0., 0.5)
    );
    assert_eq!(m.vertices[1].normal, DVec3::Z);
}

#[test]
fn archived_emission_multiplier_and_required_extension_fallbacks() {
    let mut f = Fixture::new(true);
    f.doc["materials"] = json!([{"emissiveFactor":[0.5,0.5,0.5],"extensions":{
        "VRMC_materials_hdr_emissiveMultiplier":{"emissiveMultiplier":3}}}]);
    let m = parse("m.vrm", &f.bytes()).unwrap();
    assert_eq!(m.vrm.unwrap().materials[0].emissive_strength, 3.);
    f.doc["materials"][0]["extensions"]["KHR_materials_emissive_strength"] =
        json!({"emissiveStrength":5});
    let m = parse("m.vrm", &f.bytes()).unwrap();
    assert_eq!(m.vrm.unwrap().materials[0].emissive_strength, 5.);
    f.doc["extensions"]["CUSTOM_extension"] = json!({"value":42});
    let m = parse("m.vrm", &f.bytes()).unwrap();
    assert_eq!(
        m.vrm.unwrap().document["extensions"]["CUSTOM_extension"]["value"],
        42
    );
    f.doc["extensionsRequired"] = json!(["CUSTOM_extension"]);
    assert!(parse("m.vrm", &f.bytes()).is_err());
}

/// Optional compatibility check against an explicitly configured sample checkout.
/// Run this ignored test through the IDE when the sample repository is present.
#[test]
#[ignore = "requires vrm-specification sample checkout"]
fn specification_samples() {
    let root = std::path::PathBuf::from(
        std::env::var_os("VRM_SPECIFICATION_DIR")
            .expect("Set VRM_SPECIFICATION_DIR to run the optional sample check"),
    );
    let mut stack = vec![root.join("samples")];
    let mut count = 0;
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                stack.push(path);
            } else if path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("vrm"))
            {
                let m = fdotexcl_models::load(&path)
                    .unwrap_or_else(|e| panic!("{}: {e:#}", path.display()));
                assert!(
                    m.info["physics_warning"].is_null(),
                    "{}: {}",
                    path.display(),
                    m.info
                );
                assert_eq!(m.parts.len(), m.vrm.as_ref().unwrap().primitives.len());
                count += 1;
            }
        }
    }
    assert!(count > 0);
    println!("Parsed {count} specification samples");
}
