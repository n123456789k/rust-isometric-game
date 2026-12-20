use proto::messages::{
    ChestItemType, TRADE_REQUIREMENT_ANY, TRADE_REQUIREMENT_COIN, TRADE_RULES_AUTO_MULTIPLIER, TRADE_REQUIREMENT_FURNI, TRADE_REQUIREMENT_RULES, TRADE_RULES_NO_MULTIPLIER, StuffData, TradeItem,
    TradeOffer, TradeRequirement, TradeRequirementNode, TradeRequirementRule, TradeRules, TradeRulesDefinition, TradingItemList,
    WiredTradeInitiate, WiredTradeItemsUpdate,
};
use proto::wire::Reader;

use super::room::{DemoRoom, Sink};

const TRADE_COMMAND: &str = ":wiredtrade";
const PAY_COMMAND: &str = ":wiredpay";
const BUY_COMMAND: &str = ":wiredbuy";
const BUY_PRICE: i32 = 50;
const BUY_TEXT: &str = "Demo pass 7 days";
const BUY_MAX_TIMES: i32 = 10;
const ME: i32 = 1;
const WIRED: i32 = 0;
const TIMEOUT_SECONDS: i32 = 90;
const CREATED: (i32, i32, i32) = (12, 6, 2024);
const HANDLED: [&str; 3] = ["WiredTradeAddDeleteItems", "WiredTradeConfirm", "WiredTradeCancel"];

#[derive(Default)]
pub struct DemoWiredTrade {
    open: bool,
    offered: Vec<i32>,
    reward: Option<usize>,
}

fn item_type(stock: &super::stock::Stocked) -> ChestItemType {
    ChestItemType { is_wall_item: stock.wall, type_id: stock.kind.id, legacy_poster_id: String::new() }
}

fn node(stock: &super::stock::Stocked) -> TradeRequirementNode {
    TradeRequirementNode { kind: TRADE_REQUIREMENT_FURNI, amount: 1, item_type: Some(item_type(stock)) }
}

fn trade_item(stock: &super::stock::Stocked) -> TradeItem {
    TradeItem {
        id: stock.id,
        wall: stock.wall,
        ref_id: stock.id,
        type_id: stock.kind.id,
        category: 1,
        groupable: true,
        data: StuffData { state: "0".into(), ..StuffData::default() },
        created: CREATED,
        extra: 0,
    }
}

impl DemoWiredTrade {
    pub fn handles(name: &str) -> bool {
        HANDLED.contains(&name)
    }

    pub fn command(&mut self, out: &mut impl Sink, room: &DemoRoom, text: &str) -> Result<bool, String> {
        let requirement = match text.trim() {
            TRADE_COMMAND => {
                let mut kinds = room.stock.iter().filter(|s| !s.guild);
                let Some(give) = kinds.next() else { return Ok(true) };
                let Some(get) = kinds.find(|s| s.kind.id != give.kind.id) else { return Ok(true) };
                self.reward = room.stock.iter().position(|s| s.id == get.id);
                TradeRequirement {
                    kind: TRADE_REQUIREMENT_RULES,
                    you_get_text: String::new(),
                    layout_type: "generic".into(),
                    rules: Some(TradeRules {
                        definition: TradeRulesDefinition {
                            you_give: Some(vec![TradeRequirementRule { nodes: vec![node(give)] }]),
                            you_get: Some(TradeRequirementRule { nodes: vec![node(get)] }),
                        },
                        kind: TRADE_RULES_NO_MULTIPLIER,
                        multiplier: 1,
                        auto_multiplier_max: 1,
                    }),
                }
            }
            BUY_COMMAND => {
                self.reward = None;
                TradeRequirement {
                    kind: TRADE_REQUIREMENT_RULES,
                    you_get_text: BUY_TEXT.into(),
                    layout_type: "generic".into(),
                    rules: Some(TradeRules {
                        definition: TradeRulesDefinition {
                            you_give: Some(vec![TradeRequirementRule {
                                nodes: vec![TradeRequirementNode { kind: TRADE_REQUIREMENT_COIN, amount: BUY_PRICE, item_type: None }],
                            }]),
                            you_get: None,
                        },
                        kind: TRADE_RULES_AUTO_MULTIPLIER,
                        multiplier: 1,
                        auto_multiplier_max: BUY_MAX_TIMES,
                    }),
                }
            }
            PAY_COMMAND => {
                self.reward = None;
                TradeRequirement { kind: TRADE_REQUIREMENT_ANY, you_get_text: String::new(), layout_type: "generic".into(), rules: None }
            }
            _ => return Ok(false),
        };
        self.open = true;
        self.offered.clear();
        let initiate = WiredTradeInitiate { requirement, show_requirements: true, override_previous: false, timeout_seconds: TIMEOUT_SECONDS };
        out.send("WiredTradeInitiate", |w| initiate.write(w))?;
        Ok(true)
    }

    pub fn handle(&mut self, out: &mut impl Sink, room: &mut DemoRoom, name: &str, r: &mut Reader) -> Result<(), String> {
        if !self.open {
            return Ok(());
        }
        match name {
            "WiredTradeAddDeleteItems" => {
                let delete = r.bool().unwrap_or(false);
                let ids: Vec<i32> = (0..r.int().unwrap_or(0).max(0)).map(|_| r.int().unwrap_or(-1)).collect();
                for id in ids {
                    if delete {
                        self.offered.retain(|&o| o != id);
                    } else if room.stock.iter().any(|s| s.id == id) && !self.offered.contains(&id) {
                        self.offered.push(id);
                    }
                }
                self.send_items(out, room)
            }
            "WiredTradeConfirm" if r.bool().unwrap_or(false) => {
                self.open = false;
                for id in std::mem::take(&mut self.offered) {
                    room.stock.retain(|s| s.id != id);
                    out.send("FurniListRemove", |w| {
                        w.int(id);
                    })?;
                }
                out.send("WiredTradeCompleted", |_| {})?;
                if let Some(kind) = self.reward.and_then(|i| room.stock.get(i)).map(|s| s.kind.clone()) {
                    room.receive(out, &kind, false, 1)?;
                }
                Ok(())
            }
            "WiredTradeConfirm" => Ok(()),
            _ => {
                self.open = false;
                out.send("WiredTradeCancelled", |w| {
                    w.int(0);
                })
            }
        }
    }

    fn send_items(&self, out: &mut impl Sink, room: &DemoRoom) -> Result<(), String> {
        let own: Vec<TradeItem> = self.offered.iter().filter_map(|id| room.stock.iter().find(|s| s.id == *id)).map(trade_item).collect();
        let reward: Vec<TradeItem> = self.reward.and_then(|i| room.stock.get(i)).map(trade_item).into_iter().collect();
        let update = WiredTradeItemsUpdate {
            items: TradingItemList {
                first: TradeOffer { user_id: ME, num_items: own.len() as i32, items: own, num_credits: 0 },
                second: TradeOffer { user_id: WIRED, num_items: reward.len() as i32, items: reward, num_credits: 0 },
            },
            can_accept: !self.offered.is_empty(),
            extra: 1,
        };
        out.send("WiredTradeItemsUpdate", |w| update.write(w))
    }
}
