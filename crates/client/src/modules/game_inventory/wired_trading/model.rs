use proto::messages::{
    TRADE_REQUIREMENT_ANY, TRADE_REQUIREMENT_COIN, TRADE_REQUIREMENT_CREDIT_FURNI_ONLY, TRADE_REQUIREMENT_FURNI,
    TRADE_REQUIREMENT_NON_CREDIT_FURNI, TRADE_REQUIREMENT_RULES, TradeRequirement, WiredTradeInitiate, WiredTradeItemsUpdate,
};

use super::super::trading::model::Party;
use super::super::trading::offer::TradeGroup;

pub const CANCEL_REASON_NONE: i32 = 0;
const COUNTDOWN_TICKS: u32 = 3;
const COUNTDOWN_DELAY: f32 = 1.0;
const CREDIT_FURNI_PREFIX: &str = "CF_";
const POSTER: i32 = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WiredState {
    #[default]
    Ready,
    AddingItems,
    Countdown,
    Confirming,
    Confirmed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Output {
    AddItems(Vec<i32>),
    RemoveItem(i32),
    Confirm(bool),
    Cancel,
    OpenSubPage,
    CloseSubPage,
    ActiveChanged,
    Cancelled(i32),
    Highlight,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Offerable {
    credit_furni: bool,
    wall: Vec<i32>,
    floor: Vec<i32>,
    posters: Vec<String>,
}

impl Offerable {
    fn of(requirement: &TradeRequirement) -> Self {
        let mut out = Self::default();
        let rules = requirement.rules.as_ref().and_then(|r| r.definition.you_give.as_ref());
        for node in rules.into_iter().flatten().flat_map(|rule| &rule.nodes) {
            match (node.kind, node.item_type.as_ref()) {
                (TRADE_REQUIREMENT_COIN, _) => out.credit_furni = true,
                (TRADE_REQUIREMENT_FURNI, Some(item)) if item.is_wall_item => {
                    if !item.legacy_poster_id.is_empty() {
                        out.posters.push(item.legacy_poster_id.clone());
                    }
                    out.wall.push(item.type_id);
                }
                (TRADE_REQUIREMENT_FURNI, Some(item)) => out.floor.push(item.type_id),
                _ => {}
            }
        }
        out
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Candidate<'a> {
    pub tradeable: usize,
    pub classname: &'a str,
    pub wall: bool,
    pub type_id: i32,
    pub category: i32,
    pub legacy_poster: &'a str,
}

#[derive(Debug, Default)]
pub struct WiredTradingModel {
    state: WiredState,
    running: bool,
    pub own: Party,
    pub wired: Party,
    pub can_accept: bool,
    pub extra: i32,
    pub requirement: Option<TradeRequirement>,
    pub show_requirements: bool,
    offerable: Offerable,
    timeout_seconds: i32,
    started_ms: f64,
    countdown: Option<(f32, u32)>,
    out: Vec<Output>,
}

impl WiredTradingModel {
    pub fn state(&self) -> WiredState {
        self.state
    }

    pub fn running(&self) -> bool {
        self.running
    }

    pub fn countdown(&self) -> Option<u32> {
        self.countdown.map(|(_, count)| COUNTDOWN_TICKS - count)
    }

    pub fn drain(&mut self) -> Vec<Output> {
        std::mem::take(&mut self.out)
    }

    pub fn is_payment(&self) -> bool {
        self.requirement.as_ref().is_none_or(TradeRequirement::is_payment_only)
    }

    pub fn layout_type(&self) -> &str {
        self.requirement.as_ref().map_or("", |r| r.layout_type.as_str())
    }

    pub fn seconds_left(&self, now_ms: f64) -> Option<i32> {
        if self.timeout_seconds <= 0 || self.started_ms <= 0.0 {
            return None;
        }
        let elapsed = ((now_ms - self.started_ms) / 1000.0).trunc() as i32;
        Some((self.timeout_seconds - elapsed).max(0))
    }

    pub fn initiate(&mut self, message: WiredTradeInitiate, now_ms: f64) {
        if message.override_previous {
            self.close(false, false);
        }
        self.running = false;
        if self.state != WiredState::Ready {
            self.clear();
            self.state = WiredState::Ready;
        }
        self.timeout_seconds = message.timeout_seconds;
        self.started_ms = now_ms.max(f64::MIN_POSITIVE);
        self.offerable = Offerable::of(&message.requirement);
        self.requirement = Some(message.requirement);
        self.show_requirements = message.show_requirements;
        self.out.push(Output::OpenSubPage);
        if message.override_previous {
            self.out.push(Output::Highlight);
        }
    }

    pub fn sub_page_shown(&mut self, wired: bool) {
        if !self.running && wired {
            self.running = true;
            self.clear();
            self.state = WiredState::AddingItems;
            self.out.push(Output::ActiveChanged);
        } else if self.running && !wired && self.state != WiredState::Ready {
            self.close(false, true);
        }
    }

    pub fn inventory_closing(&mut self) {
        if self.running {
            self.close(true, true);
        }
    }

    pub fn add_items(&mut self, ids: Vec<i32>) {
        if self.state == WiredState::AddingItems && !ids.is_empty() {
            self.out.push(Output::AddItems(ids));
        }
    }

    pub fn remove_item(&mut self, index: usize) {
        if self.state != WiredState::AddingItems {
            return;
        }
        if let Some(id) = self.own.groups.get(index).map(|g| g.peek().id) {
            self.out.push(Output::RemoveItem(id));
        }
    }

    pub fn press_accept(&mut self) {
        match self.state {
            WiredState::AddingItems => {
                self.out.push(Output::Confirm(false));
                self.state = WiredState::Countdown;
                self.countdown = Some((0.0, 0));
            }
            WiredState::Confirming => {
                self.out.push(Output::Confirm(true));
                self.state = WiredState::Confirmed;
            }
            _ => {}
        }
    }

    pub fn tick(&mut self, dt: f32) -> bool {
        let Some((elapsed, count)) = self.countdown.as_mut() else { return false };
        *elapsed += dt;
        if *elapsed < COUNTDOWN_DELAY {
            return false;
        }
        *elapsed -= COUNTDOWN_DELAY;
        *count += 1;
        if *count >= COUNTDOWN_TICKS {
            self.countdown = None;
            if self.state == WiredState::Countdown {
                self.state = WiredState::Confirming;
            }
        }
        true
    }

    pub fn request_cancel(&mut self) {
        self.out.push(Output::Cancel);
    }

    pub fn update_items(&mut self, update: WiredTradeItemsUpdate, populate: impl Fn(&[proto::messages::TradeItem]) -> Vec<TradeGroup>) {
        if !self.running {
            return;
        }
        let items = update.items;
        self.own.groups = populate(&items.first.items);
        self.own.num_items = items.first.num_items;
        self.own.num_credits = items.first.num_credits;
        self.wired.groups = populate(&items.second.items);
        self.wired.num_items = items.second.num_items;
        self.wired.num_credits = items.second.num_credits;
        self.can_accept = update.can_accept;
        self.extra = update.extra;
    }

    pub fn cancelled(&mut self, reason: i32) {
        self.close(true, false);
        if reason != CANCEL_REASON_NONE {
            self.out.push(Output::Cancelled(reason));
        }
    }

    pub fn completed(&mut self) {
        self.close(true, false);
    }

    pub fn can_offer(&self, item: &Candidate) -> bool {
        let Some(requirement) = self.requirement.as_ref() else { return true };
        if item.tradeable == 0 {
            return false;
        }
        let credit = item.classname.starts_with(CREDIT_FURNI_PREFIX);
        match requirement.kind {
            TRADE_REQUIREMENT_ANY => true,
            TRADE_REQUIREMENT_NON_CREDIT_FURNI => !credit,
            TRADE_REQUIREMENT_CREDIT_FURNI_ONLY => credit,
            TRADE_REQUIREMENT_RULES if credit => self.offerable.credit_furni,
            TRADE_REQUIREMENT_RULES => self.offerable_furni(item),
            _ => true,
        }
    }

    fn offerable_furni(&self, item: &Candidate) -> bool {
        let o = &self.offerable;
        if !item.wall {
            return o.floor.contains(&item.type_id);
        }
        if item.category == POSTER && !o.posters.iter().any(|p| p == item.legacy_poster) {
            return false;
        }
        o.wall.contains(&item.type_id)
    }

    fn close(&mut self, close_page: bool, send_cancel: bool) {
        if !self.running {
            return;
        }
        if self.state != WiredState::Ready && send_cancel {
            self.out.push(Output::Cancel);
        }
        self.clear();
        self.state = WiredState::Ready;
        self.running = false;
        self.countdown = None;
        self.out.push(Output::ActiveChanged);
        if close_page {
            self.out.push(Output::CloseSubPage);
        }
    }

    fn clear(&mut self) {
        self.own = Party::default();
        self.wired = Party::default();
        self.can_accept = false;
        self.extra = 0;
    }
}

#[cfg(test)]
#[path = "model_tests.rs"]
mod tests;
