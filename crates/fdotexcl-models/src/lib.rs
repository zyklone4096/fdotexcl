// Copyright 2026 Zyklone
// SPDX-License-Identifier: Apache-2.0

//! PMX 2.0/2.1 and VRM 0.x/1.0 import, before retargeting or texture decoding.
//!
//! ```no_run
//! let model = fdotexcl_models::load("avatar.vrm")?;
//! for part in &model.parts {
//!     println!("{}: {} triangles", part.name, part.triangles.len());
//! }
//! # Ok::<(), anyhow::Error>(())
//! ```

mod binary;
mod model;
pub mod pmx;
mod spring;
pub mod vrm;

use anyhow::{Context, Result, bail, ensure};
use std::{fs::File, io::Read, path::Path};

pub use model::{Body, Joint, Model, NONE, Part, Texture, Vertex};
pub use spring::{Collider, ColliderKind, Spring, SpringLimit};

const MAX_BYTES: usize = 256 << 20;

/// Load a PMX or VRM file of at most 256 MiB. External textures are referenced by path.
pub fn load(path: impl AsRef<Path>) -> Result<Model> {
    let path = path.as_ref();
    let file = File::open(path).with_context(|| path.display().to_string())?;
    ensure!(
        file.metadata()?.len() <= MAX_BYTES as u64,
        "文件过大 {}",
        path.display()
    );
    let mut bytes = Vec::new();
    file.take(MAX_BYTES as u64 + 1).read_to_end(&mut bytes)?;
    parse(path, &bytes)
}

/// Parse up to 256 MiB of model data. The source path need not exist.
///
/// The extension selects the format (case insensitive). Its directory anchors
/// PMX texture paths and its file stem supplies the VRM title. Existing PMX
/// textures are checked on disk to ensure they stay under the model directory.
/// PMX input is validated in full, including morphs, physics and the 2.1 tail.
/// Truncated or invalid PMX input returns an error rather than a partial model.
pub fn parse(path: impl AsRef<Path>, bytes: &[u8]) -> Result<Model> {
    ensure!(bytes.len() <= MAX_BYTES, "文件超出限制");
    let path = path.as_ref();
    let ext = path.extension().unwrap_or_default();
    if ext.eq_ignore_ascii_case("pmx") {
        pmx::parse(&std::path::absolute(path)?, bytes)
    } else if ext.eq_ignore_ascii_case("vrm") {
        vrm::parse(path, bytes)
    } else {
        bail!("请选择 PMX 或 VRM 文件")
    }
}
