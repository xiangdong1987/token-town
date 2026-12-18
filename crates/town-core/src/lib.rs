//! Token Town 规则内核。M0 只放首批经济规则，供后续命令处理器复用。
//!
//! 金额一律为整数游戏币；相同输入和规则版本必须得到相同结果。

/// 规则版本，写入事件，回放时据此选择规则。
pub const RULES_VERSION: u32 = 1;

/// 每个试玩账号入驻时一次性获得的余额。
pub const STARTING_BALANCE: u32 = 100;

/// 每件备货的成本。
pub const RESTOCK_UNIT_COST: u32 = 1;

/// 单次备货件数范围。
pub const RESTOCK_RANGE: std::ops::RangeInclusive<u32> = 1..=10;

/// 可建造的物件。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Home,
    Tree,
    Shop,
}

impl Kind {
    /// 建造价格（游戏设计 §4）。
    pub const fn cost(self) -> u32 {
        match self {
            Kind::Home => 20,
            Kind::Tree => 5,
            Kind::Shop => 30,
        }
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
    InsufficientFunds { needed: u32, available: u32 },
    InvalidRestock(u32),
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
