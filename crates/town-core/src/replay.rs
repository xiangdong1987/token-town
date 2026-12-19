//! 由事件序列回放出某一时刻的岛屿状态。

use crate::island::{Building, EventPayload, IslandState, Listing};
use crate::terrain::Terrain;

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
}
