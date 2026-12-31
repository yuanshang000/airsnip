// SPDX-License-Identifier: GPL-3.0-only
//! 组件管理、信任校验、下载与安装规格测试（CMP-01..09）。

use std::collections::HashMap;
use std::io::{Cursor, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use ed25519_dalek::{Signer, SigningKey};
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::component::{
    ArchiveLimits, ComponentError, ComponentManager, ComponentManifest, ComponentStatus, ComponentStore,
    ComponentTransport, DownloadToken, ModelEntry, download_with, extract_zip,
};

use super::support_tests::temp_dir;

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn sha256_hex(data: &[u8]) -> String {
    hex(&Sha256::digest(data))
}

fn key() -> SigningKey {
    SigningKey::from_bytes(&[7u8; 32])
}

fn other_key() -> SigningKey {
    SigningKey::from_bytes(&[8u8; 32])
}

fn pubkey_hex(key: &SigningKey) -> String {
    hex(&key.verifying_key().to_bytes())
}

fn zip_bytes(files: &[(&str, &[u8])], unix_mode: Option<u32>) -> Vec<u8> {
    let mut cursor = Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut cursor);
        for (name, data) in files {
            let mut options = zip::write::SimpleFileOptions::default();
            if let Some(mode) = unix_mode {
                options = options.unix_permissions(mode);
            }
            writer.start_file(*name, options).unwrap();
            writer.write_all(data).unwrap();
        }
        writer.finish().unwrap();
    }
    cursor.into_inner()
}

fn zip_symlink(name: &str, target: &str) -> Vec<u8> {
    let mut cursor = Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut cursor);
        writer
            .add_symlink(name, target, zip::write::SimpleFileOptions::default())
            .unwrap();
        writer.finish().unwrap();
    }
    cursor.into_inner()
}

fn good_package() -> Vec<u8> {
    let files: &[(&str, &[u8])] = &[
        ("rapidocrlite.dll", b"fake dll"),
        ("bin/rapidocrlite.dll", b"fake dll"),
        ("det.onnx", b"det"),
        ("models/det.onnx", b"det"),
        ("rec.onnx", b"rec"),
        ("models/rec.onnx", b"rec"),
        ("dict.txt", b"dict"),
        ("models/dict.txt", b"dict"),
        ("LICENSE", b"Apache-2.0"),
    ];
    zip_bytes(files, None)
}

fn sign(manifest: &mut ComponentManifest, key: &SigningKey) {
    manifest.signature = hex(&key.sign(manifest.payload().as_bytes()).to_bytes());
}

fn manifest(version: &str, package: &[u8]) -> ComponentManifest {
    let mut value = ComponentManifest {
        format: 1,
        component: "ocr".into(),
        version: version.into(),
        engine: "RapidOCR".into(),
        models: vec![ModelEntry {
            name: "ppocrv6-det".into(),
            version: "6".into(),
            sha256: sha256_hex(b"det"),
            license: "Apache-2.0".into(),
        }],
        package_url: format!("https://example.invalid/ocr/{version}.zip"),
        package_sha256: sha256_hex(package),
        signature: String::new(),
    };
    sign(&mut value, &key());
    value
}

#[derive(Serialize)]
struct ModelJson {
    name: String,
    version: String,
    sha256: String,
    license: String,
}

#[derive(Serialize)]
struct ManifestJson {
    format: u32,
    component: String,
    version: String,
    engine: String,
    models: Vec<ModelJson>,
    package_url: String,
    package_sha256: String,
    signature: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    public_key: Option<String>,
}

fn manifest_json(value: &ComponentManifest, embedded_key: Option<&str>) -> Vec<u8> {
    let json = ManifestJson {
        format: value.format,
        component: value.component.clone(),
        version: value.version.clone(),
        engine: value.engine.clone(),
        models: value
            .models
            .iter()
            .map(|model| ModelJson {
                name: model.name.clone(),
                version: model.version.clone(),
                sha256: model.sha256.clone(),
                license: model.license.clone(),
            })
            .collect(),
        package_url: value.package_url.clone(),
        package_sha256: value.package_sha256.clone(),
        signature: value.signature.clone(),
        public_key: embedded_key.map(str::to_string),
    };
    serde_json::to_vec(&json).expect("serialize manifest fixture")
}

struct FakeTransport {
    manifest: Mutex<Vec<u8>>,
    packages: Mutex<HashMap<String, Vec<u8>>>,
    fetch_calls: AtomicUsize,
    download_calls: AtomicUsize,
    fail_download: AtomicBool,
    chunk_size: usize,
}

impl FakeTransport {
    fn new(manifest: Vec<u8>, package: Vec<u8>) -> Self {
        let mut packages = HashMap::new();
        packages.insert("default".to_string(), package);
        Self {
            manifest: Mutex::new(manifest),
            packages: Mutex::new(packages),
            fetch_calls: AtomicUsize::new(0),
            download_calls: AtomicUsize::new(0),
            fail_download: AtomicBool::new(false),
            chunk_size: 4,
        }
    }

    fn set_package(&self, package: Vec<u8>) {
        self.packages.lock().unwrap().insert("default".to_string(), package);
    }

    fn set_fail_download(&self, fail: bool) {
        self.fail_download.store(fail, Ordering::Release);
    }
}

impl ComponentTransport for FakeTransport {
    fn fetch_manifest(&self, _url: &str) -> Result<Vec<u8>, ComponentError> {
        self.fetch_calls.fetch_add(1, Ordering::AcqRel);
        Ok(self.manifest.lock().unwrap().clone())
    }

    fn download_package(
        &self,
        _url: &str,
        token: &DownloadToken,
        on_progress: &mut dyn FnMut(usize, Option<usize>),
    ) -> Result<Vec<u8>, ComponentError> {
        self.download_calls.fetch_add(1, Ordering::AcqRel);
        if self.fail_download.load(Ordering::Acquire) {
            return Err(ComponentError::Download("offline".into()));
        }
        let package = self
            .packages
            .lock()
            .unwrap()
            .get("default")
            .cloned()
            .expect("package fixture");
        let total = package.len();
        let mut received = 0;
        for chunk in package.chunks(self.chunk_size.max(1)) {
            if token.is_cancelled() {
                return Err(ComponentError::Cancelled);
            }
            received += chunk.len();
            on_progress(received, Some(total));
        }
        if token.is_cancelled() {
            return Err(ComponentError::Cancelled);
        }
        Ok(package)
    }
}

fn preset_current(root: &Path, version: &str) {
    std::fs::create_dir_all(root.join(version)).unwrap();
    std::fs::write(root.join(version).join("rapidocrlite.dll"), b"old dll").unwrap();
    std::fs::write(root.join("current"), version).unwrap();
}

fn temp_leftovers(root: &Path) -> Vec<String> {
    std::fs::read_dir(root)
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .filter_map(|entry| entry.file_name().into_string().ok())
                .filter(|name| {
                    name.contains("staging")
                        || name.contains("download")
                        || name.starts_with('.')
                        || name.ends_with(".next")
                })
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn cmp_01_opening_settings_reads_local_state_without_network() {
    let root = temp_dir("cmp01");
    let package = good_package();
    let manifest = manifest("1.0.0", &package);
    let pubkey = pubkey_hex(&key());
    let transport = Arc::new(FakeTransport::new(manifest_json(&manifest, None), package.clone()));
    let manager = ComponentManager::with_transport(root.clone(), transport.clone());
    manager
        .install(&manifest, &package, &pubkey, &mut |_, _| {})
        .expect("prepare installed component");

    assert_eq!(
        manager.status(),
        ComponentStatus::Installed {
            version: "1.0.0".into()
        },
        "打开设置页只读本地 current / 版本目录"
    );
    let license = manager.license_info().expect("许可证信息应可见");
    assert_eq!(license.version, "1.0.0");
    assert_eq!(license.engine, "RapidOCR");
    assert_eq!(license.models.len(), 1);
    assert_eq!(license.models[0].license, "Apache-2.0");
    assert_eq!(transport.fetch_calls.load(Ordering::Acquire), 0, "不得自动获取清单");
    assert_eq!(transport.download_calls.load(Ordering::Acquire), 0, "不得自动下载");
    assert_eq!(manager.network_requests(), 0, "打开设置页不自动联网");
}

#[test]
fn cmp_02_install_success_progress_activation_license_and_release_hook() {
    let root = temp_dir("cmp02");
    let pubkey = pubkey_hex(&key());
    let package_a = good_package();
    let manifest_a = manifest("1.0.0", &package_a);
    let mut package_b_files = good_package();
    package_b_files.extend_from_slice(b"");
    let files: &[(&str, &[u8])] = &[
        ("rapidocrlite.dll", b"new dll"),
        ("det.onnx", b"new det"),
        ("rec.onnx", b"new rec"),
        ("dict.txt", b"new dict"),
        ("LICENSE", b"Apache-2.0"),
    ];
    let package_b = zip_bytes(files, None);
    let manifest_b = manifest("1.1.0", &package_b);
    let transport = Arc::new(FakeTransport::new(manifest_json(&manifest_b, None), package_a.clone()));
    let released = Arc::new(Mutex::new(Vec::new()));
    let release_root = root.clone();
    let release_sink = Arc::clone(&released);
    let manager =
        ComponentManager::with_transport(root.clone(), transport.clone()).with_release_hook(Arc::new(move || {
            let current = std::fs::read_to_string(release_root.join("current")).unwrap_or_default();
            release_sink.lock().unwrap().push(current.trim().to_string());
        }));

    manager
        .install(&manifest_a, &package_a, &pubkey, &mut |_, _| {})
        .expect("install A");
    released.lock().unwrap().clear();

    transport.set_package(package_b.clone());
    let mut progress = Vec::new();
    manager
        .download_and_install(
            &manifest_b,
            &pubkey,
            &DownloadToken::default(),
            &mut |received, total| progress.push((received, total)),
        )
        .expect("install B");

    assert!(!progress.is_empty(), "安装期间应报告下载进度");
    assert!(
        progress.windows(2).all(|pair| pair[1].0 >= pair[0].0),
        "进度必须单调不减：{progress:?}"
    );
    assert_eq!(
        progress.last().copied(),
        Some((package_b.len(), Some(package_b.len()))),
        "完成后应报告完整字节数"
    );
    assert_eq!(
        manager.status(),
        ComponentStatus::Installed {
            version: "1.1.0".into()
        }
    );
    assert!(root.join("1.1.0").is_dir(), "版本目录应存在");
    assert_eq!(std::fs::read_to_string(root.join("current")).unwrap().trim(), "1.1.0");
    assert_eq!(std::fs::read_to_string(root.join("previous")).unwrap().trim(), "1.0.0");
    assert!(root.join("1.0.0").is_dir(), "旧版本应保留为上一版本");
    let license = manager.license_info().expect("新组件许可证");
    assert_eq!(license.version, "1.1.0");
    let config = manager.ocr_config().expect("下一次 OCR 动态路径");
    assert!(config.dll_path.starts_with(root.join("1.1.0")));
    assert!(config.det_model.starts_with(root.join("1.1.0")));
    assert!(config.rec_model.starts_with(root.join("1.1.0")));
    assert!(config.dictionary.starts_with(root.join("1.1.0")));
    for path in [
        &config.dll_path,
        &config.det_model,
        &config.rec_model,
        &config.dictionary,
    ] {
        assert!(path.is_file(), "OCR 路径应指向新活动组件文件：{path:?}");
    }
    let observations = released.lock().unwrap();
    assert!(!observations.is_empty(), "切换活动组件前必须释放旧引擎");
    assert!(
        observations.iter().all(|value| value == "1.0.0"),
        "释放回调应在切换 current 之前调用：{observations:?}"
    );
    assert_eq!(transport.download_calls.load(Ordering::Acquire), 1);
    assert_eq!(
        transport.fetch_calls.load(Ordering::Acquire),
        0,
        "直接安装不隐式检查更新"
    );
}

#[test]
fn cmp_03_manifest_trust_checks_happen_before_download_and_extract() {
    let package = good_package();
    let pubkey_a = pubkey_hex(&key());
    let pubkey_b = pubkey_hex(&other_key());

    let valid = manifest("1.0.0", &package);
    let mut tampered = valid.clone();
    tampered.engine = "RapidOCR-Tampered".into();
    // 保持原签名：字段被改后验签必须失败。
    let mut other_signed = valid.clone();
    sign(&mut other_signed, &other_key());
    let mut embedded = valid.clone();
    sign(&mut embedded, &other_key());

    let mut bad_format = valid.clone();
    bad_format.format = 2;
    sign(&mut bad_format, &key());
    let mut bad_component = valid.clone();
    bad_component.component = "other".into();
    sign(&mut bad_component, &key());
    let mut bad_version = valid.clone();
    bad_version.version = "../escape".into();
    sign(&mut bad_version, &key());
    let mut bad_url = valid.clone();
    bad_url.package_url = "http://example.invalid/ocr.zip".into();
    sign(&mut bad_url, &key());
    let mut bad_sha = valid.clone();
    bad_sha.package_sha256 = "zz".into();
    sign(&mut bad_sha, &key());
    let mut bad_license = valid.clone();
    bad_license.models[0].license = "MIT".into();
    sign(&mut bad_license, &key());
    let mut bad_engine = valid.clone();
    bad_engine.engine = "RapidOCRLite-LITE".into();
    sign(&mut bad_engine, &key());
    let mut bad_model = valid.clone();
    bad_model.models[0].name = "PPOCRv6-Indra".into();
    sign(&mut bad_model, &key());

    let cases: Vec<(&str, Vec<u8>, bool)> = vec![
        ("tampered signature", manifest_json(&tampered, None), true),
        ("other signing key", manifest_json(&other_signed, None), true),
        (
            "embedded different public key is ignored",
            manifest_json(&embedded, Some(&pubkey_b)),
            true,
        ),
        ("format", manifest_json(&bad_format, None), false),
        ("component", manifest_json(&bad_component, None), false),
        ("version path characters", manifest_json(&bad_version, None), false),
        ("non-https package url", manifest_json(&bad_url, None), false),
        ("bad sha256", manifest_json(&bad_sha, None), false),
        ("non-apache license", manifest_json(&bad_license, None), false),
        ("lite engine", manifest_json(&bad_engine, None), false),
        ("indra model", manifest_json(&bad_model, None), false),
    ];

    for (name, json, expect_signature) in cases {
        let root = temp_dir("cmp03");
        preset_current(&root, "A");
        let transport = Arc::new(FakeTransport::new(json, package.clone()));
        let manager = ComponentManager::with_transport(root.clone(), transport.clone());
        let result = manager.check_updates("https://example.invalid/manifest.json", &pubkey_a);
        let error = result.expect_err(name);
        if expect_signature {
            assert!(matches!(error, ComponentError::Signature(_)), "{name}: {error:?}");
        } else {
            assert!(matches!(error, ComponentError::InvalidManifest(_)), "{name}: {error:?}");
        }
        assert_eq!(
            transport.download_calls.load(Ordering::Acquire),
            0,
            "{name}: 验签前不得下载"
        );
        assert_eq!(
            std::fs::read_to_string(root.join("current")).unwrap().trim(),
            "A",
            "{name}: current 不得改变"
        );
        let mut entries: Vec<String> = std::fs::read_dir(&root)
            .unwrap()
            .filter_map(Result::ok)
            .filter_map(|entry| entry.file_name().into_string().ok())
            .collect();
        entries.sort();
        assert_eq!(entries, vec!["A", "current"], "{name}: 不得创建版本目录或暂存目录");
    }
}

#[test]
fn cmp_04_package_hash_failure_network_failure_and_cancel_cleanup() {
    let root = temp_dir("cmp04");
    let store = ComponentStore::new(&root);
    let package = b"abcdef".to_vec();
    let good_sha = sha256_hex(&package);
    let version = "1.0.0";
    let url = "https://example.invalid/ocr/1.0.0.zip";

    let token = DownloadToken::default();
    let mut progress = Vec::new();
    let path = download_with(
        &store,
        version,
        url,
        &good_sha,
        &token,
        &mut |received, total| progress.push((received, total)),
        |emit| {
            emit(b"abc", 3, Some(6))?;
            emit(b"def", 6, Some(6))?;
            Ok(6)
        },
    )
    .expect("valid download");
    assert_eq!(std::fs::read(&path).unwrap(), package);
    assert_eq!(progress, vec![(3, Some(6)), (6, Some(6))], "进度单调且含未知/已知总长");
    std::fs::remove_file(&path).unwrap();

    let mismatched = download_with(
        &store,
        version,
        url,
        &"0".repeat(64),
        &DownloadToken::default(),
        &mut |_, _| {},
        |emit| {
            emit(b"abc", 3, Some(6))?;
            emit(b"def", 6, Some(6))?;
            Ok(6)
        },
    );
    assert!(
        matches!(mismatched, Err(ComponentError::HashMismatch)),
        "{mismatched:?}"
    );
    assert!(
        std::fs::read_dir(&root).unwrap().next().is_none(),
        "哈希不匹配应删除临时包"
    );

    let network = download_with(
        &store,
        version,
        url,
        &good_sha,
        &DownloadToken::default(),
        &mut |_, _| {},
        |emit| {
            emit(b"abc", 3, Some(6))?;
            Err("connection reset".into())
        },
    );
    assert!(matches!(network, Err(ComponentError::Download(_))), "{network:?}");
    assert!(
        std::fs::read_dir(&root).unwrap().next().is_none(),
        "网络失败应清理临时文件"
    );

    let cancel_token = DownloadToken::default();
    let cancel_clone = cancel_token.clone();
    let cancelled = download_with(&store, version, url, &good_sha, &cancel_token, &mut |_, _| {}, |emit| {
        emit(b"abc", 3, Some(6))?;
        cancel_clone.cancel();
        emit(b"def", 6, Some(6))?;
        Ok(6)
    });
    assert!(matches!(cancelled, Err(ComponentError::Cancelled)), "{cancelled:?}");
    assert!(
        std::fs::read_dir(&root).unwrap().next().is_none(),
        "取消应删除不完整文件"
    );

    let retry = download_with(
        &store,
        version,
        url,
        &good_sha,
        &DownloadToken::default(),
        &mut |_, _| {},
        |emit| {
            emit(&package, package.len(), Some(package.len()))?;
            Ok(package.len())
        },
    )
    .expect("取消后可重新下载");
    assert_eq!(std::fs::read(&retry).unwrap(), package);
}

#[test]
fn cmp_05_safe_zip_extraction_rejects_all_unsafe_forms() {
    let limits = ArchiveLimits::default();
    assert_eq!(limits.max_files, 128);
    assert_eq!(limits.max_file_bytes, 256 * 1024 * 1024);
    assert_eq!(limits.max_total_bytes, 512 * 1024 * 1024);

    let cases: Vec<(&str, Vec<u8>)> = vec![
        ("parent traversal", zip_bytes(&[("../escape.txt", b"x")], None)),
        ("absolute path", zip_bytes(&[("/abs.txt", b"x")], None)),
        ("drive prefix", zip_bytes(&[("C:/evil.txt", b"x")], None)),
        ("ADS colon", zip_bytes(&[("file:stream", b"x")], None)),
        ("symlink", zip_symlink("link", "target")),
    ];
    for (name, archive) in cases {
        let dest = temp_dir("cmp05");
        let result = extract_zip(Cursor::new(&archive), &dest, limits);
        assert!(
            matches!(result, Err(ComponentError::UnsafeArchive(_))),
            "{name}: {result:?}"
        );
        assert!(!dest.join("escape.txt").exists(), "{name}: 不得在目标目录外写入");
        assert!(!dest.join("abs.txt").exists() && !dest.join("evil.txt").exists());
    }

    let dest = temp_dir("cmp05-count");
    let files: Vec<(String, &[u8])> = (0..129).map(|i| (format!("f{i}.txt"), b"x" as &[u8])).collect();
    let borrowed: Vec<(&str, &[u8])> = files.iter().map(|(name, data)| (name.as_str(), *data)).collect();
    let too_many = zip_bytes(&borrowed, None);
    assert!(matches!(
        extract_zip(Cursor::new(&too_many), &dest, limits),
        Err(ComponentError::UnsafeArchive(_))
    ));

    let limits = ArchiveLimits {
        max_files: 128,
        max_total_bytes: 10,
        max_file_bytes: 5,
    };
    let dest = temp_dir("cmp05-size");
    let single_too_large = zip_bytes(&[("big.bin", b"123456")], None);
    assert!(
        extract_zip(Cursor::new(&single_too_large), &dest, limits).is_err(),
        "单文件超过上限必须拒绝"
    );
    let total_too_large = zip_bytes(&[("a.bin", b"1234"), ("b.bin", b"1234"), ("c.bin", b"1234")], None);
    let dest = temp_dir("cmp05-total");
    assert!(
        extract_zip(Cursor::new(&total_too_large), &dest, limits).is_err(),
        "总解压量超过上限必须拒绝"
    );

    let mut mismatch = zip_bytes(&[("declared.txt", b"hello")], None);
    // 双字节 patch 到「声明未压缩长度 = 10」，实际只有 5 字节。
    let central = mismatch
        .windows(4)
        .rposition(|window| window == b"PK\x01\x02")
        .expect("central directory header");
    mismatch[22..26].copy_from_slice(&10u32.to_le_bytes());
    mismatch[central + 24..central + 28].copy_from_slice(&10u32.to_le_bytes());
    let dest = temp_dir("cmp05-mismatch");
    assert!(
        extract_zip(Cursor::new(&mismatch), &dest, limits).is_err(),
        "实际长度与 Zip 声明不一致必须拒绝"
    );

    // 整包安装：恶意 Zip 必须拒绝且不留下暂存/版本目录，活动版本不变。
    let root = temp_dir("cmp05-manager");
    preset_current(&root, "A");
    let bad_package = zip_bytes(&[("../escape.txt", b"x")], None);
    let bad_manifest = manifest("B", &bad_package);
    let manager = ComponentManager::new(&root);
    let result = manager.install(&bad_manifest, &bad_package, &pubkey_hex(&key()), &mut |_, _| {});
    assert!(matches!(result, Err(ComponentError::UnsafeArchive(_))), "{result:?}");
    assert_eq!(std::fs::read_to_string(root.join("current")).unwrap().trim(), "A");
    assert!(!root.join("escape.txt").exists(), "不得在目标目录外创建文件");
    assert!(!root.join("B").exists(), "不得写入版本目录");
    assert!(
        temp_leftovers(&root).is_empty(),
        "临时目录应清理：{:?}",
        temp_leftovers(&root)
    );
}

#[test]
fn cmp_06_update_failure_keeps_old_version_and_successful_rollback() {
    let root = temp_dir("cmp06");
    let pubkey = pubkey_hex(&key());
    let package_a = good_package();
    let manifest_a = manifest("A", &package_a);
    let package_b = good_package();
    let mut manifest_b = manifest("B", &package_b);
    manifest_b.models[0].name = "ppocrv6-rec".into();
    sign(&mut manifest_b, &key());
    let manager = ComponentManager::new(&root);
    manager
        .install(&manifest_a, &package_a, &pubkey, &mut |_, _| {})
        .expect("install A");
    let a_files_before: Vec<Vec<u8>> = std::fs::read_dir(root.join("A"))
        .unwrap()
        .filter_map(Result::ok)
        .filter(|entry| entry.path().is_file())
        .map(|entry| std::fs::read(entry.path()).unwrap())
        .collect();

    // 哈希失败：拒绝更新，A 仍活动。
    let hash_fail = manager.install(&manifest_b, b"corrupted package", &pubkey, &mut |_, _| {});
    assert!(matches!(hash_fail, Err(ComponentError::HashMismatch)), "{hash_fail:?}");
    assert_eq!(manager.status(), ComponentStatus::Installed { version: "A".into() });
    assert_eq!(std::fs::read_to_string(root.join("current")).unwrap().trim(), "A");

    // 写版本目录失败：提前占用 B 路径为普通文件，A 必须保持可用。
    std::fs::write(root.join("B"), b"occupied").unwrap();
    let io_fail = manager.install(&manifest_b, &package_b, &pubkey, &mut |_, _| {});
    assert!(io_fail.is_err(), "写版本目录失败应返回错误");
    assert_eq!(manager.status(), ComponentStatus::Installed { version: "A".into() });
    assert_eq!(std::fs::read_to_string(root.join("current")).unwrap().trim(), "A");
    assert!(
        manager
            .ocr_config()
            .is_some_and(|config| config.dll_path.starts_with(root.join("A")))
    );
    assert_eq!(
        std::fs::read_to_string(root.join("A").join("rapidocrlite.dll")).unwrap(),
        "fake dll"
    );
    std::fs::remove_file(root.join("B")).unwrap();

    // 切换 current 失败（只读指针）：不得指向半成品。
    let current = root.join("current");
    let mut permissions = std::fs::metadata(&current).unwrap().permissions();
    permissions.set_readonly(true);
    std::fs::set_permissions(&current, permissions).unwrap();
    let switch_fail = manager.install(&manifest_b, &package_b, &pubkey, &mut |_, _| {});
    let mut permissions = std::fs::metadata(&current).unwrap().permissions();
    permissions.set_readonly(false);
    std::fs::set_permissions(&current, permissions).unwrap();
    assert!(switch_fail.is_err(), "切换 current 失败应返回错误");
    assert_eq!(std::fs::read_to_string(root.join("current")).unwrap().trim(), "A");
    assert_eq!(manager.status(), ComponentStatus::Installed { version: "A".into() });
    let a_files_after: Vec<Vec<u8>> = std::fs::read_dir(root.join("A"))
        .unwrap()
        .filter_map(Result::ok)
        .filter(|entry| entry.path().is_file())
        .map(|entry| std::fs::read(entry.path()).unwrap())
        .collect();
    assert_eq!(a_files_after, a_files_before, "旧版本文件必须保持可用且未被修改");
    assert!(
        temp_leftovers(&root).is_empty(),
        "失败后临时文件应清理：{:?}",
        temp_leftovers(&root)
    );

    // 修复后重试成功；B 为活动版本，A 保留为上一版本。
    manager
        .install(&manifest_b, &package_b, &pubkey, &mut |_, _| {})
        .expect("retry install B");
    assert_eq!(manager.status(), ComponentStatus::Installed { version: "B".into() });
    assert_eq!(std::fs::read_to_string(root.join("current")).unwrap().trim(), "B");
    assert_eq!(std::fs::read_to_string(root.join("previous")).unwrap().trim(), "A");
    assert!(root.join("A").is_dir());

    // 回滚到 A，并把 B 记为上一版本。
    let rolled = manager.rollback().expect("rollback to A");
    assert_eq!(rolled, root.join("A"));
    assert_eq!(manager.status(), ComponentStatus::Installed { version: "A".into() });
    assert_eq!(std::fs::read_to_string(root.join("current")).unwrap().trim(), "A");
    assert_eq!(std::fs::read_to_string(root.join("previous")).unwrap().trim(), "B");
    assert!(root.join("B").is_dir());

    // 没有有效上一版本时返回错误且不改变 current。
    let fresh = temp_dir("cmp06-fresh");
    preset_current(&fresh, "A");
    let fresh_manager = ComponentManager::new(&fresh);
    let error = fresh_manager.rollback().expect_err("no previous version");
    assert!(matches!(error, ComponentError::InvalidManifest(_)), "{error:?}");
    assert_eq!(std::fs::read_to_string(fresh.join("current")).unwrap().trim(), "A");
}

#[test]
fn cmp_07_uninstall_confirm_damaged_status_and_repair() {
    let parent = temp_dir("cmp07");
    let root = parent.join("components").join("ocr");
    let sibling = parent.join("keep.txt");
    std::fs::write(&sibling, b"other user file").unwrap();
    let pubkey = pubkey_hex(&key());
    let package = good_package();
    let manifest = manifest("A", &package);
    let manager = ComponentManager::new(&root);
    manager
        .install(&manifest, &package, &pubkey, &mut |_, _| {})
        .expect("install A");

    assert!(matches!(manager.uninstall_with_confirm(false), Ok(false)));
    assert_eq!(manager.status(), ComponentStatus::Installed { version: "A".into() });
    assert!(root.exists(), "取消确认不得改动文件");

    assert!(matches!(manager.uninstall_with_confirm(true), Ok(true)));
    assert_eq!(manager.status(), ComponentStatus::NotInstalled);
    assert!(manager.ocr_config().is_none(), "下一次 OCR 应报告组件缺失");
    assert!(sibling.is_file(), "卸载不得删除其他用户文件");

    // current 指向不存在目录 → 损坏。
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("current"), "missing").unwrap();
    assert_eq!(manager.status(), ComponentStatus::Damaged);
    assert!(manager.ocr_config().is_none());

    // current 存在但必需文件缺失 → 损坏。
    let broken = temp_dir("cmp07-broken");
    preset_current(&broken, "A");
    let broken_manager = ComponentManager::new(&broken);
    assert_eq!(broken_manager.status(), ComponentStatus::Damaged);

    // 重新安装合法组件后恢复（无需重启）。
    broken_manager
        .install(&manifest, &package, &pubkey, &mut |_, _| {})
        .expect("repair install");
    assert_eq!(
        broken_manager.status(),
        ComponentStatus::Installed { version: "A".into() }
    );
    assert!(broken_manager.ocr_config().is_some());
}

#[test]
fn cmp_08_busy_blocks_all_component_changes_until_ocr_finishes() {
    let root = temp_dir("cmp08");
    let pubkey = pubkey_hex(&key());
    let package_a = good_package();
    let manifest_a = manifest("A", &package_a);
    let package_b = good_package();
    let manifest_b = manifest("B", &package_b);
    let transport = Arc::new(FakeTransport::new(manifest_json(&manifest_b, None), package_b.clone()));
    let hooked = Arc::new(AtomicUsize::new(0));
    let hook_flag = Arc::clone(&hooked);
    let manager =
        ComponentManager::with_transport(root.clone(), transport.clone()).with_release_hook(Arc::new(move || {
            hook_flag.fetch_add(1, Ordering::AcqRel);
        }));
    manager
        .install(&manifest_a, &package_a, &pubkey, &mut |_, _| {})
        .expect("install A");
    let before = std::fs::read_to_string(root.join("current")).unwrap();

    manager.set_busy(true);
    assert!(manager.is_busy());
    let check = manager.check_updates("https://example.invalid/manifest.json", &pubkey);
    assert!(matches!(check, Err(ComponentError::Busy)), "check_updates: {check:?}");
    let install = manager.install(&manifest_b, &package_b, &pubkey, &mut |_, _| {});
    assert!(matches!(install, Err(ComponentError::Busy)), "install: {install:?}");
    let download = manager.download_and_install(&manifest_b, &pubkey, &DownloadToken::default(), &mut |_, _| {});
    assert!(
        matches!(download, Err(ComponentError::Busy)),
        "download_and_install: {download:?}"
    );
    let rollback = manager.rollback();
    assert!(matches!(rollback, Err(ComponentError::Busy)), "rollback: {rollback:?}");
    let uninstall = manager.uninstall();
    assert!(
        matches!(uninstall, Err(ComponentError::Busy)),
        "uninstall: {uninstall:?}"
    );
    let uninstall_confirm = manager.uninstall_with_confirm(true);
    assert!(
        matches!(uninstall_confirm, Err(ComponentError::Busy)),
        "uninstall_with_confirm: {uninstall_confirm:?}"
    );
    assert_eq!(transport.fetch_calls.load(Ordering::Acquire), 0, "忙时不得发起网络请求");
    assert_eq!(transport.download_calls.load(Ordering::Acquire), 0);
    assert_eq!(std::fs::read_to_string(root.join("current")).unwrap(), before);
    assert_eq!(manager.status(), ComponentStatus::Installed { version: "A".into() });
    assert!(!root.join("B").exists(), "忙时不得改动文件");
    assert_eq!(hooked.load(Ordering::Acquire), 0);

    // 识别结束（成功/空结果/错误都会清除忙态）后恢复可用；空闲引擎加载不算忙，切换前释放。
    manager.set_busy(false);
    manager
        .install(&manifest_b, &package_b, &pubkey, &mut |_, _| {})
        .expect("install after idle");
    assert_eq!(manager.status(), ComponentStatus::Installed { version: "B".into() });
    assert!(hooked.load(Ordering::Acquire) >= 1, "组件变更前释放空闲引擎");

    let shared = Arc::new(AtomicBool::new(false));
    let shared_manager = ComponentManager::with_busy_flag(temp_dir("cmp08-shared"), Arc::clone(&shared));
    shared.store(true, Ordering::Release);
    assert!(shared_manager.is_busy(), "OCR 服务共享忙标志");
    let blocked = shared_manager.install(&manifest_b, &package_b, &pubkey, &mut |_, _| {});
    assert!(matches!(blocked, Err(ComponentError::Busy)), "{blocked:?}");
}

#[test]
fn cmp_09_disk_and_io_failures_preserve_active_version_and_cleanup() {
    let root = temp_dir("cmp09");
    let pubkey = pubkey_hex(&key());
    let package_a = good_package();
    let manifest_a = manifest("A", &package_a);
    let package_b = good_package();
    let manifest_b = manifest("B", &package_b);
    let transport = Arc::new(FakeTransport::new(manifest_json(&manifest_b, None), package_b.clone()));
    let manager = ComponentManager::with_transport(root.clone(), transport.clone());
    manager
        .install(&manifest_a, &package_a, &pubkey, &mut |_, _| {})
        .expect("install A");
    let a_dll = std::fs::read(root.join("A").join("rapidocrlite.dll")).unwrap();

    // 写版本目录失败（目标路径被占用）。
    std::fs::write(root.join("B"), b"occupied").unwrap();
    let failed = manager.install(&manifest_b, &package_b, &pubkey, &mut |_, _| {});
    assert!(failed.is_err(), "磁盘/路径错误应返回错误");
    assert_eq!(manager.status(), ComponentStatus::Installed { version: "A".into() });
    assert_eq!(std::fs::read_to_string(root.join("current")).unwrap().trim(), "A");
    assert_eq!(std::fs::read(root.join("A").join("rapidocrlite.dll")).unwrap(), a_dll);
    assert!(temp_leftovers(&root).is_empty(), "失败后临时文件应清理");
    std::fs::remove_file(root.join("B")).unwrap();

    // 下载失败保留旧版，清理临时文件。
    transport.set_fail_download(true);
    let download_failed = manager.download_and_install(&manifest_b, &pubkey, &DownloadToken::default(), &mut |_, _| {});
    assert!(
        matches!(download_failed, Err(ComponentError::Download(_))),
        "{download_failed:?}"
    );
    assert_eq!(manager.status(), ComponentStatus::Installed { version: "A".into() });
    assert_eq!(std::fs::read_to_string(root.join("current")).unwrap().trim(), "A");
    assert!(temp_leftovers(&root).is_empty(), "下载失败后临时文件应清理");

    // 后续重试可成功。
    transport.set_fail_download(false);
    manager
        .download_and_install(&manifest_b, &pubkey, &DownloadToken::default(), &mut |_, _| {})
        .expect("retry install B");
    assert_eq!(manager.status(), ComponentStatus::Installed { version: "B".into() });
    assert_eq!(std::fs::read_to_string(root.join("current")).unwrap().trim(), "B");
    assert_eq!(std::fs::read_to_string(root.join("previous")).unwrap().trim(), "A");
    assert!(root.join("A").join("rapidocrlite.dll").is_file());
}

#[test]
#[ignore = "真实网络：从 GitHub Release 下载并安装 OCR 组件"]
fn cmp_real_github_component_manifest_and_package_download_install() {
    let root = temp_dir("cmp-real-github");
    let url = crate::settings::OcrSettings::default().manifest_url();
    let transport = Arc::new(crate::component::WinHttpComponentTransport);
    let manager = ComponentManager::with_transport(root.clone(), transport);
    let manifest = manager
        .check_updates(&url, crate::component::OCR_COMPONENT_PUBKEY_HEX)
        .expect("真实清单下载并验签应成功")
        .expect("清单应存在");
    assert_eq!(manifest.version, "5.0.0a18");
    let mut progress = Vec::new();
    manager
        .download_and_install(
            &manifest,
            crate::component::OCR_COMPONENT_PUBKEY_HEX,
            &DownloadToken::default(),
            &mut |received, total| progress.push((received, total)),
        )
        .expect("真实组件包下载、哈希校验与安装应成功");
    assert_eq!(
        manager.status(),
        ComponentStatus::Installed {
            version: "5.0.0a18".into()
        }
    );
    let config = manager.ocr_config().expect("安装后应能解析 OCR 路径");
    for path in [
        &config.dll_path,
        &config.det_model,
        &config.rec_model,
        &config.dictionary,
    ] {
        assert!(path.is_file(), "组件文件应存在：{path:?}");
    }
    assert!(!progress.is_empty(), "下载应报告进度");
    let _ = std::fs::remove_dir_all(&root);
}
