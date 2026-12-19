//! 说明文件与 `contrib/` 目录检查测试：每个测试在临时目录里搭建仓库。

use std::fs;
use std::path::Path;
use std::process::Command;

use town_assets::{
    AssetKind, CheckOptions, CheckResult, Finding, PALETTE, check_all, load, parse_meta,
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
    let (w, h) = kind.size();
    let mut rgba = Vec::new();
    for y in 0..h {
        for x in 0..w {
            let inside = match kind {
                AssetKind::Icon => (8..24).contains(&x) && (8..24).contains(&y),
                AssetKind::Decor => (8..24).contains(&x) && (17..=40).contains(&y),
            };
            if inside {
                let c = PALETTE[shade % 16];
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
    put_icon(dir.path(), "apple", "alice");
    put_decor(dir.path(), "lamp", "alice");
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

// ---- load ----

#[test]
fn load_sorts_and_pairs() {
    let dir = tempfile::tempdir().unwrap();
    let r = dir.path();
    put_decor(r, "lamp", "alice");
    put_icon(r, "pear", "alice");
    put_icon(r, "apple", "bob");
    let entries = load(&r.join("contrib")).unwrap();
    let order: Vec<_> = entries.iter().map(|e| (e.kind, e.id.as_str())).collect();
    assert_eq!(
        order,
        [
            (AssetKind::Icon, "apple"),
            (AssetKind::Icon, "pear"),
            (AssetKind::Decor, "lamp")
        ]
    );
    assert_eq!(entries[0].meta.author, "bob");
    assert!(!entries[0].png.is_empty());
}

#[test]
fn load_without_contrib_dir_is_empty() {
    let dir = tempfile::tempdir().unwrap();
    assert!(load(&dir.path().join("contrib")).unwrap().is_empty());
}

#[test]
fn load_reports_meta_errors_with_file_name() {
    let dir = tempfile::tempdir().unwrap();
    put_icon(dir.path(), "apple", "@bad");
    let errs = load(&dir.path().join("contrib")).unwrap_err();
    assert!(
        errs[0].message.contains("icons/apple.toml"),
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
        "contrib/icons/apple.png",
        &png(AssetKind::Icon, 0),
    );
    let r = check_all(dir.path(), &CheckOptions::default());
    let f = contrib(&r, "pairing");
    assert!(!f.ok && f.details[0].contains("apple.toml"), "{f:?}");
    assert!(load(&dir.path().join("contrib")).is_err());
}

#[test]
fn toml_without_png_fails() {
    let dir = tempfile::tempdir().unwrap();
    put(dir.path(), "contrib/icons/apple.toml", OK_ICON.as_bytes());
    let r = check_all(dir.path(), &CheckOptions::default());
    let f = contrib(&r, "pairing");
    assert!(!f.ok && f.details[0].contains("apple.png"), "{f:?}");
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
    put_icon(dir.path(), "lamp", "alice");
    put_decor(dir.path(), "lamp", "alice");
    let r = check_all(dir.path(), &CheckOptions::default());
    assert!(r.iter().all(|x| x.passed()), "{r:?}");
    assert!(r.iter().any(|x| x.key == "icons/lamp"));
    assert!(r.iter().any(|x| x.key == "decor/lamp"));
}

#[test]
fn stray_files_fail_pairing_but_dotfiles_are_ignored() {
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
    put_icon(dir.path(), "apple", "alice");
    put_decor(dir.path(), "lamp", "alice");
    // 换成画布错误的图，确认图片规则确实被执行。
    put(
        dir.path(),
        "contrib/icons/apple.png",
        &png(AssetKind::Decor, 0),
    );
    let r = check_all(dir.path(), &CheckOptions::default());
    assert!(finding(&r, "icons/apple", "meta").ok);
    assert!(!finding(&r, "icons/apple", "canvas").ok);
    assert!(
        finding(&r, "decor/lamp", "anchor").ok,
        "应把 meta 的 anchor_y 传给 validate"
    );
}

// ---- frozen ----

#[test]
fn frozen_asset_cannot_change_png() {
    let dir = repo_with_icon();
    put(
        dir.path(),
        "contrib/icons/apple.png",
        &png(AssetKind::Icon, 3),
    );
    let r = check_all(dir.path(), &base_opts("v0.0.1"));
    let f = contrib(&r, "frozen");
    assert!(
        !f.ok && f.details[0].contains("contrib/icons/apple.png"),
        "{f:?}"
    );
}

#[test]
fn frozen_asset_cannot_change_author() {
    let dir = repo_with_icon();
    put(
        dir.path(),
        "contrib/icons/apple.toml",
        icon_toml("mallory").as_bytes(),
    );
    let r = check_all(dir.path(), &base_opts("v0.0.1"));
    let f = contrib(&r, "frozen");
    assert!(
        !f.ok && f.details[0].contains("apple.toml") && f.details[0].contains("author"),
        "{f:?}"
    );
}

#[test]
fn frozen_asset_cannot_change_anchor() {
    let dir = repo_with_icon();
    let toml = decor_toml("alice").replace("36", "37");
    put(dir.path(), "contrib/decor/lamp.toml", toml.as_bytes());
    let r = check_all(dir.path(), &base_opts("v0.0.1"));
    let f = contrib(&r, "frozen");
    assert!(
        !f.ok && f.details[0].contains("lamp.toml") && f.details[0].contains("anchor_y"),
        "{f:?}"
    );
}

#[test]
fn frozen_asset_cannot_be_deleted() {
    let dir = repo_with_icon();
    fs::remove_file(dir.path().join("contrib/icons/apple.png")).unwrap();
    fs::remove_file(dir.path().join("contrib/icons/apple.toml")).unwrap();
    let r = check_all(dir.path(), &base_opts("v0.0.1"));
    let f = contrib(&r, "frozen");
    assert!(
        !f.ok && f.details.iter().any(|d| d.contains("apple.png")),
        "{f:?}"
    );
}

#[test]
fn frozen_asset_cannot_be_renamed() {
    let dir = repo_with_icon();
    let c = dir.path().join("contrib/icons");
    fs::rename(c.join("apple.png"), c.join("pear.png")).unwrap();
    fs::rename(c.join("apple.toml"), c.join("pear.toml")).unwrap();
    let r = check_all(dir.path(), &base_opts("v0.0.1"));
    let f = contrib(&r, "frozen");
    assert!(
        !f.ok && f.details.iter().any(|d| d.contains("apple.toml")),
        "{f:?}"
    );
}

#[test]
fn frozen_asset_may_change_titles_and_retire() {
    let dir = repo_with_icon();
    let toml = icon_toml("alice").replace("测试", "新名字") + "retired = true\n";
    put(dir.path(), "contrib/icons/apple.toml", toml.as_bytes());
    let r = check_all(dir.path(), &base_opts("v0.0.1"));
    assert!(contrib(&r, "frozen").ok, "{:?}", contrib(&r, "frozen"));
}

#[test]
fn retired_cannot_be_reverted() {
    let dir = tempfile::tempdir().unwrap();
    put_icon(dir.path(), "apple", "alice");
    let toml = icon_toml("alice") + "retired = true\n";
    put(dir.path(), "contrib/icons/apple.toml", toml.as_bytes());
    commit_tag(dir.path(), "v0.0.1");
    put(
        dir.path(),
        "contrib/icons/apple.toml",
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
    put_icon(dir.path(), "apple", "alice");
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
    // 大小写不敏感；基线里已有的素材（apple、lamp 同为 alice）不受影响
    let r = check_all(dir.path(), &opts("ALICE"));
    assert!(contrib(&r, "pr_author").ok);
    // 基线里已有的别人素材不受影响
    put_icon(dir.path(), "apple", "alice");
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

    put_icon(dir.path(), "apple", "alice");
    let (code, out) = cli(dir.path(), &["check-all", "--json"]);
    assert_eq!(code, 0);
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["contrib"]["passed"], true);
    assert_eq!(v["icons/apple"]["passed"], true);
    assert!(v["icons/apple"]["findings"].as_array().unwrap().len() > 1);
}

#[test]
fn cli_exit_codes() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(cli(dir.path(), &[]).0, 2);
    assert_eq!(cli(dir.path(), &["check", "tree", "x.png"]).0, 2);
    assert_eq!(cli(dir.path(), &["check-all", "--base"]).0, 2);
    put(
        dir.path(),
        "contrib/icons/apple.png",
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
