// Derived from RaoFoundation/subtensor sdk/python/bittensor/error_descriptions/lending.py @ e51a5410a594c9e9db91ea3cac66c093e0c832ce (Apache-2.0); modified by rtao.
//! Stable plain-language remedies for the Lending pallet.

use serde::Serialize;

use crate::errors::{CHAIN_ERRORS, DISPATCH_ERRORS};

/// A pinned guide for one Lending pallet variant.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LendingErrorGuide {
    /// Stable user-facing diagnostic code.
    pub code: &'static str,
    /// Exact chain variant.
    pub name: &'static str,
    /// A short description of the failure.
    pub what: &'static str,
    /// Why the chain rejected the operation.
    pub why: &'static str,
    next: &'static str,
}

/// The five-field wire and display projection of a guide.
#[derive(Debug, Eq, PartialEq, Serialize)]
pub struct RenderedGuide {
    /// Stable user-facing diagnostic code.
    pub code: &'static str,
    /// Exact chain variant.
    pub name: &'static str,
    /// A short description of the failure.
    pub what: &'static str,
    /// Why the chain rejected the operation.
    pub why: &'static str,
    /// Action with the supplied subnet and command group filled in.
    pub next: String,
}

impl LendingErrorGuide {
    /// Fill the pinned placeholders, retaining the generic values when unknown.
    pub fn render(self, netuid: Option<u16>, group: Option<&str>) -> RenderedGuide {
        let subnet = netuid.map_or_else(|| "N".to_owned(), |uid| uid.to_string());
        let mut next = self.next.replace("{netuid}", &subnet);
        if next.contains("{close_commands}") {
            let commands = match group {
                Some(group @ ("short" | "borrow" | "long")) => {
                    format!("`rtao lending {group} close --netuid {subnet}`")
                }
                _ => format!(
                    "`rtao lending short close --netuid {subnet}`, `rtao lending borrow close --netuid {subnet}`, or `rtao lending long close --netuid {subnet}`"
                ),
            };
            next = next.replace("{close_commands}", &commands);
        }
        RenderedGuide {
            code: self.code,
            name: self.name,
            what: self.what,
            why: self.why,
            next,
        }
    }
}

/// Resolve a stable guide code case-insensitively.
pub fn by_code(code: &str) -> Option<&'static LendingErrorGuide> {
    GUIDES
        .iter()
        .find(|guide| guide.code.eq_ignore_ascii_case(code))
}

/// Resolve the exact variant using pallet identity, known call context, or unique ownership.
pub fn for_error(
    name: &str,
    pallet: Option<&str>,
    lending_call: bool,
) -> Option<&'static LendingErrorGuide> {
    let guide = GUIDES.iter().find(|guide| guide.name == name)?;
    let belongs_to_lending = pallet.map_or_else(
        || {
            lending_call
                || (!DISPATCH_ERRORS.iter().any(|(variant, _)| *variant == name)
                    && CHAIN_ERRORS
                        .iter()
                        .any(|variant| variant.name == name && variant.pallets == ["Lending"]))
        },
        |pallet| pallet == "Lending",
    );
    belongs_to_lending.then_some(guide)
}

/// Operator-facing group for an opening or closing lending intent.
pub fn operation_group(operation: &str) -> Option<&'static str> {
    match operation {
        "open_short" | "close_short" => Some("short"),
        "open_long" | "close_long" => Some("borrow"),
        "open_buy_long" | "close_buy_long" => Some("long"),
        _ => None,
    }
}

const SWITCHED_OFF_RETRY: &str = r#"Check the switches with `rtao lending params` and try again once they are on. If they were switched on a moment ago, retry in the next block."#;

/// Pinned guides in stable-code order.
pub const GUIDES: &[LendingErrorGuide] = &[
    LendingErrorGuide {
        code: "LEND-E000",
        name: r#"ShortingDisabled"#,
        what: r#"Opening new shorts is switched off on this network."#,
        why: r#"The network's administrators have turned off new shorts. Shorts that are already open are not affected: they can still be closed. New shorts are also refused in the one block in which lending was first switched on."#,
        next: SWITCHED_OFF_RETRY,
    },
    LendingErrorGuide {
        code: "LEND-E001",
        name: r#"DissolutionInProgress"#,
        what: r#"This subnet is being shut down, so no position on it can be opened or closed."#,
        why: r#"When a subnet is shut down, the chain settles every position on it by itself and pays out what each one is owed. There is nothing for you to do."#,
        next: r#"Follow your positions with `rtao lending positions`; a position leaves the list once the shutdown has settled it. Open new positions on another subnet."#,
    },
    LendingErrorGuide {
        code: "LEND-E002",
        name: r#"SubnetNotInEmission"#,
        what: r#"Positions cannot be opened on this subnet right now."#,
        why: r#"Root has no lending pool, and a short cannot open before its subnet has started. A stable one-for-one subnet has a separate error."#,
        next: r#"Check the subnet with `rtao lending market --netuid {netuid}`, or pick a started dynamic subnet from `rtao subnets list`."#,
    },
    LendingErrorGuide {
        code: "LEND-E003",
        name: r#"PositionExists"#,
        what: r#"You already have this kind of position on this subnet."#,
        why: r#"A wallet can hold at most one short, one borrow and one long on each subnet."#,
        next: r#"See it with `rtao lending show --netuid {netuid}`. To open a new one, close it first with {close_commands}."#,
    },
    LendingErrorGuide {
        code: "LEND-E004",
        name: r#"TooManyPositions"#,
        what: r#"Your wallet already holds the most lending positions allowed."#,
        why: r#"The chain limits how many shorts, borrows and longs one wallet can hold in total, across all subnets."#,
        next: r#"List them with `rtao lending positions`. Before opening another, use `rtao lending short close --netuid N`, `rtao lending borrow close --netuid N`, or `rtao lending long close --netuid N` to free a slot."#,
    },
    LendingErrorGuide {
        code: "LEND-E005",
        name: r#"NoPosition"#,
        what: r#"You have no open position of this kind on this subnet."#,
        why: r#"There is nothing to close or quote. The position was never opened, was already closed, or the chain ended it: it ran out of collateral, reached its longest duration, or its subnet was shut down."#,
        next: r#"List what you hold with `rtao lending positions`, or look at this subnet with `rtao lending show --netuid {netuid}`."#,
    },
    LendingErrorGuide {
        code: "LEND-E006",
        name: r#"InvalidAmount"#,
        what: r#"The amount is zero, or too large for this subnet's pool."#,
        why: r#"An amount must be above zero, and a position cannot take all of the TAO or all of the alpha in the subnet's pool."#,
        next: r#"Use a smaller amount above zero. See the size of the pool with `rtao lending market --netuid {netuid}`."#,
    },
    LendingErrorGuide {
        code: "LEND-E007",
        name: r#"AlphaSupplyCap"#,
        what: r#"This short would take the subnet's alpha supply past its limit of 21,000,000."#,
        why: r#"Opening a short creates new alpha, and a subnet can never have more than 21,000,000 alpha."#,
        next: r#"Open a smaller short with a lower `--alpha`, e.g. `rtao lending short open --netuid {netuid} --alpha 1`."#,
    },
    LendingErrorGuide {
        code: "LEND-E008",
        name: r#"SlippageExceeded"#,
        what: r#"The price moved too far before your transaction ran, so it was refused to protect you."#,
        why: r#"The trade would have paid you less, or cost you more, than the limit that `--rate-tolerance` sets (5% unless you set it). Nothing changed."#,
        next: r#"Check the price with `rtao lending market --netuid {netuid}`, then run the same command again for a fresh quote, or add `--rate-tolerance 0.1` to it to accept a move of up to 10%."#,
    },
    LendingErrorGuide {
        code: "LEND-E009",
        name: r#"BelowMinNotional"#,
        what: r#"This position is smaller than the smallest size allowed."#,
        why: r#"Every position must be worth at least a minimum amount of TAO."#,
        next: r#"See the smallest size with `rtao lending market --netuid {netuid}` and use a larger amount."#,
    },
    LendingErrorGuide {
        code: "LEND-E010",
        name: r#"ShortInterestCapExceeded"#,
        what: r#"There is not enough room left for new shorts on this subnet."#,
        why: r#"The chain caps the total size of all shorts on a subnet compared with the size of its pool, and this short would go past that cap."#,
        next: r#"See the room left with `rtao lending market --netuid {netuid}`. Open a smaller short, or wait for other shorts to close."#,
    },
    LendingErrorGuide {
        code: "LEND-E011",
        name: r#"CoverageNotMet"#,
        what: r#"The collateral is not enough to back this position."#,
        why: r#"Every position must lock enough collateral to survive a large price move. The price moved after the quote, and the collateral is now short of what the chain asks for."#,
        next: r#"Check the price with `rtao lending market --netuid {netuid}`, then run the same command again for a fresh quote, add `--rate-tolerance 0.1` for a larger safety cushion, or lock more with `--collateral`."#,
    },
    LendingErrorGuide {
        code: "LEND-E012",
        name: r#"InsufficientBalance"#,
        what: r#"Your wallet does not have enough free TAO for this."#,
        why: r#"Opening a short locks TAO collateral from your free balance, and closing a borrow pays the borrowed TAO back from it. The wallet must also keep a small minimum balance."#,
        next: r#"Check your balance with `rtao wallet balance`, then add TAO or use a smaller amount."#,
    },
    LendingErrorGuide {
        code: "LEND-E013",
        name: r#"CloseInsolvent"#,
        what: r#"This position cannot be closed now: what it has locked would not pay for the close."#,
        why: r#"For a short, the locked TAO cannot buy back all the alpha it owes at the current price. For a long, selling its locked alpha would not repay the borrowed TAO. A close never takes from your free balance, so the position stays open."#,
        next: r#"See what a close would do with `rtao lending show --netuid {netuid}` and try again when the price has moved your way. The chain ends the position by itself after its longest duration."#,
    },
    LendingErrorGuide {
        code: "LEND-E014",
        name: r#"InvalidParams"#,
        what: r#"A lending setting is outside its allowed range; nothing was changed."#,
        why: r#"Only the chain's administrators can change lending settings, and every setting has limits."#,
        next: r#"Compare the values with the ones in force (`rtao lending params`) and with the limits in the lending documentation."#,
    },
    LendingErrorGuide {
        code: "LEND-E015",
        name: r#"Overflow"#,
        what: r#"An amount was too large to compute, so nothing changed."#,
        why: r#"A number in this operation went past what the chain can hold."#,
        next: r#"Use a smaller amount; see the size of the pool with `rtao lending market --netuid {netuid}`. If this happens with an ordinary amount, report it."#,
    },
    LendingErrorGuide {
        code: "LEND-E016",
        name: r#"LongingDisabled"#,
        what: r#"Opening new borrows is switched off on this network."#,
        why: r#"The network's administrators have turned off new borrows. Borrows that are already open are not affected: they can still be closed. New borrows are also refused in the one block in which lending was first switched on."#,
        next: SWITCHED_OFF_RETRY,
    },
    LendingErrorGuide {
        code: "LEND-E017",
        name: r#"LongInterestCapExceeded"#,
        what: r#"There is not enough room left to borrow on this subnet."#,
        why: r#"The chain caps the total TAO that borrows and longs take from a subnet's pool, and this one would go past that cap."#,
        next: r#"See the room left with `rtao lending market --netuid {netuid}`. Borrow less (a lower `--tao` or `--alpha`), or wait for other positions to close."#,
    },
    LendingErrorGuide {
        code: "LEND-E018",
        name: r#"InsufficientStake"#,
        what: r#"You do not have enough free stake on this hotkey on this subnet."#,
        why: r#"Borrows and longs lock alpha from your stake on the hotkey you name. Stake that is already locked for something else does not count."#,
        next: r#"Check your stake with `rtao stake list`. Use less alpha, name another `--hotkey`, or add stake first with `rtao stake add`."#,
    },
    LendingErrorGuide {
        code: "LEND-E019",
        name: r#"BuyLongingDisabled"#,
        what: r#"Opening new longs is switched off on this network."#,
        why: r#"The network's administrators have turned off new longs. Longs that are already open are not affected: they can still be closed. New longs are also refused in the one block in which lending was first switched on."#,
        next: SWITCHED_OFF_RETRY,
    },
    LendingErrorGuide {
        code: "LEND-E020",
        name: r#"BuyBackUnderfilled"#,
        what: r#"The buy-back came out slightly short, so the close was refused. Nothing changed."#,
        why: r#"Closing a short buys back the alpha it owes. The pool returned a little less alpha than that, so the chain kept the short as it was."#,
        next: r#"Run `rtao lending short close --netuid {netuid}` again."#,
    },
    LendingErrorGuide {
        code: "LEND-E021",
        name: r#"StableSubnetNotAllowed"#,
        what: r#"Lending positions cannot be opened on this stable subnet."#,
        why: r#"Shorts, borrows and longs require a dynamic-mechanism subnet. This subnet uses a stable one-for-one pool."#,
        next: r#"Check another subnet with `rtao lending market --netuid N`, or choose one from `rtao subnets list`."#,
    },
];
