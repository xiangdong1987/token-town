//! `town-assets` 命令行：本地检查单张素材，或检查整个 `contrib/` 目录（CI 用）。

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use town_assets::{
    AssetKind, CheckOptions, Finding, check_all, check_asset, id_finding, load, parse_meta,
    preview, results_to_json,
};

const USAGE: &str = "\
用法：
  town-assets check <icon|decor> <png> [--meta <toml>] [--preview <out.png>] [--json]
  town-assets check-all [--base <ref>] [--pr-base <ref>] [--pr-author <login>] [--json] [--previews <dir>]";

fn usage_error(msg: &str) -> ExitCode {
    eprintln!("{msg}\n\n{USAGE}");
    ExitCode::from(2)
}

/// 取选项的值；缺值时返回 `Err`。
fn value(args: &mut impl Iterator<Item = String>, flag: &str) -> Result<String, String> {
    args.next().ok_or_else(|| format!("{flag} 需要一个参数"))
}

fn print_findings(findings: &[Finding]) {
    for f in findings {
        println!(
            "  {} {}：{}",
            if f.ok { "✓" } else { "✗" },
            f.rule,
            f.message
        );
        for d in &f.details {
            println!("      - {d}");
        }
        if f.details.len() < f.total {
            println!("      …… 另有 {} 条未列出", f.total - f.details.len());
        }
    }
}

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some("check") => check(args),
        Some("check-all") => check_all_cmd(args),
        Some("-h" | "--help") => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        _ => usage_error("缺少或未知的子命令"),
    }
}

fn check(mut args: impl Iterator<Item = String>) -> ExitCode {
    let Some(kind) = args.next() else {
        return usage_error("缺少素材种类");
    };
    let kind: AssetKind = match kind.parse() {
        Ok(k) => k,
        Err(e) => return usage_error(&e),
    };
    let Some(png_path) = args.next() else {
        return usage_error("缺少 PNG 文件路径");
    };
    let (mut meta_path, mut preview_path, mut json) = (None, None, false);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--meta" => match value(&mut args, "--meta") {
                Ok(v) => meta_path = Some(v),
                Err(e) => return usage_error(&e),
            },
            "--preview" => match value(&mut args, "--preview") {
                Ok(v) => preview_path = Some(v),
                Err(e) => return usage_error(&e),
            },
            "--json" => json = true,
            other => return usage_error(&format!("未知参数「{other}」")),
        }
    }

    let png = match std::fs::read(&png_path) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("无法读取 {png_path}：{e}");
            return ExitCode::from(2);
        }
    };
    let meta = match &meta_path {
        None => None,
        Some(p) => match std::fs::read_to_string(p) {
            Ok(t) => Some(parse_meta(kind, &t)),
            Err(e) => {
                eprintln!("无法读取 {p}：{e}");
                return ExitCode::from(2);
            }
        },
    };
    let mut report = check_asset(
        kind,
        &png,
        meta.as_ref().map(|m| m.as_ref().map_err(Clone::clone)),
    );
    if let Some(id) = contrib_id(kind, Path::new(&png_path)) {
        report.findings.push(id_finding(kind, &id));
    }

    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&report.to_json()).expect("JSON 序列化")
        );
    } else {
        print_findings(&report.findings);
        println!(
            "{}",
            if report.passed() {
                "全部通过"
            } else {
                "未通过"
            }
        );
    }
    if let Some(out) = &preview_path {
        let anchor = meta
            .as_ref()
            .and_then(|m| m.as_ref().ok())
            .and_then(|m| m.anchor_y);
        match preview::render(kind, &png, anchor) {
            Some(bytes) => match std::fs::write(out, bytes) {
                Ok(()) => eprintln!("预览图已写入 {out}"),
                Err(e) => {
                    eprintln!("无法写入 {out}：{e}");
                    return ExitCode::from(2);
                }
            },
            None => eprintln!("图片无法解码或画布尺寸不对，未生成预览图"),
        }
    }
    if report.passed() {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}

/// PNG 放在 `contrib/<icons|decor>/<id>.png` 这样的位置时，从文件名取出 id；
/// 其他位置（草稿、临时文件）不知道将来的 id，返回 `None`。
fn contrib_id(kind: AssetKind, png: &Path) -> Option<String> {
    let dir = png.parent()?;
    let group = match kind {
        AssetKind::Icon => "icons",
        AssetKind::Decor => "decor",
    };
    let in_contrib = dir.file_name()? == group && dir.parent()?.file_name()? == "contrib";
    (in_contrib && png.extension()? == "png")
        .then(|| png.file_stem()?.to_str().map(str::to_string))?
}

/// 从当前目录向上找含 `contrib/palette.hex` 的仓库根；找不到就用当前目录。
fn repo_root() -> PathBuf {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    cwd.ancestors()
        .find(|d| d.join("contrib/palette.hex").is_file())
        .unwrap_or(Path::new(&cwd))
        .to_path_buf()
}

/// 为 `contrib/` 里每件素材写 `<dir>/<icons|decor>-<id>.png`；目录读不出来时不写（检查结果会报错）。
fn write_previews(root: &Path, dir: &Path) -> Result<(), String> {
    let Ok(entries) = load(&root.join("contrib")) else {
        return Ok(());
    };
    std::fs::create_dir_all(dir).map_err(|e| format!("无法创建 {}：{e}", dir.display()))?;
    for e in entries {
        let Some(bytes) = preview::render(e.kind, &e.png, e.meta.anchor_y) else {
            continue;
        };
        let group = match e.kind {
            AssetKind::Icon => "icons",
            AssetKind::Decor => "decor",
        };
        let path = dir.join(format!("{group}-{}.png", e.id));
        std::fs::write(&path, bytes).map_err(|e| format!("无法写入 {}：{e}", path.display()))?;
    }
    Ok(())
}

fn check_all_cmd(mut args: impl Iterator<Item = String>) -> ExitCode {
    let (mut base, mut pr_base, mut pr_author, mut json) = (None, None, None, false);
    let mut previews_dir = None;
    while let Some(a) = args.next() {
        let slot = match a.as_str() {
            "--base" => &mut base,
            "--pr-base" => &mut pr_base,
            "--pr-author" => &mut pr_author,
            "--json" => {
                json = true;
                continue;
            }
            "--previews" => {
                match value(&mut args, "--previews") {
                    Ok(v) => previews_dir = Some(v),
                    Err(e) => return usage_error(&e),
                }
                continue;
            }
            other => return usage_error(&format!("未知参数「{other}」")),
        };
        match value(&mut args, &a) {
            Ok(v) => *slot = Some(v),
            Err(e) => return usage_error(&e),
        }
    }

    let opts = CheckOptions {
        base: base.as_deref(),
        pr_author: pr_author.as_deref(),
        pr_base: pr_base.as_deref(),
    };
    let root = repo_root();
    let results = check_all(&root, &opts);
    if let Some(dir) = &previews_dir
        && let Err(e) = write_previews(&root, Path::new(dir))
    {
        eprintln!("{e}");
        return ExitCode::from(2);
    }
    let ok = results.iter().all(|r| r.passed());

    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&results_to_json(&results)).expect("JSON 序列化")
        );
    } else if ok {
        println!("contrib：{} 件素材，全部通过", results.len() - 1);
    } else {
        for r in results.iter().filter(|r| !r.passed()) {
            println!("{}：", r.key);
            print_findings(&r.findings);
        }
        let failed = results.iter().filter(|r| !r.passed()).count();
        println!("contrib：{} 项未通过", failed);
    }
    if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}
