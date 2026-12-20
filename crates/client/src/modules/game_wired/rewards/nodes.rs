use proto::messages::{ChestItemType, TRADE_REQUIREMENT_COIN, TradeRequirementNode};
use ui::layout::Node;

use super::super::style::WiredStyle;

pub const NODE_PREFIX: &str = "reward_node_";
const SLOT_PREFIX: &str = "reward_icon_";
const RULE: &str = "requirement_rule";
const GRID: &str = "grid";
const TEMPLATE: &str = "element_entry_template";
const ADD_MORE: &str = "add_more_container";
const GRID_SPACING: i32 = 6;
const QUANTITY_PADDING: i32 = 7;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeCell {
    pub slot: String,
    pub coin: bool,
    pub item: Option<ChestItemType>,
}

fn show(root: &mut Node, name: &str, visible: bool) {
    if let Some(n) = root.find_mut(name) {
        n.visible = visible;
    }
}

fn entry(template: &Node, index: usize, node: &TradeRequirementNode, fit: &mut impl FnMut(&mut Node)) -> (Node, NodeCell) {
    let mut entry = template.clone();
    entry.name = format!("{NODE_PREFIX}{index}").into();
    entry.visible = true;
    let coin = node.kind == TRADE_REQUIREMENT_COIN;
    let slot = format!("{SLOT_PREFIX}{index}");
    if let Some(icon) = entry.find_mut("element_icon_widget") {
        icon.visible = !coin;
        icon.kind = "bitmap".into();
        icon.name = slot.clone().into();
    }
    show(&mut entry, "coins_icon", coin);
    show(&mut entry, "close_region", false);
    if let Some(border) = entry.find_mut("quantity_border") {
        border.visible = node.amount != 1 || coin;
        let right = border.rect.x + border.rect.w;
        if let Some(amount) = border.find_mut("quantity_amount") {
            amount.set_caption(&node.amount.to_string());
            fit(amount);
            let width = amount.rect.w + QUANTITY_PADDING;
            border.rect.w = width;
            border.rect.x = right - width;
        }
    }
    (entry, NodeCell { slot, coin, item: node.item_type.clone() })
}

fn grid_size(count: usize, width: i32, cell: (i32, i32)) -> (usize, i32) {
    let columns = ((width + GRID_SPACING) / (cell.0 + GRID_SPACING)).max(1) as usize;
    let rows = count.div_ceil(columns) as i32;
    let height = if rows == 0 { 0 } else { rows * cell.1 + (rows - 1) * GRID_SPACING };
    (columns, height)
}

pub fn rule(style: &WiredStyle, title: &str, nodes: &[TradeRequirementNode], width: i32, mut fit: impl FnMut(&mut Node)) -> (Node, Vec<NodeCell>) {
    let mut rule = style.element(RULE);
    let grow = width - rule.rect.w;
    rule.rect.w = width;
    if let Some(t) = rule.find_mut("title") {
        t.set_caption(title);
    }
    show(&mut rule, "close_rule_region", false);
    let mut cells = Vec::with_capacity(nodes.len());
    let Some(grid) = rule.find_mut(GRID) else { return (rule, cells) };
    let template = grid.children.iter().find(|c| &*c.name == TEMPLATE).cloned().unwrap_or_default();
    grid.children.retain(|c| &*c.name != TEMPLATE && &*c.name != ADD_MORE);
    grid.rect.w += grow;
    let cell = (template.rect.w, template.rect.h);
    let (columns, height) = grid_size(nodes.len(), grid.rect.w, cell);
    for (i, node) in nodes.iter().enumerate() {
        let (mut entry, info) = entry(&template, i, node, &mut fit);
        entry.rect.x = (i % columns) as i32 * (cell.0 + GRID_SPACING);
        entry.rect.y = (i / columns) as i32 * (cell.1 + GRID_SPACING);
        grid.children.push(entry);
        cells.push(info);
    }
    let grow_y = height - grid.rect.h;
    grid.rect.h = height;
    rule.rect.h += grow_y;
    (rule, cells)
}

pub fn has_coin(nodes: &[TradeRequirementNode]) -> bool {
    nodes.iter().any(|n| n.kind == TRADE_REQUIREMENT_COIN)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nodes_wrap_into_rows_of_the_grid_width() {
        assert_eq!(grid_size(3, 181, (42, 42)), (3, 42));
        assert_eq!(grid_size(5, 181, (42, 42)), (3, 90));
        assert_eq!(grid_size(0, 181, (42, 42)), (3, 0));
        assert_eq!(grid_size(2, 20, (42, 42)), (1, 90));
    }
}
