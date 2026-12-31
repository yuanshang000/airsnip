// SPDX-License-Identifier: GPL-3.0-only
//! 独立 OCR 组件清单：验签先于字段白名单验证。

use ed25519_dalek::{Signature, VerifyingKey};
use serde::{Deserialize, Serialize};

use super::error::ComponentError;

pub const OCR_COMPONENT_PUBKEY_HEX: &str = "7f772f64493b9d720b89f6895581cde9068c9b260a59e454c84a9ecc6bfbea9d";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelEntry {
    pub name: String,
    pub version: String,
    pub sha256: String,
    pub license: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComponentManifest {
    pub format: u32,
    pub component: String,
    pub version: String,
    pub engine: String,
    pub models: Vec<ModelEntry>,
    pub package_url: String,
    pub package_sha256: String,
    pub signature: String,
}

impl ComponentManifest {
    pub fn payload(&self) -> String {
        let models = self
            .models
            .iter()
            .map(|model| {
                format!(
                    "{}\n{}\n{}\n{}",
                    model.name,
                    model.version,
                    model.sha256.to_ascii_lowercase(),
                    model.license
                )
            })
            .collect::<Vec<_>>()
            .join("\n");
        format!(
            "airsnip-ocr-component-v1\n{}\n{}\n{}\n{}\n{}\n{}",
            self.format,
            self.component,
            self.version,
            self.engine,
            self.package_url,
            format!("{}\n{}", self.package_sha256.to_ascii_lowercase(), models)
        )
    }

    pub fn verify_and_validate(&self) -> Result<(), ComponentError> {
        self.verify_and_validate_with(OCR_COMPONENT_PUBKEY_HEX)
    }

    pub fn verify_and_validate_with(&self, public_key_hex: &str) -> Result<(), ComponentError> {
        self.verify_with(public_key_hex)?;
        if self.format != 1
            || self.component != "ocr"
            || !valid_segment(&self.version)
            || !self.package_url.starts_with("https://")
            || self.package_sha256.len() != 64
            || !self.package_sha256.chars().all(|c| c.is_ascii_hexdigit())
        {
            return Err(ComponentError::InvalidManifest(
                "格式、组件名或 SHA-256 长度不符合要求".into(),
            ));
        }
        let engine = self.engine.to_ascii_lowercase();
        if engine.contains("lite") || engine.contains("indra") {
            return Err(ComponentError::InvalidManifest(
                "禁止使用 lite / Indra 权重或引擎".into(),
            ));
        }
        if self.models.is_empty()
            || self.models.iter().any(|model| {
                model.license != "Apache-2.0"
                    || !valid_segment(&model.name)
                    || !valid_segment(&model.version)
                    || model.sha256.len() != 64
                    || !model.sha256.chars().all(|c| c.is_ascii_hexdigit())
                    || {
                        let name = model.name.to_ascii_lowercase();
                        name.contains("lite") || name.contains("indra")
                    }
            })
        {
            return Err(ComponentError::InvalidManifest(
                "模型必须是 Apache-2.0 且通过白名单校验".into(),
            ));
        }
        Ok(())
    }

    pub fn verify_with(&self, public_key_hex: &str) -> Result<(), ComponentError> {
        let key = decode_hex(public_key_hex).ok_or_else(|| ComponentError::Signature("公钥格式非法".into()))?;
        let key: [u8; 32] = key
            .try_into()
            .map_err(|_| ComponentError::Signature("公钥长度非法".into()))?;
        let key = VerifyingKey::from_bytes(&key).map_err(|error| ComponentError::Signature(error.to_string()))?;
        let signature = decode_hex(&self.signature).ok_or_else(|| ComponentError::Signature("签名格式非法".into()))?;
        let signature: [u8; 64] = signature
            .try_into()
            .map_err(|_| ComponentError::Signature("签名长度非法".into()))?;
        key.verify_strict(self.payload().as_bytes(), &Signature::from_bytes(&signature))
            .map_err(|error| ComponentError::Signature(error.to_string()))
    }
}

pub(crate) fn valid_segment(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 96
        && value != "."
        && value != ".."
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
}

fn decode_hex(value: &str) -> Option<Vec<u8>> {
    if value.len() % 2 != 0 {
        return None;
    }
    value
        .as_bytes()
        .chunks_exact(2)
        .map(|pair| Some((char::from(pair[0]).to_digit(16)? as u8) << 4 | char::from(pair[1]).to_digit(16)? as u8))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    fn manifest() -> ComponentManifest {
        ComponentManifest {
            format: 1,
            component: "ocr".into(),
            version: "5.0.0a18".into(),
            engine: "RapidOCR".into(),
            models: vec![ModelEntry {
                name: "ppocrv6-det".into(),
                version: "6".into(),
                sha256: "a".repeat(64),
                license: "Apache-2.0".into(),
            }],
            package_url: "https://example.invalid/ocr.zip".into(),
            package_sha256: "b".repeat(64),
            signature: String::new(),
        }
    }

    #[test]
    fn signature_is_checked_before_whitelist() {
        let key = SigningKey::from_bytes(&[3; 32]);
        let public = super::super::store::hex(&key.verifying_key().to_bytes());
        let mut value = manifest();
        value.signature = super::super::store::hex(&key.sign(value.payload().as_bytes()).to_bytes());
        value.verify_with(&public).unwrap();
        value.engine = "lite".into();
        assert!(value.verify_and_validate().is_err());
    }

    #[test]
    fn rejects_path_like_version_and_non_https_url() {
        let key = SigningKey::from_bytes(&[4; 32]);
        let public = super::super::store::hex(&key.verifying_key().to_bytes());
        let mut value = manifest();
        value.signature = super::super::store::hex(&key.sign(value.payload().as_bytes()).to_bytes());
        value.version = "../escape".into();
        value.signature = super::super::store::hex(&key.sign(value.payload().as_bytes()).to_bytes());
        assert!(value.verify_and_validate_with(&public).is_err());
        value.version = "5.0.0".into();
        value.package_url = "http://example.invalid/ocr.zip".into();
        value.signature = super::super::store::hex(&key.sign(value.payload().as_bytes()).to_bytes());
        assert!(value.verify_and_validate_with(&public).is_err());
    }
}
