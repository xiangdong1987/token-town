//! 由事件序列回放出某一时刻的岛屿状态。

use serde::{Deserialize, Deserializer};

use crate::Kind;
use crate::island::{Building, EventPayload, Icon, IslandState, Listing};
use crate::terrain::Terrain;
use crate::wonder::Wonder;

/// 从库里读回的一条岛史事件，只用于回放。
///
/// 与直接反序列化 [`EventPayload`] 的区别：`built` 与 `listed` 里本版不认识的贡献素材
/// （`c-<id>`，来自更新的版本或被误删的素材）不报错——种类读成 [`Kind::UnknownDecor`]，
/// 图标读成 [`crate::contrib::UNKNOWN_ICON_STAND_IN`] 并在 `unknown_icon` 里带出原文。
/// 它故意不能序列化：读出来的占位不得写回事件、库或快照。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredEvent {
    pub payload: EventPayload,
    /// 仅当 `listed` 的图标是本版不认识的贡献图标时，为库里的原文。
    pub unknown_icon: Option<String>,
}

/// 宽容读取的种类。
struct StoredKind(Kind);

impl<'de> Deserialize<'de> for StoredKind {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        Kind::from_stored(&s)
            .map(StoredKind)
            .ok_or_else(|| serde::de::Error::custom(format!("未知的建筑种类「{s}」")))
    }
}

/// 宽容读取的图标：（内存里用的图标，本版不认识时的原文）。
struct StoredIcon(Icon, Option<String>);

impl<'de> Deserialize<'de> for StoredIcon {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        match Icon::from_stored(&s) {
            Some((icon, false)) => Ok(StoredIcon(icon, None)),
            Some((icon, true)) => Ok(StoredIcon(icon, Some(s))),
            None => Err(serde::de::Error::custom(format!("未知的商品图标「{s}」"))),
        }
    }
}

/// `built` 与 `listed` 用宽容字段另读，其余事件按 [`EventPayload`] 原样读。
#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Tolerant {
    Built {
        kind: StoredKind,
        x: u8,
        y: u8,
        name: Option<String>,
    },
    Listed {
        name: String,
        icon: StoredIcon,
        price: u32,
        stock: u32,
    },
    #[serde(untagged)]
    Other(EventPayload),
}

impl<'de> Deserialize<'de> for StoredEvent {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(match Tolerant::deserialize(d)? {
            Tolerant::Built { kind, x, y, name } => StoredEvent {
                payload: EventPayload::Built {
                    kind: kind.0,
                    x,
                    y,
                    name,
                },
                unknown_icon: None,
            },
            Tolerant::Listed {
                name,
                icon: StoredIcon(icon, raw),
                price,
                stock,
            } => StoredEvent {
                payload: EventPayload::Listed {
                    name,
                    icon,
                    price,
                    stock,
                },
                unknown_icon: raw,
            },
            Tolerant::Other(payload) => StoredEvent {
                payload,
                unknown_icon: None,
            },
        })
    }
}

/// [`replay_stored`] 的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Replayed {
    pub state: IslandState,
    /// 回放出的商品图标若是本版不认识的贡献图标，为库里的原文；对外显示用它替换替身。
    pub listing_icon: Option<String>,
}

/// 回放从库里读回的事件（见 [`StoredEvent`]）。
pub fn replay_stored(terrain: Terrain, events: &[StoredEvent]) -> Replayed {
    let mut listing_icon = None;
    let mut payloads = Vec::with_capacity(events.len());
    for e in events {
        // 商品只由上架事件整体替换，所以最后一次上架的原文就是回放出的商品图标原文。
        if matches!(e.payload, EventPayload::Listed { .. }) {
            listing_icon.clone_from(&e.unknown_icon);
        }
        payloads.push(e.payload.clone());
    }
    let state = replay(terrain, &payloads);
    let listing_icon = listing_icon.filter(|_| state.listing.is_some());
    Replayed {
        state,
        listing_icon,
    }
}

/// 按顺序折叠事件。遇到不合顺序的事件时忽略，绝不 panic。
pub fn replay(terrain: Terrain, events: &[EventPayload]) -> IslandState {
    let mut state = IslandState::new(terrain);
    for e in events {
        match e {
            EventPayload::Redesigned { edit } => {
                let _ = state.redesign(edit);
            }
            EventPayload::Built { kind, x, y, name } => state.buildings.push(Building {
                kind: *kind,
                x: *x,
                y: *y,
                name: name.clone(),
            }),
            EventPayload::Listed {
                name,
                icon,
                price,
                stock,
            } => {
                state.listing = Some(Listing {
                    name: name.clone(),
                    description: String::new(),
                    icon: *icon,
                    price: *price,
                    stock: *stock,
                })
            }
            EventPayload::Restocked { stock, .. } | EventPayload::NpcSale { stock, .. } => {
                if let Some(l) = state.listing.as_mut() {
                    l.stock = *stock;
                }
            }
            EventPayload::PriceChanged { to, .. } => {
                if let Some(l) = state.listing.as_mut() {
                    l.price = *to;
                }
            }
            EventPayload::Sold { .. } => {
                if let Some(l) = state.listing.as_mut() {
                    l.stock = l.stock.saturating_sub(1);
                }
            }
            EventPayload::WonderPlaced { wonder_id, cells } => state.wonders.push(Wonder {
                id: *wonder_id,
                cells: cells.clone(),
            }),
            EventPayload::WonderRemoved { wonder_id } => {
                state.wonders.retain(|w| w.id != *wonder_id)
            }
            EventPayload::Settled { .. }
            | EventPayload::ShopOpened { .. }
            | EventPayload::Bought { .. }
            | EventPayload::NoteWritten { .. }
            | EventPayload::MessageLeft { .. } => {}
        }
    }
    state
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Kind, island::Icon};

    fn events() -> Vec<EventPayload> {
        vec![
            EventPayload::Settled {
                nickname: "a".into(),
                balance: 100,
            },
            EventPayload::Built {
                kind: Kind::Home,
                x: 6,
                y: 9,
                name: None,
            },
            EventPayload::Built {
                kind: Kind::Shop,
                x: 8,
                y: 9,
                name: Some("Fufu".into()),
            },
            EventPayload::ShopOpened {
                name: "Fufu".into(),
            },
            EventPayload::Listed {
                name: "拿铁".into(),
                icon: Icon::Coffee,
                price: 5,
                stock: 5,
            },
            EventPayload::Sold {
                purchase_id: 1,
                buyer: "b".into(),
                name: "拿铁".into(),
                price: 5,
            },
        ]
    }

    fn t() -> Terrain {
        Terrain::generate(20261218)
    }

    #[test]
    fn prefixes_and_full() {
        let ev = events();
        let before_shop = replay(t(), &ev[..3]);
        assert!(before_shop.shop().is_some()); // built 已含店铺建筑
        let none = replay(t(), &ev[..2]);
        assert!(none.shop().is_none());
        assert_eq!(replay(t(), &ev[..4]).listing, None);
        assert_eq!(replay(t(), &ev[..5]).listing.unwrap().stock, 5);
        assert_eq!(replay(t(), &ev).listing.unwrap().stock, 4);
    }

    #[test]
    fn restock_and_price() {
        let mut ev = events()[..5].to_vec();
        ev.push(EventPayload::Restocked { added: 3, stock: 8 });
        ev.push(EventPayload::PriceChanged { from: 5, to: 7 });
        let l = replay(t(), &ev).listing.unwrap();
        assert_eq!((l.stock, l.price), (8, 7));
    }

    #[test]
    fn sold_saturates_and_odd_order_is_safe() {
        let ev = vec![
            EventPayload::Restocked { added: 1, stock: 1 },
            EventPayload::PriceChanged { from: 1, to: 2 },
            EventPayload::Sold {
                purchase_id: 1,
                buyer: "b".into(),
                name: "x".into(),
                price: 1,
            },
            EventPayload::Listed {
                name: "x".into(),
                icon: Icon::Tea,
                price: 1,
                stock: 0,
            },
            EventPayload::Sold {
                purchase_id: 2,
                buyer: "b".into(),
                name: "x".into(),
                price: 1,
            },
        ];
        assert_eq!(replay(t(), &ev).listing.unwrap().stock, 0);
    }

    fn stored(json: &str) -> StoredEvent {
        serde_json::from_str(json).unwrap_or_else(|e| panic!("{json}: {e}"))
    }

    /// 岛史里有本版不认识的贡献素材（新版本写下的，或素材被误删）：照常回放，
    /// 未知装饰落到 `UnknownDecor`，未知图标在内存里用替身、原文另行带出。
    #[test]
    fn stored_events_tolerate_unknown_contrib() {
        let ev = [
            stored(r#"{"type":"settled","nickname":"a","balance":100}"#),
            stored(r#"{"type":"built","kind":"home","x":6,"y":9,"name":null}"#),
            stored(r#"{"type":"built","kind":"shop","x":8,"y":9,"name":"Fufu"}"#),
            stored(r#"{"type":"built","kind":"c-test-crate","x":9,"y":9,"name":null}"#),
            stored(r#"{"type":"built","kind":"c-from-future","x":10,"y":9,"name":null}"#),
            stored(r#"{"type":"shop_opened","name":"Fufu"}"#),
            stored(r#"{"type":"listed","name":"星","icon":"c-from-future","price":5,"stock":5}"#),
            stored(r#"{"type":"sold","purchase_id":1,"buyer":"b","name":"星","price":5}"#),
        ];
        let r = replay_stored(t(), &ev);
        let kinds: Vec<Kind> = r.state.buildings.iter().map(|b| b.kind).collect();
        assert_eq!(
            kinds,
            [
                Kind::Home,
                Kind::Shop,
                Kind::Contrib(crate::contrib::DecorRef::by_id("test-crate").unwrap()),
                Kind::UnknownDecor,
            ]
        );
        let l = r.state.listing.as_ref().unwrap();
        assert_eq!(
            (l.icon, l.stock),
            (crate::contrib::UNKNOWN_ICON_STAND_IN, 4)
        );
        assert_eq!(r.listing_icon.as_deref(), Some("c-from-future"));
        // 对外 JSON：未知装饰写 c-unknown。
        assert_eq!(
            serde_json::to_value(&r.state.buildings[3]).unwrap()["kind"],
            "c-unknown"
        );
    }

    /// 认识的素材照常解析，与严格解析结果一致；之后重新上架认识的图标，原文随之清掉。
    #[test]
    fn stored_events_known_contrib_unchanged() {
        let star = Icon::Contrib(crate::contrib::IconRef::by_id("test-star").unwrap());
        for json in [
            r#"{"type":"built","kind":"c-test-old","x":1,"y":2,"name":null}"#,
            r#"{"type":"listed","name":"星","icon":"c-test-star","price":5,"stock":5}"#,
            r#"{"type":"listed","name":"茶","icon":"tea","price":5,"stock":5}"#,
            r#"{"type":"redesigned","edit":{"type":"rename","target":"town","name":"镇"}}"#,
            r#"{"type":"note_written","content_id":3,"about_seq":9}"#,
        ] {
            let strict: EventPayload = serde_json::from_str(json).unwrap();
            let s = stored(json);
            assert_eq!(s.payload, strict, "{json}");
            assert_eq!(s.unknown_icon, None, "{json}");
        }
        let ev = [
            stored(r#"{"type":"listed","name":"x","icon":"c-from-future","price":1,"stock":1}"#),
            stored(r#"{"type":"listed","name":"星","icon":"c-test-star","price":5,"stock":5}"#),
        ];
        let r = replay_stored(t(), &ev);
        assert_eq!(r.state.listing.unwrap().icon, star);
        assert_eq!(r.listing_icon, None);
    }

    /// 宽容只针对 `c-` 开头的贡献素材；其他坏数据照样报错，严格解析也不变。
    #[test]
    fn stored_events_still_reject_garbage() {
        for json in [
            r#"{"type":"built","kind":"teapot","x":1,"y":2,"name":null}"#,
            r#"{"type":"listed","name":"x","icon":"teapot","price":1,"stock":1}"#,
            r#"{"type":"built","kind":"c-from-future","x":1}"#,
            r#"{"type":"exploded"}"#,
        ] {
            assert!(serde_json::from_str::<StoredEvent>(json).is_err(), "{json}");
        }
        assert!(
            serde_json::from_str::<EventPayload>(
                r#"{"type":"built","kind":"c-from-future","x":1,"y":2,"name":null}"#
            )
            .is_err()
        );
        assert!(
            serde_json::from_str::<EventPayload>(
                r#"{"type":"listed","name":"x","icon":"c-from-future","price":1,"stock":1}"#
            )
            .is_err()
        );
    }

    #[test]
    fn new_events_roundtrip() {
        for e in [
            EventPayload::NoteWritten {
                content_id: 3,
                about_seq: 9,
            },
            EventPayload::MessageLeft { content_id: 4 },
        ] {
            let j = serde_json::to_string(&e).unwrap();
            assert_eq!(serde_json::from_str::<EventPayload>(&j).unwrap(), e);
        }
        assert_eq!(
            EventPayload::MessageLeft { content_id: 1 }.kind(),
            "message_left"
        );
        assert_eq!(
            serde_json::to_string(&EventPayload::NoteWritten {
                content_id: 3,
                about_seq: 9
            })
            .unwrap(),
            r#"{"type":"note_written","content_id":3,"about_seq":9}"#
        );
    }

    #[test]
    fn replay_folds_wonder_events() {
        let placed = |wonder_id, x| EventPayload::WonderPlaced {
            wonder_id,
            cells: vec![(x, 9, 0)],
        };
        let removed = |wonder_id| EventPayload::WonderRemoved { wonder_id };
        let ids = |ev: &[EventPayload]| -> Vec<i64> {
            replay(t(), ev).wonders.iter().map(|w| w.id).collect()
        };
        assert_eq!(ids(&[placed(1, 6)]), [1]);
        assert_eq!(replay(t(), &[placed(1, 6)]).wonders[0].cells, [(6, 9, 0)]);
        assert!(ids(&[placed(1, 6), removed(1)]).is_empty());
        assert_eq!(ids(&[placed(1, 6), removed(1), placed(2, 6)]), [2]);
        assert_eq!(placed(1, 6).kind(), "wonder_placed");
        assert_eq!(removed(1).kind(), "wonder_removed");
    }

    #[test]
    fn stored_event_reads_wonder_events() {
        assert_eq!(
            stored(r#"{"type":"wonder_placed","wonder_id":7,"cells":[[3,10,0]]}"#).payload,
            EventPayload::WonderPlaced {
                wonder_id: 7,
                cells: vec![(3, 10, 0)]
            }
        );
        assert_eq!(
            stored(r#"{"type":"wonder_removed","wonder_id":7}"#).payload,
            EventPayload::WonderRemoved { wonder_id: 7 }
        );
    }
}
