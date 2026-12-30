// Copyright 2026 Zyklone
// SPDX-License-Identifier: Apache-2.0

use crate::{Body, Joint, Model, NONE, Part, Texture, Vertex, binary::Reader};
use anyhow::{Context, Result, bail, ensure};
use glam::DVec2;
use serde_json::json;
use std::path::Path;

impl Reader<'_> {
    fn pmx_text(&mut self, wide: bool) -> Result<String> {
        let len = self.count(4 << 20)?;
        Ok(self.string(len, wide)?.trim_end_matches('\0').to_owned())
    }
    fn index(&mut self, size: usize) -> Result<usize> {
        let i = match size {
            1 => self.u8()? as i8 as i32,
            2 => self.u16()? as i16 as i32,
            _ => self.i32()?,
        };
        ensure!(i >= -1, "无效的 PMX 索引");
        Ok(i as usize)
    }
}
fn physics(
    r: &mut Reader,
    wide: bool,
    [vi, _, mi, bi, mo, body]: [usize; 6],
    bones: usize,
) -> Result<(Vec<Body>, Vec<Joint>)> {
    let sizes = [
        mo + 4,
        vi + 12,
        bi + 28,
        vi + 16,
        vi + 16,
        vi + 16,
        vi + 16,
        vi + 16,
        mi + 113,
        mo + 4,
        body + 25,
    ];
    for _ in 0..r.count(65536)? {
        r.pmx_text(wide)?;
        r.pmx_text(wide)?;
        r.skip(1)?;
        let kind = r.u8()? as usize;
        ensure!(kind < sizes.len(), "无效的 PMX 表情");
        let n = r.count(3_600_000)?;
        r.skip(sizes[kind] * n)?;
    }
    for _ in 0..r.count(65536)? {
        r.pmx_text(wide)?;
        r.pmx_text(wide)?;
        r.skip(1)?;
        for _ in 0..r.count(65536)? {
            let kind = r.u8()?;
            ensure!(kind <= 1, "显示项无效");
            r.skip(if kind == 0 { bi } else { mo })?
        }
    }
    let mut bodies = vec![];
    for _ in 0..r.count(16384)? {
        r.pmx_text(wide)?;
        r.pmx_text(wide)?;
        let bone = r.index(bi)?;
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
        ensure!(
            (bone == NONE || bone < bones) && group <= 15 && shape <= 2 && mode <= 2,
            "无效的刚体"
        );
        bodies.push(Body {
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
    let mut links = vec![];
    for _ in 0..r.count(65536)? {
        r.pmx_text(wide)?;
        r.pmx_text(wide)?;
        let kind = r.u8()?;
        let a = r.index(body)?;
        let b = r.index(body)?;
        let pivot = r.vec3()?;
        let rotation = r.vec3()?;
        let (linear_min, linear_max) = (r.vec3()?, r.vec3()?);
        let (angular_min, angular_max) = (r.vec3()?, r.vec3()?);
        let linear_spring = r.vec3()?;
        let travel = linear_min.abs().max(linear_max.abs()).max_element();
        let angle = angular_min.abs().max(angular_max.abs()).max_element();
        let spring = 0.2 * linear_spring.length() + r.vec3()?.length();
        if kind <= 1 && a != b && a < bodies.len() && b < bodies.len() {
            links.push(Joint {
                a,
                b,
                pivot,
                rotation,
                angular_min,
                angular_max,
                linear_min,
                linear_max,
                linear_spring,
                travel,
                angle,
                spring,
            })
        }
    }
    Ok((bodies, links))
}

pub(super) fn parse(path: &Path, bytes: &[u8]) -> Result<Model> {
    let mut r = Reader(bytes);
    ensure!(
        r.take(4)? == b"PMX " && matches!((r.float()? * 100.).round() as i32, 200 | 210),
        "需要 PMX 2.0 或 2.1 模型"
    );
    let size = r.u8()? as usize;
    let header = r.take(size)?;
    ensure!(
        size >= 8
            && header[0] <= 1
            && header[1] <= 4
            && header[2..8].iter().all(|n| matches!(n, 1 | 2 | 4)),
        "PMX 文件头无效"
    );
    let wide = header[0] == 0;
    let widths = std::array::from_fn(|i| header[2 + i] as usize);
    let [vi, ti, _, bi, _, _] = widths;
    let title = r.pmx_text(wide)?;
    let english = r.pmx_text(wide)?;
    let credit = r.pmx_text(wide)?;
    let credit_en = r.pmx_text(wide)?;
    let mut m = Model::default();
    for (label, text) in [("模型说明", &credit), ("模型说明（英文）", &credit_en)] {
        if !text.trim().is_empty() {
            m.notice.push_str(&format!("[PMX · {label}]\n{text}\n\n"));
        }
    }
    let mut kinds = [0usize; 5];
    for _ in 0..r.count(600000)? {
        let pos = r.vec3()?;
        let normal = r.vec3()?;
        let uv = DVec2::new(r.float()?, r.float()?);
        r.skip(header[1] as usize * 16)?;
        let k = r.u8()? as usize;
        let n = match k {
            0 => 1,
            1 | 3 => 2,
            2 | 4 => 4,
            _ => bail!("不支持的 PMX 蒙皮类型"),
        };
        kinds[k] += 1;
        let mut joints = [NONE; 4];
        let mut weights = [0.; 4];
        for i in &mut joints[..n] {
            *i = r.index(bi)?
        }
        match n {
            1 => weights[0] = 1.,
            2 => {
                weights[0] = r.float()?;
                weights[1] = (1. - weights[0]) as f32 as f64
            }
            _ => {
                for w in &mut weights {
                    *w = r.float()?
                }
            }
        }
        if k == 3 {
            r.skip(36)?
        }
        r.skip(4)?;
        m.vertices.push(Vertex {
            pos,
            normal,
            uv,
            joints,
            weights,
        });
    }
    let n = r.count(3_600_000)?;
    ensure!(n > 0 && n % 3 == 0, "三角形数量无效");
    let mut faces = Vec::with_capacity(n / 3);
    for _ in 0..n / 3 {
        let mut f = [0; 3];
        for i in &mut f {
            *i = match vi {
                1 => r.u8()? as usize,
                2 => r.u16()? as usize,
                _ => r.u32()? as usize,
            };
            ensure!(*i < m.vertices.len(), "顶点编号越界")
        }
        faces.push(f)
    }
    let mut textures = vec![];
    let base = path.parent().context("PMX 路径缺少父目录")?;
    for _ in 0..r.count(65536)? {
        let name = r.pmx_text(wide)?.replace('\\', "/");
        let rel = Path::new(&name);
        ensure!(
            rel.components().all(|s| matches!(
                s,
                std::path::Component::Normal(_) | std::path::Component::CurDir
            )),
            "贴图路径超出模型目录 {name}"
        );
        let file = base.join(rel);
        if file.exists() {
            ensure!(
                file.canonicalize()?.starts_with(base.canonicalize()?),
                "贴图路径超出模型目录"
            )
        }
        textures.push(file)
    }
    let mut offset = 0;
    for material in 0..r.count(1024)? {
        let mut name = r.pmx_text(wide)?;
        let en = r.pmx_text(wide)?;
        if name.is_empty() {
            name = en
        }
        let rgba = [r.float()?, r.float()?, r.float()?, r.float()?];
        r.skip(28)?;
        let double = r.u8()? & 1 != 0;
        r.skip(20)?;
        let tex = r.index(ti)?;
        r.skip(ti + 1)?;
        let shared = r.u8()?;
        r.skip(if shared == 0 { ti } else { 1 })?;
        let memo = r.pmx_text(wide)?;
        if !memo.trim().is_empty() {
            m.notice.push_str(&format!(
                "[PMX · 材质 {} · {name}]\n{memo}\n\n",
                material + 1
            ));
        }
        let len = r.count(n)?;
        ensure!(
            len % 3 == 0 && offset + len <= n && (tex == NONE || tex < textures.len()),
            "PMX 材质范围无效"
        );
        if len > 0 && rgba[3] > 0.001 {
            let texture = textures
                .get(tex)
                .cloned()
                .map_or(Texture::White, Texture::File);
            m.parts.push(Part {
                name,
                triangles: faces[offset / 3..(offset + len) / 3].to_vec(),
                texture,
                rgba,
                double,
                visibility: "auto".into(),
            })
        }
        offset += len;
    }
    ensure!(offset == n, "PMX 材质缺失");
    let mut alt = vec![];
    let bones = r.count(8192)?;
    for _ in 0..bones {
        m.names.push(r.pmx_text(wide)?);
        alt.push(r.pmx_text(wide)?);
        m.pivots.push(r.vec3()?);
        let p = r.index(bi)?;
        ensure!(p == NONE || p < bones, "PMX 父骨无效");
        m.parents.push(p);
        r.skip(4)?;
        let flags = r.u16()?;
        r.skip(if flags & 1 != 0 { bi } else { 12 })?;
        for (mask, size) in [(0x300, bi + 4), (0x400, 12), (0x800, 24), (0x2000, 4)] {
            if flags & mask != 0 {
                r.skip(size)?
            }
        }
        if flags & 0x20 != 0 {
            r.skip(bi + 8)?;
            for _ in 0..r.count(8192)? {
                r.skip(bi)?;
                if r.u8()? != 0 {
                    r.skip(24)?
                }
            }
        }
    }
    m.info = json!({
        "title": title,
        "english": english,
        "credit": credit,
        "credit_en": credit_en,
        "alt": alt,
        "deforms": {
            "BDEF1": kinds[0], "BDEF2": kinds[1], "BDEF4": kinds[2],
            "SDEF": kinds[3], "QDEF": kinds[4]
        }
    });
    match physics(&mut r, wide, widths, bones) {
        Ok((b, c)) => {
            m.bodies = b;
            m.constraints = c
        }
        Err(e) => m.info["physics_warning"] = json!(e.to_string()),
    }
    Ok(m)
}
