// Copyright 2026 Zyklone
// SPDX-License-Identifier: Apache-2.0

use super::{index, types::*, vec};
use anyhow::{Context, Result, ensure};
use glam::DVec2;
use serde_json::Value;

pub(super) fn binding(v: &Value, textures: usize) -> Result<Option<TextureBinding>> {
    if v.is_null() {
        return Ok(None);
    }
    let texture = index(&v["index"])?;
    ensure!(texture < textures, "VRM 纹理索引越界");
    let t = &v["extensions"]["KHR_texture_transform"];
    Ok(Some(TextureBinding {
        texture,
        tex_coord: t["texCoord"]
            .as_u64()
            .or(v["texCoord"].as_u64())
            .unwrap_or(0) as usize,
        scale: vec(&t["scale"], [1.; 2])?.into(),
        offset: vec(&t["offset"], [0.; 2])?.into(),
        rotation: number(&t["rotation"], 0.)?,
    }))
}

pub(super) fn number(v: &Value, default: f64) -> Result<f64> {
    let n = if v.is_null() {
        default
    } else {
        v.as_f64().context("无效的 VRM 数值")?
    };
    ensure!(n.is_finite(), "无效的 VRM 数值");
    Ok(n)
}

pub(super) fn read(doc: &Value, textures: usize) -> Result<Vec<Material>> {
    let mut out = Vec::new();
    for (i, v) in super::array(&doc["materials"]).iter().enumerate() {
        let p = &v["pbrMetallicRoughness"];
        let e = &v["extensions"];
        let legacy = &doc["extensions"]["VRM"]["materialProperties"][i];
        let strength = &e["KHR_materials_emissive_strength"]["emissiveStrength"];
        let strength = if strength.is_null() {
            &e["VRMC_materials_hdr_emissiveMultiplier"]["emissiveMultiplier"]
        } else {
            strength
        };
        let mut m = Material {
            name: v["name"].as_str().unwrap_or("").into(),
            base_color: vec(&p["baseColorFactor"], [1.; 4])?,
            base_color_texture: binding(&p["baseColorTexture"], textures)?,
            metallic: number(&p["metallicFactor"], 1.)?,
            roughness: number(&p["roughnessFactor"], 1.)?,
            metallic_roughness_texture: binding(&p["metallicRoughnessTexture"], textures)?,
            normal_texture: binding(&v["normalTexture"], textures)?,
            normal_scale: number(&v["normalTexture"]["scale"], 1.)?,
            occlusion_texture: binding(&v["occlusionTexture"], textures)?,
            occlusion_strength: number(&v["occlusionTexture"]["strength"], 1.)?,
            emissive: vec(&v["emissiveFactor"], [0.; 3])?,
            emissive_strength: number(strength, 1.)?,
            emissive_texture: binding(&v["emissiveTexture"], textures)?,
            alpha_mode: v["alphaMode"].as_str().unwrap_or("OPAQUE").into(),
            alpha_cutoff: number(&v["alphaCutoff"], 0.5)?,
            double_sided: v["doubleSided"] == true,
            unlit: !e["KHR_materials_unlit"].is_null(),
            mtoon: None,
            legacy: (!legacy.is_null()).then(|| legacy.clone()),
        };
        ensure!(
            matches!(m.alpha_mode.as_str(), "OPAQUE" | "MASK" | "BLEND"),
            "无效的 VRM alphaMode"
        );
        let t = &e["VRMC_materials_mtoon"];
        if !t.is_null() {
            super::version(t)?;
            m.mtoon = Some(Mtoon {
                transparent_with_z_write: t["transparentWithZWrite"] == true,
                render_queue_offset: t["renderQueueOffsetNumber"].as_i64().unwrap_or(0),
                shade_color: vec(&t["shadeColorFactor"], [1.; 3])?,
                shade_multiply_texture: binding(&t["shadeMultiplyTexture"], textures)?,
                shading_shift: number(&t["shadingShiftFactor"], 0.)?,
                shading_shift_texture: binding(&t["shadingShiftTexture"], textures)?,
                shading_shift_texture_scale: number(&t["shadingShiftTexture"]["scale"], 1.)?,
                shading_toony: number(&t["shadingToonyFactor"], 0.9)?,
                gi_equalization: number(&t["giEqualizationFactor"], 0.9)?,
                matcap: vec(&t["matcapFactor"], [1.; 3])?,
                matcap_texture: binding(&t["matcapTexture"], textures)?,
                rim_color: vec(&t["parametricRimColorFactor"], [0.; 3])?,
                rim_multiply_texture: binding(&t["rimMultiplyTexture"], textures)?,
                rim_lighting_mix: number(&t["rimLightingMixFactor"], 1.)?,
                rim_fresnel_power: number(&t["parametricRimFresnelPowerFactor"], 5.)?,
                rim_lift: number(&t["parametricRimLiftFactor"], 0.)?,
                outline_width_mode: t["outlineWidthMode"].as_str().unwrap_or("none").into(),
                outline_width: number(&t["outlineWidthFactor"], 0.)?,
                outline_width_multiply_texture: binding(
                    &t["outlineWidthMultiplyTexture"],
                    textures,
                )?,
                outline_color: vec(&t["outlineColorFactor"], [0.; 3])?,
                outline_lighting_mix: number(&t["outlineLightingMixFactor"], 1.)?,
                uv_animation_mask_texture: binding(&t["uvAnimationMaskTexture"], textures)?,
                uv_animation_scroll: DVec2::new(
                    number(&t["uvAnimationScrollXSpeedFactor"], 0.)?,
                    number(&t["uvAnimationScrollYSpeedFactor"], 0.)?,
                ),
                uv_animation_rotation: number(&t["uvAnimationRotationSpeedFactor"], 0.)?,
            });
        }
        // VRM 0 custom shaders have authoritative Unity properties; the
        // glTF material is only a fallback. Preserve every property above.
        if !legacy.is_null() && legacy["shader"] != "VRM_USE_GLTFSHADER" {
            let f = &legacy["floatProperties"];
            let p = &legacy["vectorProperties"];
            m.base_color = vec(&p["_Color"], m.base_color)?;
            if let Some(id) = legacy["textureProperties"]["_MainTex"]
                .as_i64()
                .filter(|&id| id >= 0)
            {
                ensure!((id as usize) < textures, "VRM 0 主纹理越界");
                let uv = vec(&p["_MainTex"], [0., 0., 1., 1.])?;
                m.base_color_texture = Some(TextureBinding {
                    texture: id as usize,
                    tex_coord: 0,
                    offset: DVec2::new(uv[0], uv[1]),
                    scale: DVec2::new(uv[2], uv[3]),
                    rotation: 0.,
                });
            }
            if !f["_CullMode"].is_null() {
                m.double_sided = f["_CullMode"] == 0;
            }
            if let Some(mode) = f["_BlendMode"].as_f64() {
                m.alpha_mode = match mode as i64 {
                    1 => "MASK",
                    2 | 3 => "BLEND",
                    _ => "OPAQUE",
                }
                .into();
            }
            m.alpha_cutoff = number(&f["_Cutoff"], m.alpha_cutoff)?;
        }
        out.push(m);
    }
    Ok(out)
}
