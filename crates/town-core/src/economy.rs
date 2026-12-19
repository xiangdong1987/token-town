//! 小镇经营按整轮推进。余下的秒数由服务端保留，客户端不提供时间或产量。
use crate::Kind;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const PERIOD: i64 = 120;
pub const MAX_ROUNDS: i64 = 8 * 3600 / PERIOD;
pub const CAP: u32 = 40;
pub const BUDGET: u32 = 30;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Resource {
    Fruit,
    Wheat,
    Flour,
    Vegetables,
    Fish,
    Software,
}

impl Resource {
    pub fn value(self) -> u32 {
        match self {
            Self::Software => 3,
            Self::Flour | Self::Vegetables => 2,
            _ => 1,
        }
    }

    pub fn prices() -> BTreeMap<Self, u32> {
        use Resource::*;
        [Fruit, Wheat, Flour, Vegetables, Fish, Software]
            .into_iter()
            .map(|r| (r, r.value()))
            .collect()
    }
}

#[derive(Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Warehouse {
    pub goods: BTreeMap<Resource, u32>,
    pub round: u32,
    pub spent: u32,
}

#[derive(Default, Debug, Serialize, PartialEq)]
pub struct Report {
    pub produced: BTreeMap<Resource, u32>,
    pub milled: u32,
    pub shop: u32,
    pub stalls: BTreeMap<Resource, u32>,
    pub income: u32,
}

impl Warehouse {
    pub fn take(&mut self, kind: Resource, qty: u32) -> bool {
        let n = self.goods.entry(kind).or_default();
        if *n < qty || qty == 0 {
            return false;
        }
        *n -= qty;
        true
    }

    fn produce(&mut self, report: &mut Report, kind: Resource, qty: u32) {
        let n = self.goods.entry(kind).or_default();
        let added = qty.min(CAP - *n);
        if added > 0 {
            *n += added;
            *report.produced.entry(kind).or_default() += added;
        }
    }

    /// 每十轮重置全岛客流预算。商品优先，摊位用剩余预算收购仓库里的货。
    pub fn advance(
        &mut self,
        rounds: u32,
        buildings: &[Kind],
        mut stock: u32,
        price: u32,
    ) -> Report {
        use Resource::*;
        let has = |kind| buildings.contains(&kind);
        let trees = buildings.iter().filter(|&&k| k == Kind::Tree).count() as u32;
        let mut r = Report::default();
        for _ in 0..rounds {
            let phase = self.round;
            self.produce(&mut r, Fruit, trees);
            if has(Kind::Barn) {
                self.produce(&mut r, Wheat, 1)
            }
            if has(Kind::Greenhouse) {
                self.produce(&mut r, Vegetables, 1)
            }
            if has(Kind::Boathouse) {
                self.produce(&mut r, Fish, 1)
            }
            if phase % 2 == 1 && (has(Kind::Studio) || has(Kind::Desk)) {
                self.produce(&mut r, Software, 1)
            }
            if has(Kind::Windmill)
                && self.goods.get(&Flour).copied().unwrap_or(0) < CAP
                && self.take(Wheat, 1)
            {
                r.milled += 1;
                self.produce(&mut r, Flour, 1);
            }
            // 不同轮次访客的单件心理价位为 5 / 10 / 15 币。
            if stock > 0 && price <= 5 * (1 + phase % 3) && self.spent + price <= BUDGET {
                stock -= 1;
                r.shop += 1;
                r.income += price;
                self.spent += price;
            }
            for (stall, kind, value) in [(Kind::Fruitstall, Fruit, 2), (Kind::Fishstall, Fish, 3)] {
                if has(stall) && self.spent + value <= BUDGET && self.take(kind, 1) {
                    self.spent += value;
                    r.income += value;
                    *r.stalls.entry(kind).or_default() += 1;
                }
            }
            self.round = (phase + 1) % 10;
            if self.round == 0 {
                self.spent = 0
            }
        }
        r
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Resource::*;
    #[test]
    fn production_and_storage() {
        let mut w = Warehouse::default();
        let b = [
            Kind::Tree,
            Kind::Tree,
            Kind::Barn,
            Kind::Greenhouse,
            Kind::Boathouse,
            Kind::Studio,
            Kind::Desk,
            Kind::Windmill,
        ];
        let r = w.advance(2, &b, 0, 0);
        assert_eq!(r.milled, 2);
        assert_eq!(
            w.goods,
            BTreeMap::from([
                (Fruit, 4),
                (Wheat, 0),
                (Flour, 2),
                (Vegetables, 2),
                (Fish, 2),
                (Software, 1)
            ])
        );
        w.advance(238, &b, 0, 0);
        assert!(w.goods.values().all(|n| *n == CAP));
        assert!(!w.take(Fish, 41));
        assert!(w.take(Fish, 40));
    }
    #[test]
    fn budget_stock_and_offline_match() {
        let b = [
            Kind::Tree,
            Kind::Fruitstall,
            Kind::Boathouse,
            Kind::Fishstall,
        ];
        let mut w = Warehouse::default();
        let r = w.advance(10, &b, 20, 5);
        assert_eq!(
            (r.income, r.shop, r.stalls[&Fruit], r.stalls[&Fish]),
            (30, 3, 3, 3)
        );
        assert_eq!(w.spent, 0);
        let mut online = Warehouse::default();
        let mut stock = 20;
        for _ in 0..10 {
            stock -= online.advance(1, &b, stock, 5).shop
        }
        assert_eq!(online, w);
        assert_eq!(stock, 17);
        assert_eq!(w.advance(10, &[], 20, 16).shop, 0);
        assert_eq!(w.advance(10, &[], 1, 5).shop, 1);
    }
}
