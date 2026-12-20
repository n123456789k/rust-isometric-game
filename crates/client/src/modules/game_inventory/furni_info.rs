use web_time::Instant;

use ahash::AHashMap;
use proto::messages::InventoryItem;
use ui::layout::{TOOL_TIP_CAPTION, localize};

use super::Inventory;
use super::model::Group;
use super::view::{Category, InventoryView};
use crate::host::Ctx;
use crate::modules::game_messenger::time::friendly_text;

const TRADE_ICON: &str = "inventory_furni_trade_icon";
const NO_TRADE_ICON: &str = "inventory_furni_no_trade_icon";
const RECYCLE_ICON: &str = "inventory_furni_recycle_icon";
const NO_RECYCLE_ICON: &str = "inventory_furni_no_recycle_icon";
const TRADEABLE: &str = "${inventory.furni.preview.tradeable_amount}";
const NOT_TRADEABLE: &str = "${inventory.furni.preview.not_tradeable}";
const RECYCLABLE: &str = "${inventory.furni.preview.recyclable_amount}";
const NOT_RECYCLABLE: &str = "${inventory.furni.preview.not_recyclable}";
const RARITY_KEY: &str = "rarity";
const EXTRA: &str = "furni_extra";
const ASSET_VAR: &str = "asset_uri";
const FRIENDLY_THRESHOLD: f64 = 3.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Counts {
    pub tradeable: usize,
    pub recyclable: usize,
}

pub fn counts(group: &Group, locked: impl Fn(i32) -> bool) -> Counts {
    let free = || group.items.iter().filter(|i| !locked(i.ref_id));
    Counts { tradeable: free().filter(|i| i.tradeable).count(), recyclable: free().filter(|i| i.recyclable).count() }
}

pub fn rarity_level(item: &InventoryItem) -> Option<i32> {
    item.data.values.get(RARITY_KEY).filter(|v| !v.is_empty()).and_then(|v| v.parse().ok()).filter(|l: &i32| *l >= 0)
}

pub fn rent_seconds(item: &InventoryItem, stamp: Option<Instant>) -> Option<i64> {
    if item.expires_in < 0 {
        return None;
    }
    let elapsed = if item.rent_started { stamp.map_or(0, |s| s.elapsed().as_secs() as i64) } else { 0 };
    Some(i64::from(item.expires_in) - elapsed)
}

pub fn extra(item: &InventoryItem, rent: Option<i64>, texts: impl Fn(&str) -> Option<String>) -> Option<String> {
    if let Some(seconds) = rent {
        let key = if item.rent_started { "inventory.rent.expiration" } else { "inventory.rent.inactive" };
        let time = friendly_text(&texts, seconds as f64, "", FRIENDLY_THRESHOLD);
        return Some(texts(key).unwrap_or_default().replace("%time%", &time));
    }
    if let Some(level) = rarity_level(item) {
        return Some(texts("inventory.rarity").unwrap_or_default().replace("%rarity%", &level.to_string()));
    }
    (!item.data.chest_name.is_empty())
        .then(|| texts("inventory.chest_name").unwrap_or_default().replace("%chest_name%", &item.data.chest_name))
}

#[derive(Default)]
pub struct FurniInfo {
    stamps: AHashMap<i32, Instant>,
    shown: Option<(usize, i32, Counts)>,
}

impl FurniInfo {
    pub fn stamp(&mut self, items: &[InventoryItem]) {
        let now = Instant::now();
        for item in items.iter().filter(|i| i.expires_in >= 0) {
            self.stamps.insert(item.id, now);
        }
    }

    pub fn invalidate(&mut self, items: &[InventoryItem]) {
        self.stamps.retain(|id, _| items.iter().any(|i| i.id == *id));
        self.shown = None;
    }
}

struct Indicator<'a> {
    region: &'a str,
    icon: &'a str,
    number: &'a str,
}

const TRADE: Indicator = Indicator { region: "tradeable_info_region", icon: "tradeable_icon", number: "tradeable_number" };
const RECYCLE: Indicator = Indicator { region: "recyclable_info_region", icon: "recyclable_icon", number: "recyclable_number" };

impl InventoryView {
    fn set_indicator(&mut self, indicator: &Indicator, count: usize, (on, off): (&str, &str), tip: String) {
        if let Some(icon) = self.tab_node_mut(Category::Furni, indicator.icon) {
            icon.vars.insert(ASSET_VAR.into(), if count == 0 { off } else { on }.into());
        }
        if let Some(number) = self.tab_node_mut(Category::Furni, indicator.number) {
            number.visible = count > 0;
            number.caption = if count > 0 { count.to_string() } else { String::new() };
        }
        if let Some(region) = self.tab_node_mut(Category::Furni, indicator.region) {
            region.vars.insert(TOOL_TIP_CAPTION.into(), tip.into());
        }
    }

    fn set_extra(&mut self, extra: Option<String>) {
        if let Some(node) = self.tab_node_mut(Category::Furni, EXTRA) {
            node.visible = extra.is_some();
            node.caption = extra.unwrap_or_default();
        }
    }
}

impl Inventory {
    pub(super) fn sync_furni_info(&mut self, ctx: &Ctx) {
        let Some(group) = self.groups.get(self.selected) else { return };
        let item = group.peek();
        let counts = counts(group, |r| self.is_locked(r));
        let key = (self.selected, item.id, counts);
        if self.info.shown == Some(key) {
            return;
        }
        let (Some(boot), Some(view)) = (ctx.state.boot.as_ref(), self.view.as_mut()) else { return };
        let texts = |k: &str| boot.gamedata.texts.get(k);
        let tip = |key: &str| localize(key, texts);
        let trade_tip = tip(if counts.tradeable == 0 { NOT_TRADEABLE } else { TRADEABLE });
        let recycle_tip = tip(if counts.recyclable == 0 { NOT_RECYCLABLE } else { RECYCLABLE });
        view.set_indicator(&TRADE, counts.tradeable, (TRADE_ICON, NO_TRADE_ICON), trade_tip);
        view.set_indicator(&RECYCLE, counts.recyclable, (RECYCLE_ICON, NO_RECYCLE_ICON), recycle_tip);
        let rent = rent_seconds(item, self.info.stamps.get(&item.id).copied());
        view.set_extra(extra(item, rent, texts));
        view.window.arrange();
        self.info.shown = Some(key);
    }
}

#[cfg(test)]
mod tests {
    use proto::messages::{StuffData, StuffValues};

    use super::*;

    fn item(id: i32, tradeable: bool, recyclable: bool) -> InventoryItem {
        InventoryItem {
            id,
            wall: false,
            ref_id: id,
            type_id: 7,
            category: 1,
            data: StuffData::default(),
            recyclable,
            tradeable,
            groupable: true,
            sellable: false,
            expires_in: -1,
            rent_started: false,
            flat_id: -1,
            extra: 0,
        }
    }

    fn group(items: Vec<InventoryItem>) -> Group {
        Group { type_id: 7, wall: false, category: 1, items, name: String::new(), description: String::new(), creation: 0 }
    }

    #[test]
    fn counts_skip_locked_items() {
        let g = group(vec![item(1, true, true), item(2, true, false), item(3, false, true)]);
        assert_eq!(counts(&g, |_| false), Counts { tradeable: 2, recyclable: 2 });
        assert_eq!(counts(&g, |r| r == 1), Counts { tradeable: 1, recyclable: 1 });
    }

    #[test]
    fn extra_prefers_rent_then_rarity_then_chest() {
        let texts = |k: &str| {
            Some(match k {
                "inventory.rarity" => "Rarity %rarity%".to_string(),
                "inventory.chest_name" => "Chest %chest_name%".to_string(),
                "inventory.rent.inactive" => "Rent %time%".to_string(),
                "friendlytime.minutes" => "%amount% min".to_string(),
                _ => return None,
            })
        };
        let mut i = item(1, true, true);
        assert_eq!(extra(&i, None, texts), None);
        i.data.chest_name = "Box".into();
        assert_eq!(extra(&i, None, texts).as_deref(), Some("Chest Box"));
        i.data.values = StuffValues::Map(vec![("rarity".into(), "4".into())]);
        assert_eq!(extra(&i, None, texts).as_deref(), Some("Rarity 4"));
        i.expires_in = 600;
        assert_eq!(extra(&i, rent_seconds(&i, None), texts).as_deref(), Some("Rent 10 min"));
    }
}
