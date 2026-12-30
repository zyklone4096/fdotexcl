// Copyright 2026 Zyklone
// SPDX-License-Identifier: Apache-2.0

use anyhow::Result;
use fdotexcl_models::{NONE, Texture, load, parse};
use std::{fs, io::Write};

fn text(bytes: &mut Vec<u8>, s: &str) {
    bytes.extend((s.len() as u32).to_le_bytes());
    bytes.extend(s.as_bytes());
}

fn triangle(texture: &str) -> Vec<u8> {
    let mut bytes = b"PMX ".to_vec();
    bytes.extend(2_f32.to_le_bytes());
    bytes.extend([8, 1, 0, 1, 1, 1, 1, 1, 1]); // UTF-8, one-byte indices
    for s in ["示例", "", "作者", ""] {
        text(&mut bytes, s);
    }
    bytes.extend(3_u32.to_le_bytes());
    for [x, y] in [[0_f32, 0.], [1., 0.], [0., 1.]] {
        for v in [x, y, 0., 0., 0., 1., x, y] {
            bytes.extend(v.to_le_bytes());
        }
        bytes.extend([0, 0]); // BDEF1, bone 0
        bytes.extend(1_f32.to_le_bytes());
    }
    bytes.extend(3_u32.to_le_bytes());
    bytes.extend([0, 1, 2]);
    bytes.extend(1_u32.to_le_bytes());
    text(&mut bytes, texture);
    bytes.extend(1_u32.to_le_bytes());
    text(&mut bytes, "base");
    text(&mut bytes, "");
    for _ in 0..4 {
        bytes.extend(1_f32.to_le_bytes());
    }
    bytes.extend([0; 28 + 1 + 20]); // lighting, flags, edges
    bytes.extend([0, 255, 0, 1, 0]); // texture 0, no sphere map, shared toon
    text(&mut bytes, "材质说明");
    bytes.extend(3_u32.to_le_bytes());
    bytes.extend(1_u32.to_le_bytes());
    text(&mut bytes, "root");
    text(&mut bytes, "");
    bytes.extend([0; 12]);
    bytes.push(255); // no parent
    bytes.extend([0; 4 + 2 + 12]); // layer, flags, tail offset
    bytes.extend([0; 8]); // morphs, display frames
    bytes.extend(1_u32.to_le_bytes());
    bytes.extend([0; 8]); // body names
    bytes.extend([0, 1, 0, 0, 2]); // bone, group, mask, capsule
    bytes.extend([0; 14 * 4]); // shape, transform, physical properties
    bytes.push(1); // dynamic body
    bytes.extend(0_u32.to_le_bytes()); // joints
    bytes
}

#[test]
fn load_resolves_textures_and_preserves_skinning_and_physics() -> Result<()> {
    let path = std::env::temp_dir().join(format!("fdotexcl-{}.PMX", std::process::id()));
    fs::File::create_new(&path)?.write_all(&triangle(r"tex\body.png"))?;
    let result = load(&path);
    fs::remove_file(&path)?;
    let model = result?;
    assert_eq!(model.info["title"], "示例");
    assert!(model.notice.contains("作者") && model.notice.contains("材质说明"));
    assert_eq!(model.parts[0].triangles, [[0, 1, 2]]);
    assert_eq!(
        model.parts[0].texture,
        Texture::File(path.with_file_name("tex/body.png"))
    );
    assert_eq!(model.parents, [NONE]);
    assert_eq!(model.vertices[1].joints, [0, NONE, NONE, NONE]);
    assert_eq!(model.vertices[1].weights, [1., 0., 0., 0.]);
    assert_eq!(model.bodies[0].shape, 2);
    assert_eq!(model.bodies[0].mode, 1);
    assert!(model.info.get("physics_warning").is_none());
    Ok(())
}

#[test]
fn only_optional_physics_can_be_truncated() -> Result<()> {
    let mut bytes = triangle("body.png");
    bytes.pop();
    let model = parse("example.pmx", &bytes)?;
    assert!(model.info["physics_warning"].is_string());
    assert!(model.bodies.is_empty());
    assert_eq!(model.vertices.len(), 3);
    assert!(parse("example.pmx", &bytes[..50]).is_err());
    assert!(parse("example.pmx", &triangle(r"..\outside.png")).is_err());
    Ok(())
}
