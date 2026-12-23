//! 一座岛的状态与建造、上架规则。所有校验整批进行：任一动作失败，整批无变化。

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::contrib::{CONTRIB_DECOR_TOTAL_LIMIT, IconRef};
use crate::terrain::{Terrain, Tile};
use crate::wonder::{Cell, Wonder};
use crate::{Kind, RESTOCK_RANGE, RuleError, STOCK_CAP, Spend, apply_spends};

/// 每批动作上限。
pub const MAX_ACTIONS: usize = 8;
/// 单价范围。
pub const PRICE_RANGE: std::ops::RangeInclusive<u32> = 1..=20;
/// 店名、商品名最大字符数。
pub const NAME_MAX_CHARS: usize = 24;
/// 商品介绍最大字符数。
pub const DESCRIPTION_MAX_CHARS: usize = 80;

/// 商品图标：预设图标写小写名，贡献图标写 `c-<id>`。
#[derive(Debug, Clone, Copy, PartialEq, Eq, TS)]
#[ts(export, rename_all = "lowercase")]
pub enum Icon {
    Coffee,
    Tea,
    Cake,
    Bread,
    Flower,
    Gift,
    Apple,
    Pumpkin,
    Cherries,
    Mushroom,
    Croissant,
    Donut,
    Cookie,
    Pancakes,
    Honey,
    Jam,
    Milk,
    Juice,
    Lantern,
    Letter,
    Book,
    Sprout,
    /// 玩家贡献的图标。
    #[ts(untagged, type = "`c-${string}`")]
    Contrib(IconRef),
}

impl Icon {
    /// 全部预设图标（不含贡献图标）。
    pub const ALL: [Self; 22] = [
        Self::Coffee,
        Self::Tea,
        Self::Cake,
        Self::Bread,
        Self::Flower,
        Self::Gift,
        Self::Apple,
        Self::Pumpkin,
        Self::Cherries,
        Self::Mushroom,
        Self::Croissant,
        Self::Donut,
        Self::Cookie,
        Self::Pancakes,
        Self::Honey,
        Self::Jam,
        Self::Milk,
        Self::Juice,
        Self::Lantern,
        Self::Letter,
        Self::Book,
        Self::Sprout,
    ];

    /// 对外写法。
    pub fn as_str(self) -> &'static str {
        match self {
            Icon::Coffee => "coffee",
            Icon::Tea => "tea",
            Icon::Cake => "cake",
            Icon::Bread => "bread",
            Icon::Flower => "flower",
            Icon::Gift => "gift",
            Icon::Apple => "apple",
            Icon::Pumpkin => "pumpkin",
            Icon::Cherries => "cherries",
            Icon::Mushroom => "mushroom",
            Icon::Croissant => "croissant",
            Icon::Donut => "donut",
            Icon::Cookie => "cookie",
            Icon::Pancakes => "pancakes",
            Icon::Honey => "honey",
            Icon::Jam => "jam",
            Icon::Milk => "milk",
            Icon::Juice => "juice",
            Icon::Lantern => "lantern",
            Icon::Letter => "letter",
            Icon::Book => "book",
            Icon::Sprout => "sprout",
            Icon::Contrib(i) => i.key(),
        }
    }

    /// 已下架的贡献图标不能再用于上架。
    fn retired(self) -> bool {
        match self {
            Icon::Contrib(i) => i.asset().retired,
            Icon::Coffee
            | Icon::Tea
            | Icon::Cake
            | Icon::Bread
            | Icon::Flower
            | Icon::Gift
            | Icon::Apple
            | Icon::Pumpkin
            | Icon::Cherries
            | Icon::Mushroom
            | Icon::Croissant
            | Icon::Donut
            | Icon::Cookie
            | Icon::Pancakes
            | Icon::Honey
            | Icon::Jam
            | Icon::Milk
            | Icon::Juice
            | Icon::Lantern
            | Icon::Letter
            | Icon::Book
            | Icon::Sprout => false,
        }
    }
}

impl Serialize for Icon {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.as_str())
    }
}

/// 只接受预设图标与目录里有的贡献图标（含已下架的，旧商品照常回放）。
impl<'de> Deserialize<'de> for Icon {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        Icon::from_key(&s).ok_or_else(|| serde::de::Error::custom(format!("未知的商品图标「{s}」")))
    }
}

impl Icon {
    /// 按对外写法查找：预设图标或目录里有的贡献图标（含已下架的）。
    pub fn from_key(s: &str) -> Option<Icon> {
        Icon::ALL
            .into_iter()
            .find(|i| i.as_str() == s)
            .or_else(|| IconRef::by_key(s).map(Icon::Contrib))
    }

    /// 读回库里存的图标：同 [`Icon::from_key`]，但本版不认识的贡献图标（`c-` 开头）读成
    /// [`crate::contrib::UNKNOWN_ICON_STAND_IN`]，第二项为真。替身只供规则层装下这件商品，
    /// 对外显示与写库一律用库里的原文。
    pub fn from_stored(s: &str) -> Option<(Icon, bool)> {
        match Icon::from_key(s) {
            Some(icon) => Some((icon, false)),
            None => crate::contrib::is_contrib_key(s)
                .then_some((crate::contrib::UNKNOWN_ICON_STAND_IN, true)),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Building {
    pub kind: Kind,
    pub x: u8,
    pub y: u8,
    pub name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Listing {
    pub name: String,
    pub description: String,
    pub icon: Icon,
    pub price: u32,
    pub stock: u32,
}

/// 计算规则所需的岛屿状态。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IslandState {
    pub design: crate::design::Design,
    pub terrain: Terrain,
    pub buildings: Vec<Building>,
    pub wonders: Vec<Wonder>,
    pub listing: Option<Listing>,
}

impl IslandState {
    pub fn new(terrain: Terrain) -> Self {
        IslandState {
            design: Default::default(),
            terrain,
            buildings: Vec::new(),
            wonders: Vec::new(),
            listing: None,
        }
    }

    pub fn shop(&self) -> Option<&Building> {
        self.buildings.iter().find(|b| b.kind == Kind::Shop)
    }

    pub fn shop_name(&self) -> Option<&str> {
        self.shop().and_then(|b| b.name.as_deref())
    }

    pub(crate) fn building_at(&self, x: u8, y: u8) -> Option<&Building> {
        self.buildings.iter().find(|b| b.x == x && b.y == y)
    }

    fn count(&self, kind: Kind) -> usize {
        self.buildings.iter().filter(|b| b.kind == kind).count()
    }

    fn contrib_count(&self) -> usize {
        self.buildings
            .iter()
            .filter(|b| b.kind.is_contrib())
            .count()
    }
}

/// 浏览器与 AI 共用的动作格式（技术方案 §3）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "lowercase")]
#[ts(export)]
pub enum Action {
    Build {
        kind: Kind,
        x: u8,
        y: u8,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        name: Option<String>,
        /// 同批次后续动作引用本建筑用。
        #[serde(default, rename = "ref", skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        reference: Option<String>,
    },
    List {
        /// 引用同批次新建的店铺；省略时使用岛上已有店铺。
        #[serde(default, rename = "shopRef", skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        shop_ref: Option<String>,
        name: String,
        #[serde(default)]
        description: String,
        icon: Icon,
        price: u32,
        stock: u32,
    },
    /// 给本岛已上架商品补货。
    Restock { stock: u32 },
    /// 调整本岛已上架商品的单价，不花钱。
    #[serde(rename = "set_price")]
    SetPrice { price: u32 },
}

/// 写入岛史的已结算事件。保存结果，不用新规则重算。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export)]
pub enum EventPayload {
    Redesigned {
        edit: crate::design::Edit,
    },
    /// 玩家入驻，获得初始余额。
    Settled {
        nickname: String,
        balance: u32,
    },
    Built {
        kind: Kind,
        x: u8,
        y: u8,
        name: Option<String>,
    },
    ShopOpened {
        name: String,
    },
    Listed {
        name: String,
        icon: Icon,
        price: u32,
        stock: u32,
    },
    Restocked {
        added: u32,
        stock: u32,
    },
    PriceChanged {
        from: u32,
        to: u32,
    },
    NpcSale {
        quantity: u32,
        price: u32,
        stock: u32,
    },
    /// 卖家岛：商品被买走。
    Sold {
        #[ts(type = "number")]
        purchase_id: i64,
        buyer: String,
        name: String,
        price: u32,
    },
    /// 买家岛：买到了商品。
    Bought {
        #[ts(type = "number")]
        purchase_id: i64,
        seller: String,
        shop: String,
        name: String,
        price: u32,
    },
    /// 写了一段手记（正文在 contents 表）。
    NoteWritten {
        #[ts(type = "number")]
        content_id: i64,
        #[ts(type = "number")]
        about_seq: i64,
    },
    /// 访客在签名簿留言（正文在 contents 表）。
    MessageLeft {
        #[ts(type = "number")]
        content_id: i64,
    },
    /// 建成一件奇观。
    WonderPlaced {
        #[ts(type = "number")]
        wonder_id: i64,
        cells: Vec<Cell>,
    },
    /// 拆除一件奇观。
    WonderRemoved {
        #[ts(type = "number")]
        wonder_id: i64,
    },
}

impl EventPayload {
    pub const fn kind(&self) -> &'static str {
        match self {
            EventPayload::Redesigned { .. } => "redesigned",
            EventPayload::Settled { .. } => "settled",
            EventPayload::Built { .. } => "built",
            EventPayload::ShopOpened { .. } => "shop_opened",
            EventPayload::Listed { .. } => "listed",
            EventPayload::Restocked { .. } => "restocked",
            EventPayload::PriceChanged { .. } => "price_changed",
            EventPayload::NpcSale { .. } => "npc_sale",
            EventPayload::Sold { .. } => "sold",
            EventPayload::Bought { .. } => "bought",
            EventPayload::NoteWritten { .. } => "note_written",
            EventPayload::MessageLeft { .. } => "message_left",
            EventPayload::WonderPlaced { .. } => "wonder_placed",
            EventPayload::WonderRemoved { .. } => "wonder_removed",
        }
    }
}

/// 被拒绝的动作：index 为出错动作的序号，整批层面的错误（如余额不足）为 None。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionError {
    pub index: Option<usize>,
    pub error: RuleError,
}

/// 模拟成功的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    pub spent: u32,
    pub balance_after: u32,
    pub events: Vec<EventPayload>,
    pub state: IslandState,
}

pub(crate) fn clean_text(
    text: &str,
    max_chars: usize,
    allow_empty: bool,
    field: &'static str,
) -> Result<String, RuleError> {
    let t = text.trim();
    let bad = (t.is_empty() && !allow_empty)
        || t.chars().count() > max_chars
        || t.chars().any(char::is_control);
    if bad {
        Err(RuleError::InvalidText(field))
    } else {
        Ok(t.to_owned())
    }
}

/// 按顺序模拟一批动作。预览与提交共用此函数；失败时整批无变化。
pub fn simulate(
    state: &IslandState,
    balance: u32,
    actions: &[Action],
) -> Result<Outcome, ActionError> {
    let batch = |error| ActionError { index: None, error };
    if actions.is_empty() {
        return Err(batch(RuleError::EmptyBatch));
    }
    if actions.len() > MAX_ACTIONS {
        return Err(batch(RuleError::TooManyActions));
    }

    let mut next = state.clone();
    let mut refs: Vec<(&str, usize)> = Vec::new();
    let mut events = Vec::new();
    let mut spends = Vec::new();

    for (index, action) in actions.iter().enumerate() {
        apply_one(&mut next, action, &mut refs, &mut events, &mut spends).map_err(|error| {
            ActionError {
                index: Some(index),
                error,
            }
        })?;
    }

    let balance_after = apply_spends(balance, &spends).map_err(batch)?;
    Ok(Outcome {
        spent: balance - balance_after,
        balance_after,
        events,
        state: next,
    })
}

/// 能否新建：已下架的贡献装饰与未知装饰不能。
fn buildable(kind: Kind) -> bool {
    match kind {
        Kind::Contrib(d) => !d.asset().retired,
        Kind::UnknownDecor => false,
        Kind::Home
        | Kind::Tree
        | Kind::Shop
        | Kind::Windmill
        | Kind::Barn
        | Kind::Greenhouse
        | Kind::Clocktower
        | Kind::Well
        | Kind::Gazebo
        | Kind::Bench
        | Kind::Lamp
        | Kind::Planter
        | Kind::Desk
        | Kind::Studio
        | Kind::Fountain
        | Kind::Fruitstall
        | Kind::Mailbox
        | Kind::Maple
        | Kind::Signpost
        | Kind::Mushrooms
        | Kind::Lighthouse
        | Kind::Boathouse
        | Kind::Fishstall
        | Kind::Fishcrate
        | Kind::Lifebuoy
        | Kind::Launchpad => true,
    }
}

fn apply_one<'a>(
    st: &mut IslandState,
    action: &'a Action,
    refs: &mut Vec<(&'a str, usize)>,
    events: &mut Vec<EventPayload>,
    spends: &mut Vec<Spend>,
) -> Result<(), RuleError> {
    match action {
        Action::Build {
            kind,
            x,
            y,
            name,
            reference,
        } => {
            let (kind, x, y) = (*kind, *x, *y);
            if !buildable(kind) {
                return Err(RuleError::Retired);
            }
            match st.terrain.tile(x, y) {
                None => return Err(RuleError::OutOfBounds { x, y }),
                Some(Tile::Grass) => {}
                Some(_) => return Err(RuleError::NotBuildable { x, y }),
            }
            if st.occupied(x, y) {
                return Err(RuleError::Occupied { x, y });
            }
            if st.count(kind) >= kind.limit() {
                return Err(RuleError::LimitReached(kind));
            }
            if kind.is_contrib() && st.contrib_count() >= CONTRIB_DECOR_TOTAL_LIMIT {
                return Err(RuleError::ContribLimitReached);
            }
            let name = match (kind, name) {
                (Kind::Shop, None) => return Err(RuleError::InvalidText("shopName")),
                (Kind::Shop, Some(n)) => Some(clean_text(n, NAME_MAX_CHARS, false, "shopName")?),
                (_, Some(n)) => Some(clean_text(n, NAME_MAX_CHARS, false, "name")?),
                (_, None) => None,
            };
            if let Some(r) = reference {
                refs.push((r.as_str(), st.buildings.len()));
            }
            st.buildings.push(Building {
                kind,
                x,
                y,
                name: name.clone(),
            });
            events.push(EventPayload::Built {
                kind,
                x,
                y,
                name: name.clone(),
            });
            if kind == Kind::Shop {
                events.push(EventPayload::ShopOpened {
                    name: name.unwrap_or_default(),
                });
            }
            spends.push(Spend::Build(kind));
        }
        Action::List {
            shop_ref,
            name,
            description,
            icon,
            price,
            stock,
        } => {
            let has_shop = match shop_ref {
                Some(r) => refs
                    .iter()
                    .rev()
                    .find(|(name, _)| name == r)
                    .is_some_and(|&(_, i)| st.buildings[i].kind == Kind::Shop),
                None => st.shop().is_some(),
            };
            if !has_shop {
                return Err(RuleError::ShopNotFound);
            }
            if st.listing.is_some() {
                return Err(RuleError::AlreadyListed);
            }
            if icon.retired() {
                return Err(RuleError::Retired);
            }
            if !PRICE_RANGE.contains(price) {
                return Err(RuleError::InvalidPrice(*price));
            }
            if !RESTOCK_RANGE.contains(stock) {
                return Err(RuleError::InvalidRestock(*stock));
            }
            let listing = Listing {
                name: clean_text(name, NAME_MAX_CHARS, false, "productName")?,
                description: clean_text(description, DESCRIPTION_MAX_CHARS, true, "description")?,
                icon: *icon,
                price: *price,
                stock: *stock,
            };
            events.push(EventPayload::Listed {
                name: listing.name.clone(),
                icon: listing.icon,
                price: listing.price,
                stock: listing.stock,
            });
            st.listing = Some(listing);
            spends.push(Spend::Restock(*stock));
        }
        Action::Restock { stock } => {
            let listing = st.listing.as_mut().ok_or(RuleError::ListingNotFound)?;
            if !RESTOCK_RANGE.contains(stock) {
                return Err(RuleError::InvalidRestock(*stock));
            }
            let total = listing.stock + stock;
            if total > STOCK_CAP {
                return Err(RuleError::StockCapExceeded { total });
            }
            listing.stock = total;
            events.push(EventPayload::Restocked {
                added: *stock,
                stock: total,
            });
            spends.push(Spend::Restock(*stock));
        }
        Action::SetPrice { price } => {
            let listing = st.listing.as_mut().ok_or(RuleError::ListingNotFound)?;
            if !PRICE_RANGE.contains(price) {
                return Err(RuleError::InvalidPrice(*price));
            }
            events.push(EventPayload::PriceChanged {
                from: listing.price,
                to: *price,
            });
            listing.price = *price;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Kind, STARTING_BALANCE, terrain::Terrain};

    fn empty_island() -> IslandState {
        IslandState::new(Terrain::generate(20261218))
    }

    fn build(kind: Kind, x: u8, y: u8) -> Action {
        Action::Build {
            kind,
            x,
            y,
            name: None,
            reference: None,
        }
    }

    /// 技术方案 §3 的示例提案。
    fn sample_plan() -> Vec<Action> {
        vec![
            build(Kind::Home, 6, 9),
            build(Kind::Tree, 7, 9),
            Action::Build {
                kind: Kind::Shop,
                x: 8,
                y: 9,
                name: Some("Fufu Coffee".into()),
                reference: Some("shop1".into()),
            },
            Action::List {
                shop_ref: Some("shop1".into()),
                name: "橘猫拿铁".into(),
                description: String::new(),
                icon: Icon::Coffee,
                price: 5,
                stock: 5,
            },
        ]
    }

    fn water_cell(state: &IslandState) -> (u8, u8) {
        for y in 0..32 {
            for x in 0..32 {
                if state.terrain.tile(x, y) == Some(crate::terrain::Tile::River) {
                    return (x, y);
                }
            }
        }
        unreachable!()
    }

    #[test]
    fn sample_plan_opens_fufu_coffee_with_40_left_and_stock_5() {
        let outcome = simulate(&empty_island(), STARTING_BALANCE, &sample_plan()).unwrap();
        assert_eq!(outcome.spent, 60);
        assert_eq!(outcome.balance_after, 40);
        assert_eq!(outcome.state.buildings.len(), 3);
        let listing = outcome.state.listing.as_ref().unwrap();
        assert_eq!(listing.stock, 5);
        assert_eq!(listing.price, 5);
        assert_eq!(outcome.state.shop_name(), Some("Fufu Coffee"));
        let kinds: Vec<_> = outcome.events.iter().map(EventPayload::kind).collect();
        assert_eq!(kinds, ["built", "built", "built", "shop_opened", "listed"]);
    }

    #[test]
    fn simulate_is_deterministic() {
        let a = simulate(&empty_island(), 100, &sample_plan()).unwrap();
        let b = simulate(&empty_island(), 100, &sample_plan()).unwrap();
        assert_eq!(a, b);
    }

    fn rejected(state: &IslandState, balance: u32, plan: &[Action]) -> ActionError {
        simulate(state, balance, plan).unwrap_err()
    }

    /// T02：河水、越界、重叠、超额建筑或超支整批失败，并指出是第几项。
    #[test]
    fn invalid_batches_fail_whole_with_reason() {
        let island = empty_island();
        let (wx, wy) = water_cell(&island);

        let e = rejected(
            &island,
            100,
            &[build(Kind::Tree, 6, 9), build(Kind::Home, wx, wy)],
        );
        assert_eq!((e.index, e.error.code()), (Some(1), "NOT_BUILDABLE"));

        let e = rejected(&island, 100, &[build(Kind::Home, 32, 0)]);
        assert_eq!(e.error.code(), "OUT_OF_BOUNDS");

        let e = rejected(
            &island,
            100,
            &[build(Kind::Home, 6, 9), build(Kind::Tree, 6, 9)],
        );
        assert_eq!((e.index, e.error.code()), (Some(1), "OCCUPIED"));

        let e = rejected(
            &island,
            100,
            &[build(Kind::Home, 6, 9), build(Kind::Home, 6, 10)],
        );
        assert_eq!(e.error.code(), "LIMIT_REACHED");

        let trees: Vec<_> = (0..6).map(|i| build(Kind::Tree, 6 + i, 10)).collect();
        let e = rejected(&island, 100, &trees);
        assert_eq!((e.index, e.error.code()), (Some(5), "LIMIT_REACHED"));

        let e = rejected(&island, 59, &sample_plan());
        assert_eq!((e.index, e.error.code()), (None, "INSUFFICIENT_FUNDS"));
    }

    #[test]
    fn existing_buildings_count_toward_limits_and_occupancy() {
        let opened = simulate(&empty_island(), 100, &sample_plan())
            .unwrap()
            .state;
        let e = rejected(&opened, 40, &[build(Kind::Tree, 7, 9)]);
        assert_eq!(e.error.code(), "OCCUPIED");
        let e = rejected(
            &opened,
            40,
            &[Action::Build {
                kind: Kind::Shop,
                x: 6,
                y: 12,
                name: Some("Second".into()),
                reference: None,
            }],
        );
        assert_eq!(e.error.code(), "LIMIT_REACHED");
    }

    #[test]
    fn listing_rules() {
        let island = empty_island();
        let list = |shop_ref: Option<&str>, price, stock| Action::List {
            shop_ref: shop_ref.map(Into::into),
            name: "拿铁".into(),
            description: String::new(),
            icon: Icon::Coffee,
            price,
            stock,
        };
        // 没有店铺不能上架
        assert_eq!(
            rejected(&island, 100, &[list(None, 5, 5)]).error.code(),
            "SHOP_NOT_FOUND"
        );
        assert_eq!(
            rejected(&island, 100, &[list(Some("x"), 5, 5)])
                .error
                .code(),
            "SHOP_NOT_FOUND"
        );
        // 店铺必须有名字
        let unnamed = build(Kind::Shop, 8, 9);
        assert_eq!(
            rejected(&island, 100, &[unnamed]).error.code(),
            "INVALID_TEXT"
        );

        let opened = simulate(&island, 100, &sample_plan()[..3]).unwrap().state;
        assert_eq!(
            rejected(&opened, 45, &[list(None, 0, 5)]).error.code(),
            "INVALID_PRICE"
        );
        assert_eq!(
            rejected(&opened, 45, &[list(None, 21, 5)]).error.code(),
            "INVALID_PRICE"
        );
        assert_eq!(
            rejected(&opened, 45, &[list(None, 5, 11)]).error.code(),
            "INVALID_RESTOCK"
        );
        let listed = simulate(&opened, 45, &[list(None, 20, 10)]).unwrap();
        assert_eq!(listed.balance_after, 35);
        // 每店 1 款
        assert_eq!(
            rejected(&listed.state, 35, &[list(None, 5, 1)])
                .error
                .code(),
            "ALREADY_LISTED"
        );
    }

    #[test]
    fn batch_size_is_1_to_8() {
        let island = empty_island();
        assert_eq!(rejected(&island, 100, &[]).error.code(), "EMPTY_BATCH");
        let nine: Vec<_> = (0..9).map(|i| build(Kind::Tree, i, 0)).collect();
        assert_eq!(
            rejected(&island, 100, &nine).error.code(),
            "TOO_MANY_ACTIONS"
        );
    }

    #[test]
    fn text_is_trimmed_and_bounded() {
        let island = empty_island();
        let shop = |name: &str| Action::Build {
            kind: Kind::Shop,
            x: 8,
            y: 9,
            name: Some(name.into()),
            reference: None,
        };
        assert_eq!(
            rejected(&island, 100, &[shop("   ")]).error.code(),
            "INVALID_TEXT"
        );
        assert_eq!(
            rejected(&island, 100, &[shop(&"店".repeat(25))])
                .error
                .code(),
            "INVALID_TEXT"
        );
        assert_eq!(
            rejected(&island, 100, &[shop("a\u{0}b")]).error.code(),
            "INVALID_TEXT"
        );
        let ok = simulate(&island, 100, &[shop("  猫咖  ")]).unwrap();
        assert_eq!(ok.state.shop_name(), Some("猫咖"));
    }

    /// 浏览器和 AI 提交的是同一份 JSON（技术方案 §3）。
    #[test]
    fn actions_parse_from_contract_json() {
        let json = r#"[
          {"type":"build","kind":"home","x":6,"y":9},
          {"type":"build","kind":"shop","x":8,"y":9,"name":"Fufu Coffee","ref":"shop1"},
          {"type":"list","shopRef":"shop1","name":"橘猫拿铁","icon":"coffee","price":5,"stock":5}
        ]"#;
        let actions: Vec<Action> = serde_json::from_str(json).unwrap();
        assert_eq!(actions.len(), 3);
        assert!(matches!(actions[2], Action::List { price: 5, .. }));
    }

    fn listed_island() -> IslandState {
        simulate(&empty_island(), 100, &sample_plan())
            .unwrap()
            .state
    }

    #[test]
    fn restock_adds_stock_and_costs_one_per_item() {
        let o = simulate(&listed_island(), 40, &[Action::Restock { stock: 5 }]).unwrap();
        assert_eq!((o.spent, o.balance_after), (5, 35));
        assert_eq!(o.state.listing.as_ref().unwrap().stock, 10);
        assert_eq!(
            o.events,
            [EventPayload::Restocked {
                added: 5,
                stock: 10
            }]
        );
    }

    #[test]
    fn restock_beyond_cap_is_rejected() {
        let mut st = listed_island();
        st.listing.as_mut().unwrap().stock = 18;
        let e = rejected(&st, 40, &[Action::Restock { stock: 3 }]);
        assert_eq!((e.index, e.error.code()), (Some(0), "STOCK_CAP_EXCEEDED"));
        assert_eq!(e.error, RuleError::StockCapExceeded { total: 21 });
    }

    #[test]
    fn restock_and_set_price_need_a_listing() {
        let e = rejected(&empty_island(), 100, &[Action::Restock { stock: 1 }]);
        assert_eq!(e.error.code(), "LISTING_NOT_FOUND");
        let e = rejected(&empty_island(), 100, &[Action::SetPrice { price: 5 }]);
        assert_eq!(e.error.code(), "LISTING_NOT_FOUND");
    }

    #[test]
    fn set_price_validates_range_and_is_free() {
        let e = rejected(&listed_island(), 40, &[Action::SetPrice { price: 21 }]);
        assert_eq!(e.error.code(), "INVALID_PRICE");
        let o = simulate(&listed_island(), 40, &[Action::SetPrice { price: 8 }]).unwrap();
        assert_eq!((o.spent, o.balance_after), (0, 40));
        assert_eq!(o.state.listing.as_ref().unwrap().price, 8);
        assert_eq!(o.events, [EventPayload::PriceChanged { from: 5, to: 8 }]);
    }

    #[test]
    fn restock_can_follow_list_in_same_batch() {
        let mut plan = sample_plan();
        plan.push(Action::Restock { stock: 2 });
        let o = simulate(&empty_island(), 100, &plan).unwrap();
        assert_eq!(o.spent, 62);
        assert_eq!(o.state.listing.as_ref().unwrap().stock, 7);
    }

    #[test]
    fn new_actions_parse_from_contract_json() {
        let a: Action = serde_json::from_str(r#"{"type":"restock","stock":4}"#).unwrap();
        assert_eq!(a, Action::Restock { stock: 4 });
        let a: Action = serde_json::from_str(r#"{"type":"set_price","price":9}"#).unwrap();
        assert_eq!(a, Action::SetPrice { price: 9 });
        assert_eq!(
            serde_json::to_string(&Action::SetPrice { price: 9 }).unwrap(),
            r#"{"type":"set_price","price":9}"#
        );
    }

    fn contrib(id: &str) -> Kind {
        Kind::Contrib(crate::contrib::DecorRef::by_id(id).unwrap())
    }

    /// 岛上前 n 块草地（按行扫描）。
    fn grass_cells(state: &IslandState, n: usize) -> Vec<(u8, u8)> {
        let mut cells = Vec::new();
        for y in 0..32 {
            for x in 0..32 {
                if state.terrain.tile(x, y) == Some(crate::terrain::Tile::Grass)
                    && state.building_at(x, y).is_none()
                {
                    cells.push((x, y));
                }
            }
        }
        cells.truncate(n);
        assert_eq!(cells.len(), n);
        cells
    }

    #[test]
    fn contrib_decor_costs_5_and_limits_5() {
        let island = empty_island();
        let cells = grass_cells(&island, 6);
        let five: Vec<_> = cells[..5]
            .iter()
            .map(|&(x, y)| build(contrib("test-crate"), x, y))
            .collect();
        let o = simulate(&island, 100, &five).unwrap();
        assert_eq!((o.spent, o.balance_after), (25, 75));
        assert_eq!(
            o.events[0],
            EventPayload::Built {
                kind: contrib("test-crate"),
                x: cells[0].0,
                y: cells[0].1,
                name: None,
            }
        );
        let (x, y) = cells[5];
        let e = rejected(&o.state, 75, &[build(contrib("test-crate"), x, y)]);
        assert_eq!(e.error, RuleError::LimitReached(contrib("test-crate")));
        assert_eq!(e.error.code(), "LIMIT_REACHED");
    }

    #[test]
    fn contrib_total_limit_is_20() {
        let mut island = empty_island();
        let cells = grass_cells(&island, 21);
        // 下架或未知的装饰不受每种 5 件的建造上限约束（它们本就不能新建），这里直接塞进状态。
        for (i, &(x, y)) in cells[..20].iter().enumerate() {
            let kind = match i {
                0..4 => contrib("test-crate"),
                4..12 => Kind::UnknownDecor,
                _ => contrib("test-old"),
            };
            island.buildings.push(Building {
                kind,
                x,
                y,
                name: None,
            });
        }
        // 内置装饰不计入合计。
        let (x, y) = cells[20];
        assert!(simulate(&island, 100, &[build(Kind::Tree, x, y)]).is_ok());

        // test-crate 只有 4 件，没到每种上限；挡住它的是合计上限。
        let e = rejected(&island, 100, &[build(contrib("test-crate"), x, y)]);
        assert_eq!(
            (e.index, e.error.clone()),
            (Some(0), RuleError::ContribLimitReached)
        );
        assert_eq!(e.error.code(), "CONTRIB_LIMIT_REACHED");
        // 合计 19 件时可以再建一件。
        island.buildings.pop();
        let o = simulate(&island, 100, &[build(contrib("test-crate"), x, y)]).unwrap();
        assert_eq!(o.balance_after, 95);
    }

    #[test]
    fn retired_decor_is_movable_but_not_buildable() {
        let island = empty_island();
        let cells = grass_cells(&island, 3);
        let (x, y) = cells[0];
        let e = rejected(&island, 100, &[build(contrib("test-old"), x, y)]);
        assert_eq!((e.index, e.error.clone()), (Some(0), RuleError::Retired));
        assert_eq!(e.error.code(), "RETIRED");
        // 未知装饰同样不能新建。
        let e = rejected(&island, 100, &[build(Kind::UnknownDecor, x, y)]);
        assert_eq!(e.error, RuleError::Retired);

        // 下架前建好的照常存在，可搬迁、可拆除。
        let built = EventPayload::Built {
            kind: contrib("test-old"),
            x,
            y,
            name: None,
        };
        let moved = EventPayload::Redesigned {
            edit: crate::design::Edit::Move { x, y, to: cells[1] },
        };
        let events = vec![built.clone(), moved];
        let st = crate::replay::replay(Terrain::generate(20261218), &events);
        assert_eq!(st.buildings.len(), 1);
        assert_eq!(
            (st.buildings[0].kind, st.buildings[0].x, st.buildings[0].y),
            (contrib("test-old"), cells[1].0, cells[1].1)
        );
        let mut removed = st.clone();
        removed
            .redesign(&crate::design::Edit::Remove {
                x: cells[1].0,
                y: cells[1].1,
            })
            .unwrap();
        assert!(removed.buildings.is_empty());

        // 事件经 JSON 往返后回放结果一致。
        let json = serde_json::to_string(&events).unwrap();
        assert!(json.contains("\"c-test-old\""));
        let parsed: Vec<EventPayload> = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, events);
        assert_eq!(
            crate::replay::replay(Terrain::generate(20261218), &parsed),
            st
        );
    }

    #[test]
    fn retired_icon_cannot_be_listed_but_existing_listing_stays() {
        use crate::contrib::IconRef;
        let faded = Icon::Contrib(IconRef::by_id("test-faded").unwrap());
        let star = Icon::Contrib(IconRef::by_id("test-star").unwrap());
        let opened = simulate(&empty_island(), 100, &sample_plan()[..3])
            .unwrap()
            .state;
        let list = |icon| Action::List {
            shop_ref: None,
            name: "星星".into(),
            description: String::new(),
            icon,
            price: 5,
            stock: 5,
        };
        let e = rejected(&opened, 45, &[list(faded)]);
        assert_eq!((e.index, e.error.clone()), (Some(0), RuleError::Retired));
        let o = simulate(&opened, 45, &[list(star)]).unwrap();
        assert_eq!(o.state.listing.as_ref().unwrap().icon, star);

        // 下架前上架的商品照常补货、改价，回放不变。
        let mut st = opened.clone();
        st.listing = Some(Listing {
            name: "星星".into(),
            description: String::new(),
            icon: faded,
            price: 5,
            stock: 5,
        });
        let o = simulate(
            &st,
            45,
            &[Action::Restock { stock: 2 }, Action::SetPrice { price: 6 }],
        )
        .unwrap();
        let l = o.state.listing.as_ref().unwrap();
        assert_eq!((l.icon, l.stock, l.price), (faded, 7, 6));

        let listed = EventPayload::Listed {
            name: "星星".into(),
            icon: faded,
            price: 5,
            stock: 5,
        };
        let json = serde_json::to_string(&listed).unwrap();
        assert!(json.contains("\"c-test-faded\""));
        let parsed: EventPayload = serde_json::from_str(&json).unwrap();
        let replayed = crate::replay::replay(Terrain::generate(20261218), &[parsed]);
        assert_eq!(replayed.listing.unwrap().icon, faded);
    }

    #[test]
    fn new_event_kinds() {
        let k = |e: EventPayload| e.kind();
        assert_eq!(
            k(EventPayload::Restocked { added: 1, stock: 1 }),
            "restocked"
        );
        assert_eq!(
            k(EventPayload::PriceChanged { from: 1, to: 2 }),
            "price_changed"
        );
        let sold = EventPayload::Sold {
            purchase_id: 1,
            buyer: "a".into(),
            name: "n".into(),
            price: 5,
        };
        assert_eq!(k(sold), "sold");
        let bought = EventPayload::Bought {
            purchase_id: 1,
            seller: "a".into(),
            shop: "s".into(),
            name: "n".into(),
            price: 5,
        };
        assert_eq!(k(bought), "bought");
    }
}
