// Copyright 2026 Zyklone
// SPDX-License-Identifier: Apache-2.0

use super::{array, glb::Glb, index, material::number, types::*, vec};
use crate::Model;
use anyhow::{Context, Result, bail, ensure};
use glam::{DMat4, DVec3};
use serde_json::Value;
use std::sync::Arc;

fn node_id(v: &Value, doc: &Value) -> Result<usize> {
    let i = index(v)?;
    ensure!(i < array(&doc["nodes"]).len(), "VRM 节点索引越界");
    Ok(i)
}

fn material_id(v: &Value, doc: &Value) -> Result<usize> {
    let i = index(v)?;
    ensure!(i < array(&doc["materials"]).len(), "VRM 材质索引越界");
    Ok(i)
}

fn override_value(v: &Value) -> Result<Override> {
    Ok(match v.as_str().unwrap_or("none") {
        "none" => Override::None,
        "block" => Override::Block,
        "blend" => Override::Blend,
        _ => bail!("无效的 VRM 表情覆盖模式"),
    })
}

fn morph_bind(out: &mut Expression, doc: &Value, node: usize, b: &Value, scale: f64) -> Result<()> {
    let target = index(&b["index"])?;
    let mesh = index(&doc["nodes"][node]["mesh"])?;
    let primitives = doc["meshes"][mesh]["primitives"]
        .as_array()
        .context("表情绑定缺少网格")?;
    ensure!(
        !primitives.is_empty()
            && primitives
                .iter()
                .all(|p| target < array(&p["targets"]).len()),
        "VRM 表情 Morph Target 越界"
    );
    out.morph_target_binds.push(MorphTargetBind {
        node,
        index: target,
        weight: number(&b["weight"], 0.)? * scale,
    });
    Ok(())
}

fn expression(
    name: &str,
    preset: Option<String>,
    v: &Value,
    doc: &Value,
    v1: bool,
) -> Result<Expression> {
    let mut e = Expression {
        name: name.into(),
        preset,
        is_binary: v["isBinary"] == true,
        override_blink: override_value(&v["overrideBlink"])?,
        override_look_at: override_value(&v["overrideLookAt"])?,
        override_mouth: override_value(&v["overrideMouth"])?,
        morph_target_binds: Vec::new(),
        material_color_binds: Vec::new(),
        texture_transform_binds: Vec::new(),
        legacy_material_binds: Vec::new(),
    };
    if v1 {
        for b in array(&v["morphTargetBinds"]) {
            morph_bind(&mut e, doc, node_id(&b["node"], doc)?, b, 1.)?;
        }
        for b in array(&v["materialColorBinds"]) {
            let kind = b["type"].as_str().context("缺少表情材质绑定类型")?;
            ensure!(
                matches!(
                    kind,
                    "color"
                        | "emissionColor"
                        | "shadeColor"
                        | "matcapColor"
                        | "rimColor"
                        | "outlineColor"
                ),
                "无效的表情材质绑定类型"
            );
            ensure!(!b["targetValue"].is_null(), "缺少表情材质目标值");
            e.material_color_binds.push(MaterialColorBind {
                material: material_id(&b["material"], doc)?,
                kind: kind.into(),
                target: vec(&b["targetValue"], [0.; 4])?,
            });
        }
        for b in array(&v["textureTransformBinds"]) {
            e.texture_transform_binds.push(TextureTransformBind {
                material: material_id(&b["material"], doc)?,
                scale: vec(&b["scale"], [1.; 2])?.into(),
                offset: vec(&b["offset"], [0.; 2])?.into(),
            });
        }
    } else {
        for b in array(&v["binds"]) {
            let mesh = index(&b["mesh"])?;
            ensure!(mesh < array(&doc["meshes"]).len(), "VRM 0 表情网格越界");
            for (i, node) in array(&doc["nodes"]).iter().enumerate() {
                if node["mesh"].as_u64() == Some(mesh as u64) {
                    morph_bind(&mut e, doc, i, b, 0.01)?;
                }
            }
        }
        for b in array(&v["materialValues"]) {
            let name = b["materialName"]
                .as_str()
                .context("缺少 VRM 0 表情材质名称")?;
            let materials = array(&doc["materials"])
                .iter()
                .enumerate()
                .filter_map(|(i, m)| {
                    let legacy = &doc["extensions"]["VRM"]["materialProperties"][i];
                    (m["name"].as_str() == Some(name) || legacy["name"].as_str() == Some(name))
                        .then_some(i)
                })
                .collect();
            let target = b["targetValue"]
                .as_array()
                .context("缺少 VRM 0 表情材质目标值")?
                .iter()
                .map(|x| number(x, 0.))
                .collect::<Result<_>>()?;
            e.legacy_material_binds.push(LegacyMaterialBind {
                material_name: name.into(),
                materials,
                property: b["propertyName"]
                    .as_str()
                    .context("缺少 VRM 0 表情材质属性")?
                    .into(),
                target,
            });
        }
    }
    Ok(e)
}

fn expressions(doc: &Value, ext: &Value, v1: bool) -> Result<Vec<Expression>> {
    let mut out = Vec::new();
    if v1 {
        for group in ["preset", "custom"] {
            if let Some(items) = ext["expressions"][group].as_object() {
                for (name, v) in items {
                    out.push(expression(
                        name,
                        (group == "preset").then(|| name.clone()),
                        v,
                        doc,
                        true,
                    )?);
                }
            }
        }
    } else {
        for v in array(&ext["blendShapeMaster"]["blendShapeGroups"]) {
            let p = v["presetName"]
                .as_str()
                .unwrap_or("unknown")
                .to_ascii_lowercase();
            let preset = match p.as_str() {
                "unknown" => None,
                "a" => Some("aa"),
                "i" => Some("ih"),
                "u" => Some("ou"),
                "e" => Some("ee"),
                "o" => Some("oh"),
                "joy" => Some("happy"),
                "sorrow" => Some("sad"),
                "fun" => Some("relaxed"),
                "lookup" => Some("lookUp"),
                "lookdown" => Some("lookDown"),
                "lookleft" => Some("lookLeft"),
                "lookright" => Some("lookRight"),
                "blink_l" => Some("blinkLeft"),
                "blink_r" => Some("blinkRight"),
                _ => Some(p.as_str()),
            }
            .map(str::to_owned);
            out.push(expression(
                v["name"].as_str().unwrap_or(&p),
                preset,
                v,
                doc,
                false,
            )?);
        }
    }
    Ok(out)
}

fn legacy_offset(v: &Value) -> Result<DVec3> {
    Ok(if v.is_null() {
        DVec3::ZERO
    } else {
        DVec3::new(
            number(&v["x"], 0.)?,
            number(&v["y"], 0.)?,
            -number(&v["z"], 0.)?,
        )
    })
}

fn range(v: &Value, v1: bool) -> Result<RangeMap> {
    let input = number(&v[if v1 { "inputMaxValue" } else { "xRange" }], 90.)?;
    let output = number(&v[if v1 { "outputScale" } else { "yRange" }], 10.)?;
    ensure!(
        input >= 0. && (!v1 || input <= 180.),
        "无效的 VRM 视线角度范围"
    );
    let values = array(&v["curve"])
        .iter()
        .map(|x| number(x, 0.))
        .collect::<Result<Vec<_>>>()?;
    ensure!(values.len() % 4 == 0, "无效的 VRM 0 视线曲线");
    Ok(RangeMap {
        input_max_value: input,
        output_scale: output,
        curve: values.as_chunks::<4>().0.to_vec(),
    })
}

fn constraints(doc: &Value) -> Result<Vec<NodeConstraint>> {
    let nodes = array(&doc["nodes"]);
    let mut result = Vec::new();
    let mut sources = vec![None; nodes.len()];
    for (node, v) in nodes.iter().enumerate() {
        let v = &v["extensions"]["VRMC_node_constraint"];
        if v.is_null() {
            continue;
        }
        super::version(v)?;
        let c = &v["constraint"];
        let kinds: Vec<_> = ["roll", "aim", "rotation"]
            .into_iter()
            .filter(|k| !c[*k].is_null())
            .collect();
        ensure!(kinds.len() == 1, "节点约束必须指定一种类型");
        let key = kinds[0];
        let c = &c[key];
        let source = node_id(&c["source"], doc)?;
        ensure!(node != source, "节点不能约束自身");
        sources[node] = Some(source);
        let weight = number(&c["weight"], 1.)?;
        ensure!((0. ..=1.).contains(&weight), "无效的节点约束权重");
        let kind = match key {
            "roll" => {
                let axis = c["rollAxis"].as_str().context("缺少 rollAxis")?;
                ensure!(matches!(axis, "X" | "Y" | "Z"), "无效的 rollAxis");
                ConstraintKind::Roll(axis.into())
            }
            "aim" => {
                let axis = c["aimAxis"].as_str().context("缺少 aimAxis")?;
                ensure!(
                    matches!(
                        axis,
                        "PositiveX"
                            | "NegativeX"
                            | "PositiveY"
                            | "NegativeY"
                            | "PositiveZ"
                            | "NegativeZ"
                    ),
                    "无效的 aimAxis"
                );
                ConstraintKind::Aim(axis.into())
            }
            _ => ConstraintKind::Rotation,
        };
        result.push(NodeConstraint {
            node,
            source,
            weight,
            kind,
        });
    }
    let mut visited = vec![0; nodes.len()];
    for c in &result {
        let mut i = Some(c.node);
        let mut stack = Vec::new();
        while let Some(j) = i {
            if visited[j] == 2 {
                break;
            }
            ensure!(visited[j] == 0, "VRM 节点约束循环引用");
            visited[j] = 1;
            stack.push(j);
            i = sources[j];
        }
        for j in stack {
            visited[j] = 2;
        }
    }
    Ok(result)
}

pub(super) fn read(g: &Glb<'_>, m: &Model, world: &[DMat4], v1: bool) -> Result<Vrm> {
    let doc = &g.doc;
    let ext = &doc["extensions"][if v1 { "VRMC_vrm" } else { "VRM" }];
    let mut images = Vec::new();
    let mut image_views = std::collections::BTreeMap::<usize, Arc<[u8]>>::new();
    let mut image_bytes = 0;
    for image in array(&doc["images"]) {
        let id = index(&image["bufferView"])?;
        if let std::collections::btree_map::Entry::Vacant(entry) = image_views.entry(id) {
            let bytes = g.view(id)?;
            image_bytes += bytes.len();
            ensure!(image_bytes <= 256 << 20, "VRM 图像数据过多");
            entry.insert(Arc::from(bytes));
        }
        images.push(image_views[&id].clone());
    }
    let mut textures = Vec::new();
    for texture in array(&doc["textures"]) {
        let image = index(&texture["source"])?;
        ensure!(image < images.len(), "VRM 图像索引越界");
        let sampler = if texture["sampler"].is_null() {
            &Value::Null
        } else {
            let i = index(&texture["sampler"])?;
            ensure!(i < array(&doc["samplers"]).len(), "VRM 采样器越界");
            &doc["samplers"][i]
        };
        textures.push(TextureInfo {
            image,
            mag_filter: sampler["magFilter"].as_u64(),
            min_filter: sampler["minFilter"].as_u64(),
            wrap_s: sampler["wrapS"].as_u64().unwrap_or(10497),
            wrap_t: sampler["wrapT"].as_u64().unwrap_or(10497),
        });
    }
    let thumb = &ext["meta"][if v1 { "thumbnailImage" } else { "texture" }];
    let thumbnail = if thumb.is_null() || (!v1 && thumb.as_i64() == Some(-1)) {
        None
    } else {
        let i = index(thumb)?;
        Some(if v1 {
            ensure!(i < images.len(), "VRM 缩略图越界");
            i
        } else {
            textures.get(i).context("VRM 0 缩略图纹理越界")?.image
        })
    };
    let fp = &ext["firstPerson"];
    let bone = if v1 || fp["firstPersonBone"].is_null() || fp["firstPersonBone"] == -1 {
        m.humanoid.get("head").copied()
    } else {
        Some(node_id(&fp["firstPersonBone"], doc)?)
    };
    let offset = if v1 {
        vec(&ext["lookAt"]["offsetFromHeadBone"], [0.; 3])?.into()
    } else {
        legacy_offset(&fp["firstPersonBoneOffset"])?
    };
    let look = if v1 { &ext["lookAt"] } else { fp };
    let kind = look[if v1 { "type" } else { "lookAtTypeName" }].as_str();
    let look_at = if (v1 && !look.is_null()) || kind.is_some() {
        let kind = match kind.unwrap_or(if v1 { "bone" } else { "Bone" }) {
            "bone" | "Bone" => LookAtType::Bone,
            "expression" | "BlendShape" => LookAtType::Expression,
            _ => bail!("无效的 VRM 视线类型"),
        };
        let prefix = if v1 { "rangeMap" } else { "lookAt" };
        Some(LookAt {
            kind,
            offset,
            horizontal_inner: range(&look[format!("{prefix}HorizontalInner")], v1)?,
            horizontal_outer: range(&look[format!("{prefix}HorizontalOuter")], v1)?,
            vertical_down: range(&look[format!("{prefix}VerticalDown")], v1)?,
            vertical_up: range(&look[format!("{prefix}VerticalUp")], v1)?,
        })
    } else {
        None
    };
    Ok(Vrm {
        version: if v1 { Version::V1 } else { Version::V0 },
        document: Value::Null,
        local_transforms: array(&doc["nodes"])
            .iter()
            .map(super::local)
            .collect::<Result<_>>()?,
        world_transforms: world.to_vec(),
        primitives: Vec::new(),
        expressions: expressions(doc, ext, v1)?,
        first_person: FirstPerson { bone, offset },
        look_at,
        materials: super::material::read(doc, textures.len())?,
        images,
        textures,
        thumbnail,
        node_constraints: constraints(doc)?,
    })
}
