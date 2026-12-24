//! Token Town 规则内核。M0 只放首批经济规则，供后续命令处理器复用。
//!
//! 金额一律为整数游戏币；相同输入和规则版本必须得到相同结果。

pub mod content;
pub mod contrib;
pub mod design;
pub mod economy;
pub mod island;
pub mod replay;
pub mod terrain;
pub mod trade;
pub mod wonder;

/// 规则版本，写入事件，回放时据此选择规则。
pub const RULES_VERSION: u32 = 1;

/// 每个试玩账号入驻时一次性获得的余额。
pub const STARTING_BALANCE: u32 = 100;

/// 每件备货的成本。
pub const RESTOCK_UNIT_COST: u32 = 1;

/// 单次备货件数范围。
pub const RESTOCK_RANGE: std::ops::RangeInclusive<u32> = 1..=10;

/// 单件商品库存上限。
pub const STOCK_CAP: u32 = 20;

/// 每日委托发放的币数。
pub const DAILY_GRANT: u32 = 5;

/// 余额低于此值才可领取每日委托。
pub const DAILY_THRESHOLD: u32 = 10;

/// 可建造的物件。
///
/// 对外 JSON：内置种类写小写名，贡献装饰写 `c-<id>`，未知装饰写 `c-unknown`（只写不读）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, ts_rs::TS)]
#[ts(export, rename_all = "lowercase")]
pub enum Kind {
    Home,
    Tree,
    Shop,
    Windmill,
    Barn,
    Greenhouse,
    Clocktower,
    Well,
    Gazebo,
    Bench,
    Lamp,
    Planter,
    Desk,
    Studio,
    Fountain,
    Fruitstall,
    Mailbox,
    Maple,
    Signpost,
    Mushrooms,
    Lighthouse,
    Boathouse,
    Fishstall,
    Fishcrate,
    Lifebuoy,
    Launchpad,
    /// 玩家贡献的装饰。
    #[ts(untagged, type = "`c-${string}`")]
    Contrib(contrib::DecorRef),
    /// 目录里已不存在的贡献装饰：只由服务端加载旧数据时构造，不可建造，按贡献装饰计数。
    #[ts(rename = "c-unknown")]
    UnknownDecor,
}

impl Kind {
    pub const ALL: [Self; 26] = [
        Self::Home,
        Self::Tree,
        Self::Shop,
        Self::Windmill,
        Self::Barn,
        Self::Greenhouse,
        Self::Clocktower,
        Self::Well,
        Self::Gazebo,
        Self::Bench,
        Self::Lamp,
        Self::Planter,
        Self::Desk,
        Self::Studio,
        Self::Fountain,
        Self::Fruitstall,
        Self::Mailbox,
        Self::Maple,
        Self::Signpost,
        Self::Mushrooms,
        Self::Lighthouse,
        Self::Boathouse,
        Self::Fishstall,
        Self::Fishcrate,
        Self::Lifebuoy,
        Self::Launchpad,
    ];

    /// 对外写法。
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Home => "home",
            Kind::Tree => "tree",
            Kind::Shop => "shop",
            Kind::Windmill => "windmill",
            Kind::Barn => "barn",
            Kind::Greenhouse => "greenhouse",
            Kind::Clocktower => "clocktower",
            Kind::Well => "well",
            Kind::Gazebo => "gazebo",
            Kind::Bench => "bench",
            Kind::Lamp => "lamp",
            Kind::Planter => "planter",
            Kind::Desk => "desk",
            Kind::Studio => "studio",
            Kind::Fountain => "fountain",
            Kind::Fruitstall => "fruitstall",
            Kind::Mailbox => "mailbox",
            Kind::Maple => "maple",
            Kind::Signpost => "signpost",
            Kind::Mushrooms => "mushrooms",
            Kind::Lighthouse => "lighthouse",
            Kind::Boathouse => "boathouse",
            Kind::Fishstall => "fishstall",
            Kind::Fishcrate => "fishcrate",
            Kind::Lifebuoy => "lifebuoy",
            Kind::Launchpad => "launchpad",
            Kind::Contrib(d) => d.key(),
            Kind::UnknownDecor => "c-unknown",
        }
    }

    /// 贡献装饰（含未知装饰）：计入每岛合计 20 件。
    pub const fn is_contrib(self) -> bool {
        matches!(self, Kind::Contrib(_) | Kind::UnknownDecor)
    }

    /// 建造价格（游戏设计 §4）。
    pub const fn cost(self) -> u32 {
        match self {
            Kind::Home => 20,
            Kind::Tree
            | Kind::Well
            | Kind::Gazebo
            | Kind::Bench
            | Kind::Lamp
            | Kind::Planter
            | Kind::Desk
            | Kind::Mailbox
            | Kind::Maple
            | Kind::Signpost
            | Kind::Mushrooms
            | Kind::Fishcrate
            | Kind::Lifebuoy => 5,
            Kind::Shop | Kind::Launchpad => 30,
            Kind::Windmill
            | Kind::Barn
            | Kind::Greenhouse
            | Kind::Clocktower
            | Kind::Studio
            | Kind::Fountain
            | Kind::Fruitstall
            | Kind::Lighthouse
            | Kind::Boathouse
            | Kind::Fishstall => 10,
            Kind::Contrib(_) | Kind::UnknownDecor => contrib::CONTRIB_DECOR_COST,
        }
    }

    /// 每岛数量上限：每种建筑一座，每种装饰五件。
    pub const fn limit(self) -> usize {
        match self {
            Kind::Home
            | Kind::Shop
            | Kind::Windmill
            | Kind::Barn
            | Kind::Greenhouse
            | Kind::Clocktower
            | Kind::Studio
            | Kind::Fountain
            | Kind::Fruitstall
            | Kind::Lighthouse
            | Kind::Boathouse
            | Kind::Fishstall
            | Kind::Launchpad => 1,
            Kind::Tree
            | Kind::Well
            | Kind::Gazebo
            | Kind::Bench
            | Kind::Lamp
            | Kind::Planter
            | Kind::Desk
            | Kind::Mailbox
            | Kind::Maple
            | Kind::Signpost
            | Kind::Mushrooms
            | Kind::Fishcrate
            | Kind::Lifebuoy => 5,
            Kind::Contrib(_) | Kind::UnknownDecor => contrib::CONTRIB_DECOR_LIMIT,
        }
    }
}

impl serde::Serialize for Kind {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.as_str())
    }
}

/// 只接受内置种类与目录里有的贡献装饰；`c-unknown` 不可读入。
impl<'de> serde::Deserialize<'de> for Kind {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        Kind::from_key(&s).ok_or_else(|| serde::de::Error::custom(format!("未知的建筑种类「{s}」")))
    }
}

impl Kind {
    /// 按对外写法查找：内置种类或目录里有的贡献装饰（含已下架的）；`c-unknown` 查不到。
    pub fn from_key(s: &str) -> Option<Kind> {
        Kind::ALL
            .into_iter()
            .find(|k| k.as_str() == s)
            .or_else(|| contrib::DecorRef::by_key(s).map(Kind::Contrib))
    }

    /// 读回库里存的种类：同 [`Kind::from_key`]，但本版不认识的贡献装饰（`c-` 开头）读成
    /// [`Kind::UnknownDecor`]。只用于读，读出的 `UnknownDecor` 不得写回。
    pub fn from_stored(s: &str) -> Option<Kind> {
        Kind::from_key(s).or_else(|| contrib::is_contrib_key(s).then_some(Kind::UnknownDecor))
    }
}

/// 一次花费。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spend {
    Build(Kind),
    /// 备货件数。
    Restock(u32),
}

/// 规则拒绝的原因。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuleError {
    InsufficientFunds {
        needed: u32,
        available: u32,
    },
    InvalidRestock(u32),
    OutOfBounds {
        x: u8,
        y: u8,
    },
    NotBuildable {
        x: u8,
        y: u8,
    },
    Occupied {
        x: u8,
        y: u8,
    },
    LimitReached(Kind),
    /// 每岛贡献装饰合计已达上限。
    ContribLimitReached,
    /// 素材已下架（或未知），不能新建或上架。
    Retired,
    InvalidPrice(u32),
    ShopNotFound,
    AlreadyListed,
    EmptyBatch,
    TooManyActions,
    /// 文本字段为空、过长或含控制字符。
    InvalidText(&'static str),
    ListingNotFound,
    StockCapExceeded {
        total: u32,
    },
    CannotBuyOwn,
    PriceChanged {
        expected: u32,
        actual: u32,
    },
    SoldOut,
    DailyNotEligible,
    DailyAlreadyClaimed,
    /// 每岛奇观已达上限。
    WonderLimit,
    /// 奇观的块数或格子不合规。
    InvalidWonder,
    /// 岛上没有这件奇观。
    WonderNotFound,
}

impl RuleError {
    /// 稳定的错误码，供接口和界面使用。
    pub const fn code(&self) -> &'static str {
        match self {
            RuleError::InsufficientFunds { .. } => "INSUFFICIENT_FUNDS",
            RuleError::InvalidRestock(_) => "INVALID_RESTOCK",
            RuleError::OutOfBounds { .. } => "OUT_OF_BOUNDS",
            RuleError::NotBuildable { .. } => "NOT_BUILDABLE",
            RuleError::Occupied { .. } => "OCCUPIED",
            RuleError::LimitReached(_) => "LIMIT_REACHED",
            RuleError::ContribLimitReached => "CONTRIB_LIMIT_REACHED",
            RuleError::Retired => "RETIRED",
            RuleError::InvalidPrice(_) => "INVALID_PRICE",
            RuleError::ShopNotFound => "SHOP_NOT_FOUND",
            RuleError::AlreadyListed => "ALREADY_LISTED",
            RuleError::EmptyBatch => "EMPTY_BATCH",
            RuleError::TooManyActions => "TOO_MANY_ACTIONS",
            RuleError::InvalidText(_) => "INVALID_TEXT",
            RuleError::ListingNotFound => "LISTING_NOT_FOUND",
            RuleError::StockCapExceeded { .. } => "STOCK_CAP_EXCEEDED",
            RuleError::CannotBuyOwn => "CANNOT_BUY_OWN",
            RuleError::PriceChanged { .. } => "PRICE_CHANGED",
            RuleError::SoldOut => "SOLD_OUT",
            RuleError::DailyNotEligible => "DAILY_NOT_ELIGIBLE",
            RuleError::DailyAlreadyClaimed => "DAILY_ALREADY_CLAIMED",
            RuleError::WonderLimit => "WONDER_LIMIT",
            RuleError::InvalidWonder => "INVALID_WONDER",
            RuleError::WonderNotFound => "WONDER_NOT_FOUND",
        }
    }
}

impl std::fmt::Display for RuleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RuleError::InsufficientFunds { needed, available } => {
                write!(f, "余额不足：需要 {needed}，现有 {available}")
            }
            RuleError::InvalidRestock(q) => write!(f, "备货数量 {q} 不在 1–10 之间"),
            RuleError::OutOfBounds { x, y } => write!(f, "({x},{y}) 超出岛屿范围"),
            RuleError::NotBuildable { x, y } => write!(f, "({x},{y}) 不是草地，不能建造"),
            RuleError::Occupied { x, y } => write!(f, "({x},{y}) 已有建筑或奇观"),
            RuleError::LimitReached(Kind::Contrib(d)) => {
                write!(
                    f,
                    "{} 已达每岛上限 {}",
                    d.asset().title_zh,
                    contrib::CONTRIB_DECOR_LIMIT
                )
            }
            RuleError::LimitReached(kind) => write!(f, "{kind:?} 已达每岛上限 {}", kind.limit()),
            RuleError::ContribLimitReached => write!(
                f,
                "玩家贡献的装饰每岛合计最多 {} 件",
                contrib::CONTRIB_DECOR_TOTAL_LIMIT
            ),
            RuleError::Retired => write!(f, "这件素材已下架，不能再建造或上架"),
            RuleError::InvalidPrice(p) => write!(f, "单价 {p} 不在 1–20 之间"),
            RuleError::ShopNotFound => write!(f, "还没有店铺"),
            RuleError::AlreadyListed => write!(f, "每家店只能上架 1 款商品"),
            RuleError::EmptyBatch => write!(f, "没有要执行的动作"),
            RuleError::TooManyActions => write!(f, "每批最多 8 项"),
            RuleError::InvalidText(field) => write!(f, "{field} 为空、过长或含非法字符"),
            RuleError::ListingNotFound => write!(f, "没有在售的商品"),
            RuleError::StockCapExceeded { total } => {
                write!(f, "补货后库存 {total} 超过上限 {STOCK_CAP}")
            }
            RuleError::CannotBuyOwn => write!(f, "不能购买自己店里的商品"),
            RuleError::PriceChanged { expected, actual } => {
                write!(f, "价格已变化：你看到的是 {expected}，现价 {actual}")
            }
            RuleError::SoldOut => write!(f, "商品已售罄"),
            RuleError::DailyNotEligible => {
                write!(f, "余额不低于 {DAILY_THRESHOLD}，暂不能领取每日委托")
            }
            RuleError::DailyAlreadyClaimed => write!(f, "今天已经领取过每日委托"),
            RuleError::WonderLimit => write!(f, "每座岛最多 {} 件奇观", wonder::LIMIT),
            RuleError::InvalidWonder => write!(f, "奇观的块数或格子不合规"),
            RuleError::WonderNotFound => write!(f, "岛上没有这件奇观"),
        }
    }
}

impl Spend {
    fn cost(self) -> Result<u32, RuleError> {
        match self {
            Spend::Build(kind) => Ok(kind.cost()),
            Spend::Restock(qty) if RESTOCK_RANGE.contains(&qty) => Ok(qty * RESTOCK_UNIT_COST),
            Spend::Restock(qty) => Err(RuleError::InvalidRestock(qty)),
        }
    }
}

/// 按顺序结算一批花费，返回剩余余额。任何一项不合法或余额不足，整批失败。
pub fn apply_spends(balance: u32, spends: &[Spend]) -> Result<u32, RuleError> {
    let mut needed: u32 = 0;
    for spend in spends {
        needed = needed.saturating_add(spend.cost()?);
    }
    balance
        .checked_sub(needed)
        .ok_or(RuleError::InsufficientFunds {
            needed,
            available: balance,
        })
}

/// 世界日：自纪元起每 86400 秒一天，从第 1 天算起；纪元之前按第 1 天。
pub fn world_day(epoch_secs: i64, now_secs: i64) -> i64 {
    (now_secs - epoch_secs).max(0) / 86_400 + 1
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 游戏设计 §4 对账样例：建房 20、种树 5、开店 30、备货 5 件，余 40。
    #[test]
    fn sample_opening_plan_leaves_40() {
        let plan = [
            Spend::Build(Kind::Home),
            Spend::Build(Kind::Tree),
            Spend::Build(Kind::Shop),
            Spend::Restock(5),
        ];
        assert_eq!(apply_spends(STARTING_BALANCE, &plan), Ok(40));
    }

    /// 整批失败：余额不够时不扣任何一项。
    #[test]
    fn overspending_batch_fails_as_a_whole() {
        let plan = [Spend::Build(Kind::Shop), Spend::Build(Kind::Shop)];
        assert_eq!(
            apply_spends(50, &plan),
            Err(RuleError::InsufficientFunds {
                needed: 60,
                available: 50
            })
        );
    }

    /// 世界日：从 1 起算，每 86400 秒一天；纪元之前按第 1 天。
    #[test]
    fn world_day_counts_from_one() {
        assert_eq!(world_day(0, 0), 1);
        assert_eq!(world_day(0, 86_399), 1);
        assert_eq!(world_day(0, 86_400), 2);
        assert_eq!(world_day(100, 50), 1);
    }

    /// 每次备货 1–10 件。
    #[test]
    fn restock_quantity_must_be_1_to_10() {
        assert_eq!(
            apply_spends(100, &[Spend::Restock(0)]),
            Err(RuleError::InvalidRestock(0))
        );
        assert_eq!(
            apply_spends(100, &[Spend::Restock(11)]),
            Err(RuleError::InvalidRestock(11))
        );
        assert_eq!(apply_spends(100, &[Spend::Restock(10)]), Ok(90));
    }
}
