fn main() {
    // v0.4.3：Linux 上的 tauri.linux.conf.json 引用了 AppImage 内置运行时包，
    // 但该二进制包由 scripts/prepare-linux-runtime.sh 在打包前生成、且不进 git。
    // 普通 cargo test / clippy / dev 构建并不需要它；这里只保证资源路径存在，
    // 避免 tauri-build 在 Linux CI 上因缺文件直接失败。真正打 AppImage 前仍须运行
    // prepare 脚本生成真实包（占位文件体积很小，脚本检测到后会自动重建）。
    #[cfg(target_os = "linux")]
    {
        let manifest = std::path::PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
        let resource = manifest
            .join("resources")
            .join("runtime-linux-x64.tar.gz");
        if !resource.exists() {
            if let Some(parent) = resource.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            // 空占位：足以通过构建期资源存在性校验；不参与运行（AppImage 需由真实包替换）。
            let _ = std::fs::write(&resource, b"");
        }
    }
    tauri_build::build()
}
