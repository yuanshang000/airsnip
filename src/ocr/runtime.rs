// SPDX-License-Identifier: GPL-3.0-only
//! OCR 运行时解析（ADR 0069 / OCR-01、CMP-07）：组件目录优先，手动路径兼容。

use std::path::{Path, PathBuf};

use crate::component::{ComponentManager, ComponentStatus};
use crate::settings::OcrSettings;

use super::OcrConfig;

/// OCR 运行就绪状态。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OcrRuntimeState {
    Ready(OcrConfig),
    Missing,
    Damaged,
}

/// 手动路径全部填写时检查文件是否齐全；否则读取 `config_dir/components/ocr`。
pub fn resolve_ocr_runtime(config_dir: &Path, settings: &OcrSettings) -> OcrRuntimeState {
    if let Some(config) = manual_config(settings) {
        let all_present = [
            &config.dll_path,
            &config.det_model,
            &config.rec_model,
            &config.dictionary,
        ]
        .iter()
        .all(|path| path.is_file());
        return if all_present {
            OcrRuntimeState::Ready(config)
        } else {
            OcrRuntimeState::Damaged
        };
    }
    let manager = ComponentManager::new(config_dir.join("components").join("ocr"));
    match manager.status() {
        ComponentStatus::Installed { .. } => match manager.ocr_config() {
            Some(config) => OcrRuntimeState::Ready(config),
            None => OcrRuntimeState::Damaged,
        },
        ComponentStatus::Damaged => OcrRuntimeState::Damaged,
        ComponentStatus::NotInstalled => OcrRuntimeState::Missing,
    }
}

fn manual_config(settings: &OcrSettings) -> Option<OcrConfig> {
    Some(OcrConfig {
        dll_path: PathBuf::from(settings.dll_path.as_deref()?),
        det_model: PathBuf::from(settings.det_model.as_deref()?),
        rec_model: PathBuf::from(settings.rec_model.as_deref()?),
        dictionary: PathBuf::from(settings.dictionary.as_deref()?),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(dll: Option<&str>) -> OcrSettings {
        OcrSettings {
            dll_path: dll.map(str::to_string),
            det_model: dll.map(str::to_string),
            rec_model: dll.map(str::to_string),
            dictionary: dll.map(str::to_string),
            ..OcrSettings::default()
        }
    }

    #[test]
    fn empty_config_dir_reports_missing_component() {
        let dir = std::env::temp_dir().join(format!("airsnip-ocr-runtime-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(resolve_ocr_runtime(&dir, &settings(None)), OcrRuntimeState::Missing);
        let missing = dir.join("does-not-exist.dll");
        assert_eq!(
            resolve_ocr_runtime(&dir, &settings(Some(missing.to_str().unwrap()))),
            OcrRuntimeState::Damaged
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
