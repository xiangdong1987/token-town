//! 玩家贡献的图标与装饰（`contrib/`）。
//!
//! 目录在构建时由 `build.rs` 读入并生成两张按 id 升序的表，运行时不读文件。
//! 说明文件不携带任何数值规则：贡献装饰一律造价 5、每种每岛 5 件、每岛合计 20 件、
//! 占一格、无产出；贡献图标只用于商品。对外 JSON 写作 `c-<id>`。

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// 一件贡献素材在规则层可见的部分（图片由网页另行加载）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContribAsset {
    pub id: &'static str,
    pub title_zh: &'static str,
    pub title_en: &'static str,
    pub author: &'static str,
    /// 装饰站在格子上的基准行；图标为 0。
    pub anchor_y: u8,
    /// 已下架：不能再新建或上架，已有的照常显示、回放。
    pub retired: bool,
}

include!(concat!(env!("OUT_DIR"), "/contrib_table.rs"));

/// 每件贡献装饰的造价。
pub const CONTRIB_DECOR_COST: u32 = 5;
/// 每种贡献装饰每岛件数上限。
pub const CONTRIB_DECOR_LIMIT: usize = 5;
/// 每岛所有贡献装饰（含未知装饰）合计上限。
pub const CONTRIB_DECOR_TOTAL_LIMIT: usize = 20;

/// 对外 JSON 里贡献素材的前缀。
const PREFIX: &str = "c-";

/// 是否贡献素材的对外写法（`c-` 开头），不管本版认不认识。
pub fn is_contrib_key(key: &str) -> bool {
    key.starts_with(PREFIX)
}

/// 本版不认识的贡献图标（新版本上架的 `c-<id>`，或素材被误删）在内存里的替身。
/// 它只用来让规则层能装下这件商品：对外显示、成交快照与写库一律用库里存的原文，替身从不外露。
pub const UNKNOWN_ICON_STAND_IN: crate::island::Icon = crate::island::Icon::Gift;

macro_rules! asset_ref {
    ($(#[$doc:meta])* $name:ident, $table:ident, $keys:ident, $what:literal) => {
        $(#[$doc])*
        #[derive(Clone, Copy, PartialEq, Eq, Debug)]
        pub struct $name(u16);

        impl $name {
            pub fn asset(self) -> &'static ContribAsset {
                &$table[usize::from(self.0)]
            }

            /// 对外写法 `c-<id>`。
            pub fn key(self) -> &'static str {
                $keys[usize::from(self.0)]
            }

            /// 按 id（不带 `c-` 前缀）查找；已下架的也能找到。
            pub fn by_id(id: &str) -> Option<Self> {
                $table
                    .binary_search_by(|a| a.id.cmp(id))
                    .ok()
                    .map(|i| Self(i as u16))
            }

            /// 按对外写法 `c-<id>` 查找。
            pub fn by_key(key: &str) -> Option<Self> {
                key.strip_prefix(PREFIX).and_then(Self::by_id)
            }

            /// 按 id 升序列出全部（含已下架）。
            pub fn all() -> impl Iterator<Item = Self> {
                (0..$table.len()).map(|i| Self(i as u16))
            }
        }

        impl Serialize for $name {
            fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                s.serialize_str(self.key())
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                let key = String::deserialize(d)?;
                Self::by_key(&key).ok_or_else(|| {
                    serde::de::Error::custom(format!(concat!("未知的", $what, "「{}」"), key))
                })
            }
        }
    };
}

asset_ref!(
    /// 贡献装饰：`DECOR` 表的下标。
    DecorRef,
    DECOR,
    DECOR_KEYS,
    "贡献装饰"
);

asset_ref!(
    /// 贡献图标：`ICONS` 表的下标。
    IconRef,
    ICONS,
    ICON_KEYS,
    "贡献图标"
);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Kind;
    use crate::economy::Warehouse;
    use crate::island::Icon;

    fn crate_kind() -> Kind {
        Kind::Contrib(DecorRef::by_id("test-crate").unwrap())
    }

    #[test]
    fn contrib_kind_round_trips_as_prefixed_string() {
        let kind = crate_kind();
        let json = serde_json::to_string(&kind).unwrap();
        assert_eq!(json, "\"c-test-crate\"");
        assert_eq!(serde_json::from_str::<Kind>(&json).unwrap(), kind);
        assert!(serde_json::from_str::<Kind>("\"c-nope\"").is_err());
        assert_eq!(
            serde_json::from_str::<Kind>("\"bench\"").unwrap(),
            Kind::Bench
        );
        // 已下架的素材仍能解析，旧岛史照常回放。
        let old = Kind::Contrib(DecorRef::by_id("test-old").unwrap());
        assert_eq!(serde_json::from_str::<Kind>("\"c-test-old\"").unwrap(), old);
    }

    #[test]
    fn unknown_decor_serializes_but_never_deserializes() {
        assert_eq!(
            serde_json::to_string(&Kind::UnknownDecor).unwrap(),
            "\"c-unknown\""
        );
        assert!(serde_json::from_str::<Kind>("\"c-unknown\"").is_err());
        assert!(serde_json::from_str::<Kind>("\"unknown\"").is_err());
        assert!(serde_json::from_str::<Kind>("\"c-\"").is_err());
        assert!(serde_json::from_str::<Kind>("\"test-crate\"").is_err());
        assert!(DecorRef::by_id("unknown").is_none());
    }

    #[test]
    fn contrib_icon_round_trips() {
        let icon = Icon::Contrib(IconRef::by_id("test-star").unwrap());
        let json = serde_json::to_string(&icon).unwrap();
        assert_eq!(json, "\"c-test-star\"");
        assert_eq!(serde_json::from_str::<Icon>(&json).unwrap(), icon);
        assert!(serde_json::from_str::<Icon>("\"c-nope\"").is_err());
        assert!(serde_json::from_str::<Icon>("\"c-test-crate\"").is_err());
        assert_eq!(
            serde_json::from_str::<Icon>("\"coffee\"").unwrap(),
            Icon::Coffee
        );
    }

    #[test]
    fn contrib_ids_do_not_collide_with_builtins() {
        let kinds: Vec<String> = Kind::ALL
            .iter()
            .map(|k| {
                serde_json::to_value(k)
                    .unwrap()
                    .as_str()
                    .unwrap()
                    .to_owned()
            })
            .collect();
        for a in DECOR {
            assert!(
                !kinds.iter().any(|k| k == a.id),
                "装饰 {} 与内置种类重名",
                a.id
            );
        }
        let icons: Vec<String> = Icon::ALL
            .iter()
            .map(|i| {
                serde_json::to_value(i)
                    .unwrap()
                    .as_str()
                    .unwrap()
                    .to_owned()
            })
            .collect();
        for a in ICONS {
            assert!(
                !icons.iter().any(|i| i == a.id),
                "图标 {} 与内置图标重名",
                a.id
            );
        }

        // town-assets 的保留名单（check-all、build.rs 据此拒绝重名）必须与内置名字逐个一致。
        assert_eq!(
            town_assets::RESERVED_DECOR_IDS,
            kinds.iter().map(String::as_str).collect::<Vec<_>>(),
            "town_assets::RESERVED_DECOR_IDS 与 Kind::ALL 不一致"
        );
        assert_eq!(
            town_assets::RESERVED_ICON_IDS,
            icons.iter().map(String::as_str).collect::<Vec<_>>(),
            "town_assets::RESERVED_ICON_IDS 与 Icon::ALL 不一致"
        );
        assert_eq!(
            town_assets::RESERVED_UNKNOWN_ID,
            Kind::UnknownDecor.as_str().trim_start_matches("c-")
        );

        // 测试总是开着样例素材，所以另读一次仓库里真实的 contrib/（双保险，town-assets 也查）。
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../contrib");
        let entries = town_assets::load(&dir).unwrap_or_else(|findings| {
            let msg: Vec<String> = findings
                .iter()
                .map(|f| format!("{}：{} {:?}", f.rule, f.message, f.details))
                .collect();
            panic!("读取 {} 失败：\n{}", dir.display(), msg.join("\n"))
        });
        for e in &entries {
            assert_ne!(e.id, "unknown", "{:?} 素材 id「unknown」是保留字", e.kind);
            let builtins = match e.kind {
                town_assets::AssetKind::Decor => &kinds,
                town_assets::AssetKind::Icon => &icons,
            };
            assert!(
                !builtins.contains(&e.id),
                "contrib/ 里的 {:?} 素材 id「{}」与内置名字重名",
                e.kind,
                e.id
            );
        }
    }

    #[test]
    fn tables_are_sorted_and_carry_metadata() {
        let ids: Vec<_> = DecorRef::all().map(|d| d.asset().id).collect();
        assert_eq!(ids, ["test-crate", "test-old"]);
        let crate_asset = DecorRef::by_id("test-crate").unwrap().asset();
        assert_eq!(crate_asset.author, "fixture-bot");
        assert_eq!(crate_asset.anchor_y, 38);
        assert!(!crate_asset.retired);
        assert!(DecorRef::by_id("test-old").unwrap().asset().retired);
        let star = IconRef::by_id("test-star").unwrap().asset();
        assert_eq!((star.anchor_y, star.retired), (0, false));
        assert_eq!(IconRef::all().count(), ICONS.len());
    }

    #[test]
    fn contrib_kinds_are_contrib() {
        assert!(crate_kind().is_contrib());
        assert!(Kind::UnknownDecor.is_contrib());
        assert!(Kind::ALL.iter().all(|k| !k.is_contrib()));
        assert!(!Kind::ALL.contains(&crate_kind()));
        assert_eq!((crate_kind().cost(), crate_kind().limit()), (5, 5));
        assert_eq!(
            (Kind::UnknownDecor.cost(), Kind::UnknownDecor.limit()),
            (5, 5)
        );
        assert_eq!(CONTRIB_DECOR_COST, 5);
        assert_eq!(CONTRIB_DECOR_LIMIT, 5);
        assert_eq!(CONTRIB_DECOR_TOTAL_LIMIT, 20);
    }

    #[test]
    fn contrib_decor_produces_nothing() {
        let old = Kind::Contrib(DecorRef::by_id("test-old").unwrap());
        let buildings = [crate_kind(), old, Kind::UnknownDecor];
        let mut w = Warehouse::default();
        let r = w.advance(100, &buildings, 0, 0);
        assert!(r.produced.is_empty());
        assert_eq!(r.income, 0);
        assert!(w.goods.values().all(|n| *n == 0));
    }
}
