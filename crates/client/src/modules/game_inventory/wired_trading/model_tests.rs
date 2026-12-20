use proto::messages::{
    ChestItemType, TRADE_REQUIREMENT_COIN, TRADE_REQUIREMENT_FURNI, TRADE_REQUIREMENT_RULES, TradeRequirementNode, TradeRequirementRule, TradeRules,
    TradeRulesDefinition, TradingItemList,
};

use super::*;

fn initiate(requirement: TradeRequirement, override_previous: bool) -> WiredTradeInitiate {
    WiredTradeInitiate { requirement, show_requirements: true, override_previous, timeout_seconds: 60 }
}

fn plain(kind: i32) -> TradeRequirement {
    TradeRequirement { kind, you_get_text: String::new(), layout_type: "gold".into(), rules: None }
}

fn rules(nodes: Vec<TradeRequirementNode>, you_get: Option<TradeRequirementRule>) -> TradeRequirement {
    TradeRequirement {
        kind: TRADE_REQUIREMENT_RULES,
        you_get_text: String::new(),
        layout_type: String::new(),
        rules: Some(TradeRules {
            definition: TradeRulesDefinition { you_give: Some(vec![TradeRequirementRule { nodes }]), you_get },
            kind: 0,
            multiplier: 1,
            auto_multiplier_max: 1,
        }),
    }
}

fn furni(wall: bool, type_id: i32, poster: &str) -> TradeRequirementNode {
    TradeRequirementNode {
        kind: TRADE_REQUIREMENT_FURNI,
        amount: 1,
        item_type: Some(ChestItemType { is_wall_item: wall, type_id, legacy_poster_id: poster.into() }),
    }
}

fn candidate<'a>(classname: &'a str, wall: bool, type_id: i32, category: i32, poster: &'a str) -> Candidate<'a> {
    Candidate { tradeable: 1, classname, wall, type_id, category, legacy_poster: poster }
}

fn running(requirement: TradeRequirement) -> WiredTradingModel {
    let mut model = WiredTradingModel::default();
    model.initiate(initiate(requirement, false), 1000.0);
    model.sub_page_shown(true);
    model.drain();
    model
}

#[test]
fn an_initiated_trade_opens_its_page_and_runs_once_shown() {
    let mut model = WiredTradingModel::default();
    model.initiate(initiate(plain(TRADE_REQUIREMENT_ANY), false), 1000.0);
    assert_eq!(model.drain(), vec![Output::OpenSubPage]);
    assert!(!model.running());
    model.sub_page_shown(true);
    assert_eq!((model.running(), model.state()), (true, WiredState::AddingItems));
    assert_eq!(model.drain(), vec![Output::ActiveChanged]);
    assert_eq!(model.seconds_left(31_000.0), Some(30));
}

#[test]
fn accepting_counts_down_before_the_confirmation() {
    let mut model = running(plain(TRADE_REQUIREMENT_ANY));
    model.add_items(vec![7, 8]);
    model.press_accept();
    assert_eq!(model.drain(), vec![Output::AddItems(vec![7, 8]), Output::Confirm(false)]);
    assert_eq!(model.state(), WiredState::Countdown);
    model.add_items(vec![9]);
    assert!(model.drain().is_empty(), "no items once accepted");
    for _ in 0..3 {
        assert!(model.tick(1.0));
    }
    assert_eq!(model.state(), WiredState::Confirming);
    model.press_accept();
    assert_eq!(model.drain(), vec![Output::Confirm(true)]);
    assert_eq!(model.state(), WiredState::Confirmed);
}

#[test]
fn leaving_the_page_cancels_and_a_completed_trade_closes_it() {
    let mut model = running(plain(TRADE_REQUIREMENT_ANY));
    model.sub_page_shown(false);
    assert_eq!(model.drain(), vec![Output::Cancel, Output::ActiveChanged]);
    let mut model = running(plain(TRADE_REQUIREMENT_ANY));
    model.completed();
    assert_eq!(model.drain(), vec![Output::ActiveChanged, Output::CloseSubPage]);
    assert!(!model.running());
}

#[test]
fn a_cancelled_trade_alerts_only_with_a_reason() {
    let mut model = running(plain(TRADE_REQUIREMENT_ANY));
    model.cancelled(CANCEL_REASON_NONE);
    assert_eq!(model.drain(), vec![Output::ActiveChanged, Output::CloseSubPage]);
    let mut model = running(plain(TRADE_REQUIREMENT_ANY));
    model.cancelled(3);
    assert_eq!(model.drain(), vec![Output::ActiveChanged, Output::CloseSubPage, Output::Cancelled(3)]);
}

#[test]
fn item_updates_fill_both_sides() {
    let mut model = running(plain(TRADE_REQUIREMENT_ANY));
    let mut list = TradingItemList::default();
    list.first.num_credits = 5;
    list.second.num_items = 2;
    model.update_items(WiredTradeItemsUpdate { items: list, can_accept: true, extra: 4 }, |_| Vec::new());
    assert_eq!((model.own.num_credits, model.wired.num_items, model.can_accept, model.extra), (5, 2, true, 4));
}

#[test]
fn plain_requirements_filter_credit_furni() {
    let credit = candidate("CF_gold", false, 1, 1, "");
    let chair = candidate("chair", false, 2, 1, "");
    assert!(running(plain(TRADE_REQUIREMENT_ANY)).can_offer(&credit));
    assert!(!running(plain(TRADE_REQUIREMENT_NON_CREDIT_FURNI)).can_offer(&credit));
    assert!(running(plain(TRADE_REQUIREMENT_CREDIT_FURNI_ONLY)).can_offer(&credit));
    assert!(!running(plain(TRADE_REQUIREMENT_CREDIT_FURNI_ONLY)).can_offer(&chair));
    assert!(!running(plain(TRADE_REQUIREMENT_ANY)).can_offer(&Candidate { tradeable: 0, ..chair }));
}

#[test]
fn rules_offer_only_the_furni_they_name() {
    let coin = TradeRequirementNode { kind: TRADE_REQUIREMENT_COIN, amount: 5, item_type: None };
    let model = running(rules(vec![coin, furni(false, 2, ""), furni(true, 9, "poster_7")], None));
    assert!(model.can_offer(&candidate("CF_gold", false, 1, 1, "")));
    assert!(model.can_offer(&candidate("chair", false, 2, 1, "")));
    assert!(!model.can_offer(&candidate("table", false, 3, 1, "")));
    assert!(model.can_offer(&candidate("poster", true, 9, POSTER, "poster_7")));
    assert!(!model.can_offer(&candidate("poster", true, 9, POSTER, "poster_8")));
    assert!(model.is_payment());
    let trade = running(rules(vec![furni(false, 2, "")], Some(TradeRequirementRule { nodes: vec![furni(false, 4, "")] })));
    assert!(!trade.is_payment());
    assert!(!trade.can_offer(&candidate("CF_gold", false, 1, 1, "")));
}
