// Copyright 2026 Zyklone
// SPDX-License-Identifier: Apache-2.0

use anyhow::Result;
use fdotexcl_models::{NONE, Texture, parse};
use serde_json::{Value, json};

fn triangle(extensions: Value) -> Vec<u8> {
    let data = [
        0_f32, 0., 0., 1., 0., 0., 0., 1., 0., // positions
        0., 0., 1., 0., 0., 1., 0., 0., 1., // normals
    ]
    .into_iter()
    .flat_map(f32::to_le_bytes)
    .collect::<Vec<_>>();
    let doc = json!({
        "asset": {"version": "2.0"},
        "extensions": extensions,
        "nodes": [
            {"name": "hips", "translation": [1, 0, 0], "children": [1]},
            {"name": "hair", "translation": [0, 2, 0], "mesh": 0, "children": [2]},
            {"translation": [0, -1, 0]}
        ],
        "buffers": [{"byteLength": data.len()}],
        "bufferViews": [{"buffer": 0, "byteLength": data.len()}],
        "accessors": [
            {"bufferView":0, "type":"VEC3", "componentType":5126, "count":3},
            {"bufferView":0, "type":"VEC3", "componentType":5126, "count":3, "byteOffset":36}
        ],
        "meshes": [{"primitives":[{"attributes":{"POSITION":0, "NORMAL":1}}]}]
    });
    let mut json = serde_json::to_vec(&doc).unwrap();
    json.resize(json.len().next_multiple_of(4), b' ');
    let mut glb = b"glTF".to_vec();
    glb.extend(2_u32.to_le_bytes());
    glb.extend(((28 + json.len() + data.len()) as u32).to_le_bytes());
    for (tag, payload) in [(b"JSON", json), (b"BIN\0", data)] {
        glb.extend((payload.len() as u32).to_le_bytes());
        glb.extend(tag);
        glb.extend(payload);
    }
    glb
}

#[test]
fn vrm1_applies_node_transforms_and_decodes_spring_segments() -> Result<()> {
    let bytes = triangle(json!({
        "VRMC_vrm": {
            "humanoid": {"humanBones": {"hips": {"node":0}}},
            "firstPerson": {"meshAnnotations":[{"node":1, "type":"thirdPersonOnly"}]}
        },
        "VRMC_springBone": {
            "springs": [{"joints":[{"node":1, "stiffness":1.5}, {"node":2}],
                         "colliderGroups":[0], "center":0}],
            "colliderGroups": [{"colliders":[0, 0]}],
            "colliders": [{"node":0, "shape":{"capsule":{"tail":[0,1,0], "radius":0.1}}}]
        }
    }));
    let model = parse("example.VrM", &bytes)?;
    assert_eq!(model.info["title"], "example");
    assert_eq!(model.humanoid["hips"], 0);
    assert_eq!(model.parents, [NONE, 0, 1]);
    assert_eq!(model.vertices[1].pos.to_array(), [2., 2., 0.]);
    assert_eq!(model.parts[0].visibility, "thirdpersononly");
    assert_eq!(model.parts[0].texture, Texture::White);
    assert_eq!(model.springs.len(), 1);
    let spring = &model.springs[0];
    assert_eq!(spring.tip, model.pivots[2]);
    assert_eq!(spring.center, Some(0));
    assert_eq!(spring.colliders.len(), 1);
    assert_eq!(spring.colliders[0].end.to_array(), [1., 1., 0.]);
    assert!(parse("example.vrm", &bytes[..bytes.len() - 1]).is_err());
    Ok(())
}

#[test]
fn vrm0_maps_legacy_bones_and_infers_terminal_tips() -> Result<()> {
    let bytes = triangle(json!({"VRM":{
        "humanoid": {"humanBones":[{"bone":"hips", "node":0}, {"bone":"leftThumbProximal", "node":1}]},
        "secondaryAnimation": {"boneGroups":[{"bones":[1], "center":-1, "stiffiness":1.5}]}
    }}));
    let model = parse("legacy.vrm", &bytes)?;
    assert_eq!(model.humanoid["leftThumbMetacarpal"], 1);
    assert_eq!(model.springs.len(), 2);
    assert_eq!(model.springs[0].stiffness, 1.5);
    assert_eq!(model.springs[1].center, None);
    assert!((model.springs[1].tip.y - 0.93).abs() < 1e-9);
    Ok(())
}
