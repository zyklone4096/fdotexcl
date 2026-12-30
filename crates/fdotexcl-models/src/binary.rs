// Copyright 2026 Zyklone
// SPDX-License-Identifier: Apache-2.0

use anyhow::{Context, Result, ensure};
use glam::DVec3;
pub struct Reader<'a>(pub &'a [u8]);
impl<'a> Reader<'a> {
    pub fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let (data, tail) = self.0.split_at_checked(n).context("数据截断")?;
        self.0 = tail;
        Ok(data)
    }
    pub fn skip(&mut self, n: usize) -> Result<()> {
        self.take(n)?;
        Ok(())
    }
    pub fn u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }
    pub fn u16(&mut self) -> Result<u16> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into()?))
    }
    pub fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into()?))
    }
    pub fn i32(&mut self) -> Result<i32> {
        Ok(self.u32()? as i32)
    }
    pub fn count(&mut self, max: usize) -> Result<usize> {
        let n = self.u32()? as usize;
        ensure!(n <= max, "数量超限 {n}");
        Ok(n)
    }
    pub fn float(&mut self) -> Result<f64> {
        let f = f32::from_bits(self.u32()?);
        ensure!(f.is_finite(), "非有限浮点数");
        Ok(f as f64)
    }
    pub fn vec3(&mut self) -> Result<DVec3> {
        Ok(DVec3::new(self.float()?, self.float()?, self.float()?))
    }
    pub fn string(&mut self, n: usize, wide: bool) -> Result<String> {
        let b = self.take(n)?;
        if wide {
            ensure!(n.is_multiple_of(2), "UTF-16 长度无效");
            Ok(String::from_utf16(
                &b.as_chunks::<2>()
                    .0
                    .iter()
                    .map(|p| u16::from_le_bytes(*p))
                    .collect::<Vec<_>>(),
            )?)
        } else {
            Ok(std::str::from_utf8(b)?.to_owned())
        }
    }
}
