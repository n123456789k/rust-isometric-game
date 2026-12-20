use ui::layout::{Node, localize};
use ui::skin::Rect;

use super::super::ClientEnv;
use super::super::form::{Caption, Form, Text};
use super::super::layout::{Env, Layouter, at, container, stack};
use super::super::style::{StyleKind, WiredStyle};
use super::nodes::{self, NodeCell};
use super::store::Reward;
use crate::rich_html::{RichText, link_style};

pub const OK: &str = "reward_ok";
pub const CLOSE: &str = "header_button_close";
pub const EARNINGS: &str = "reward_earnings";
const FRAME_WIDTH: i32 = 276;
const PADDING: i32 = 7;
const CONTENT: &str = "_CONTENT";
const SCALER: &str = "_SCALER";
const TITLE: &str = "${wiredrewards.title}";
const OK_CAPTION: &str = "${wiredrewards.ok}";
const DEFAULT_TEXT: &str = "${wiredrewards.desc_default}";
const EARNINGS_KEY: &str = "wiredrewards.earnings";

pub struct Built {
    pub root: Node,
    pub cells: Vec<NodeCell>,
    pub earnings: Option<RichText>,
}

fn margins(frame: &Node) -> [i32; 4] {
    let m = |k: &str| frame.var(k).and_then(|v| v.parse().ok()).unwrap_or(0);
    [m("margin_left"), m("margin_top"), m("margin_right"), m("margin_bottom")]
}

pub fn build(style_template: &Node, env: &mut ClientEnv, reward: &Reward) -> Built {
    let texts = env.texts;
    let loc = |text: &str| localize(text, |k| texts.get(k));
    let form = Form::styled(StyleKind::Ubuntu);
    let style = WiredStyle::new(StyleKind::Ubuntu, style_template);
    let mut frame = style.frame();
    let [left, top, right, bottom] = margins(&frame);
    let inner = FRAME_WIDTH - left - right;
    let width = inner - 2 * PADDING;
    let spacing = style.m.generic_horizontal_spacing;
    let frame_color = style.m.frame_color;
    let mut layouter = Layouter::new(style, env, &form, None);
    let caption = loc(if reward.text.is_empty() { DEFAULT_TEXT } else { &reward.text });
    let text = layouter.text(&Text::multiline(Caption::Raw(caption.clone())), &caption, width);
    let title = loc(TITLE);
    let (rule, cells) = nodes::rule(&layouter.style, &title, &reward.rule.nodes, width, |n| layouter.env.fit(n));
    let mut html = layouter.style.element("text_html");
    html.name = EARNINGS.into();
    html.caption.clear();
    let earnings = nodes::has_coin(&reward.rule.nodes).then(|| {
        let source = texts.get(EARNINGS_KEY).unwrap_or_default();
        RichText::new(layouter.env.ui, layouter.env.text, &html, &source, Some(&link_style()), Some(width as f64))
    });
    html.visible = earnings.is_some();
    html.rect = Rect::new(0, 0, width, earnings.as_ref().map_or(0, RichText::height));
    let mut button = layouter.style.button();
    button.name = OK.into();
    button.set_caption(&loc(OK_CAPTION));
    button.width_limits = (width, width);
    let h = button.rect.h;
    button.resize(width, h);
    layouter.env.fit(&mut button);
    let mut items = vec![text, rule, html, button];
    let height = stack(&mut items, spacing);
    let padded = container(inner, height + 2 * PADDING, vec![at(container(width, height, items), PADDING, PADDING)]);
    let content_height = padded.rect.h;
    frame.color = Some(frame_color);
    if let Some(scaler) = frame.find_tag_mut(SCALER) {
        scaler.visible = false;
    }
    frame.resize(FRAME_WIDTH, content_height + top + bottom);
    if let Some(content) = frame.find_tag_mut(CONTENT) {
        content.rect = Rect::new(left, top, inner, content_height);
        content.children = vec![padded];
    }
    frame.set_caption(&title);
    Built { root: frame, cells, earnings }
}

pub fn earnings_link(rich: &RichText, area: Rect, x: i32, y: i32) -> Option<String> {
    let href = rich.link_at(x - area.x, y - area.y)?;
    Some(href.strip_prefix("event:").unwrap_or(href).to_string())
}
