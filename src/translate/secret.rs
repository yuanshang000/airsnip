// SPDX-License-Identifier: GPL-3.0-only
//! Windows DPAPI 用户范围密钥存储。

use std::path::Path;
use windows::Win32::Foundation::{HLOCAL, LocalFree};
use windows::Win32::Security::Cryptography::{
    CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
};

#[derive(Debug)]
pub enum SecretError {
    Protect(String),
    Unprotect(String),
    InvalidUtf8,
}

pub struct SecretStore;

impl SecretStore {
    pub fn protect(value: &str) -> Result<Vec<u8>, SecretError> {
        let input = value.as_bytes();
        let blob = CRYPT_INTEGER_BLOB {
            cbData: input.len() as u32,
            pbData: input.as_ptr() as *mut u8,
        };
        let mut output = CRYPT_INTEGER_BLOB::default();
        unsafe { CryptProtectData(&blob, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut output) }
            .map_err(|error| SecretError::Protect(error.to_string()))?;
        let bytes = unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec() };
        unsafe {
            LocalFree(Some(HLOCAL(output.pbData.cast())));
        }
        Ok(bytes)
    }

    pub fn unprotect(value: &[u8]) -> Result<String, SecretError> {
        let blob = CRYPT_INTEGER_BLOB {
            cbData: value.len() as u32,
            pbData: value.as_ptr() as *mut u8,
        };
        let mut output = CRYPT_INTEGER_BLOB::default();
        unsafe { CryptUnprotectData(&blob, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut output) }
            .map_err(|error| SecretError::Unprotect(error.to_string()))?;
        let bytes = unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec() };
        unsafe {
            LocalFree(Some(HLOCAL(output.pbData.cast())));
        }
        String::from_utf8(bytes).map_err(|_| SecretError::InvalidUtf8)
    }

    pub fn write_file(path: &Path, value: &str) -> Result<(), SecretError> {
        let encrypted = Self::protect(value)?;
        let temp = path.with_extension("tmp");
        std::fs::write(&temp, encrypted).map_err(|error| SecretError::Protect(error.to_string()))?;
        if let Err(error) = std::fs::rename(&temp, path) {
            let _ = std::fs::remove_file(&temp);
            return Err(SecretError::Protect(error.to_string()));
        }
        Ok(())
    }

    pub fn read_file(path: &Path) -> Result<String, SecretError> {
        let encrypted = std::fs::read(path).map_err(|error| SecretError::Unprotect(error.to_string()))?;
        Self::unprotect(&encrypted)
    }

    /// 独立密文文件路径：`<配置目录>\secrets\translate_api_key.dpapi`。
    pub fn api_key_path(config_dir: &Path) -> std::path::PathBuf {
        config_dir.join("secrets").join("translate_api_key.dpapi")
    }

    /// 读取翻译 API Key；文件缺失、损坏或由其他 Windows 用户加密时返回 None。
    pub fn load_api_key(config_dir: &Path) -> Option<String> {
        Self::read_file(&Self::api_key_path(config_dir))
            .ok()
            .filter(|key| !key.is_empty())
    }

    /// 原子保存翻译 API Key：临时文件 + 原子替换，失败时旧密钥仍可用且不留下半写文件。
    pub fn save_api_key(config_dir: &Path, value: &str) -> Result<(), SecretError> {
        let path = Self::api_key_path(config_dir);
        std::fs::create_dir_all(
            path.parent()
                .ok_or_else(|| SecretError::Protect("invalid secret path".into()))?,
        )
        .map_err(|e| SecretError::Protect(e.to_string()))?;
        if path.exists()
            && std::fs::metadata(&path)
                .map_err(|e| SecretError::Protect(e.to_string()))?
                .permissions()
                .readonly()
        {
            return Err(SecretError::Protect("secret file is read-only".into()));
        }
        let temp = path.with_extension(format!("{}.{}.tmp", std::process::id(), thread_id()));
        let encrypted = Self::protect(value)?;
        std::fs::write(&temp, encrypted).map_err(|e| SecretError::Protect(e.to_string()))?;
        std::fs::rename(&temp, &path).map_err(|e| {
            let _ = std::fs::remove_file(&temp);
            SecretError::Protect(e.to_string())
        })
    }

    /// 清除翻译 API Key 密文文件。
    pub fn clear_api_key(config_dir: &Path) -> Result<(), SecretError> {
        let path = Self::api_key_path(config_dir);
        if path.exists() {
            std::fs::remove_file(path).map_err(|e| SecretError::Unprotect(e.to_string()))?;
        }
        Ok(())
    }
}

fn thread_id() -> String {
    format!("{:?}", std::thread::current().id()).replace(['(', ')', ' '], "")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_dpapi() {
        let encrypted = SecretStore::protect("token").expect("DPAPI protect");
        assert_ne!(encrypted, b"token");
        assert_eq!(SecretStore::unprotect(&encrypted).expect("DPAPI unprotect"), "token");
    }

    #[test]
    fn encrypted_file_round_trip() {
        let path = std::env::temp_dir().join(format!("airsnip-secret-{}.bin", std::process::id()));
        let _ = std::fs::remove_file(&path);
        SecretStore::write_file(&path, "file-token").expect("write encrypted secret");
        assert_ne!(std::fs::read(&path).unwrap(), b"file-token");
        assert_eq!(SecretStore::read_file(&path).unwrap(), "file-token");
        let _ = std::fs::remove_file(path);
    }
}
