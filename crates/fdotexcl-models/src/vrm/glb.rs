// Copyright 2026 Zyklone
// SPDX-License-Identifier: Apache-2.0

use super::index;
use crate::binary::Reader;
use anyhow::{Context, Result, bail, ensure};
use serde_json::Value;

pub(super) struct Glb<'a> {
    pub doc: Value,
    pub data: &'a [u8],
}

pub(super) struct Access<'a> {
    data: Option<&'a [u8]>,
    stride: usize,
    width: usize,
    pub count: usize,
    pub kind: u64,
    pub normalized: bool,
    components: usize,
    sparse: Vec<usize>,
    replacements: &'a [u8],
}

impl Access<'_> {
    pub fn get<const N: usize>(&self, i: usize) -> Result<[f64; N]> {
        ensure!(
            i < self.count && N == self.components,
            "VRM 属性索引或维数无效"
        );
        let data = match self.sparse.binary_search(&i) {
            Ok(k) => &self.replacements[k * self.width..],
            Err(_) => match self.data {
                Some(data) => &data[i * self.stride..],
                None => return Ok([0.; N]),
            },
        };
        let mut r = Reader(data);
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
            ensure!(x.is_finite(), "VRM 属性包含非有限数值");
        }
        Ok(values)
    }

    pub fn same_count(&self, count: usize) -> Result<()> {
        ensure!(self.count == count, "VRM 顶点属性数量不一致");
        Ok(())
    }
}

impl<'a> Glb<'a> {
    pub fn read(bytes: &'a [u8]) -> Result<Self> {
        let mut r = Reader(bytes);
        ensure!(
            r.take(4)? == b"glTF" && r.u32()? == 2 && r.u32()? as usize == bytes.len(),
            "GLB 文件头无效"
        );
        let n = r.count(32 << 20)?;
        ensure!(n % 4 == 0 && r.take(4)? == b"JSON", "缺少 VRM JSON");
        let doc: Value = serde_json::from_slice(r.take(n)?)?;
        ensure!(doc["asset"]["version"] == "2.0", "VRM 需要 glTF 2.0");
        let mut data = None;
        while !r.0.is_empty() {
            let size = r.u32()? as usize;
            let tag = r.take(4)?;
            ensure!(size % 4 == 0, "GLB 块长度未对齐");
            let chunk = r.take(size)?;
            if tag == b"BIN\0" {
                ensure!(data.is_none(), "重复的 GLB BIN 块");
                data = Some(chunk);
            } else {
                ensure!(tag != b"JSON", "重复的 GLB JSON 块");
                // glTF readers must ignore unknown chunk types.
            }
        }
        let data = data.context("需要内嵌 VRM 数据")?;
        let buffers = doc["buffers"].as_array().context("缺少 VRM 缓冲区")?;
        ensure!(
            buffers.len() == 1 && buffers[0]["uri"].is_null(),
            "仅支持内嵌 VRM"
        );
        let len = index(&buffers[0]["byteLength"])?;
        ensure!(
            len <= data.len() && data.len() - len <= 3,
            "GLB BIN 长度无效"
        );
        Ok(Self {
            doc,
            data: &data[..len],
        })
    }

    pub fn view(&self, id: usize) -> Result<&'a [u8]> {
        let v = &self.doc["bufferViews"][id];
        ensure!(v["buffer"] == 0, "仅支持内嵌 VRM");
        let s = v["byteOffset"].as_u64().unwrap_or(0) as usize;
        self.data
            .get(s..)
            .and_then(|b| b.get(..v["byteLength"].as_u64()? as usize))
            .context("VRM 缓冲区越界")
    }

    pub fn access(&self, id: &Value, ty: &str) -> Result<Access<'a>> {
        let a = &self.doc["accessors"][index(id)?];
        ensure!(a["type"] == ty, "不支持的 VRM 属性 {ty}");
        let kind = index(&a["componentType"])? as u64;
        let bytes = match kind {
            5120 | 5121 => 1,
            5122 | 5123 => 2,
            5125 | 5126 => 4,
            _ => bail!("不支持的 VRM 数字类型"),
        };
        let components = match ty {
            "MAT4" => 16,
            "VEC4" => 4,
            "VEC3" => 3,
            "VEC2" => 2,
            "SCALAR" => 1,
            _ => bail!("不支持的 VRM 属性 {ty}"),
        };
        let width = bytes * components;
        let count = index(&a["count"])?;
        ensure!((1..=3_600_000).contains(&count), "VRM 属性数量无效");
        let mut stride = width;
        let data = if a["bufferView"].is_null() {
            ensure!(
                a["byteOffset"].as_u64().unwrap_or(0) == 0,
                "无缓冲区属性不能设置偏移"
            );
            None
        } else {
            let k = index(&a["bufferView"])?;
            let offset = a["byteOffset"].as_u64().unwrap_or(0) as usize;
            let data = self.view(k)?.get(offset..).context("属性偏移无效")?;
            stride = self.doc["bufferViews"][k]["byteStride"]
                .as_u64()
                .unwrap_or(width as u64) as usize;
            ensure!(
                stride >= width
                    && stride % bytes == 0
                    && data.len() >= width
                    && (count - 1) <= (data.len() - width) / stride,
                "VRM 属性越界"
            );
            Some(data)
        };
        let normalized = a["normalized"] == true;
        ensure!(
            !normalized || matches!(kind, 5120..=5123),
            "VRM 属性不能归一化此类型"
        );
        let mut sparse = Vec::new();
        let mut replacements = &[][..];
        if !a["sparse"].is_null() {
            let s = &a["sparse"];
            let n = index(&s["count"])?;
            ensure!(n > 0 && n <= count, "VRM 稀疏属性数量无效");
            let indices = &s["indices"];
            let values = &s["values"];
            let raw = self
                .view(index(&indices["bufferView"])?)?
                .get(indices["byteOffset"].as_u64().unwrap_or(0) as usize..)
                .context("稀疏索引偏移无效")?;
            let k = index(&indices["componentType"])?;
            let size = match k {
                5121 => 1,
                5123 => 2,
                5125 => 4,
                _ => bail!("无效的稀疏索引类型"),
            };
            ensure!(n <= raw.len() / size, "VRM 稀疏索引越界");
            let mut r = Reader(raw);
            for _ in 0..n {
                let i = match k {
                    5121 => r.u8()? as usize,
                    5123 => r.u16()? as usize,
                    _ => r.u32()? as usize,
                };
                ensure!(
                    i < count && sparse.last().is_none_or(|&prev| prev < i),
                    "VRM 稀疏索引必须递增且不越界"
                );
                sparse.push(i);
            }
            replacements = self
                .view(index(&values["bufferView"])?)?
                .get(values["byteOffset"].as_u64().unwrap_or(0) as usize..)
                .context("稀疏值偏移无效")?;
            ensure!(n <= replacements.len() / width, "VRM 稀疏值越界");
        }
        Ok(Access {
            data,
            stride,
            width,
            count,
            kind,
            normalized,
            components,
            sparse,
            replacements,
        })
    }
}
