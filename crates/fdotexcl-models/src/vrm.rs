// Copyright 2026 Zyklone
// SPDX-License-Identifier: Apache-2.0

use crate::{Model, NONE, Part, Texture, Vertex, binary::Reader, spring};
use anyhow::{Context, Result, bail, ensure};
use glam::{DMat3, DMat4, DQuat, DVec2, DVec3};
use serde_json::{Value, json};
use std::{collections::BTreeMap, path::Path, sync::Arc};

fn index(v: &Value) -> Result<usize> {
    Ok(v.as_u64().context("缺少 VRM 索引")? as usize)
}
fn vec<const N: usize>(v: &Value, defaults: [f64; N]) -> Result<[f64; N]> {
    if v.is_null() {
        return Ok(defaults);
    }
    let mut arr = defaults;
    for (i, x) in arr.iter_mut().enumerate() {
        *x = v[i].as_f64().context("无效的向量")?
    }
    Ok(arr)
}
struct Glb<'a> {
    doc: Value,
    data: &'a [u8],
}
struct Access<'a> {
    data: &'a [u8],
    stride: usize,
    count: usize,
    kind: u64,
    normalized: bool,
}
impl Access<'_> {
    fn get<const N: usize>(&self, i: usize) -> Result<[f64; N]> {
        ensure!(i < self.count, "VRM 顶点索引无效");
        let mut r = Reader(&self.data[i * self.stride..]);
        let mut values = [0.; N];
        for x in &mut values {
            let (n, d) = match self.kind {
                5120 => (r.u8()? as i8 as f64, 127.),
                5121 => (r.u8()? as f64, 255.),
                5122 => (r.u16()? as i16 as f64, 32767.),
                5123 => (r.u16()? as f64, 65535.),
                5125 => (r.u32()? as f64, u32::MAX as f64),
                _ => (r.float()?, 1.),
            };
            *x = if self.normalized { (n / d).max(-1.) } else { n };
        }
        Ok(values)
    }
}
impl<'a> Glb<'a> {
    fn view(&self, id: usize) -> Result<&'a [u8]> {
        let v = &self.doc["bufferViews"][id];
        ensure!(v["buffer"] == 0, "仅支持内嵌 VRM");
        let s = v["byteOffset"].as_u64().unwrap_or(0) as usize;
        self.data
            .get(s..)
            .and_then(|b| b.get(..v["byteLength"].as_u64()? as usize))
            .context("VRM 缓冲区越界")
    }
    fn access(&self, id: &Value, ty: &str) -> Result<Access<'a>> {
        let a = &self.doc["accessors"][index(id)?];
        ensure!(
            a["sparse"].is_null() && a["type"] == ty,
            "不支持的 VRM 属性 {ty}"
        );
        let k = index(&a["bufferView"])?;
        let offset = a["byteOffset"].as_u64().unwrap_or(0) as usize;
        let data = self.view(k)?.get(offset..).context("属性偏移无效")?;
        let kind = index(&a["componentType"])? as u64;
        let bytes = match kind {
            5120 | 5121 => 1,
            5122 | 5123 => 2,
            5125 | 5126 => 4,
            _ => bail!("不支持的 VRM 数字类型"),
        };
        let width = bytes
            * match ty {
                "MAT4" => 16,
                "VEC4" => 4,
                "VEC3" => 3,
                "VEC2" => 2,
                _ => 1,
            };
        let stride = self.doc["bufferViews"][k]["byteStride"]
            .as_u64()
            .unwrap_or(width as u64) as usize;
        let count = index(&a["count"])?;
        ensure!(
            (1..=3_600_000).contains(&count)
                && stride >= width
                && data.len() >= width
                && (count - 1) <= (data.len() - width) / stride,
            "VRM 属性越界"
        );
        Ok(Access {
            data,
            stride,
            count,
            kind,
            normalized: a["normalized"] == true,
        })
    }
}
fn local(v: &Value) -> Result<DMat4> {
    if !v["matrix"].is_null() {
        return Ok(DMat4::from_cols_array(&vec(&v["matrix"], [0.; 16])?));
    }
    Ok(DMat4::from_scale_rotation_translation(
        vec(&v["scale"], [1.; 3])?.into(),
        DQuat::from_array(vec(&v["rotation"], [0., 0., 0., 1.])?).normalize(),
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
    let mut r = Reader(bytes);
    ensure!(
        r.take(4)? == b"glTF" && r.u32()? == 2 && r.u32()? as usize == bytes.len(),
        "GLB 文件头无效"
    );
    let n = r.count(32 << 20)?;
    ensure!(r.take(4)? == b"JSON", "缺少 VRM JSON");
    let doc: Value = serde_json::from_slice(r.take(n)?)?;
    let size = r.u32()? as usize;
    ensure!(
        r.take(4)? == b"BIN\0" && r.0.len() == size,
        "需要内嵌 VRM 数据"
    );
    let g = Glb { doc, data: r.0 };
    let doc = &g.doc;
    let nodes = doc["nodes"].as_array().context("缺少节点")?;
    let mut m = Model::default();
    let n = nodes.len();
    ensure!(n <= 65536, "节点过多");
    let v1 = !doc["extensions"]["VRMC_vrm"].is_null();
    let ext = &doc["extensions"][if v1 { "VRMC_vrm" } else { "VRM" }];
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
        annotations.insert(
            index(&a[if v1 { "node" } else { "mesh" }])?,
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
    let mut images = BTreeMap::<usize, Arc<[u8]>>::new();
    let mut total = 0;
    for (i, node) in nodes.iter().enumerate() {
        if node["mesh"].is_null() {
            continue;
        }
        let mesh = index(&node["mesh"])?;
        let vis = annotations
            .get(&if v1 { i } else { mesh })
            .cloned()
            .unwrap_or_else(|| "auto".into());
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
        for p in doc["meshes"][mesh]["primitives"]
            .as_array()
            .context("缺少 VRM 网格")?
        {
            ensure!(p["mode"].is_null() || p["mode"] == 4, "仅支持三角形网格");
            let a = &p["attributes"];
            let pos = g.access(&a["POSITION"], "VEC3")?;
            let normal = g.access(&a["NORMAL"], "VEC3")?;
            let bones = skinned
                .then(|| g.access(&a["JOINTS_0"], "VEC4"))
                .transpose()?;
            let weights = skinned
                .then(|| g.access(&a["WEIGHTS_0"], "VEC4"))
                .transpose()?;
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
            used.sort_unstable();
            used.dedup();
            ensure!(used.len() + m.vertices.len() <= 600000, "VRM 顶点过多");
            let offset = m.vertices.len();
            let triangles = indices
                .as_chunks::<3>()
                .0
                .iter()
                .map(|f| std::array::from_fn(|j| offset + used.binary_search(&f[j]).unwrap()))
                .collect();
            let mat = if p["material"].is_null() {
                &Value::Null
            } else {
                &doc["materials"][index(&p["material"])?]
            };
            let pbr = &mat["pbrMetallicRoughness"];
            let tex = &pbr["baseColorTexture"];
            let transform = &tex["extensions"]["KHR_texture_transform"];
            let scale = DVec2::from(vec(&transform["scale"], [1.; 2])?);
            let shift = DVec2::from(vec(&transform["offset"], [0.; 2])?);
            let rot = DVec2::from_angle(transform["rotation"].as_f64().unwrap_or(0.));
            let (texture, uv) = if tex.is_null() {
                (Texture::White, None)
            } else {
                let source = index(&doc["textures"][index(&tex["index"])?]["source"])?;
                let img = images.entry(source).or_insert_with(|| Arc::from([]));
                if img.is_empty() {
                    *img = Arc::from(g.view(index(&doc["images"][source]["bufferView"])?)?)
                }
                let ch = transform["texCoord"]
                    .as_u64()
                    .or(tex["texCoord"].as_u64())
                    .unwrap_or(0);
                (
                    Texture::Embedded(img.clone()),
                    Some(g.access(&a[format!("TEXCOORD_{ch}")], "VEC2")?),
                )
            };
            for j in used {
                let xyz = DVec3::from(pos.get::<3>(j)?);
                let norm = DVec3::from(normal.get::<3>(j)?);
                let mut v = Vertex::default();
                if let Some(uv) = &uv {
                    v.uv = rot.rotate(DVec2::from(uv.get::<2>(j)?) * scale) + shift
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
                let sum = v.weights.iter().sum::<f64>().max(1e-9);
                for (k, s) in slots.into_iter().enumerate() {
                    ensure!(s < ids.len(), "无效的蒙皮索引");
                    v.weights[k] /= sum;
                    v.joints[k] = ids[s];
                    v.pos += rest[s].transform_point3(xyz) * v.weights[k];
                    v.normal += normal_mats[s] * norm * v.weights[k];
                }
                v.normal = v.normal.normalize_or_zero();
                m.vertices.push(v)
            }
            m.parts.push(Part {
                name: mat["name"].as_str().unwrap_or(&m.names[i]).into(),
                triangles,
                texture,
                rgba: vec(&pbr["baseColorFactor"], [1.; 4])?,
                double: mat["doubleSided"] == true,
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
