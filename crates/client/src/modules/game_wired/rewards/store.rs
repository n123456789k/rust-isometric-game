use std::collections::VecDeque;

use proto::messages::{TradeRequirementRule, WiredTransactionSuccess};

pub const MAX_OPEN: usize = 10;
const KEPT: usize = 64;
const CASCADE_STEP: i32 = 25;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reward {
    pub id: i32,
    pub rule: TradeRequirementRule,
    pub text: String,
}

#[derive(Debug, Default)]
pub struct Store {
    last_id: i32,
    kept: VecDeque<Reward>,
}

impl Store {
    pub fn received(&mut self, success: WiredTransactionSuccess) -> Option<(i32, bool)> {
        self.last_id += 1;
        let id = self.last_id;
        let rule = success.reward_contents?;
        if self.kept.len() == KEPT {
            self.kept.pop_front();
        }
        self.kept.push_back(Reward { id, rule, text: success.reward_text.unwrap_or_default() });
        Some((id, success.open_by_default))
    }

    pub fn get(&self, id: i32) -> Option<&Reward> {
        self.kept.iter().find(|r| r.id == id)
    }
}

pub fn next_index(last: Option<usize>) -> usize {
    last.map_or(0, |i| (i + 1) % MAX_OPEN)
}

pub fn cascade(index: usize) -> (i32, i32) {
    if index == 0 {
        return (0, 0);
    }
    let step = (index + 1).div_euclid(2) as i32 * CASCADE_STEP;
    if (index + 1).is_multiple_of(2) { (step, step) } else { (-step, -step) }
}

pub fn open_link(link: &str) -> Option<i32> {
    let mut parts = link.split('/');
    if parts.next()? != "wiredrewards" || parts.next()? != "open" {
        return None;
    }
    parts.next()?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use proto::messages::{TRADE_REQUIREMENT_COIN, TradeRequirementNode};

    fn success(reward: bool, open: bool) -> WiredTransactionSuccess {
        let rule = TradeRequirementRule { nodes: vec![TradeRequirementNode { kind: TRADE_REQUIREMENT_COIN, amount: 5, item_type: None }] };
        WiredTransactionSuccess {
            success_type: 2,
            reward_contents: reward.then_some(rule),
            reward_text: reward.then(|| "Well done".into()),
            open_by_default: open,
        }
    }

    #[test]
    fn every_success_takes_an_id_like_the_notification_link() {
        let mut store = Store::default();
        assert_eq!(store.received(success(false, false)), None);
        assert_eq!(store.received(success(true, true)), Some((2, true)));
        assert_eq!(store.received(success(true, false)), Some((3, false)));
        assert_eq!(store.get(2).map(|r| r.text.as_str()), Some("Well done"));
        assert!(store.get(1).is_none());
    }

    #[test]
    fn kept_rewards_are_bounded() {
        let mut store = Store::default();
        for _ in 0..KEPT + 5 {
            store.received(success(true, false));
        }
        assert!(store.get(1).is_none());
        assert!(store.get((KEPT + 5) as i32).is_some());
    }

    #[test]
    fn views_cascade_around_the_centre_like_the_reference() {
        assert_eq!(cascade(0), (0, 0));
        assert_eq!(cascade(1), (25, 25));
        assert_eq!(cascade(2), (-25, -25));
        assert_eq!(cascade(3), (50, 50));
        assert_eq!(cascade(4), (-50, -50));
        assert_eq!(next_index(None), 0);
        assert_eq!(next_index(Some(9)), 0);
        assert_eq!(next_index(Some(3)), 4);
    }

    #[test]
    fn the_open_link_names_the_reward() {
        assert_eq!(open_link("wiredrewards/open/7"), Some(7));
        assert_eq!(open_link("wiredrewards/open"), None);
        assert_eq!(open_link("wiredmenu/open/7"), None);
    }
}
