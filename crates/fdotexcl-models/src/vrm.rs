// Copyright 2026 Zyklone
// SPDX-License-Identifier: Apache-2.0

//! VRM 0.x/1.0 source records, supplementing the common [`Model`] geometry.
//! See [`Vrm`] for index conventions and the boundary between decoding and
//! runtime evaluation.

use crate::{Model, NONE, Part, Texture, Vertex, spring};
use anyhow::{Context, Result, ensure};
use glam::{DMat3, DMat4, DQuat, DVec2, DVec3};
use serde_json::{Value, json};
use std::{collections::BTreeMap, path::Path};

mod glb;
mod material;
mod metadata;
mod types;
use glb::Glb;
pub use types::*;

fn array(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}

fn version(v: &Value) -> Result<()> {
    ensure!(
        v["specVersion"].is_null() || v["specVersion"] == "1.0",
        "不支持的 VRM 扩展版本"
    );
    Ok(())
}

fn index(v: &Value) -> Result<usize> {
    Ok(v.as_u64().context("缺少 VRM 索引")? as usize)
}
fn vec<const N: usize>(v: &Value, defaults: [f64; N]) -> Result<[f64; N]> {
    if v.is_null() {
        return Ok(defaults);
    }
    ensure!(
        v.as_array().is_some_and(|a| a.len() == N),
        "无效的 VRM 向量长度"
    );
    let mut arr = defaults;
    for (i, x) in arr.iter_mut().enumerate() {
        *x = v[i].as_f64().context("无效的向量")?
    }
    Ok(arr)
}
fn local(v: &Value) -> Result<DMat4> {
    if !v["matrix"].is_null() {
        return Ok(DMat4::from_cols_array(&vec(&v["matrix"], [0.; 16])?));
    }
    let rotation = DQuat::from_array(vec(&v["rotation"], [0., 0., 0., 1.])?);
    ensure!(rotation.length_squared() > 1e-20, "无效的 VRM 节点旋转");
    Ok(DMat4::from_scale_rotation_translation(
        vec(&v["scale"], [1.; 3])?.into(),
        rotation.normalize(),
        vec(&v["translation"], [0.; 3])?.into(),
    ))
}
fn model_notice(doc: &Value) -> String {
    let mut out = String::new();
    if let Some(text) = doc["asset"]["copyright"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
    {
        out.push_str(&format!("[glTF · 版权]\n{text}\n\n"));
    }
    // Keep the source keys and values, including explicit false and the VRM 0.x
    // spelling "Ussage". Do not infer permissions for missing properties.
    for (ext, version) in [("VRMC_vrm", "1.0"), ("VRM", "0.x")] {
        let meta = &doc["extensions"][ext]["meta"];
        let mut fields = Vec::new();
        for (key, label) in [
            ("name", "名称"),
            ("title", "标题"),
            ("version", "版本"),
            ("authors", "作者"),
            ("author", "作者"),
            ("copyrightInformation", "版权"),
            ("copyright", "版权"),
            ("contactInformation", "联系方式"),
            ("reference", "参考来源"),
            ("references", "参考来源"),
            ("description", "使用说明"),
            ("thirdPartyLicenses", "第三方许可"),
            ("licenseName", "许可证"),
            ("licenseUrl", "许可链接"),
            ("otherLicenseUrl", "其他许可链接"),
            ("otherPermissionUrl", "其他使用条件"),
            ("avatarPermission", "允许使用者"),
            ("allowedUserName", "允许使用者"),
            ("creditNotation", "署名要求"),
            ("modification", "修改限制"),
            ("allowRedistribution", "允许再分发"),
            ("commercialUsage", "商业用途"),
            ("commercialUssageName", "商业用途"),
            ("violentUssageName", "暴力内容"),
            ("sexualUssageName", "色情内容"),
            ("allowExcessivelyViolentUsage", "允许过度暴力内容"),
            ("allowExcessivelySexualUsage", "允许过度色情内容"),
            ("allowPoliticalOrReligiousUsage", "允许政治或宗教用途"),
            ("allowAntisocialOrHateUsage", "允许反社会或仇恨内容"),
        ] {
            let value = match &meta[key] {
                Value::String(s) => s.clone(),
                Value::Bool(b) => b.to_string(),
                Value::Array(items) => items
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join("\n"),
                _ => continue,
            };
            if !value.trim().is_empty() {
                fields.push(format!("{label} ({key})\n{value}"));
            }
        }
        if !fields.is_empty() {
            out.push_str(&format!(
                "[VRM {version} · {ext}.meta]\n{}\n\n",
                fields.join("\n\n")
            ));
        }
    }
    out
}

pub(super) fn parse(path: &Path, bytes: &[u8]) -> Result<Model> {
    let g = Glb::read(bytes)?;
    let doc = &g.doc;
    for required in array(&doc["extensionsRequired"]) {
        let name = required.as_str().context("无效的必需扩展名称")?;
        ensure!(
            matches!(
                name,
                "VRM"
                    | "VRMC_vrm"
                    | "VRMC_materials_mtoon"
                    | "VRMC_springBone"
                    | "VRMC_node_constraint"
                    | "VRMC_springBone_extended_collider"
                    | "VRMC_springBone_limit"
                    | "VRMC_materials_hdr_emissiveMultiplier"
                    | "KHR_materials_unlit"
                    | "KHR_texture_transform"
                    | "KHR_materials_emissive_strength"
                    | "KHR_mesh_quantization"
            ),
            "不支持的必需 VRM/glTF 扩展 {name}"
        );
    }
    let nodes = doc["nodes"].as_array().context("缺少节点")?;
    let mut m = Model::default();
    let n = nodes.len();
    ensure!(n <= 65536, "节点过多");
    let v1 = !doc["extensions"]["VRMC_vrm"].is_null();
    let ext = &doc["extensions"][if v1 { "VRMC_vrm" } else { "VRM" }];
    ensure!(ext.is_object(), "缺少 VRM 扩展");
    if v1 {
        version(ext)?;
    }
    let humanoid = &ext["humanoid"]["humanBones"];
    if v1 {
        for (k, v) in humanoid.as_object().context("缺少 VRM 1.0 人形骨骼")? {
            m.humanoid.insert(k.clone(), index(&v["node"])?);
        }
    } else {
        for b in humanoid.as_array().context("缺少 VRM 0.x 人形骨骼")? {
            let k = b["bone"]
                .as_str()
                .context("骨骼名称错误")?
                .replace("ThumbProximal", "ThumbMetacarpal")
                .replace("ThumbIntermediate", "ThumbProximal");
            m.humanoid.insert(k, index(&b["node"])?);
        }
    }
    ensure!(
        !m.humanoid.is_empty() && m.humanoid.values().all(|i| *i < n),
        "VRM 骨架无效"
    );
    let mut annotations = BTreeMap::new();
    for a in ext["firstPerson"]["meshAnnotations"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let target = index(&a[if v1 { "node" } else { "mesh" }])?;
        ensure!(
            target < if v1 { n } else { array(&doc["meshes"]).len() },
            "第一人称标记索引越界"
        );
        annotations.insert(
            target,
            a[if v1 { "type" } else { "firstPersonFlag" }]
                .as_str()
                .unwrap_or("auto")
                .to_lowercase(),
        );
    }
    m.parents = vec![NONE; n];
    for (i, node) in nodes.iter().enumerate() {
        m.names.push(
            node["name"]
                .as_str()
                .map_or_else(|| i.to_string(), str::to_owned),
        );
        for child in node["children"].as_array().into_iter().flatten() {
            let j = index(child)?;
            ensure!(j < n && m.parents[j] == NONE, "节点父子关系无效");
            m.parents[j] = i;
        }
    }
    let mut world = vec![DMat4::IDENTITY; n];
    let mut visited = vec![0; n];
    for i in 0..n {
        let mut j = i;
        let mut stack = vec![];
        while j != NONE && visited[j] != 2 {
            ensure!(visited[j] == 0, "VRM 节点循环引用");
            visited[j] = 1;
            stack.push(j);
            j = m.parents[j];
        }
        let mut t = world.get(j).copied().unwrap_or(DMat4::IDENTITY);
        for k in stack.into_iter().rev() {
            t *= local(&nodes[k])?;
            world[k] = t;
            visited[k] = 2;
        }
    }
    m.pivots = world.iter().map(|w| w.w_axis.truncate()).collect();
    let mut vrm = metadata::read(&g, &m, &world, v1)?;
    let mut head_related = vec![false; n];
    let mut stack: Vec<_> = vrm.first_person.bone.into_iter().collect();
    while let Some(i) = stack.pop() {
        head_related[i] = true;
        for child in array(&nodes[i]["children"]) {
            stack.push(index(child)?);
        }
    }
    let mut total = 0;
    let mut morph_values = 0;
    let mut uv_values = 0;
    for (i, node) in nodes.iter().enumerate() {
        if node["mesh"].is_null() {
            continue;
        }
        let mesh = index(&node["mesh"])?;
        ensure!(mesh < array(&doc["meshes"]).len(), "VRM 网格索引越界");
        let vis = annotations
            .get(&if v1 { i } else { mesh })
            .cloned()
            .unwrap_or_else(|| "auto".into());
        ensure!(
            matches!(
                vis.as_str(),
                "auto" | "both" | "thirdpersononly" | "firstpersononly"
            ),
            "无效的第一人称可见性标记"
        );
        let skinned = !node["skin"].is_null();
        let mut ids = vec![i];
        let mut rest = vec![world[i]];
        if skinned {
            let skin = &doc["skins"][index(&node["skin"])?];
            ids = skin["joints"]
                .as_array()
                .context("缺少蒙皮骨架")?
                .iter()
                .map(index)
                .collect::<Result<_>>()?;
            ensure!(
                !ids.is_empty() && ids.len() <= n && ids.iter().all(|k| *k < n),
                "错误的蒙皮骨架"
            );
            let ib = &skin["inverseBindMatrices"];
            let ibm = (!ib.is_null()).then(|| g.access(ib, "MAT4")).transpose()?;
            rest.clear();
            for (j, &k) in ids.iter().enumerate() {
                // Keep the no-accessor identity fallback for a missing matrix tail.
                let bind = ibm
                    .as_ref()
                    .filter(|a| j < a.count)
                    .map(|a| a.get(j).map(|v| DMat4::from_cols_array(&v)))
                    .transpose()?
                    .unwrap_or(DMat4::IDENTITY);
                rest.push(world[k] * bind)
            }
        }
        let normal_mats: Vec<_> = rest
            .iter()
            .map(|w| DMat3::from_mat4(*w).inverse().transpose())
            .collect();
        for (primitive, p) in doc["meshes"][mesh]["primitives"]
            .as_array()
            .context("缺少 VRM 网格")?
            .iter()
            .enumerate()
        {
            ensure!(p["mode"].is_null() || p["mode"] == 4, "仅支持三角形网格");
            let a = &p["attributes"];
            let pos = g.access(&a["POSITION"], "VEC3")?;
            let normal = (!a["NORMAL"].is_null())
                .then(|| g.access(&a["NORMAL"], "VEC3"))
                .transpose()?;
            let bones = skinned
                .then(|| g.access(&a["JOINTS_0"], "VEC4"))
                .transpose()?;
            let weights = skinned
                .then(|| g.access(&a["WEIGHTS_0"], "VEC4"))
                .transpose()?;
            if let Some(normal) = &normal {
                normal.same_count(pos.count)?;
            }
            if let Some(b) = &bones {
                b.same_count(pos.count)?;
                ensure!(
                    matches!(b.kind, 5121 | 5123) && !b.normalized,
                    "无效的 VRM 蒙皮关节类型"
                );
            }
            if let Some(w) = &weights {
                w.same_count(pos.count)?;
            }
            let mut indices = vec![];
            if p["indices"].is_null() {
                indices.extend(0..pos.count)
            } else {
                let ix = g.access(&p["indices"], "SCALAR")?;
                ensure!(
                    matches!(ix.kind, 5121 | 5123 | 5125) && !ix.normalized,
                    "无效的三角形编号"
                );
                for j in 0..ix.count {
                    indices.push(ix.get::<1>(j)?[0] as usize)
                }
            }
            total += indices.len();
            ensure!(
                total <= 3_600_000
                    && indices.len() % 3 == 0
                    && indices.iter().all(|&j| j < pos.count),
                "VRM 三角形数量或编号异常"
            );
            let mut used = indices.clone();
            if normal.is_some() {
                used.sort_unstable();
                used.dedup();
            }
            ensure!(used.len() + m.vertices.len() <= 600000, "VRM 顶点过多");
            let offset = m.vertices.len();
            // glTF requires flat normals when NORMAL is missing. Give each
            // face its own vertices, keeping every auxiliary stream aligned.
            let triangles: Vec<[usize; 3]> = if normal.is_none() {
                (0..indices.len() / 3)
                    .map(|i| std::array::from_fn(|j| offset + 3 * i + j))
                    .collect()
            } else {
                indices
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .map(|f| std::array::from_fn(|j| offset + used.binary_search(&f[j]).unwrap()))
                    .collect()
            };
            let material = (!p["material"].is_null())
                .then(|| index(&p["material"]))
                .transpose()?;
            let mat = material
                .map(|i| vrm.materials.get(i).context("VRM 材质索引越界"))
                .transpose()?;
            let tex = mat.and_then(|m| m.base_color_texture.as_ref());
            let texture = tex.map_or(Texture::White, |t| {
                Texture::Embedded(vrm.images[vrm.textures[t.texture].image].clone())
            });
            let mut tex_coords = BTreeMap::new();
            for (key, value) in a.as_object().context("缺少 VRM 顶点属性")? {
                if let Some(channel) = key.strip_prefix("TEXCOORD_") {
                    uv_values += used.len();
                    ensure!(uv_values <= 3_600_000, "VRM UV 数据过多");
                    let ch = channel.parse::<usize>()?;
                    let uv = g.access(value, "VEC2")?;
                    uv.same_count(pos.count)?;
                    tex_coords.insert(
                        ch,
                        used.iter()
                            .map(|&j| uv.get::<2>(j).map(DVec2::from))
                            .collect::<Result<Vec<_>>>()?,
                    );
                }
            }
            if let Some(t) = tex {
                ensure!(
                    tex_coords.contains_key(&t.tex_coord),
                    "缺少 VRM 材质 UV 通道"
                );
            }
            let color = &a["COLOR_0"];
            let colors = if color.is_null() {
                vec![[1.; 4]; used.len()]
            } else {
                let ty = doc["accessors"][index(color)?]["type"]
                    .as_str()
                    .context("缺少颜色类型")?;
                ensure!(matches!(ty, "VEC3" | "VEC4"), "无效的顶点颜色类型");
                let color = g.access(color, ty)?;
                color.same_count(pos.count)?;
                used.iter()
                    .map(|&j| {
                        if ty == "VEC3" {
                            color.get::<3>(j).map(|[r, g, b]| [r, g, b, 1.])
                        } else {
                            color.get::<4>(j)
                        }
                    })
                    .collect::<Result<_>>()?
            };
            let mut morph_targets = Vec::new();
            for (target, t) in array(&p["targets"]).iter().enumerate() {
                morph_values += used.len();
                ensure!(morph_values <= 3_600_000, "VRM Morph 数据过多");
                let positions = (!t["POSITION"].is_null())
                    .then(|| g.access(&t["POSITION"], "VEC3"))
                    .transpose()?;
                let normals = (!t["NORMAL"].is_null())
                    .then(|| g.access(&t["NORMAL"], "VEC3"))
                    .transpose()?;
                if let Some(p) = &positions {
                    p.same_count(pos.count)?;
                }
                if let Some(n) = &normals {
                    n.same_count(pos.count)?;
                }
                morph_targets.push((
                    MorphTarget {
                        name: doc["meshes"][mesh]["extras"]["targetNames"][target]
                            .as_str()
                            .map(str::to_owned)
                            .unwrap_or_else(|| target.to_string()),
                        positions: Vec::new(),
                        normals: Vec::new(),
                    },
                    positions,
                    normals,
                ));
            }
            let mw = if node["weights"].is_null() {
                &doc["meshes"][mesh]["weights"]
            } else {
                &node["weights"]
            };
            let morph_weights = if mw.is_null() {
                vec![0.; morph_targets.len()]
            } else {
                let values = mw.as_array().context("无效的 Morph 权重")?;
                ensure!(values.len() == morph_targets.len(), "Morph 权重数量不一致");
                values
                    .iter()
                    .map(|v| material::number(v, 0.))
                    .collect::<Result<_>>()?
            };
            let mut base_normals = Vec::with_capacity(used.len());
            for (compact, &j) in used.iter().enumerate() {
                let xyz = DVec3::from(pos.get::<3>(j)?);
                let norm = normal
                    .as_ref()
                    .map(|n| n.get::<3>(j))
                    .transpose()?
                    .map(DVec3::from)
                    .unwrap_or_default();
                let mut v = Vertex::default();
                if let Some(t) = tex {
                    v.uv = DVec2::from_angle(t.rotation)
                        .rotate(tex_coords[&t.tex_coord][compact] * t.scale)
                        + t.offset;
                } else if let Some(uv) = tex_coords.get(&0) {
                    v.uv = uv[compact];
                }
                let slots = if let Some(b) = &bones {
                    b.get::<4>(j)?.map(|x| x as usize)
                } else {
                    [0; 4]
                };
                v.weights = if let Some(w) = &weights {
                    w.get(j)?
                } else {
                    [1., 0., 0., 0.]
                };
                let sum = v.weights.iter().sum::<f64>();
                ensure!(
                    sum > 0. && v.weights.iter().all(|w| *w >= 0.),
                    "无效的 VRM 蒙皮权重"
                );
                for (k, s) in slots.into_iter().enumerate() {
                    ensure!(s < ids.len(), "无效的蒙皮索引");
                    v.weights[k] /= sum;
                    v.joints[k] = ids[s];
                    v.pos += rest[s].transform_point3(xyz) * v.weights[k];
                    v.normal += normal_mats[s] * norm * v.weights[k];
                }
                base_normals.push(v.normal);
                v.normal = v.normal.normalize_or_zero();
                for (target, positions, normals) in &mut morph_targets {
                    let dp = positions
                        .as_ref()
                        .map(|p| p.get::<3>(j))
                        .transpose()?
                        .map(DVec3::from)
                        .unwrap_or_default();
                    let dn = normals
                        .as_ref()
                        .map(|n| n.get::<3>(j))
                        .transpose()?
                        .map(DVec3::from)
                        .unwrap_or_default();
                    let mut position = DVec3::ZERO;
                    let mut normal = DVec3::ZERO;
                    for (k, s) in slots.into_iter().enumerate() {
                        position += rest[s].transform_vector3(dp) * v.weights[k];
                        normal += normal_mats[s] * dn * v.weights[k];
                    }
                    target.positions.push(position);
                    target.normals.push(normal);
                }
                m.vertices.push(v)
            }
            if normal.is_none() {
                for &[a, b, c] in &triangles {
                    let face = (m.vertices[b].pos - m.vertices[a].pos)
                        .cross(m.vertices[c].pos - m.vertices[a].pos);
                    for j in [a, b, c] {
                        m.vertices[j].normal += face;
                    }
                }
                for v in &mut m.vertices[offset..] {
                    v.normal = v.normal.normalize_or_zero();
                }
                base_normals = m.vertices[offset..].iter().map(|v| v.normal).collect();
            }
            let first_person_triangles = match vis.as_str() {
                "thirdpersononly" => Vec::new(),
                "auto" => triangles
                    .iter()
                    .copied()
                    .filter(|f| {
                        !f.iter().any(|&j| {
                            m.vertices[j].joints.iter().zip(m.vertices[j].weights).any(
                                |(&bone, weight)| {
                                    if weight <= 0. {
                                        return false;
                                    }
                                    head_related[bone]
                                },
                            )
                        })
                    })
                    .collect(),
                _ => triangles.clone(),
            };
            vrm.primitives.push(Primitive {
                node: i,
                mesh,
                primitive,
                material,
                source_vertices: used,
                vertex_offset: offset,
                morph_targets: morph_targets.into_iter().map(|(t, _, _)| t).collect(),
                morph_weights,
                base_normals,
                colors,
                tex_coords,
                first_person_triangles,
            });
            m.parts.push(Part {
                name: mat
                    .map(|m| m.name.as_str())
                    .filter(|s| !s.is_empty())
                    .unwrap_or(&m.names[i])
                    .into(),
                triangles,
                texture,
                rgba: mat.map_or([1.; 4], |m| m.base_color),
                double: mat.is_some_and(|m| m.double_sided),
                visibility: vis.clone(),
            })
        }
    }
    ensure!(!m.parts.is_empty(), "缺少 VRM 网格");
    m.notice = model_notice(doc);
    m.info = json!({
        "title": path.file_stem().unwrap_or_default().to_string_lossy(),
        "vrm": v1 as u8
    });
    match spring::load(doc, &world, &m.parents, v1) {
        Ok(springs) => m.springs = springs,
        Err(e) => m.info["physics_warning"] = json!(e.to_string()),
    }
    vrm.document = g.doc;
    m.vrm = Some(vrm);
    Ok(m)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notices_preserve_vrm_restrictions_and_authorship() {
        let legacy = model_notice(&json!({"extensions":{"VRM":{"meta":{
            "author":"原作者", "licenseName":"Redistribution_Prohibited",
            "violentUssageName":"Disallow", "otherPermissionUrl":"https://example.org/rules"
        }}}}));
        for value in [
            "原作者",
            "Redistribution_Prohibited",
            "Disallow",
            "https://example.org/rules",
        ] {
            assert!(legacy.contains(value));
        }
        let current = model_notice(&json!({
            "asset":{"copyright":"© Studio"},
            "extensions":{"VRMC_vrm":{"meta":{
                "authors":["甲", "乙"], "allowRedistribution":false,
                "thirdPartyLicenses":"Texture\nCC BY", "creditNotation":"required",
                "modification":"prohibited", "licenseUrl":"https://example.org/license",
                "extras":{"unused":"omit me"}
            }}}
        }));
        for value in [
            "© Studio",
            "甲\n乙",
            "allowRedistribution)\nfalse",
            "Texture\nCC BY",
            "required",
            "prohibited",
            "https://example.org/license",
        ] {
            assert!(current.contains(value));
        }
        assert!(!current.contains("omit me"));
        assert!(model_notice(&json!({"extensions":{"VRM":{"meta":{"texture":5}}}})).is_empty());
    }
}
