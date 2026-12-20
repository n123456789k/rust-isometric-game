use super::Inventory;
use super::filter::{ANY, Item, MainFilter, SORTS, type_ids, type_label};
use super::view::Menu;
use crate::host::Ctx;

pub const FILTER_FIELD: &str = "furni_filter";

impl Inventory {
    fn furni_items<'a>(&'a self, gamedata: &'a assets::gamedata::Gamedata) -> impl Iterator<Item = Item<'a>> {
        self.groups.iter().map(move |g| Item {
            group: g,
            kind: if g.wall { gamedata.furnidata.wall(g.type_id) } else { gamedata.furnidata.floor(g.type_id) },
        })
    }

    pub(super) fn populate_furni_filters(&mut self, ctx: &Ctx) {
        let Some(boot) = ctx.state.boot.clone() else { return };
        let texts = |k: &str| boot.gamedata.texts.get(k);
        let mains: Vec<String> = MainFilter::ALL.iter().map(|m| m.label(texts)).collect();
        let sorts: Vec<String> =
            SORTS.iter().map(|(id, default)| texts(&format!("inventory.sort.{id}")).unwrap_or_else(|| default.to_string())).collect();
        if let Some(view) = self.view.as_mut() {
            view.populate(Menu::FurniMain, mains, 0);
            view.populate(Menu::FurniSort, sorts, 0);
        }
        self.populate_types(ctx, MainFilter::All, ANY);
        self.furni_text.clear();
    }

    fn populate_types(&mut self, ctx: &Ctx, main: MainFilter, keep: &str) {
        let Some(boot) = ctx.state.boot.clone() else { return };
        let texts = |k: &str| boot.gamedata.texts.get(k);
        let ids = type_ids(main, self.furni_items(&boot.gamedata));
        let labels: Vec<String> = ids.iter().map(|id| type_label(main, id, texts)).collect();
        let selection = ids.iter().position(|id| id == keep).unwrap_or(0);
        self.type_ids = ids;
        if let Some(view) = self.view.as_mut() {
            view.populate(Menu::FurniType, labels, selection);
        }
    }

    fn selected_main(&self) -> MainFilter {
        let index = self.view.as_ref().and_then(|v| v.menu(Menu::FurniMain)).and_then(ui::dropmenu::selection).unwrap_or(0);
        MainFilter::ALL.get(index).copied().unwrap_or_default()
    }

    fn menu_index(&self, menu: Menu) -> usize {
        self.view.as_ref().and_then(|v| v.menu(menu)).and_then(ui::dropmenu::selection).unwrap_or(0)
    }

    pub(super) fn furni_menu_selected(&mut self, ctx: &Ctx, menu: Menu) {
        if menu == Menu::FurniMain {
            let main = self.selected_main();
            let keep =
                if type_ids_contain(&self.type_ids_for(ctx, main), &self.filter.kind) { self.filter.kind.clone() } else { ANY.to_string() };
            self.populate_types(ctx, main, &keep);
        }
        self.apply_furni_filter(ctx);
    }

    fn type_ids_for(&self, ctx: &Ctx, main: MainFilter) -> Vec<String> {
        ctx.state.boot.as_ref().map_or_else(Vec::new, |b| type_ids(main, self.furni_items(&b.gamedata)))
    }

    pub(super) fn apply_furni_filter(&mut self, ctx: &Ctx) {
        let Some(boot) = ctx.state.boot.clone() else { return };
        if self.view.is_some() {
            let main = self.selected_main();
            if main.is_attribute() && self.type_ids_for(ctx, main) != self.type_ids {
                let keep = self.filter.kind.clone();
                self.populate_types(ctx, main, &keep);
            }
            let index = self.menu_index(Menu::FurniType);
            self.filter.main = main;
            self.filter.kind = self.type_ids.get(index).or(self.type_ids.first()).cloned().unwrap_or_default();
            self.filter.sort = self.menu_index(Menu::FurniSort);
        }
        self.filter.text = self.furni_text.clone();
        let wired = self.wired.filters();
        let offerable = |item: &Item| {
            let tradeable = item.group.items.iter().filter(|i| i.tradeable && !self.is_locked(i.ref_id)).count();
            !wired || self.wired.can_offer(item.group, item.kind.map_or("", |k| &*k.classname), tradeable)
        };
        let passed: Vec<usize> = self
            .furni_items(&boot.gamedata)
            .enumerate()
            .filter(|(_, item)| self.filter.passes(item) && offerable(item))
            .map(|(i, _)| i)
            .collect();
        let mut shown = passed;
        if self.filter.sorted() {
            shown.sort_by(|&a, &b| self.filter.compare(&self.groups[a], &self.groups[b]));
        }
        self.shown = shown;
        self.rebuild_thumbs();
    }
}

fn type_ids_contain(ids: &[String], id: &str) -> bool {
    ids.iter().any(|i| i == id)
}
