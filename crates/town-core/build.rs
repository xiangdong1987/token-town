//! 构建时读取贡献目录，生成 `OUT_DIR/contrib_table.rs`（`DECOR`、`ICONS` 两张表）。
//!
//! 正式构建读仓库根目录的 `contrib/`；开启 `contrib-fixtures` 时读 `tests/fixtures/contrib/`。
//! 目录不存在或有任何不合规的素材时构建失败：缺目录绝不当作空目录。
//! 除目录与说明文件外，每张图片也按 `check-all` 的同一套规则重新检查一遍（`load_checked`），
//! 即使 PR 检查没拦住（或被绕过），不合规的图片也进不了正式构建。

use std::fmt::Write as _;
use std::path::PathBuf;

use town_assets::{AssetKind, Entry, Finding};

fn main() {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let dir = if std::env::var_os("CARGO_FEATURE_CONTRIB_FIXTURES").is_some() {
        manifest.join("tests/fixtures/contrib")
    } else {
        manifest.join("../../contrib")
    };
    println!("cargo:rerun-if-changed={}", dir.display());

    if !dir.is_dir() {
        panic!(
            "贡献目录 {} 不存在。town-core 构建时必须能读到它（Docker 构建请 COPY contrib）。",
            dir.display()
        );
    }

    // load_checked：配对、id（含与内置名字、unknown 重名）、说明文件，外加每张图片的全部规则。
    let entries = town_assets::load_checked(&dir).unwrap_or_else(|findings| fail(&dir, &findings));

    let out = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    std::fs::write(out.join("contrib_table.rs"), table(&entries)).expect("写 contrib_table.rs");
}

/// 列出全部违规后让构建失败。
fn fail(dir: &std::path::Path, findings: &[Finding]) -> ! {
    let mut msg = format!("贡献目录 {} 有不合规的素材：\n", dir.display());
    for f in findings {
        let _ = writeln!(msg, "  ✗ {}：{}", f.rule, f.message);
        for d in &f.details {
            let _ = writeln!(msg, "      {d}");
        }
    }
    panic!("{msg}");
}

/// 生成两张按 id 升序的表，外加对应的 `c-<id>` 字符串表。
fn table(entries: &[Entry]) -> String {
    let mut src = String::from("// 由 build.rs 根据贡献目录生成，请勿手改。\n\n");
    for (kind, name, keys) in [
        (AssetKind::Decor, "DECOR", "DECOR_KEYS"),
        (AssetKind::Icon, "ICONS", "ICON_KEYS"),
    ] {
        // `load` 已按 (kind, id) 排序。
        let items: Vec<&Entry> = entries.iter().filter(|e| e.kind == kind).collect();
        assert!(
            items.len() <= usize::from(u16::MAX),
            "{name} 超过 {} 件，DecorRef/IconRef 的下标放不下",
            u16::MAX
        );
        let _ = writeln!(src, "pub static {name}: &[ContribAsset] = &[");
        for e in &items {
            let m = &e.meta;
            let _ = writeln!(
                src,
                "    ContribAsset {{ id: {:?}, title_zh: {:?}, title_en: {:?}, author: {:?}, anchor_y: {}, retired: {} }},",
                e.id,
                m.title_zh,
                m.title_en,
                m.author,
                m.anchor_y.unwrap_or(0),
                m.retired
            );
        }
        src.push_str("];\n\n");
        let _ = writeln!(src, "static {keys}: &[&str] = &[");
        for e in &items {
            let _ = writeln!(src, "    {:?},", format!("c-{}", e.id));
        }
        src.push_str("];\n\n");
    }
    src
}
