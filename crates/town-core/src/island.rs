//! 一座岛的状态与建造、上架规则。所有校验整批进行：任一动作失败，整批无变化。

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::terrain::{Terrain, Tile};
use crate::{Kind, RESTOCK_RANGE, RuleError, STOCK_CAP, Spend, apply_spends};

/// 每批动作上限。
pub const MAX_ACTIONS: usize = 8;
/// 单价范围。
pub const PRICE_RANGE: std::ops::RangeInclusive<u32> = 1..=20;
/// 店名、商品名最大字符数。
pub const NAME_MAX_CHARS: usize = 24;
/// 商品介绍最大字符数。
pub const DESCRIPTION_MAX_CHARS: usize = 80;

/// 商品预设图标。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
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
    pub listing: Option<Listing>,
}

impl IslandState {
    pub fn new(terrain: Terrain) -> Self {
        IslandState {
            design: Default::default(),
            terrain,
            buildings: Vec::new(),
            listing: None,
        }
    }

    pub fn shop(&self) -> Option<&Building> {
        self.buildings.iter().find(|b| b.kind == Kind::Shop)
    }

    pub fn shop_name(&self) -> Option<&str> {
        self.shop().and_then(|b| b.name.as_deref())
    }

    fn building_at(&self, x: u8, y: u8) -> Option<&Building> {
        self.buildings.iter().find(|b| b.x == x && b.y == y)
    }

    fn count(&self, kind: Kind) -> usize {
        self.buildings.iter().filter(|b| b.kind == kind).count()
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
            match st.terrain.tile(x, y) {
                None => return Err(RuleError::OutOfBounds { x, y }),
                Some(Tile::Grass) => {}
                Some(_) => return Err(RuleError::NotBuildable { x, y }),
            }
            if st.building_at(x, y).is_some() {
                return Err(RuleError::Occupied { x, y });
            }
            if st.count(kind) >= kind.limit() {
                return Err(RuleError::LimitReached(kind));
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
