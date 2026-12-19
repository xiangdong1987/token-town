//! 构建时读取贡献目录，生成 `OUT_DIR/contrib_table.rs`（`DECOR`、`ICONS` 两张表）。
//!
//! 正式构建读仓库根目录的 `contrib/`；开启 `contrib-fixtures` 时读 `tests/fixtures/contrib/`。
//! 目录不存在或有任何不合规的素材时构建失败：缺目录绝不当作空目录。

use std::fmt::Write as _;
use std::path::PathBuf;

use town_assets::{AssetKind, Entry};

/// `Kind::UnknownDecor` 对外写作 `c-unknown`，这个 id 不能留给贡献素材。
const RESERVED_ID: &str = "unknown";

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

    let entries = match town_assets::load(&dir) {
        Ok(entries) => entries,
        Err(findings) => {
            let mut msg = format!("贡献目录 {} 有不合规的素材：\n", dir.display());
            for f in &findings {
                let _ = writeln!(msg, "  ✗ {}：{}", f.rule, f.message);
                for d in &f.details {
                    let _ = writeln!(msg, "      {d}");
                }
            }
            panic!("{msg}");
        }
    };

    if let Some(e) = entries.iter().find(|e| e.id == RESERVED_ID) {
        panic!(
            "贡献目录 {} 里的 {:?} 素材 id 为「{RESERVED_ID}」：这个 id 保留给未知装饰，请换一个。",
            dir.display(),
            e.kind
        );
    }

    let out = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    std::fs::write(out.join("contrib_table.rs"), table(&entries)).expect("写 contrib_table.rs");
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
