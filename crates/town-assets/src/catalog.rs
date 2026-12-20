//! `contrib/` 目录：读取、配对、编号、与基线比较（`frozen`）、PR 署名（`pr_author`）。

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde_json::{Map, Value, json};

use crate::{
    AssetKind, Finding, Meta, RESERVED_DECOR_IDS, RESERVED_ICON_IDS, RESERVED_UNKNOWN_ID, Report,
    git, parse_meta, validate,
};

/// 一件已通过解析的贡献素材。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub kind: AssetKind,
    pub id: String,
    pub meta: Meta,
    pub png: Vec<u8>,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct CheckOptions<'a> {
    /// 已发布版本标签：相对它，已发布的素材不得改动（`frozen`）。
    pub base: Option<&'a str>,
    /// PR 作者的 GitHub 登录名：PR 新增素材的 `author` 必须与之一致。
    pub pr_author: Option<&'a str>,
    /// PR 的目标分支：在它上面已存在的素材不算 PR 新增。缺省时所有素材都算新增。
    pub pr_base: Option<&'a str>,
}

/// `check_all` 的一项结果：键为 `contrib`、`icons/<id>` 或 `decor/<id>`。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckResult {
    pub key: String,
    pub findings: Vec<Finding>,
}

impl CheckResult {
    pub fn passed(&self) -> bool {
        self.findings.iter().all(|f| f.ok)
    }

    pub fn to_json(&self) -> Value {
        json!({
            "passed": self.passed(),
            "findings": self.findings.iter().map(finding_json).collect::<Vec<_>>(),
        })
    }
}

fn finding_json(f: &Finding) -> Value {
    json!({
        "rule": f.rule,
        "ok": f.ok,
        "message": f.message,
        "details": f.details,
        "total": f.total,
    })
}

/// `check_all` 结果整体转成以键为索引的 JSON 对象。
pub fn results_to_json(results: &[CheckResult]) -> Value {
    let mut map = Map::new();
    for r in results {
        map.insert(r.key.clone(), r.to_json());
    }
    Value::Object(map)
}

fn dir_name(kind: AssetKind) -> &'static str {
    match kind {
        AssetKind::Icon => "icons",
        AssetKind::Decor => "decor",
    }
}

const KINDS: [AssetKind; 2] = [AssetKind::Icon, AssetKind::Decor];

/// `[a-z][a-z0-9-]{2,23}`
fn valid_id(id: &str) -> bool {
    let b = id.as_bytes();
    (3..=24).contains(&b.len())
        && b[0].is_ascii_lowercase()
        && b.iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-')
}

/// id 不合法或与内置名字冲突时返回说明（不含文件名前缀）；合法返回 `None`。
fn id_problem(kind: AssetKind, id: &str) -> Option<String> {
    if !valid_id(id) {
        return Some(format!("id「{id}」不合法，须匹配 [a-z][a-z0-9-]{{2,23}}"));
    }
    if id == RESERVED_UNKNOWN_ID {
        return Some(format!(
            "id「{id}」是保留字（留给已不存在的贡献装饰），请换一个"
        ));
    }
    let (builtins, what) = match kind {
        AssetKind::Icon => (RESERVED_ICON_IDS, "内置商品图标"),
        AssetKind::Decor => (RESERVED_DECOR_IDS, "内置建筑或装饰"),
    };
    builtins
        .contains(&id)
        .then(|| format!("id「{id}」与{what}重名，请换一个"))
}

/// 单件素材的 `id` 规则（供 `check` 命令在知道 id 时使用）。
pub fn id_finding(kind: AssetKind, id: &str) -> Finding {
    match id_problem(kind, id) {
        None => Finding::pass("id", format!("id「{id}」合法，且不与内置名字冲突")),
        Some(problem) => Finding::fail("id", problem),
    }
}

/// `contrib/` 根目录下允许出现的条目（`icons/`、`decor/` 另行检查是否为目录）。
const ROOT_FILES: [&str; 4] = ["palette.hex", "README.md", "PROMPT.md", ".gitkeep"];

/// 唯一允许的隐藏文件。
const GITKEEP: &str = ".gitkeep";

/// 操作系统自己生成的元数据文件（macOS Finder 的 `.DS_Store`、AppleDouble `._*`，
/// Windows 的 `Thumbs.db`、`desktop.ini`）：素材目录与 `contrib/` 根目录里一律静默跳过，
/// 既不算素材也不报错——仅限普通文件，同名的目录或符号链接照常报错。
/// 名字必须完全一致（`._` 只看前缀），其余隐藏文件照旧报错。
fn is_os_junk(name: &str) -> bool {
    matches!(name, ".DS_Store" | "Thumbs.db" | "desktop.ini") || name.starts_with("._")
}

/// 不跟随符号链接，判断是不是普通文件。
fn is_regular_file(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_file())
}

/// `contrib/` 根目录：只许有素材目录与几份说明文件；素材目录必须是真目录（不是链接）。
fn check_root(contrib: &Path, pairing: &mut Vec<String>) {
    let Ok(rd) = std::fs::read_dir(contrib) else {
        return;
    };
    let mut names: Vec<String> = rd
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    for name in names {
        let path = contrib.join(&name);
        // 只有普通文件才按杂项跳过；同名的目录或链接照常报错，免得借名字藏进未检查的文件
        if is_os_junk(&name) && is_regular_file(&path) {
            continue;
        }
        let ft = std::fs::symlink_metadata(&path).map(|m| m.file_type());
        if KINDS.iter().any(|k| dir_name(*k) == name) {
            if !ft.is_ok_and(|t| t.is_dir()) {
                pairing.push(format!(
                    "contrib/{name} 必须是普通目录（不能是符号链接或文件）"
                ));
            }
        } else if !ROOT_FILES.contains(&name.as_str()) {
            pairing.push(format!(
                "contrib/{name} 多余：contrib/ 下只允许 icons/、decor/、palette.hex、README.md、PROMPT.md"
            ));
        } else if !ft.is_ok_and(|t| t.is_file()) {
            pairing.push(format!(
                "contrib/{name} 必须是普通文件（不能是符号链接或目录）"
            ));
        }
    }
}

#[derive(Default)]
struct Slot {
    png: Option<Vec<u8>>,
    toml: Option<String>,
}

struct Asset {
    kind: AssetKind,
    id: String,
    png: Vec<u8>,
    meta: Result<Meta, Vec<Finding>>,
}

struct Scan {
    /// `pairing`、`id`、`unique` 三条目录级 finding。
    dir_findings: Vec<Finding>,
    assets: Vec<Asset>,
}

fn summarize(rule: &'static str, ok_msg: &str, fail_msg: &str, bad: Vec<String>) -> Finding {
    if bad.is_empty() {
        Finding::pass(rule, ok_msg)
    } else {
        Finding::fail_with(rule, format!("{fail_msg}（{} 处）", bad.len()), bad)
    }
}

fn scan(contrib: &Path) -> Scan {
    let mut slots: BTreeMap<(AssetKind, String), Slot> = BTreeMap::new();
    let mut bad_ids = Vec::new();
    let mut pairing = Vec::new();
    check_root(contrib, &mut pairing);

    for kind in KINDS {
        let dir = contrib.join(dir_name(kind));
        if !std::fs::symlink_metadata(&dir).is_ok_and(|m| m.file_type().is_dir()) {
            continue; // 目录不存在等同于没有素材；是链接或文件时 check_root 已报错
        }
        let Ok(rd) = std::fs::read_dir(&dir) else {
            pairing.push(format!("contrib/{} 无法读取", dir_name(kind)));
            continue;
        };
        let mut names: Vec<_> = rd.flatten().collect();
        names.sort_by_key(|e| e.file_name());
        for e in names {
            let name = e.file_name().to_string_lossy().into_owned();
            let label = format!("{}/{name}", dir_name(kind));
            // 只有普通文件才跳过；同名的目录或链接落到下面的报错
            if (name == GITKEEP || is_os_junk(&name)) && is_regular_file(&e.path()) {
                continue;
            }
            if name.starts_with('.') {
                pairing.push(format!("{label} 多余：隐藏文件只允许 {GITKEEP}"));
                continue;
            }
            if !is_regular_file(&e.path()) {
                pairing.push(format!("{label} 不是普通文件（不能是符号链接或目录）"));
                continue;
            }
            let Some((id, ext)) = name.rsplit_once('.') else {
                pairing.push(format!("{label} 多余：只允许 .png 和 .toml"));
                continue;
            };
            if ext != "png" && ext != "toml" {
                pairing.push(format!("{label} 多余：只允许 .png 和 .toml"));
                continue;
            }
            if let Some(problem) = id_problem(kind, id) {
                // 同一 id 的 .png 与 .toml 只报一次
                let entry = format!("{}/{id} 的 {problem}", dir_name(kind));
                if !bad_ids.contains(&entry) {
                    bad_ids.push(entry);
                }
                continue;
            }
            let slot = slots.entry((kind, id.to_string())).or_default();
            let read = if ext == "png" {
                std::fs::read(e.path()).map(|b| slot.png = Some(b))
            } else {
                std::fs::read_to_string(e.path()).map(|s| slot.toml = Some(s))
            };
            if let Err(err) = read {
                pairing.push(format!("{label} 无法读取：{err}"));
            }
        }
    }

    let mut assets = Vec::new();
    let mut seen = BTreeSet::new();
    let mut dup = Vec::new();
    for ((kind, id), slot) in slots {
        let label = format!("{}/{id}", dir_name(kind));
        match (slot.png, slot.toml) {
            (Some(png), Some(toml)) => {
                if !seen.insert((kind, id.clone())) {
                    dup.push(format!("{label} 重复"));
                }
                assets.push(Asset {
                    kind,
                    meta: parse_meta(kind, &toml),
                    id,
                    png,
                });
            }
            (Some(_), None) => pairing.push(format!("{label}.png 缺少对应的 {id}.toml")),
            (None, Some(_)) => pairing.push(format!("{label}.toml 缺少对应的 {id}.png")),
            (None, None) => {} // 读取失败，已记录
        }
    }

    Scan {
        dir_findings: vec![
            summarize(
                "pairing",
                "每张 PNG 都有说明文件，反之亦然",
                "PNG 与说明文件没有一一对应",
                pairing,
            ),
            summarize(
                "id",
                "id 全部合法，且不与内置名字冲突",
                "有不合法或与内置名字冲突的 id",
                bad_ids,
            ),
            summarize("unique", "同一种类内 id 唯一", "id 重复", dup),
        ],
        assets,
    }
}

/// 读取 `contrib/` 下全部素材，按 `(kind, id)` 排序（先图标后装饰，id 升序）。
/// 只做解析与配对，不检查图片；任何违规都返回 `Err`。
pub fn load(contrib_dir: &Path) -> Result<Vec<Entry>, Vec<Finding>> {
    let scan = scan(contrib_dir);
    let mut errors: Vec<Finding> = scan.dir_findings.into_iter().filter(|f| !f.ok).collect();
    let mut entries = Vec::new();
    for a in scan.assets {
        match a.meta {
            Ok(meta) => entries.push(Entry {
                kind: a.kind,
                id: a.id,
                meta,
                png: a.png,
            }),
            Err(fs) => errors.extend(fs.into_iter().map(|mut f| {
                f.message = format!("{}/{}.toml：{}", dir_name(a.kind), a.id, f.message);
                f
            })),
        }
    }
    if errors.is_empty() {
        Ok(entries)
    } else {
        Err(errors)
    }
}

/// `load` 之后再对每件素材跑一遍图片规则（与 `check_all` 相同，含 `anchor_y`）。
/// 构建时用它：PR 检查没拦住的不合规图片也进不了正式构建。
/// 图片违规的 `message` 以 `<icons|decor>/<id>.png：` 开头。
pub fn load_checked(contrib_dir: &Path) -> Result<Vec<Entry>, Vec<Finding>> {
    let entries = load(contrib_dir)?;
    let errors: Vec<Finding> = entries
        .iter()
        .flat_map(|e| {
            let label = format!("{}/{}.png", dir_name(e.kind), e.id);
            check_asset(e.kind, &e.png, Some(Ok(&e.meta)))
                .findings
                .into_iter()
                .filter(|f| !f.ok)
                .map(move |mut f| {
                    f.message = format!("{label}：{}", f.message);
                    f
                })
        })
        .collect();
    if errors.is_empty() {
        Ok(entries)
    } else {
        Err(errors)
    }
}

fn is_asset_file(path: &str) -> bool {
    let parts: Vec<&str> = path.split('/').collect();
    parts.len() == 3
        && parts[0] == "contrib"
        && (parts[1] == "icons" || parts[1] == "decor")
        && !is_os_junk(parts[2])
        && (path.ends_with(".png") || path.ends_with(".toml"))
}

const EDITABLE_KEYS: [&str; 3] = ["title_zh", "title_en", "retired"];

/// 说明文件相对基线的违规：除标题与 `retired` 外不得改动，`retired` 只能 false → true。
fn meta_changes(old: &str, new: &str) -> Vec<String> {
    let (Ok(mut old), Ok(mut new)) = (old.parse::<toml::Table>(), new.parse::<toml::Table>())
    else {
        return vec!["说明文件无法解析".to_string()];
    };
    let was_retired = old
        .get("retired")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let is_retired = new
        .get("retired")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    for k in EDITABLE_KEYS {
        old.remove(k);
        new.remove(k);
    }
    let keys: BTreeSet<_> = old.keys().chain(new.keys()).cloned().collect();
    let mut bad: Vec<String> = keys
        .into_iter()
        .filter(|k| old.get(k) != new.get(k))
        .map(|k| format!("字段 {k} 被修改"))
        .collect();
    if was_retired && !is_retired {
        bad.push("retired 不能从 true 改回 false".to_string());
    }
    bad
}

fn check_frozen(repo: &Path, base: &str) -> Finding {
    let files = match git::ls_tree(repo, base, "contrib") {
        Ok(f) => f,
        Err(e) => return Finding::fail("frozen", e),
    };
    let mut bad = Vec::new();
    for path in files.iter().filter(|p| is_asset_file(p)) {
        let full = repo.join(path);
        if std::fs::symlink_metadata(&full).is_err() {
            bad.push(format!("{path}：已发布的素材不能删除或改名"));
            continue;
        }
        if !is_regular_file(&full) {
            bad.push(format!("{path}：不是普通文件（不能是符号链接或目录）"));
            continue;
        }
        let Ok(current) = std::fs::read(&full) else {
            bad.push(format!("{path}：无法读取"));
            continue;
        };
        let Some(old) = git::show(repo, base, path) else {
            continue;
        };
        if path.ends_with(".png") {
            if current != old {
                bad.push(format!("{path}：已发布的图片不能修改"));
            }
        } else {
            let old = String::from_utf8_lossy(&old);
            let new = String::from_utf8_lossy(&current);
            bad.extend(
                meta_changes(&old, &new)
                    .into_iter()
                    .map(|m| format!("{path}：已发布的素材 {m}")),
            );
        }
    }
    summarize(
        "frozen",
        &format!("已发布素材相对 {base} 没有被改动"),
        &format!("已发布素材相对 {base} 被改动"),
        bad,
    )
}

/// 说明文件文本里的 `author`；解析不了或没有时返回空串。
fn author_of(toml: &str) -> String {
    toml.parse::<toml::Table>()
        .ok()
        .and_then(|t| t.get("author")?.as_str().map(str::to_string))
        .unwrap_or_default()
}

/// PR 署名规则：
/// - PR 新增的素材，`author` 必须是 PR 作者；
/// - 目标分支上已有（已合并、可能未发布）的素材，若图片或 `author` 有改动，
///   原作者与新作者都必须是 PR 作者——只能改自己的素材，也不能把别人的素材署成自己。
///   只改标题等其他字段不受限制（发布后的改动另由 `frozen` 管）。
fn check_pr_author(
    assets: &[Asset],
    repo: &Path,
    pr_author: &str,
    pr_base: Option<&str>,
) -> Finding {
    let existing: BTreeSet<String> = match pr_base {
        None => BTreeSet::new(),
        Some(r) => match git::ls_tree(repo, r, "contrib") {
            Ok(f) => f.into_iter().collect(),
            Err(e) => return Finding::fail("pr_author", e),
        },
    };
    let is_author = |a: &str| a.eq_ignore_ascii_case(pr_author);
    let mut bad = Vec::new();
    for a in assets {
        let Ok(meta) = a.meta.as_ref() else {
            continue; // 说明文件本身不合法，meta 规则已报错
        };
        let label = format!("{}/{}", dir_name(a.kind), a.id);
        let png_path = format!("contrib/{label}.png");
        let (Some(base), true) = (pr_base, existing.contains(&png_path)) else {
            if !is_author(&meta.author) {
                bad.push(format!(
                    "{label}：author = {}，但 PR 作者是 {pr_author}",
                    meta.author
                ));
            }
            continue;
        };
        let old_png = git::show(repo, base, &png_path).unwrap_or_default();
        let old_author = git::show(repo, base, &format!("contrib/{label}.toml"))
            .map(|b| author_of(&String::from_utf8_lossy(&b)))
            .unwrap_or_default();
        let png_changed = old_png != a.png;
        let author_changed = old_author != meta.author;
        if (png_changed || author_changed) && !(is_author(&old_author) && is_author(&meta.author)) {
            let what = match (png_changed, author_changed) {
                (true, true) => "图片和 author",
                (true, false) => "图片",
                _ => "author",
            };
            bad.push(format!(
                "{label}：改了{what}，但原作者是 {old_author}、现在的 author = {}，PR 作者是 {pr_author}；只能改自己的素材",
                meta.author
            ));
        }
    }
    summarize(
        "pr_author",
        "PR 新增或改动的素材都署 PR 作者本人",
        "PR 新增或改动的素材署名与 PR 作者不一致",
        bad,
    )
}

/// 检查仓库里 `contrib/` 的全部素材：目录级规则放在键 `contrib` 下，
/// 每件素材另有一项（说明文件 + 图片规则）。
pub fn check_all(repo_root: &Path, opts: &CheckOptions) -> Vec<CheckResult> {
    let Scan {
        mut dir_findings,
        assets,
    } = scan(&repo_root.join("contrib"));
    if let Some(base) = opts.base {
        dir_findings.push(check_frozen(repo_root, base));
    }
    if let Some(author) = opts.pr_author {
        dir_findings.push(check_pr_author(&assets, repo_root, author, opts.pr_base));
    }
    let mut results = vec![CheckResult {
        key: "contrib".to_string(),
        findings: dir_findings,
    }];
    for a in assets {
        results.push(CheckResult {
            key: format!("{}/{}", dir_name(a.kind), a.id),
            findings: check_asset(a.kind, &a.png, Some(a.meta.as_ref().map_err(Clone::clone)))
                .findings,
        });
    }
    results
}

/// 检查单件素材：说明文件（已解析的结果）加上全部图片规则；
/// `meta` 为 `None` 时只检查图片。
pub fn check_asset(
    kind: AssetKind,
    png: &[u8],
    meta: Option<Result<&Meta, Vec<Finding>>>,
) -> Report {
    let (mut findings, anchor) = match meta {
        None => (Vec::new(), None),
        Some(Ok(m)) => (vec![Finding::pass("meta", "说明文件合法")], m.anchor_y),
        Some(Err(fs)) => (fs, None),
    };
    findings.extend(validate(kind, png, anchor).findings);
    Report { kind, findings }
}
