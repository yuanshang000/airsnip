// SPDX-License-Identifier: GPL-3.0-only
//! 组件 Zip 安全解包：拒绝路径穿越、ADS、符号链接与超大包。

use std::io::{Read, Seek};
use std::path::{Component, Path, PathBuf};

use super::error::ComponentError;

#[derive(Debug, Clone, Copy)]
pub struct ArchiveLimits {
    pub max_files: usize,
    pub max_total_bytes: u64,
    pub max_file_bytes: u64,
}

impl Default for ArchiveLimits {
    fn default() -> Self {
        Self {
            max_files: 128,
            max_total_bytes: 512 * 1024 * 1024,
            max_file_bytes: 256 * 1024 * 1024,
        }
    }
}

pub fn extract_zip<R: Read + Seek>(reader: R, destination: &Path, limits: ArchiveLimits) -> Result<(), ComponentError> {
    let mut archive = zip::ZipArchive::new(reader)?;
    if archive.len() > limits.max_files {
        return Err(ComponentError::UnsafeArchive("文件数量超限".into()));
    }
    let mut total = 0u64;
    for index in 0..archive.len() {
        let mut file = archive.by_index(index)?;
        let name = file.name()?.to_string();
        let relative = safe_relative(&name)?;
        let target = destination.join(&relative);
        if file.is_dir() {
            std::fs::create_dir_all(&target)?;
            continue;
        }
        let declared = file.size();
        if declared > limits.max_file_bytes || total.saturating_add(declared) > limits.max_total_bytes {
            return Err(ComponentError::UnsafeArchive("文件大小超限".into()));
        }
        if file.unix_mode().is_some_and(|mode| mode & 0o170000 == 0o120000) {
            return Err(ComponentError::UnsafeArchive("拒绝符号链接".into()));
        }
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut output = std::fs::File::create(&target)?;
        let copied = std::io::copy(&mut file, &mut output)?;
        if copied != declared {
            return Err(ComponentError::UnsafeArchive("文件长度与清单不一致".into()));
        }
        total += copied;
    }
    Ok(())
}

fn safe_relative(name: &str) -> Result<PathBuf, ComponentError> {
    if name.is_empty() || name.contains('\0') || name.contains(':') {
        return Err(ComponentError::UnsafeArchive(name.into()));
    }
    let path = Path::new(name);
    if path.is_absolute() {
        return Err(ComponentError::UnsafeArchive(name.into()));
    }
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Normal(part) => out.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(ComponentError::UnsafeArchive(name.into()));
            }
        }
    }
    if out.as_os_str().is_empty() {
        return Err(ComponentError::UnsafeArchive(name.into()));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    use zip::write::SimpleFileOptions;

    fn archive(name: &str, contents: &[u8]) -> Cursor<Vec<u8>> {
        let mut data = Cursor::new(Vec::new());
        {
            let mut writer = zip::ZipWriter::new(&mut data);
            writer.start_file(name, SimpleFileOptions::default()).unwrap();
            std::io::Write::write_all(&mut writer, contents).unwrap();
            writer.finish().unwrap();
        }
        data.set_position(0);
        data
    }

    #[test]
    fn rejects_zip_slip_and_ads() {
        let destination = tempfile_dir();
        assert!(extract_zip(archive("../escape.txt", b"x"), &destination, ArchiveLimits::default()).is_err());
        assert!(extract_zip(archive("file:stream", b"x"), &destination, ArchiveLimits::default()).is_err());
    }

    #[test]
    fn extracts_normal_file() {
        let destination = tempfile_dir();
        extract_zip(
            archive("models/det.onnx", b"ok"),
            &destination,
            ArchiveLimits::default(),
        )
        .unwrap();
        assert_eq!(std::fs::read(destination.join("models/det.onnx")).unwrap(), b"ok");
    }

    fn tempfile_dir() -> PathBuf {
        let path = std::env::temp_dir().join(format!("airsnip-component-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        path
    }
}
