//! 对 `git` 命令的两个薄封装，用来读取基线（已发布标签）里的素材。

use std::path::Path;
use std::process::Command;

fn run(repo: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(args)
        .output()
        .map_err(|e| format!("无法运行 git：{e}"))?;
    if out.status.success() {
        Ok(out.stdout)
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

/// 拒绝以 `-` 开头的引用名，避免被 git 当成选项。
fn check_ref(base: &str) -> Result<(), String> {
    if base.is_empty() || base.starts_with('-') {
        Err(format!("非法的 git 引用「{base}」"))
    } else {
        Ok(())
    }
}

/// 列出 `base` 下 `dir` 里的全部文件（相对仓库根的路径）。目录不存在时返回空列表；
/// `base` 不存在时返回带说明的错误。
pub fn ls_tree(repo: &Path, base: &str, dir: &str) -> Result<Vec<String>, String> {
    check_ref(base)?;
    let commit = format!("{base}^{{commit}}");
    run(repo, &["rev-parse", "--verify", "--quiet", &commit]).map_err(|_| {
        format!("找不到 git 引用「{base}」，无法与基线比较（CI 需要 fetch-depth: 0 与 tags）")
    })?;
    let out = run(
        repo,
        &["ls-tree", "-r", "-z", "--name-only", &commit, "--", dir],
    )?;
    Ok(String::from_utf8_lossy(&out)
        .split('\0')
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect())
}

/// 读取 `base` 里某个文件的内容；不存在时返回 `None`。
pub fn show(repo: &Path, base: &str, path: &str) -> Option<Vec<u8>> {
    check_ref(base).ok()?;
    run(repo, &["show", &format!("{base}:{path}")]).ok()
}
