//! 购买与每日委托规则。

use crate::island::Listing;
use crate::{DAILY_GRANT, DAILY_THRESHOLD, RuleError};

/// 校验一次购买，返回成交单价。
/// 顺序：不能买自己 → 有在售商品 → 单价一致 → 有库存 → 余额足够。
pub fn check_purchase(
    listing: Option<&Listing>,
    buyer_balance: u32,
    expected_price: u32,
    is_own_shop: bool,
) -> Result<u32, RuleError> {
    if is_own_shop {
        return Err(RuleError::CannotBuyOwn);
    }
    let listing = listing.ok_or(RuleError::ListingNotFound)?;
    if listing.price != expected_price {
        return Err(RuleError::PriceChanged {
            expected: expected_price,
            actual: listing.price,
        });
    }
    if listing.stock == 0 {
        return Err(RuleError::SoldOut);
    }
    if buyer_balance < listing.price {
        return Err(RuleError::InsufficientFunds {
            needed: listing.price,
            available: buyer_balance,
        });
    }
    Ok(listing.price)
}

/// 每日委托：余额低于门槛且当天未领过，补 DAILY_GRANT，返回领取后余额。
pub fn claim_daily(
    balance: u32,
    last_claim_day: Option<i64>,
    today: i64,
) -> Result<u32, RuleError> {
    if balance >= DAILY_THRESHOLD {
        return Err(RuleError::DailyNotEligible);
    }
    if last_claim_day == Some(today) {
        return Err(RuleError::DailyAlreadyClaimed);
    }
    Ok(balance + DAILY_GRANT)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::RuleError;
    use crate::island::{Icon, Listing};

    fn listing(price: u32, stock: u32) -> Listing {
        Listing {
            name: "橘猫拿铁".into(),
            description: String::new(),
            icon: Icon::Coffee,
            price,
            stock,
        }
    }

    fn code(r: Result<u32, RuleError>) -> &'static str {
        r.unwrap_err().code()
    }

    #[test]
    fn purchase_happy_path_returns_unit_price() {
        assert_eq!(check_purchase(Some(&listing(5, 5)), 100, 5, false), Ok(5));
    }

    #[test]
    fn purchase_rejections() {
        let l = listing(5, 5);
        assert_eq!(
            code(check_purchase(Some(&l), 100, 5, true)),
            "CANNOT_BUY_OWN"
        );
        assert_eq!(
            code(check_purchase(None, 100, 5, false)),
            "LISTING_NOT_FOUND"
        );
        let e = check_purchase(Some(&l), 100, 4, false).unwrap_err();
        assert_eq!(
            e,
            RuleError::PriceChanged {
                expected: 4,
                actual: 5
            }
        );
        assert_eq!(e.code(), "PRICE_CHANGED");
        assert_eq!(
            code(check_purchase(Some(&listing(5, 0)), 100, 5, false)),
            "SOLD_OUT"
        );
        assert_eq!(
            code(check_purchase(Some(&l), 4, 5, false)),
            "INSUFFICIENT_FUNDS"
        );
    }

    #[test]
    fn purchase_check_order() {
        // 自买优先于售罄
        assert_eq!(
            code(check_purchase(Some(&listing(5, 0)), 100, 5, true)),
            "CANNOT_BUY_OWN"
        );
        // 缺商品优先于自买? 自买先判
        assert_eq!(code(check_purchase(None, 100, 5, true)), "CANNOT_BUY_OWN");
        // 价格变动优先于售罄
        assert_eq!(
            code(check_purchase(Some(&listing(5, 0)), 100, 4, false)),
            "PRICE_CHANGED"
        );
        // 售罄优先于余额
        assert_eq!(
            code(check_purchase(Some(&listing(5, 0)), 1, 5, false)),
            "SOLD_OUT"
        );
    }

    #[test]
    fn daily_claim_rules() {
        assert_eq!(claim_daily(9, None, 1), Ok(14));
        assert_eq!(
            claim_daily(10, None, 1).unwrap_err().code(),
            "DAILY_NOT_ELIGIBLE"
        );
        assert_eq!(
            claim_daily(9, Some(1), 1).unwrap_err().code(),
            "DAILY_ALREADY_CLAIMED"
        );
        assert_eq!(claim_daily(9, Some(1), 2), Ok(14));
    }
}
