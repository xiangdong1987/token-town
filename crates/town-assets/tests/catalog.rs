//! 说明文件与 `contrib/` 目录检查测试：每个测试在临时目录里搭建仓库。

use std::fs;
use std::path::Path;
use std::process::Command;

use town_assets::{
    AssetKind, CheckOptions, CheckResult, Finding, PALETTE, check_all, load, load_checked,
    parse_meta,
};

const OK_ICON: &str = r#"
title_zh = "测试"
title_en = "Test"
author = "alice"
license = "CC0-1.0"
model = "claude-x"
"#;

fn decor_toml(author: &str) -> String {
    format!(
        "title_zh = \"测试\"\ntitle_en = \"Test\"\nauthor = \"{author}\"\nlicense = \"CC-BY-4.0\"\nmodel = \"claude-x\"\nanchor_y = 36\n"
    )
}

fn icon_toml(author: &str) -> String {
    OK_ICON.replace("alice", author)
}

fn png(kind: AssetKind, shade: usize) -> Vec<u8> {
    png_rgb(kind, PALETTE[shade % 16])
}

/// 与 `png` 同形状，颜色任意（可以不在调色板里）。
fn png_rgb(kind: AssetKind, c: [u8; 3]) -> Vec<u8> {
    let (w, h) = kind.size();
    let mut rgba = Vec::new();
    for y in 0..h {
        for x in 0..w {
            let inside = match kind {
                AssetKind::Icon => (8..24).contains(&x) && (8..24).contains(&y),
                AssetKind::Decor => (8..24).contains(&x) && (17..=40).contains(&y),
            };
            if inside {
                rgba.extend_from_slice(&[c[0], c[1], c[2], 255]);
            } else {
                rgba.extend_from_slice(&[0, 0, 0, 0]);
            }
        }
    }
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header().unwrap();
    writer.write_image_data(&rgba).unwrap();
    writer.finish().unwrap();
    out
}

fn put(root: &Path, rel: &str, bytes: &[u8]) {
    let p = root.join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, bytes).unwrap();
}

fn put_icon(root: &Path, id: &str, author: &str) {
    put(
        root,
        &format!("contrib/icons/{id}.png"),
        &png(AssetKind::Icon, 0),
    );
    put(
        root,
        &format!("contrib/icons/{id}.toml"),
        icon_toml(author).as_bytes(),
    );
}

fn put_decor(root: &Path, id: &str, author: &str) {
    put(
        root,
        &format!("contrib/decor/{id}.png"),
        &png(AssetKind::Decor, 0),
    );
    put(
        root,
        &format!("contrib/decor/{id}.toml"),
        decor_toml(author).as_bytes(),
    );
}

fn git(root: &Path, args: &[&str]) {
    let st = Command::new("git")
        .arg("-C")
        .arg(root)
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.com",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "tag.gpgsign=false",
        ])
        .args(args)
        .status()
        .unwrap();
    assert!(st.success(), "git {args:?} 失败");
}

/// 提交当前全部文件，并打上标签。
fn commit_tag(root: &Path, tag: &str) {
    if !root.join(".git").exists() {
        git(root, &["init", "-q", "-b", "main"]);
    }
    git(root, &["add", "-A"]);
    git(root, &["commit", "-q", "--allow-empty", "-m", tag]);
    git(root, &["tag", tag]);
}

fn repo_with_icon() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    put_icon(dir.path(), "plum", "alice");
    put_decor(dir.path(), "torch", "alice");
    commit_tag(dir.path(), "v0.0.1");
    dir
}

fn base_opts(base: &str) -> CheckOptions<'_> {
    CheckOptions {
        base: Some(base),
        ..Default::default()
    }
}

fn finding<'a>(results: &'a [CheckResult], key: &str, rule: &str) -> &'a Finding {
    results
        .iter()
        .find(|r| r.key == key)
        .unwrap_or_else(|| panic!("没有键 {key}"))
        .findings
        .iter()
        .find(|f| f.rule == rule)
        .unwrap_or_else(|| panic!("{key} 没有规则 {rule}"))
}

fn contrib<'a>(results: &'a [CheckResult], rule: &str) -> &'a Finding {
    finding(results, "contrib", rule)
}

fn meta_err(kind: AssetKind, toml: &str) -> String {
    let fs = parse_meta(kind, toml).expect_err("应当失败");
    assert!(fs.iter().all(|f| f.rule == "meta" && !f.ok));
    fs.into_iter()
        .map(|f| f.message)
        .collect::<Vec<_>>()
        .join("\n")
}

// ---- parse_meta ----

#[test]
fn parse_meta_accepts_valid_files() {
    let m = parse_meta(AssetKind::Icon, OK_ICON).unwrap();
    assert_eq!(m.author, "alice");
    assert_eq!(m.anchor_y, None);
    assert!(!m.retired);
    let d = parse_meta(AssetKind::Decor, &decor_toml("bob-1")).unwrap();
    assert_eq!(d.anchor_y, Some(36));
}

#[test]
fn parse_meta_rejects_unknown_field() {
    let msg = meta_err(AssetKind::Icon, &format!("{OK_ICON}cost = 1\n"));
    assert!(msg.contains("cost"), "{msg}");
}

#[test]
fn rejects_license_not_listed() {
    let msg = meta_err(AssetKind::Icon, &OK_ICON.replace("CC0-1.0", "MIT"));
    assert!(msg.contains("MIT") || msg.contains("license"), "{msg}");
}

#[test]
fn rejects_title_over_12_chars() {
    let long = "一二三四五六七八九十一二三";
    let msg = meta_err(AssetKind::Icon, &OK_ICON.replace("测试", long));
    assert!(msg.contains("title_zh"), "{msg}");
    let msg = meta_err(AssetKind::Icon, &OK_ICON.replace("\"Test\"", "\"\""));
    assert!(msg.contains("title_en"), "{msg}");
    // 恰好 12 个字可以
    assert!(parse_meta(AssetKind::Icon, &OK_ICON.replace("测试", &long[..36])).is_ok());
}

#[test]
fn icon_meta_must_not_have_anchor() {
    let msg = meta_err(AssetKind::Icon, &format!("{OK_ICON}anchor_y = 36\n"));
    assert!(msg.contains("anchor_y"), "{msg}");
}

#[test]
fn decor_meta_requires_anchor() {
    let msg = meta_err(AssetKind::Decor, OK_ICON);
    assert!(msg.contains("anchor_y"), "{msg}");
    let msg = meta_err(AssetKind::Decor, &format!("{OK_ICON}anchor_y = 50\n"));
    assert!(msg.contains("33"), "{msg}");
}

#[test]
fn rejects_empty_author_or_model() {
    let msg = meta_err(AssetKind::Icon, &OK_ICON.replace("alice", ""));
    assert!(msg.contains("author"), "{msg}");
    let msg = meta_err(AssetKind::Icon, &OK_ICON.replace("claude-x", "  "));
    assert!(msg.contains("model"), "{msg}");
}

#[test]
fn rejects_author_with_at_sign() {
    let msg = meta_err(AssetKind::Icon, &OK_ICON.replace("alice", "@alice"));
    assert!(msg.contains("author"), "{msg}");
    let msg = meta_err(AssetKind::Icon, &OK_ICON.replace("alice", &"a".repeat(40)));
    assert!(msg.contains("author"), "{msg}");
}

#[test]
fn rejects_model_over_100_chars() {
    let msg = meta_err(
        AssetKind::Icon,
        &OK_ICON.replace("claude-x", &"m".repeat(101)),
    );
    assert!(msg.contains("model") && msg.contains("100"), "{msg}");
    assert!(
        parse_meta(
            AssetKind::Icon,
            &OK_ICON.replace("claude-x", &"m".repeat(100))
        )
        .is_ok()
    );
}

#[test]
fn rejects_control_and_format_characters() {
    // TOML 基本字符串里的 \uXXXX 转义：零宽空格、双向覆盖、响铃、换行、BOM
    for (field, from, bad) in [
        ("title_zh", "测试", r"测\u200B试"),
        ("title_en", "\"Test\"", r#""Te\u202Est""#),
        ("model", "claude-x", r"claude\u0007x"),
        ("title_zh", "测试", r"测\n试"),
        ("model", "claude-x", r"\uFEFFclaude"),
    ] {
        let msg = meta_err(AssetKind::Icon, &OK_ICON.replacen(from, bad, 1));
        assert!(
            msg.contains(field) && msg.contains("控制字符"),
            "{field} 含 {bad} 应失败：{msg}"
        );
    }
}

// ---- load ----

#[test]
fn load_sorts_and_pairs() {
    let dir = tempfile::tempdir().unwrap();
    let r = dir.path();
    put_decor(r, "torch", "alice");
    put_icon(r, "pear", "alice");
    put_icon(r, "fig", "bob");
    let entries = load(&r.join("contrib")).unwrap();
    let order: Vec<_> = entries.iter().map(|e| (e.kind, e.id.as_str())).collect();
    assert_eq!(
        order,
        [
            (AssetKind::Icon, "fig"),
            (AssetKind::Icon, "pear"),
            (AssetKind::Decor, "torch")
        ]
    );
    assert_eq!(entries[0].meta.author, "bob");
    assert!(!entries[0].png.is_empty());
}

#[test]
fn load_checked_also_runs_image_rules() {
    let dir = tempfile::tempdir().unwrap();
    put_icon(dir.path(), "plum", "alice");
    put_decor(dir.path(), "torch", "alice");
    let contrib = dir.path().join("contrib");
    assert_eq!(load_checked(&contrib).unwrap(), load(&contrib).unwrap());

    // 图标画布放进装饰，再加一处调色板外的颜色：load 只看配对与说明文件，照样通过
    put(
        dir.path(),
        "contrib/decor/torch.png",
        &png(AssetKind::Icon, 0),
    );
    put(
        dir.path(),
        "contrib/icons/plum.png",
        &png_rgb(AssetKind::Icon, [1, 2, 3]),
    );
    assert!(load(&contrib).is_ok());
    let errs = load_checked(&contrib).unwrap_err();
    let msgs: Vec<_> = errs.iter().map(|f| (f.rule, f.message.as_str())).collect();
    assert!(
        errs.iter()
            .any(|f| f.rule == "canvas" && f.message.starts_with("decor/torch.png")),
        "{msgs:?}"
    );
    assert!(
        errs.iter()
            .any(|f| f.rule == "palette" && f.message.starts_with("icons/plum.png")),
        "{msgs:?}"
    );
    assert!(errs.iter().all(|f| !f.ok));
}

#[test]
fn load_without_contrib_dir_is_empty() {
    let dir = tempfile::tempdir().unwrap();
    assert!(load(&dir.path().join("contrib")).unwrap().is_empty());
}

#[test]
fn load_reports_meta_errors_with_file_name() {
    let dir = tempfile::tempdir().unwrap();
    put_icon(dir.path(), "plum", "@bad");
    let errs = load(&dir.path().join("contrib")).unwrap_err();
    assert!(
        errs[0].message.contains("icons/plum.toml"),
        "{}",
        errs[0].message
    );
}

// ---- 目录级规则 ----

#[test]
fn png_without_toml_fails() {
    let dir = tempfile::tempdir().unwrap();
    put(
        dir.path(),
        "contrib/icons/plum.png",
        &png(AssetKind::Icon, 0),
    );
    let r = check_all(dir.path(), &CheckOptions::default());
    let f = contrib(&r, "pairing");
    assert!(!f.ok && f.details[0].contains("plum.toml"), "{f:?}");
    assert!(load(&dir.path().join("contrib")).is_err());
}

#[test]
fn toml_without_png_fails() {
    let dir = tempfile::tempdir().unwrap();
    put(dir.path(), "contrib/icons/plum.toml", OK_ICON.as_bytes());
    let r = check_all(dir.path(), &CheckOptions::default());
    let f = contrib(&r, "pairing");
    assert!(!f.ok && f.details[0].contains("plum.png"), "{f:?}");
}

#[test]
fn bad_id_fails() {
    for id in ["Ab", "a", &"a".repeat(25), "1abc", "ab_c"] {
        let dir = tempfile::tempdir().unwrap();
        put_icon(dir.path(), id, "alice");
        let r = check_all(dir.path(), &CheckOptions::default());
        let f = contrib(&r, "id");
        assert!(!f.ok, "id {id} 应当失败");
    }
}

#[test]
fn same_id_in_icons_and_decor_is_allowed() {
    let dir = tempfile::tempdir().unwrap();
    put_icon(dir.path(), "torch", "alice");
    put_decor(dir.path(), "torch", "alice");
    let r = check_all(dir.path(), &CheckOptions::default());
    assert!(r.iter().all(|x| x.passed()), "{r:?}");
    assert!(r.iter().any(|x| x.key == "icons/torch"));
    assert!(r.iter().any(|x| x.key == "decor/torch"));
}

#[test]
fn stray_files_fail_pairing_but_gitkeep_is_ignored() {
    let dir = tempfile::tempdir().unwrap();
    put(dir.path(), "contrib/icons/.gitkeep", b"");
    put(dir.path(), "contrib/icons/notes.txt", b"x");
    let r = check_all(dir.path(), &CheckOptions::default());
    let f = contrib(&r, "pairing");
    assert!(
        !f.ok && f.details.len() == 1 && f.details[0].contains("notes.txt"),
        "{f:?}"
    );
}

#[test]
fn check_all_runs_image_rules_per_asset() {
    let dir = tempfile::tempdir().unwrap();
    put_icon(dir.path(), "plum", "alice");
    put_decor(dir.path(), "torch", "alice");
    // 换成画布错误的图，确认图片规则确实被执行。
    put(
        dir.path(),
        "contrib/icons/plum.png",
        &png(AssetKind::Decor, 0),
    );
    let r = check_all(dir.path(), &CheckOptions::default());
    assert!(finding(&r, "icons/plum", "meta").ok);
    assert!(!finding(&r, "icons/plum", "canvas").ok);
    assert!(
        finding(&r, "decor/torch", "anchor").ok,
        "应把 meta 的 anchor_y 传给 validate"
    );
}

#[test]
fn builtin_icon_names_are_reserved() {
    for id in ["lantern", "book", "gift", "coffee", "unknown"] {
        let dir = tempfile::tempdir().unwrap();
        put_icon(dir.path(), id, "alice");
        let r = check_all(dir.path(), &CheckOptions::default());
        let f = contrib(&r, "id");
        assert!(
            !f.ok && f.details.len() == 1 && f.details[0].contains(&format!("「{id}」")),
            "图标 id {id} 应当失败：{f:?}"
        );
        assert!(load(&dir.path().join("contrib")).is_err(), "{id}");
    }
}

#[test]
fn builtin_decor_names_are_reserved() {
    for id in ["lamp", "home", "lifebuoy", "unknown"] {
        let dir = tempfile::tempdir().unwrap();
        put_decor(dir.path(), id, "alice");
        let r = check_all(dir.path(), &CheckOptions::default());
        let f = contrib(&r, "id");
        assert!(
            !f.ok && f.details.len() == 1 && f.details[0].contains(&format!("「{id}」")),
            "装饰 id {id} 应当失败：{f:?}"
        );
        assert!(load(&dir.path().join("contrib")).is_err(), "{id}");
    }
}

#[test]
fn builtin_name_of_the_other_kind_is_allowed() {
    // 图标里没有 windmill，装饰里没有 lantern：跨种类不算重名
    let dir = tempfile::tempdir().unwrap();
    put_icon(dir.path(), "windmill", "alice");
    put_decor(dir.path(), "lantern", "alice");
    let r = check_all(dir.path(), &CheckOptions::default());
    assert!(r.iter().all(|x| x.passed()), "{r:?}");
}

#[test]
fn hidden_files_other_than_gitkeep_fail_pairing() {
    let dir = tempfile::tempdir().unwrap();
    put_icon(dir.path(), "plum", "alice");
    put(dir.path(), "contrib/icons/.gitkeep", b"");
    put(dir.path(), "contrib/decor/.gitkeep", b"");
    let r = check_all(dir.path(), &CheckOptions::default());
    assert!(contrib(&r, "pairing").ok, "{:?}", contrib(&r, "pairing"));

    put(dir.path(), "contrib/icons/.x.toml", OK_ICON.as_bytes());
    put(
        dir.path(),
        "contrib/decor/.hidden.png",
        &png(AssetKind::Decor, 0),
    );
    let r = check_all(dir.path(), &CheckOptions::default());
    let f = contrib(&r, "pairing");
    assert!(!f.ok && f.details.len() == 2, "{f:?}");
    assert!(
        f.details.iter().any(|d| d.contains("icons/.x.toml")),
        "{f:?}"
    );
    assert!(
        f.details.iter().any(|d| d.contains("decor/.hidden.png")),
        "{f:?}"
    );
    assert!(load(&dir.path().join("contrib")).is_err());
}

#[test]
fn os_junk_files_are_ignored_in_kind_dirs_and_at_root() {
    let dir = tempfile::tempdir().unwrap();
    put_icon(dir.path(), "test-star", "alice");
    put_decor(dir.path(), "torch", "alice");
    for rel in [
        "contrib/.DS_Store",
        "contrib/._README.md",
        "contrib/Thumbs.db",
        "contrib/desktop.ini",
        "contrib/icons/.DS_Store",
        "contrib/icons/._test-star.png",
        "contrib/icons/Thumbs.db",
        "contrib/icons/desktop.ini",
        "contrib/decor/.DS_Store",
        "contrib/decor/._torch.toml",
    ] {
        put(dir.path(), rel, b"\x00\x05\x16\x07junk");
    }
    let r = check_all(dir.path(), &CheckOptions::default());
    assert!(r.iter().all(|x| x.passed()), "{r:?}");
    // 杂项文件不算素材：只有两件真素材
    assert_eq!(r.iter().filter(|x| x.key != "contrib").count(), 2, "{r:?}");
    let entries = load(&dir.path().join("contrib")).expect("应当通过");
    assert_eq!(entries.len(), 2);
    assert!(load_checked(&dir.path().join("contrib")).is_ok());
}

#[test]
fn junk_and_gitkeep_names_are_skipped_only_as_regular_files() {
    // 目录用了杂项文件或 .gitkeep 的名字：不能借此藏进未检查的文件
    let dir = tempfile::tempdir().unwrap();
    put_icon(dir.path(), "plum", "alice");
    put(dir.path(), "contrib/icons/Thumbs.db/huge.bin", b"x");
    put(dir.path(), "contrib/decor/.gitkeep/x.png", b"x");
    put(dir.path(), "contrib/._stash/x.png", b"x");
    let r = check_all(dir.path(), &CheckOptions::default());
    let f = contrib(&r, "pairing");
    assert!(!f.ok && f.details.len() == 3, "{f:?}");
    for name in ["icons/Thumbs.db", "decor/.gitkeep", "contrib/._stash"] {
        assert!(f.details.iter().any(|d| d.contains(name)), "{name}：{f:?}");
    }
    assert!(load(&dir.path().join("contrib")).is_err());
}

#[cfg(unix)]
#[test]
fn symlinked_junk_name_fails_pairing() {
    let dir = tempfile::tempdir().unwrap();
    put_icon(dir.path(), "plum", "alice");
    let real = dir.path().join("real.bin");
    fs::write(&real, b"x").unwrap();
    std::os::unix::fs::symlink(&real, dir.path().join("contrib/icons/.DS_Store")).unwrap();
    std::os::unix::fs::symlink(&real, dir.path().join("contrib/desktop.ini")).unwrap();
    let r = check_all(dir.path(), &CheckOptions::default());
    let f = contrib(&r, "pairing");
    assert!(!f.ok && f.details.len() == 2, "{f:?}");
    for name in ["icons/.DS_Store", "contrib/desktop.ini"] {
        assert!(f.details.iter().any(|d| d.contains(name)), "{name}：{f:?}");
    }
}

#[test]
fn os_junk_names_never_count_as_assets() {
    // 只有 ._plum.png，没有 plum.png：plum.toml 仍然缺图，不能拿杂项文件凑数。
    let dir = tempfile::tempdir().unwrap();
    put(
        dir.path(),
        "contrib/icons/._plum.png",
        &png(AssetKind::Icon, 0),
    );
    put(dir.path(), "contrib/icons/plum.toml", OK_ICON.as_bytes());
    let r = check_all(dir.path(), &CheckOptions::default());
    let f = contrib(&r, "pairing");
    assert!(
        !f.ok && f.details.len() == 1 && f.details[0].contains("plum.toml 缺少对应的 plum.png"),
        "{f:?}"
    );
    assert!(
        !r.iter()
            .any(|x| x.key == "icons/plum" || x.key == "icons/._plum")
    );
    assert!(load(&dir.path().join("contrib")).is_err());

    // 名字只是相像的文件照旧报错：大小写不同、带后缀、目录里的同名之外的隐藏文件。
    let dir = tempfile::tempdir().unwrap();
    put_icon(dir.path(), "plum", "alice");
    for rel in [
        "contrib/icons/.DS_Store.png",
        "contrib/icons/thumbs.db",
        "contrib/icons/Desktop.ini",
        "contrib/.hidden.png",
    ] {
        put(dir.path(), rel, b"x");
    }
    let r = check_all(dir.path(), &CheckOptions::default());
    let f = contrib(&r, "pairing");
    assert!(!f.ok && f.details.len() == 4, "{f:?}");
}

#[test]
fn unexpected_entries_under_contrib_fail_pairing() {
    let dir = tempfile::tempdir().unwrap();
    put_icon(dir.path(), "plum", "alice");
    for ok in ["palette.hex", "README.md", "PROMPT.md", ".gitkeep"] {
        put(dir.path(), &format!("contrib/{ok}"), b"x");
    }
    let r = check_all(dir.path(), &CheckOptions::default());
    assert!(contrib(&r, "pairing").ok, "{:?}", contrib(&r, "pairing"));

    put(dir.path(), "contrib/notes.txt", b"x");
    put(dir.path(), "contrib/sounds/a.ogg", b"x");
    put(dir.path(), "contrib/.env", b"x");
    let r = check_all(dir.path(), &CheckOptions::default());
    let f = contrib(&r, "pairing");
    assert!(!f.ok && f.details.len() == 3, "{f:?}");
    for name in ["contrib/notes.txt", "contrib/sounds", "contrib/.env"] {
        assert!(f.details.iter().any(|d| d.contains(name)), "{name}：{f:?}");
    }
}

#[cfg(unix)]
#[test]
fn symlinked_png_fails_pairing() {
    let dir = tempfile::tempdir().unwrap();
    put_icon(dir.path(), "plum", "alice");
    let real = dir.path().join("real.png");
    fs::write(&real, png(AssetKind::Icon, 0)).unwrap();
    let link = dir.path().join("contrib/icons/plum.png");
    fs::remove_file(&link).unwrap();
    std::os::unix::fs::symlink(&real, &link).unwrap();
    let r = check_all(dir.path(), &CheckOptions::default());
    let f = contrib(&r, "pairing");
    assert!(
        !f.ok && f.details.iter().any(|d| d.contains("icons/plum.png")),
        "{f:?}"
    );
    assert!(load(&dir.path().join("contrib")).is_err());
}

#[cfg(unix)]
#[test]
fn symlinked_kind_dir_fails_pairing() {
    let dir = tempfile::tempdir().unwrap();
    put_icon(dir.path(), "plum", "alice");
    let elsewhere = dir.path().join("elsewhere");
    fs::rename(dir.path().join("contrib/icons"), &elsewhere).unwrap();
    std::os::unix::fs::symlink(&elsewhere, dir.path().join("contrib/icons")).unwrap();
    let r = check_all(dir.path(), &CheckOptions::default());
    let f = contrib(&r, "pairing");
    assert!(
        !f.ok && f.details.iter().any(|d| d.contains("contrib/icons")),
        "{f:?}"
    );
    assert!(load(&dir.path().join("contrib")).is_err());
}

#[cfg(unix)]
#[test]
fn frozen_asset_replaced_by_symlink_fails() {
    let dir = repo_with_icon();
    // 链接指向同样的字节：跟随链接比较会误判为“没改动”
    let real = dir.path().join("real.png");
    fs::copy(dir.path().join("contrib/icons/plum.png"), &real).unwrap();
    let link = dir.path().join("contrib/icons/plum.png");
    fs::remove_file(&link).unwrap();
    std::os::unix::fs::symlink(&real, &link).unwrap();
    let r = check_all(dir.path(), &base_opts("v0.0.1"));
    let f = contrib(&r, "frozen");
    assert!(
        !f.ok
            && f.details
                .iter()
                .any(|d| d.contains("contrib/icons/plum.png")),
        "{f:?}"
    );
    assert!(!contrib(&r, "pairing").ok);
}

// ---- frozen ----

#[test]
fn frozen_asset_cannot_change_png() {
    let dir = repo_with_icon();
    put(
        dir.path(),
        "contrib/icons/plum.png",
        &png(AssetKind::Icon, 3),
    );
    let r = check_all(dir.path(), &base_opts("v0.0.1"));
    let f = contrib(&r, "frozen");
    assert!(
        !f.ok && f.details[0].contains("contrib/icons/plum.png"),
        "{f:?}"
    );
}

#[test]
fn frozen_asset_cannot_change_author() {
    let dir = repo_with_icon();
    put(
        dir.path(),
        "contrib/icons/plum.toml",
        icon_toml("mallory").as_bytes(),
    );
    let r = check_all(dir.path(), &base_opts("v0.0.1"));
    let f = contrib(&r, "frozen");
    assert!(
        !f.ok && f.details[0].contains("plum.toml") && f.details[0].contains("author"),
        "{f:?}"
    );
}

#[test]
fn frozen_asset_cannot_change_anchor() {
    let dir = repo_with_icon();
    let toml = decor_toml("alice").replace("36", "37");
    put(dir.path(), "contrib/decor/torch.toml", toml.as_bytes());
    let r = check_all(dir.path(), &base_opts("v0.0.1"));
    let f = contrib(&r, "frozen");
    assert!(
        !f.ok && f.details[0].contains("torch.toml") && f.details[0].contains("anchor_y"),
        "{f:?}"
    );
}

#[test]
fn frozen_asset_cannot_be_deleted() {
    let dir = repo_with_icon();
    fs::remove_file(dir.path().join("contrib/icons/plum.png")).unwrap();
    fs::remove_file(dir.path().join("contrib/icons/plum.toml")).unwrap();
    let r = check_all(dir.path(), &base_opts("v0.0.1"));
    let f = contrib(&r, "frozen");
    assert!(
        !f.ok && f.details.iter().any(|d| d.contains("plum.png")),
        "{f:?}"
    );
}

#[test]
fn os_junk_in_release_is_not_frozen() {
    // 万一系统杂项文件被提交进了发布版本，它也不是素材：删掉它不算改动已发布素材。
    let dir = tempfile::tempdir().unwrap();
    put_icon(dir.path(), "plum", "alice");
    put(dir.path(), "contrib/icons/._plum.png", b"junk");
    put(dir.path(), "contrib/icons/.DS_Store", b"junk");
    commit_tag(dir.path(), "v0.0.1");
    fs::remove_file(dir.path().join("contrib/icons/._plum.png")).unwrap();
    fs::remove_file(dir.path().join("contrib/icons/.DS_Store")).unwrap();
    let r = check_all(dir.path(), &base_opts("v0.0.1"));
    assert!(contrib(&r, "frozen").ok, "{:?}", contrib(&r, "frozen"));
}

#[test]
fn frozen_asset_cannot_be_renamed() {
    let dir = repo_with_icon();
    let c = dir.path().join("contrib/icons");
    fs::rename(c.join("plum.png"), c.join("pear.png")).unwrap();
    fs::rename(c.join("plum.toml"), c.join("pear.toml")).unwrap();
    let r = check_all(dir.path(), &base_opts("v0.0.1"));
    let f = contrib(&r, "frozen");
    assert!(
        !f.ok && f.details.iter().any(|d| d.contains("plum.toml")),
        "{f:?}"
    );
}

#[test]
fn frozen_asset_may_change_titles_and_retire() {
    let dir = repo_with_icon();
    let toml = icon_toml("alice").replace("测试", "新名字") + "retired = true\n";
    put(dir.path(), "contrib/icons/plum.toml", toml.as_bytes());
    let r = check_all(dir.path(), &base_opts("v0.0.1"));
    assert!(contrib(&r, "frozen").ok, "{:?}", contrib(&r, "frozen"));
}

#[test]
fn retired_cannot_be_reverted() {
    let dir = tempfile::tempdir().unwrap();
    put_icon(dir.path(), "plum", "alice");
    let toml = icon_toml("alice") + "retired = true\n";
    put(dir.path(), "contrib/icons/plum.toml", toml.as_bytes());
    commit_tag(dir.path(), "v0.0.1");
    put(
        dir.path(),
        "contrib/icons/plum.toml",
        icon_toml("alice").as_bytes(),
    );
    let r = check_all(dir.path(), &base_opts("v0.0.1"));
    let f = contrib(&r, "frozen");
    assert!(!f.ok && f.details[0].contains("retired"), "{f:?}");
}

#[test]
fn unreleased_asset_is_free_to_change() {
    let dir = repo_with_icon();
    put_icon(dir.path(), "pear", "alice");
    commit_tag(dir.path(), "v0.0.2");
    // 相对 v0.0.1 新增的素材随便改
    put(
        dir.path(),
        "contrib/icons/pear.png",
        &png(AssetKind::Icon, 5),
    );
    put(
        dir.path(),
        "contrib/icons/pear.toml",
        icon_toml("bob").as_bytes(),
    );
    let r = check_all(dir.path(), &base_opts("v0.0.1"));
    assert!(contrib(&r, "frozen").ok);
}

#[test]
fn base_without_contrib_dir_passes() {
    let dir = tempfile::tempdir().unwrap();
    put(dir.path(), "README.md", b"hi");
    commit_tag(dir.path(), "v0.0.1");
    put_icon(dir.path(), "plum", "alice");
    let r = check_all(dir.path(), &base_opts("v0.0.1"));
    assert!(contrib(&r, "frozen").ok);
}

#[test]
fn unknown_base_fails_frozen_with_explanation() {
    let dir = repo_with_icon();
    let r = check_all(dir.path(), &base_opts("v9.9.9"));
    let f = contrib(&r, "frozen");
    assert!(!f.ok && f.message.contains("v9.9.9"), "{f:?}");
}

// ---- pr_author ----

#[test]
fn new_asset_author_must_match_pr_author() {
    let dir = repo_with_icon();
    put_icon(dir.path(), "pear", "alice");
    let opts = |a| CheckOptions {
        base: Some("v0.0.1"),
        pr_base: Some("v0.0.1"),
        pr_author: Some(a),
    };
    let r = check_all(dir.path(), &opts("Bob"));
    let f = contrib(&r, "pr_author");
    assert!(!f.ok && f.details[0].contains("icons/pear"), "{f:?}");
    // 大小写不敏感；基线里已有的素材（plum、torch 同为 alice）不受影响
    let r = check_all(dir.path(), &opts("ALICE"));
    assert!(contrib(&r, "pr_author").ok);
    // 基线里已有的别人素材不受影响
    put_icon(dir.path(), "plum", "alice");
    let r = check_all(dir.path(), &opts("alice"));
    assert!(contrib(&r, "pr_author").ok);
    let r = check_all(dir.path(), &opts("bob"));
    assert_eq!(
        contrib(&r, "pr_author").details.len(),
        1,
        "只有 pear 是新增的"
    );
}

#[test]
fn pr_author_without_pr_base_treats_everything_as_new() {
    let dir = repo_with_icon();
    let r = check_all(
        dir.path(),
        &CheckOptions {
            pr_author: Some("bob"),
            ..Default::default()
        },
    );
    assert_eq!(contrib(&r, "pr_author").details.len(), 2);
}

#[test]
fn merged_but_unreleased_asset_by_someone_else_is_not_checked_for_pr_author() {
    let dir = repo_with_icon();
    // carol 的素材已合并进主分支，但还没发布（不在 v0.0.1 里）
    put_icon(dir.path(), "pear", "carol");
    commit_tag(dir.path(), "merged-main");
    let r = check_all(
        dir.path(),
        &CheckOptions {
            base: Some("v0.0.1"),
            pr_base: Some("merged-main"),
            pr_author: Some("alice"),
        },
    );
    assert!(
        contrib(&r, "pr_author").ok,
        "{:?}",
        contrib(&r, "pr_author")
    );
    assert!(contrib(&r, "frozen").ok);
    // 若不告诉它 PR 目标分支，carol 的素材会被当成新增而失败
    let r = check_all(
        dir.path(),
        &CheckOptions {
            pr_author: Some("alice"),
            ..Default::default()
        },
    );
    assert!(!contrib(&r, "pr_author").ok);
}

/// carol 的 pear 已合并进主分支（`merged-main`）但未发布；返回以 `who` 身份检查的结果。
fn unreleased_pear_by_carol() -> tempfile::TempDir {
    let dir = repo_with_icon();
    put_icon(dir.path(), "pear", "carol");
    commit_tag(dir.path(), "merged-main");
    dir
}

fn check_as(dir: &Path, who: &str) -> Vec<CheckResult> {
    check_all(
        dir,
        &CheckOptions {
            base: Some("v0.0.1"),
            pr_base: Some("merged-main"),
            pr_author: Some(who),
        },
    )
}

#[test]
fn third_party_cannot_change_unreleased_png() {
    let dir = unreleased_pear_by_carol();
    put(
        dir.path(),
        "contrib/icons/pear.png",
        &png(AssetKind::Icon, 4),
    );
    let r = check_as(dir.path(), "alice");
    let f = contrib(&r, "pr_author");
    assert!(
        !f.ok && f.details.len() == 1 && f.details[0].contains("icons/pear"),
        "{f:?}"
    );
}

#[test]
fn third_party_cannot_take_over_unreleased_author() {
    let dir = unreleased_pear_by_carol();
    put(
        dir.path(),
        "contrib/icons/pear.toml",
        icon_toml("alice").as_bytes(),
    );
    let r = check_as(dir.path(), "alice");
    let f = contrib(&r, "pr_author");
    assert!(
        !f.ok && f.details.len() == 1 && f.details[0].contains("carol"),
        "{f:?}"
    );
}

#[test]
fn original_author_may_change_own_unreleased_png() {
    let dir = unreleased_pear_by_carol();
    put(
        dir.path(),
        "contrib/icons/pear.png",
        &png(AssetKind::Icon, 4),
    );
    let r = check_as(dir.path(), "Carol");
    assert!(
        contrib(&r, "pr_author").ok,
        "{:?}",
        contrib(&r, "pr_author")
    );
}

#[test]
fn anyone_may_edit_unreleased_titles() {
    let dir = unreleased_pear_by_carol();
    let toml = icon_toml("carol").replace("测试", "梨子");
    put(dir.path(), "contrib/icons/pear.toml", toml.as_bytes());
    let r = check_as(dir.path(), "alice");
    assert!(
        contrib(&r, "pr_author").ok,
        "{:?}",
        contrib(&r, "pr_author")
    );
}

// ---- 命令行 ----

fn cli(dir: &Path, args: &[&str]) -> (i32, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_town-assets"))
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    (
        out.status.code().unwrap(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
    )
}

#[test]
fn cli_check_all_empty_and_json() {
    let dir = tempfile::tempdir().unwrap();
    let (code, out) = cli(dir.path(), &["check-all"]);
    assert_eq!(code, 0);
    assert!(out.contains("contrib：0 件素材，全部通过"), "{out}");

    put_icon(dir.path(), "plum", "alice");
    let (code, out) = cli(dir.path(), &["check-all", "--json"]);
    assert_eq!(code, 0);
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["contrib"]["passed"], true);
    assert_eq!(v["icons/plum"]["passed"], true);
    assert!(v["icons/plum"]["findings"].as_array().unwrap().len() > 1);
}

#[test]
fn cli_exit_codes() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(cli(dir.path(), &[]).0, 2);
    assert_eq!(cli(dir.path(), &["check", "tree", "x.png"]).0, 2);
    assert_eq!(cli(dir.path(), &["check-all", "--base"]).0, 2);
    put(
        dir.path(),
        "contrib/icons/plum.png",
        &png(AssetKind::Icon, 0),
    );
    assert_eq!(cli(dir.path(), &["check-all"]).0, 1);

    let png_path = dir.path().join("a.png");
    fs::write(&png_path, png(AssetKind::Icon, 0)).unwrap();
    let toml_path = dir.path().join("a.toml");
    fs::write(&toml_path, OK_ICON).unwrap();
    let (code, out) = cli(
        dir.path(),
        &[
            "check",
            "icon",
            png_path.to_str().unwrap(),
            "--meta",
            toml_path.to_str().unwrap(),
            "--preview",
            "out.png",
        ],
    );
    assert_eq!(code, 0, "{out}");
    let (code, _) = cli(
        dir.path(),
        &["check", "decor", png_path.to_str().unwrap(), "--json"],
    );
    assert_eq!(code, 1, "图标图放进装饰应失败");
}

#[test]
fn cli_check_rejects_builtin_name_from_contrib_path() {
    let dir = tempfile::tempdir().unwrap();
    put_icon(dir.path(), "lantern", "alice");
    put_icon(dir.path(), "plum", "alice");
    let run = |id: &str| {
        cli(
            dir.path(),
            &[
                "check",
                "icon",
                &format!("contrib/icons/{id}.png"),
                "--meta",
                &format!("contrib/icons/{id}.toml"),
            ],
        )
    };
    let (code, out) = run("lantern");
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("「lantern」"), "{out}");
    let (code, out) = run("plum");
    assert_eq!(code, 0, "{out}");
}
