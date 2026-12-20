use proto::messages::{
    TRADE_REQUIREMENT_ANY, TRADE_REQUIREMENT_COIN, TRADE_REQUIREMENT_CREDIT_FURNI_ONLY, TRADE_REQUIREMENT_FURNI,
    TRADE_REQUIREMENT_NON_CREDIT_FURNI, TRADE_REQUIREMENT_RULES, TRADE_RULES_AUTO_MULTIPLIER, TRADE_RULES_MULTIPLIER, TradeRequirement,
    TradeRequirementNode, TradeRequirementRule,
};
use ui::layout::Node;
use ui::window::Window;

use super::model::WiredTradingModel;
use super::view::Texts;
use crate::content::UiContent;
use crate::engine::text::TextCache;
use crate::rich_html::RichText;

pub const BUBBLE: &str = "trade_requirements_bubble";
pub const BUTTON: &str = "requirements_button";
pub const HIGHLIGHT: &str = "highlight_border";
const SLOT_PREFIX: &str = "wired_requirement_icon_";
const MAX_COLS: usize = 2;
const MIN_BORDER_HEIGHT: i32 = 80;
const BORDER_TOP_BOTTOM_OFFSET: i32 = 18;
const MINIMALIZED_BORDER_WIDTH: i32 = 122;
const NORMAL_BORDER_WIDTH: i32 = 180;
const CUSTOM_TEXT_MINIMAL_WIDTH: i32 = 100;
const HTML_LINE_HEIGHT: i32 = 15;
const HTML_EXTRA: i32 = 2;
const BUBBLE_GAP: i32 = 4;
const POINTER: &str = "_POINTER";
const CONTENT: &str = "_CONTENT";
const POINTER_OVERHANG: i32 = 2;
const LIST_SPACING: i32 = 6;
const ROW_SPACING: i32 = 3;
const NODE_SPACING: i32 = 1;
const MIN_CONTENT_WIDTH: i32 = 220;
const STRETCHED: [&str; 5] = ["bubble_title", "requirements_met_container", "req_met_text", "additional_text", "disclaimer_text"];

pub struct Measure<'a> {
    pub ui: &'a UiContent,
    pub cache: &'a mut TextCache,
}

impl Measure<'_> {
    fn fit(&mut self, node: &mut Node) {
        let mut window = Window::new(std::mem::take(node));
        crate::windows::autosize(&mut window, self.ui, self.cache);
        *node = window.root;
    }

    fn text_height(&mut self, node: &Node) -> i32 {
        crate::windows::text_height(self.ui, self.cache, node)
    }

    fn text_width(&mut self, node: &Node) -> i32 {
        crate::windows::text_width(self.ui, self.cache, node)
    }
}

pub struct IconSlot {
    pub slot: String,
    pub type_id: i32,
    pub wall: bool,
}

pub struct Built {
    pub html: Vec<(&'static str, RichText)>,
    pub icons: Vec<IconSlot>,
}

struct Offering {
    node: Node,
    active: Option<(&'static str, i32)>,
    can_minimalize: bool,
    single_rule: bool,
}

fn show(node: &mut Node, name: &str, visible: bool) {
    if let Some(n) = node.find_mut(name) {
        n.visible = visible;
    }
}

fn row(nodes: &mut [Node], spacing: i32) -> (i32, i32) {
    let mut x = 0;
    let mut height = 0;
    for n in nodes.iter_mut().filter(|n| n.visible) {
        n.rect.x = x;
        x += n.rect.w + spacing;
        height = height.max(n.rect.h);
    }
    ((x - spacing).max(0), height)
}

fn column(nodes: &mut [Node], spacing: i32) -> i32 {
    let mut y = 0;
    for n in nodes.iter_mut().filter(|n| n.visible) {
        n.rect.y = y;
        y += n.rect.h + spacing;
    }
    (y - spacing).max(0)
}

fn rule_node(template: &Node, node: &TradeRequirementNode, index: usize, icons: &mut Vec<IconSlot>, m: &mut Measure) -> Node {
    let mut view = template.clone();
    show(&mut view, "and_text", index > 0);
    if let Some(amount) = view.find_mut("amount_text") {
        amount.visible = node.amount > 1;
        if amount.visible {
            amount.set_caption(&format!("{}x", node.amount));
            m.fit(amount);
        }
    }
    let furni = node.kind == TRADE_REQUIREMENT_FURNI;
    show(&mut view, "coin_icon", node.kind == TRADE_REQUIREMENT_COIN);
    if let Some(icon) = view.find_mut("furni_icon") {
        icon.visible = furni;
        if let (true, Some(item)) = (furni, node.item_type.as_ref()) {
            let slot = format!("{SLOT_PREFIX}{}", icons.len());
            icon.kind = "bitmap".into();
            icon.name = slot.clone().into();
            icons.push(IconSlot { slot, type_id: item.type_id, wall: item.is_wall_item });
        }
    }
    let (width, height) = row(&mut view.children, NODE_SPACING);
    view.rect.w = width;
    view.rect.h = height.max(view.rect.h);
    view
}

fn rule_view(template: &Node, rule: &TradeRequirementRule, index: usize, width: i32, icons: &mut Vec<IconSlot>, m: &mut Measure) -> Node {
    let mut view = template.clone();
    view.rect.w = width;
    show(&mut view, "or_text", index > 0);
    let Some(rows) = view.find_mut("rule_nodes_rows") else { return view };
    let Some(mut row_template) = rows.children.first().cloned() else { return view };
    let Some(node_template) = row_template.children.first().cloned() else { return view };
    row_template.children.clear();
    rows.children.clear();
    for (i, node) in rule.nodes.iter().enumerate() {
        if rows.children.last().is_none_or(|r| r.children.len() >= MAX_COLS) {
            rows.children.push(row_template.clone());
        }
        let cell = rule_node(&node_template, node, i, icons, m);
        if let Some(current) = rows.children.last_mut() {
            current.children.push(cell);
        }
    }
    for r in &mut rows.children {
        let (w, h) = row(&mut r.children, NODE_SPACING);
        (r.rect.w, r.rect.h) = (w, h);
    }
    rows.rect.h = column(&mut rows.children, ROW_SPACING);
    rows.rect.w = width - rows.rect.x;
    view.rect.h = rows.rect.h;
    view
}

fn cols_width(rule: &Node) -> i32 {
    rule.find("rule_nodes_rows").map_or(0, |rows| rows.children.iter().map(|r| r.rect.w).max().unwrap_or(0))
}

struct OfferingSide<'a> {
    rules: &'a [TradeRequirementRule],
    text: Option<&'a str>,
    give: bool,
}

fn offering(
    template: &Node,
    requirement: &TradeRequirement,
    side: OfferingSide,
    texts: &Texts<impl Fn(&str) -> Option<String>>,
    icons: &mut Vec<IconSlot>,
    m: &mut Measure,
) -> Offering {
    let OfferingSide { rules, text, give } = side;
    let mut node = template.clone();
    for name in ["rules_list", "custom_text", "any_all_text", "any_coins_text", "any_furni_text"] {
        show(&mut node, name, false);
    }
    let mut active = None;
    let mut can_minimalize = false;
    if requirement.kind != TRADE_REQUIREMENT_RULES && give {
        let name = match requirement.kind {
            TRADE_REQUIREMENT_CREDIT_FURNI_ONLY => Some("any_coins_text"),
            TRADE_REQUIREMENT_NON_CREDIT_FURNI => Some("any_furni_text"),
            TRADE_REQUIREMENT_ANY => Some("any_all_text"),
            _ => None,
        };
        if let Some(name) = name
            && let Some(n) = node.find_mut(name)
        {
            n.visible = true;
            let h = m.text_height(n).max(n.rect.h);
            n.rect.h = h;
            active = Some((name, h));
        }
    } else {
        if !rules.is_empty()
            && let Some(list) = node.find_mut("rules_list")
        {
            let template = list.children.first().cloned().unwrap_or_default();
            let width = list.rect.w;
            list.children = rules.iter().enumerate().map(|(i, rule)| rule_view(&template, rule, i, width, icons, m)).collect();
            list.rect.h = column(&mut list.children, 0);
            list.visible = true;
            active = Some(("rules_list", list.rect.h));
            can_minimalize = rules.iter().all(|r| r.nodes.len() == 1);
        }
        if active.is_none()
            && let Some(text) = text.filter(|t| !t.is_empty())
            && let Some(n) = node.find_mut("custom_text")
        {
            n.visible = true;
            n.set_caption(text);
            let h = m.text_height(n).max(n.rect.h);
            n.rect.h = h;
            can_minimalize = m.text_width(n) <= CUSTOM_TEXT_MINIMAL_WIDTH;
            active = Some(("custom_text", h));
        }
    }
    if let Some(title) = node.find_mut("offerings_title") {
        let key = if give { "inventory.wired_trading.requirements.offering" } else { "inventory.wired_trading.requirements.receiving" };
        title.set_caption(&texts.text(key));
    }
    let single_rule = requirement.kind == TRADE_REQUIREMENT_RULES && rules.len() == 1;
    Offering { node, active, can_minimalize, single_rule }
}

fn stretch(offering: &mut Offering, width: i32, height: i32, margins: i32) {
    let node = &mut offering.node;
    let (grow_w, def_height) = (width - node.rect.w, height - margins);
    (node.rect.w, node.rect.h) = (width, height);
    if let Some(title) = node.find_mut("offerings_title") {
        title.rect.w += grow_w;
    }
    let Some(def) = node.find_mut("requirements_definition") else { return };
    def.rect.w += grow_w;
    def.rect.h = def_height;
    let def_width = def.rect.w;
    for child in &mut def.children {
        child.rect.w += grow_w;
    }
    if let Some(list) = def.find_mut("rules_list") {
        for rule in &mut list.children {
            rule.rect.w += grow_w;
            if let Some(rows) = rule.find_mut("rule_nodes_rows") {
                rows.rect.w += grow_w;
            }
        }
    }
    if let Some((name, h)) = offering.active
        && let Some(active) = def.find_mut(name)
    {
        active.rect.y = def_height / 2 - h / 2;
        let list_x = active.rect.x;
        if offering.single_rule
            && let Some(rule) = active.children.first_mut()
        {
            let cols = cols_width(rule);
            if let Some(rows) = rule.find_mut("rule_nodes_rows") {
                rows.rect.x = (def_width - list_x * 2) / 2 - cols / 2;
            }
        }
    }
}

fn rich(m: &mut Measure, bubble: &mut Node, name: &'static str, html: &str, out: &mut Vec<(&'static str, RichText)>) -> i32 {
    let Some(node) = bubble.find_mut(name) else { return 0 };
    let text = RichText::new(m.ui, m.cache, node, html, None, Some(node.rect.w as f64));
    let height = text.lines() as i32 * HTML_LINE_HEIGHT + HTML_EXTRA;
    let grow = height - node.rect.h;
    node.rect.h = height;
    node.caption.clear();
    out.push((name, text));
    grow
}

pub fn build(
    root: &mut Node,
    pristine: &Node,
    model: &WiredTradingModel,
    texts: &Texts<impl Fn(&str) -> Option<String>>,
    m: &mut Measure,
) -> Built {
    let mut built = Built { html: Vec::new(), icons: Vec::new() };
    let Some(requirement) = model.requirement.as_ref() else { return built };
    let button = root.find(BUTTON).map(|b| b.rect);
    let Some(bubble) = root.find_mut(BUBBLE) else { return built };
    let visible = bubble.visible;
    if let Some(fresh) = pristine.find(BUBBLE) {
        *bubble = fresh.clone();
    }
    bubble.visible = visible;
    let payment = requirement.is_payment_only();
    let trade_type = super::view::trade_type(model, texts);
    if let Some(title) = bubble.find_mut("bubble_title") {
        title.set_caption(&texts.with("inventory.wired_trading.requirements.title", &[("type", &trade_type)]));
    }
    let show_get = !payment || !requirement.you_get_text.is_empty();
    let Some(template) = bubble.find("offering_requirements_template").cloned() else { return built };
    let margins = template.rect.h - template.find("requirements_definition").map_or(0, |d| d.rect.h);
    let rules = requirement.rules.as_ref();
    let give_rules = rules.and_then(|r| r.definition.you_give.clone()).unwrap_or_default();
    let get_rules: Vec<TradeRequirementRule> = rules.and_then(|r| r.definition.you_get.clone()).into_iter().collect();
    let give_side = OfferingSide { rules: &give_rules, text: None, give: true };
    let mut give = offering(&template, requirement, give_side, texts, &mut built.icons, m);
    let mut get = show_get.then(|| {
        let side = OfferingSide { rules: &get_rules, text: Some(&requirement.you_get_text), give: false };
        offering(&template, requirement, side, texts, &mut built.icons, m)
    });
    let minimal = get.as_ref().is_some_and(|g| g.can_minimalize) && give.can_minimalize;
    let width = if minimal { MINIMALIZED_BORDER_WIDTH } else { NORMAL_BORDER_WIDTH };
    let tallest = give.active.map_or(0, |a| a.1).max(get.as_ref().and_then(|g| g.active).map_or(0, |a| a.1));
    let border = (tallest + 2 * BORDER_TOP_BOTTOM_OFFSET).max(MIN_BORDER_HEIGHT);
    let height = border + margins;
    stretch(&mut give, width, height, margins);
    if let Some(get) = get.as_mut() {
        stretch(get, width, height, margins);
    }
    if let Some(offerings) = bubble.find_mut("offerings") {
        let mut x = 0;
        for child in &mut offerings.children {
            match &*child.name {
                "you_give_container" => {
                    child.children = vec![give.node.clone()];
                    (child.rect.w, child.rect.h) = (width, height);
                }
                "offering_containers_separator" => {
                    child.visible = show_get;
                    child.rect.h = border;
                }
                "you_get_container" => {
                    child.visible = show_get;
                    child.children = get.as_ref().map(|g| g.node.clone()).into_iter().collect();
                    (child.rect.w, child.rect.h) = (width, height);
                }
                _ => {}
            }
            if child.visible {
                child.rect.x = x;
                x += child.rect.w;
            }
        }
        let used = x;
        offerings.rect.w = used;
        offerings.rect.h = height;
    }
    let offerings_width = bubble.find("offerings").map_or(0, |o| o.rect.w);
    let content_width = bubble.find("bubble_contents").map_or(0, |c| c.rect.w);
    let width_grow = offerings_width.max(MIN_CONTENT_WIDTH) - content_width;
    for name in STRETCHED {
        if let Some(n) = bubble.find_mut(name) {
            n.rect.w += width_grow;
        }
    }
    if let Some(icon) = bubble.find_mut("req_met_icon") {
        icon.rect.x += width_grow;
    }
    if let Some(contents) = bubble.find_mut("bubble_contents") {
        contents.rect.w += width_grow;
    }
    let new_width = content_width + width_grow;
    if let Some(offerings) = bubble.find_mut("offerings") {
        offerings.rect.x = (new_width - offerings_width) / 2;
    }
    let met_html = met_text(model, requirement, texts);
    let met_grow = rich(m, bubble, "req_met_text", &met_html, &mut built.html);
    if let Some(container) = bubble.find_mut("requirements_met_container") {
        container.rect.h += met_grow;
    }
    if let Some(icon) = bubble.find_mut("req_met_icon") {
        icon.vars.insert("asset_uri".into(), if model.can_accept { "common_check_mark" } else { "common_cross_mark" }.into());
    }
    let auto = rules.filter(|r| r.kind == TRADE_RULES_AUTO_MULTIPLIER);
    show(bubble, "additional_text", auto.is_some());
    if let Some(rules) = auto {
        let key = if payment {
            "inventory.wired_trading.requirements.auto_mode_hint_payment"
        } else {
            "inventory.wired_trading.requirements.auto_mode_hint_trade"
        };
        let html = texts.with(key, &[("amount", &rules.auto_multiplier_max.to_string())]);
        rich(m, bubble, "additional_text", &html, &mut built.html);
    }
    let disclaimer = payment && show_get;
    show(bubble, "disclaimer_text", disclaimer);
    if disclaimer {
        let name = texts.text("inventory.wired_trading.requirements.receiving");
        let html = texts.with("inventory.wired_trading.requirements.receive_text_disclaimer", &[("you_get_name", &name)]);
        rich(m, bubble, "disclaimer_text", &html, &mut built.html);
    }
    let original = (bubble.rect.w, bubble.rect.h);
    let Some(contents) = bubble.find_mut("bubble_contents") else { return built };
    let original_contents = contents.rect.h;
    contents.rect.h = column(&mut contents.children, LIST_SPACING);
    let grow = contents.rect.h - original_contents;
    bubble.rect.h = original.1 + grow;
    bubble.rect.w = original.0 + width_grow;
    if let Some(highlight) = bubble.find_mut(HIGHLIGHT) {
        highlight.rect.h += grow;
        highlight.rect.w += width_grow;
    }
    let (bubble_w, bubble_h) = (bubble.rect.w, bubble.rect.h);
    for child in bubble.children.iter_mut().filter(|c| c.has_tag(POINTER) || c.has_tag(CONTENT)) {
        if child.has_tag(CONTENT) {
            child.rect.w += width_grow;
            child.rect.h += grow;
        } else if &*child.name == "left" || &*child.name == "right" {
            child.rect.y = (bubble_h - child.rect.h) / 2;
            if &*child.name == "right" {
                child.rect.x = bubble_w - child.rect.w + POINTER_OVERHANG;
            }
        } else {
            child.rect.x = (bubble_w - child.rect.w) / 2;
            if &*child.name == "down" {
                child.rect.y = bubble_h - child.rect.h + POINTER_OVERHANG;
            }
        }
    }
    if let Some(b) = button {
        bubble.rect.x = b.x + b.w + BUBBLE_GAP;
        bubble.rect.y = b.y + b.h / 2 - bubble.rect.h / 2;
    }
    built
}

fn met_text(model: &WiredTradingModel, requirement: &TradeRequirement, texts: &Texts<impl Fn(&str) -> Option<String>>) -> String {
    let rules = requirement.rules.as_ref();
    if let Some(rules) = rules.filter(|r| r.kind == TRADE_RULES_MULTIPLIER) {
        return texts.with(
            "inventory.wired_trading.requirements.indicator.multi",
            &[("times", &rules.multiplier.to_string()), ("amount", &model.extra.to_string())],
        );
    }
    if !model.can_accept {
        return texts.text("inventory.wired_trading.requirements.indicator.not_met");
    }
    if rules.is_some_and(|r| r.kind == TRADE_RULES_AUTO_MULTIPLIER) && model.extra > 1 {
        return texts.with("inventory.wired_trading.requirements.indicator.met_numbered", &[("amount", &model.extra.to_string())]);
    }
    texts.text("inventory.wired_trading.requirements.indicator.met")
}

#[cfg(test)]
mod tests {
    use proto::messages::{TradeRules, TradeRulesDefinition, WiredTradeInitiate};

    use super::*;

    fn model(kind: i32, can_accept: bool, extra: i32) -> WiredTradingModel {
        let requirement = TradeRequirement {
            kind: TRADE_REQUIREMENT_RULES,
            you_get_text: String::new(),
            layout_type: String::new(),
            rules: Some(TradeRules { definition: TradeRulesDefinition::default(), kind, multiplier: 3, auto_multiplier_max: 10 }),
        };
        let mut model = WiredTradingModel::default();
        model.initiate(WiredTradeInitiate { requirement, show_requirements: true, override_previous: false, timeout_seconds: 0 }, 1.0);
        model.can_accept = can_accept;
        model.extra = extra;
        model
    }

    fn met(model: &WiredTradingModel) -> String {
        let texts = Texts(|k: &str| Some(format!("{k}|%times%|%amount%")));
        met_text(model, model.requirement.as_ref().unwrap(), &texts)
    }

    #[test]
    fn the_indicator_follows_the_rules_type_and_the_accept_state() {
        assert!(met(&model(TRADE_RULES_MULTIPLIER, false, 2)).starts_with("inventory.wired_trading.requirements.indicator.multi|3|2"));
        assert!(met(&model(0, false, 0)).starts_with("inventory.wired_trading.requirements.indicator.not_met"));
        assert!(met(&model(0, true, 5)).starts_with("inventory.wired_trading.requirements.indicator.met|"));
        assert!(met(&model(TRADE_RULES_AUTO_MULTIPLIER, true, 4)).starts_with("inventory.wired_trading.requirements.indicator.met_numbered|%times%|4"));
        assert!(met(&model(TRADE_RULES_AUTO_MULTIPLIER, true, 1)).starts_with("inventory.wired_trading.requirements.indicator.met|"));
    }

    #[test]
    fn rule_nodes_wrap_after_two_columns() {
        let mut nodes = vec![Node::default(), Node::default(), Node::default()];
        for n in &mut nodes {
            n.rect.w = 20;
            n.rect.h = 10;
        }
        assert_eq!(row(&mut nodes, NODE_SPACING), (62, 10));
        assert_eq!(column(&mut nodes, ROW_SPACING), 36);
    }
}
