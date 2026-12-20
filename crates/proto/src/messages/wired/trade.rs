use crate::messages::trading::TradingItemList;
use crate::wire::{Reader, WireResult, Writer};

use super::transactions::TradeRequirementRule;

pub const TRADE_REQUIREMENT_CREDIT_FURNI_ONLY: i32 = 0;
pub const TRADE_REQUIREMENT_NON_CREDIT_FURNI: i32 = 1;
pub const TRADE_REQUIREMENT_ANY: i32 = 2;
pub const TRADE_REQUIREMENT_RULES: i32 = 4;
pub const TRADE_RULES_NO_MULTIPLIER: i32 = 0;
pub const TRADE_RULES_MULTIPLIER: i32 = 1;
pub const TRADE_RULES_AUTO_MULTIPLIER: i32 = 2;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TradeRulesDefinition {
    pub you_give: Option<Vec<TradeRequirementRule>>,
    pub you_get: Option<TradeRequirementRule>,
}

impl TradeRulesDefinition {
    pub fn parse(r: &mut Reader) -> WireResult<Self> {
        let you_give = if r.bool()? {
            let n = r.int()?.max(0) as usize;
            let mut rules = Vec::with_capacity(n.min(64));
            for _ in 0..n {
                rules.push(TradeRequirementRule::parse(r)?);
            }
            Some(rules)
        } else {
            None
        };
        let you_get = if r.bool()? { Some(TradeRequirementRule::parse(r)?) } else { None };
        Ok(Self { you_give, you_get })
    }

    pub fn write(&self, w: &mut Writer) {
        w.bool(self.you_give.is_some());
        if let Some(rules) = &self.you_give {
            w.int(rules.len() as i32);
            for rule in rules {
                rule.write(w);
            }
        }
        w.bool(self.you_get.is_some());
        if let Some(rule) = &self.you_get {
            rule.write(w);
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TradeRules {
    pub definition: TradeRulesDefinition,
    pub kind: i32,
    pub multiplier: i32,
    pub auto_multiplier_max: i32,
}

impl TradeRules {
    pub fn parse(r: &mut Reader) -> WireResult<Self> {
        let definition = TradeRulesDefinition::parse(r)?;
        let kind = r.int()?;
        let multiplier = if kind == TRADE_RULES_MULTIPLIER { r.int()? } else { 1 };
        let auto_multiplier_max = if kind == TRADE_RULES_AUTO_MULTIPLIER { r.int()? } else { 1 };
        Ok(Self { definition, kind, multiplier, auto_multiplier_max })
    }

    pub fn write(&self, w: &mut Writer) {
        self.definition.write(w);
        w.int(self.kind);
        match self.kind {
            TRADE_RULES_MULTIPLIER => {
                w.int(self.multiplier);
            }
            TRADE_RULES_AUTO_MULTIPLIER => {
                w.int(self.auto_multiplier_max);
            }
            _ => {}
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TradeRequirement {
    pub kind: i32,
    pub you_get_text: String,
    pub layout_type: String,
    pub rules: Option<TradeRules>,
}

impl TradeRequirement {
    pub fn parse(r: &mut Reader) -> WireResult<Self> {
        let kind = r.int()?;
        let you_get_text = r.string()?;
        let layout_type = r.string()?;
        let rules = if kind == TRADE_REQUIREMENT_RULES { Some(TradeRules::parse(r)?) } else { None };
        Ok(Self { kind, you_get_text, layout_type, rules })
    }

    pub fn write(&self, w: &mut Writer) {
        w.int(self.kind).str(&self.you_get_text).str(&self.layout_type);
        if self.kind == TRADE_REQUIREMENT_RULES
            && let Some(rules) = &self.rules
        {
            rules.write(w);
        }
    }

    pub fn is_payment_only(&self) -> bool {
        match (&self.rules, self.kind == TRADE_REQUIREMENT_RULES) {
            (Some(rules), true) => rules.definition.you_get.as_ref().is_none_or(|rule| rule.nodes.is_empty()),
            _ => true,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WiredTradeInitiate {
    pub requirement: TradeRequirement,
    pub show_requirements: bool,
    pub override_previous: bool,
    pub timeout_seconds: i32,
}

impl WiredTradeInitiate {
    pub fn parse(r: &mut Reader) -> WireResult<Self> {
        Ok(Self { requirement: TradeRequirement::parse(r)?, show_requirements: r.bool()?, override_previous: r.bool()?, timeout_seconds: r.int()? })
    }

    pub fn write(&self, w: &mut Writer) {
        self.requirement.write(w);
        w.bool(self.show_requirements).bool(self.override_previous).int(self.timeout_seconds);
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct WiredTradeItemsUpdate {
    pub items: TradingItemList,
    pub can_accept: bool,
    pub extra: i32,
}

impl WiredTradeItemsUpdate {
    pub fn parse(r: &mut Reader) -> WireResult<Self> {
        Ok(Self { items: TradingItemList::parse(r)?, can_accept: r.bool()?, extra: r.int()? })
    }

    pub fn write(&self, w: &mut Writer) {
        self.items.write(w);
        w.bool(self.can_accept).int(self.extra);
    }
}

pub fn write_trade_add_delete_items(w: &mut Writer, delete: bool, item_ids: &[i32]) {
    w.bool(delete).int(item_ids.len() as i32);
    for &id in item_ids {
        w.int(id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::messages::trading::TradeOffer;
    use crate::messages::wired::transactions::{TRADE_REQUIREMENT_COIN, TradeRequirementNode};

    fn body(f: impl FnOnce(&mut Writer)) -> Vec<u8> {
        let mut out = Vec::new();
        let mut w = Writer::begin(&mut out, 0);
        f(&mut w);
        w.finish();
        out[6..].to_vec()
    }

    fn coins(amount: i32) -> TradeRequirementRule {
        TradeRequirementRule { nodes: vec![TradeRequirementNode { kind: TRADE_REQUIREMENT_COIN, amount, item_type: None }] }
    }

    #[test]
    fn a_rules_trade_round_trips_with_its_multiplier() {
        let initiate = WiredTradeInitiate {
            requirement: TradeRequirement {
                kind: TRADE_REQUIREMENT_RULES,
                you_get_text: "a prize".into(),
                layout_type: "gold".into(),
                rules: Some(TradeRules {
                    definition: TradeRulesDefinition { you_give: Some(vec![coins(5), coins(9)]), you_get: Some(coins(1)) },
                    kind: TRADE_RULES_AUTO_MULTIPLIER,
                    multiplier: 1,
                    auto_multiplier_max: 4,
                }),
            },
            show_requirements: true,
            override_previous: false,
            timeout_seconds: 90,
        };
        let b = body(|w| initiate.write(w));
        let mut r = Reader::new(&b);
        assert_eq!(WiredTradeInitiate::parse(&mut r).unwrap(), initiate);
        assert_eq!(r.remaining(), 0);
        assert!(!initiate.requirement.is_payment_only());
    }

    #[test]
    fn plain_requirements_carry_no_rules_and_are_payments() {
        let requirement = TradeRequirement { kind: TRADE_REQUIREMENT_ANY, you_get_text: String::new(), layout_type: "basic".into(), rules: None };
        let b = body(|w| requirement.write(w));
        let mut r = Reader::new(&b);
        assert_eq!(TradeRequirement::parse(&mut r).unwrap(), requirement);
        assert_eq!(r.remaining(), 0);
        assert!(requirement.is_payment_only());
    }

    #[test]
    fn items_updates_round_trip() {
        let update = WiredTradeItemsUpdate {
            items: TradingItemList { first: TradeOffer { user_id: 1, ..Default::default() }, second: TradeOffer { user_id: 2, ..Default::default() } },
            can_accept: true,
            extra: 3,
        };
        let b = body(|w| update.write(w));
        let mut r = Reader::new(&b);
        assert_eq!(WiredTradeItemsUpdate::parse(&mut r).unwrap(), update);
        assert_eq!(r.remaining(), 0);
    }

    #[test]
    fn adding_items_lists_their_ids() {
        let b = body(|w| write_trade_add_delete_items(w, true, &[4, 5]));
        let mut r = Reader::new(&b);
        assert_eq!((r.bool().unwrap(), r.int().unwrap(), r.int().unwrap(), r.int().unwrap()), (true, 2, 4, 5));
    }
}
