//! `contrib/` 目录：读取、配对、编号、与基线比较（`frozen`）、PR 署名（`pr_author`）。

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde_json::{Map, Value, json};

use crate::{AssetKind, Finding, Meta, Report, git, parse_meta, validate};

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

    for kind in KINDS {
        let dir = contrib.join(dir_name(kind));
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue; // 目录不存在等同于没有素材
        };
        let mut names: Vec<_> = rd.flatten().collect();
        names.sort_by_key(|e| e.file_name());
        for e in names {
            let name = e.file_name().to_string_lossy().into_owned();
            let label = format!("{}/{name}", dir_name(kind));
            if name.starts_with('.') {
                continue; // .gitkeep 等
            }
            if !e.path().is_file() {
                pairing.push(format!("{label} 不是文件"));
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
            if !valid_id(id) {
                bad_ids.push(format!(
                    "{label} 的 id「{id}」不合法，须匹配 [a-z][a-z0-9-]{{2,23}}"
                ));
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
            summarize("id", "id 全部合法", "有不合法的 id", bad_ids),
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

fn is_asset_file(path: &str) -> bool {
    let parts: Vec<&str> = path.split('/').collect();
    parts.len() == 3
        && parts[0] == "contrib"
        && (parts[1] == "icons" || parts[1] == "decor")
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
        let Ok(current) = std::fs::read(repo.join(path)) else {
            bad.push(format!("{path}：已发布的素材不能删除或改名"));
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
    let bad: Vec<String> = assets
        .iter()
        .filter(|a| !existing.contains(&format!("contrib/{}/{}.png", dir_name(a.kind), a.id)))
        .filter_map(|a| {
            let meta = a.meta.as_ref().ok()?;
            (!meta.author.eq_ignore_ascii_case(pr_author)).then(|| {
                format!(
                    "{}/{}：author = {}，但 PR 作者是 {pr_author}",
                    dir_name(a.kind),
                    a.id,
                    meta.author
                )
            })
        })
        .collect();
    summarize(
        "pr_author",
        "PR 新增素材的 author 与 PR 作者一致",
        "PR 新增素材的 author 与 PR 作者不一致",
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
