use ui::layout::Node;
use ui::skin::State;

use super::model::{WiredState, WiredTradingModel};

const LOCKED_ICON: &str = "inventory_trading_trading_locked_icon";
const UNLOCKED_ICON: &str = "inventory_trading_trading_unlocked_icon";
const ARROW_ICON: &str = "inventory_trading_trading_arrow_icon";
const SPLIT_ICON: &str = "inventory_trading_trading_split_icon";
const SECONDS_SHOWN: i32 = 120;
pub const BUBBLE: &str = "trade_requirements_bubble";

pub struct Texts<F: Fn(&str) -> Option<String>>(pub F);

impl<F: Fn(&str) -> Option<String>> Texts<F> {
    pub fn text(&self, key: &str) -> String {
        (self.0)(key).unwrap_or_default()
    }

    pub fn with(&self, key: &str, params: &[(&str, &str)]) -> String {
        let mut text = self.text(key);
        for (name, value) in params {
            text = crate::localization::fill(&text, name, value);
        }
        text
    }
}

fn find<'a>(node: &'a mut Node, name: &str) -> Option<&'a mut Node> {
    node.find_mut(name)
}

fn asset(node: &mut Node, name: &str, uri: &str) {
    if let Some(n) = find(node, name) {
        n.vars.insert("asset_uri".into(), uri.into());
    }
}

fn caption(node: &mut Node, name: &str, text: String) {
    if let Some(n) = find(node, name) {
        n.caption = text;
    }
}

fn show(node: &mut Node, name: &str, visible: bool) {
    if let Some(n) = find(node, name) {
        n.visible = visible;
    }
}

pub fn trade_type(model: &WiredTradingModel, texts: &Texts<impl Fn(&str) -> Option<String>>) -> String {
    texts.text(if model.is_payment() { "inventory.wired_trading.payment" } else { "inventory.wired_trading.trade" })
}

pub fn setup(node: &mut Node) {
    show(node, "seconds_left_text", false);
    show(node, BUBBLE, false);
}

fn accept_disabled(model: &WiredTradingModel) -> bool {
    match model.state() {
        WiredState::AddingItems | WiredState::Ready => !model.can_accept,
        WiredState::Countdown | WiredState::Confirmed => true,
        WiredState::Confirming => false,
    }
}

pub fn update(node: &mut Node, model: &WiredTradingModel, texts: &Texts<impl Fn(&str) -> Option<String>>, seconds_left: Option<i32>) {
    let payment = model.is_payment();
    asset(node, "trade_type_splitter", if payment { ARROW_ICON } else { SPLIT_ICON });
    if payment {
        asset(node, "payment_layout_image", &format!("wired_chests_images_{}_payments", model.layout_type()));
    }
    show(node, "offers_1", !payment);
    show(node, "offers_1_payment_placeholder", payment);
    let adding = matches!(model.state(), WiredState::AddingItems | WiredState::Ready);
    asset(node, "lock_0", if adding { UNLOCKED_ICON } else { LOCKED_ICON });
    let kind = trade_type(model, texts).to_lowercase();
    let (info, accept) = match model.state() {
        WiredState::Ready | WiredState::AddingItems => {
            (texts.with("inventory.wired_trading.note.add_items", &[("type", &kind)]), texts.text("inventory.trading.accept"))
        }
        WiredState::Countdown => {
            let counter = model.countdown().unwrap_or(0).to_string();
            (texts.text("inventory.wired_trading.note.countdown"), texts.with("inventory.trading.countdown", &[("counter", &counter)]))
        }
        WiredState::Confirming | WiredState::Confirmed => {
            (texts.with("inventory.wired_trading.note.verify", &[("type", &kind)]), texts.text("inventory.trading.confirm"))
        }
    };
    caption(node, "info_text", info);
    if let Some(button) = find(node, "button_accept") {
        button.set_caption(&accept);
        button.state = if accept_disabled(model) { State::Disabled } else { State::Default };
    }
    for (side, (items_name, credits_name)) in [(&model.own, ("content_text_1_a", "content_text_1_b")), (&model.wired, ("content_text_2_a", "content_text_2_b"))] {
        caption(node, items_name, texts.with("inventory.trading.info.itemcount", &[("value", &side.num_items.to_string())]));
        caption(node, credits_name, texts.with("inventory.trading.info.creditvalue", &[("value", &side.num_credits.to_string())]));
    }
    let shown = seconds_left.filter(|s| (0..SECONDS_SHOWN).contains(s));
    show(node, "seconds_left_text", shown.is_some());
    if let Some(left) = shown {
        let (minutes, seconds) = (left / 60, left % 60);
        let seconds = format!("{seconds:02}");
        caption(node, "seconds_left_text", texts.with("inventory.wired_trading.seconds_left", &[("seconds", &seconds), ("minutes", &minutes.to_string())]));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_accept_button_follows_the_trade_state() {
        let model = WiredTradingModel::default();
        assert!(accept_disabled(&model), "nothing to accept yet");
        let mut model = WiredTradingModel::default();
        model.can_accept = true;
        assert!(!accept_disabled(&model));
    }
}
