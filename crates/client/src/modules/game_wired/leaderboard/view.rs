use proto::messages::LeaderboardDescriptor;
use ui::layout::Node;
use ui::window::{Context, Window};

use super::format::{self, Column};
use super::overlay::{Body, Overlay};

const MIN_WINDOW_WIDTH: i32 = 250;
const RANK_GUTTER: i32 = 38;
const CELL_PADDING: i32 = 6;
const USERNAME_TEXT_OFFSET: i32 = 0;
const USERNAME_RIGHT_GAP: i32 = 3;
const ODD_ROW: u32 = 0xff242424;
const EVEN_ROW: u32 = 0xff1c1c1c;
const CHOICE_NORMAL: u32 = 0xffeeeeee;
const CHOICE_HOVER: u32 = 0xffd7d7d7;
const DROPDOWN_EXTRA: i32 = 4;
const DATA_CELLS: [&str; 3] = ["data_cell_1", "data_cell_2", "data_cell_3"];
const HEADERS: &str = "headers_container";
const HEADER_TEMPLATE: &str = "header_template";
const HEADER_TEXT: &str = "header_text";
const ROWS: &str = "rows_list";
const ROW_TEMPLATE: &str = "row_template";
const CHOICES: &str = "choice_list";
const CHOICE_TEMPLATE: &str = "choice_template";
const DROPDOWN: &str = "choice_dropdown";
const HEADER_PREFIX: &str = "header_";
const ROW_PREFIX: &str = "row_";
const CHOICE_PREFIX: &str = "choice_";
const FACE: &str = "face_bitmap";
const FACE_PREFIX: &str = "face_bitmap_";
const LOADING: &str = "wiredfurni.variable_leaderboard.loading";
const NO_ENTRIES: &str = "wiredfurni.variable_leaderboard.no_entries";
const PAGE: &str = "wiredfurni.variable_leaderboard.page";
const PAGE_DEFAULT: &str = "Page %page% / %pages%";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Previous,
    Next,
    ToggleChoices,
    Choice(usize),
    Profile(usize),
}

fn index(path: &[String], prefix: &str) -> Option<usize> {
    path.iter().find_map(|p| p.strip_prefix(prefix).and_then(|i| i.parse().ok()))
}

pub fn classify(path: &[String]) -> Option<Action> {
    path.iter().rev().find_map(|name| match name.as_str() {
        "previous_button" => Some(Action::Previous),
        "next_button" => Some(Action::Next),
        "choice_toggle" => Some(Action::ToggleChoices),
        "profile_region" => index(path, ROW_PREFIX).map(Action::Profile),
        _ => name.strip_prefix(CHOICE_PREFIX).and_then(|i| i.parse().ok()).map(Action::Choice),
    })
}

pub fn face_slot(row: usize) -> String {
    format!("{FACE_PREFIX}{row}")
}

fn holder<'a>(node: &'a mut Node, child: &str) -> Option<&'a mut Node> {
    if node.children.iter().any(|c| &*c.name == child) {
        return Some(node);
    }
    node.children.iter_mut().find_map(|c| holder(c, child))
}

fn take(root: &mut Node, child: &str) -> Node {
    holder(root, child).and_then(|h| h.children.iter().position(|c| &*c.name == child).map(|at| h.children.remove(at))).unwrap_or_default()
}

fn caption(node: &mut Node, name: &str, text: impl Into<String>) {
    if let Some(n) = node.find_mut(name) {
        n.caption = text.into();
    }
}

fn show(node: &mut Node, name: &str, visible: bool) {
    if let Some(n) = node.find_mut(name) {
        n.visible = visible;
    }
}

pub struct View {
    pub window: Window,
    header: Node,
    row: Node,
    choice: Node,
    extra: (i32, i32),
    pub dropdown: bool,
    pub hovered_choice: Option<usize>,
    pub figures: Vec<String>,
}

impl View {
    pub fn new(mut root: Node) -> Self {
        let rows = root.find(ROWS).map(|n| n.rect).unwrap_or_default();
        let extra = (root.rect.w - rows.w, root.rect.h - rows.h);
        let header = take(&mut root, HEADER_TEMPLATE);
        let row = take(&mut root, ROW_TEMPLATE);
        let choice = take(&mut root, CHOICE_TEMPLATE);
        let window = Window::new(root).in_context(Context::Room);
        Self { window, header, row, choice, extra, dropdown: false, hovered_choice: None, figures: Vec::new() }
    }

    pub fn present(
        &mut self,
        d: &LeaderboardDescriptor,
        overlay: &Overlay,
        body: Body,
        text: &impl Fn(&str) -> Option<String>,
        now_ms: i64,
    ) {
        let columns: Vec<(Column, &str, i32)> =
            d.columns.iter().map(|c| (Column::of(c.kind), c.label.as_str(), format::pixel_width(c.width))).collect();
        let entries = overlay.paging.entries_per_page().max(0) as usize;
        let root = &mut self.window.root;
        caption(root, "description_text", d.description.clone());
        show(root, "description_text", !d.description.is_empty());
        let width = MIN_WINDOW_WIDTH.max(RANK_GUTTER + columns.iter().map(|c| c.2).sum::<i32>() + self.extra.0);
        let height = root.rect.h;
        root.resize(width, height);
        let row_height = self.row.rect.h;
        let rows_width = root.find(ROWS).map_or(0, |n| n.rect.w);
        if let Some(rows) = root.find_mut(ROWS) {
            rows.rect.h = entries as i32 * row_height;
        }
        root.resize(width, entries as i32 * row_height + self.extra.1);
        self.headers(&columns);
        self.rows(overlay, body, &columns, entries, rows_width, text, now_ms);
        self.choices(d, overlay);
        self.title(d, overlay);
        let root = &mut self.window.root;
        show(root, ROWS, body == Body::Available);
        show(root, "body_state_text", body != Body::Available);
        let state = match body {
            Body::Loading => text(LOADING).unwrap_or_else(|| LOADING.into()),
            Body::NoEntries => text(NO_ENTRIES).unwrap_or_else(|| NO_ENTRIES.into()),
            Body::Available => String::new(),
        };
        caption(root, "body_state_text", state);
        let paging = &overlay.paging;
        let known = paging.total_known() && paging.total_count() > 0;
        let page = paging.client_page() + 1;
        let pager = text(PAGE).unwrap_or_else(|| PAGE_DEFAULT.into());
        let pager = crate::localization::fill(
            &crate::localization::fill(&pager, "page", &page.to_string()),
            "pages",
            &paging.page_count().to_string(),
        );
        caption(root, "page_text", pager);
        self.window.enable("previous_button", known && paging.client_page() > 0);
        self.window.enable("next_button", known && page < paging.page_count());
        self.window.arrange();
    }

    fn headers(&mut self, columns: &[(Column, &str, i32)]) {
        let Some(container) = self.window.root.find_mut(HEADERS) else { return };
        container.children.retain(|c| !c.name.starts_with(HEADER_PREFIX));
        let mut x = RANK_GUTTER;
        for (i, &(column, label, width)) in columns.iter().enumerate() {
            let mut header = self.header.clone();
            header.name = format!("{HEADER_PREFIX}{i}").into();
            header.rect.x = x;
            header.rect.w = width;
            header.visible = true;
            if let Some(text) = header.find_mut(HEADER_TEXT) {
                let username = column == Column::Username;
                text.rect.x = if username { USERNAME_TEXT_OFFSET } else { 0 };
                text.rect.w = width - text.rect.x;
                text.caption = label.to_string();
                text.vars.insert("auto_size".into(), if username { "none" } else { "center" }.into());
            }
            container.children.push(header);
            x += width;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn rows(
        &mut self,
        overlay: &Overlay,
        body: Body,
        columns: &[(Column, &str, i32)],
        entries: usize,
        width: i32,
        text: &impl Fn(&str) -> Option<String>,
        now_ms: i64,
    ) {
        self.figures.clear();
        let Some(list) = self.window.root.find_mut(ROWS) else { return };
        list.children.clear();
        for slot in 0..entries {
            let mut row = self.row.clone();
            row.name = format!("{ROW_PREFIX}{slot}").into();
            row.rect.w = width;
            if let Some(background) = row.find_mut("row_background") {
                background.color = Some(if slot % 2 == 1 { ODD_ROW } else { EVEN_ROW });
                background.rect.w = width;
            }
            if let Some(face) = row.find_mut(FACE) {
                face.name = face_slot(slot).into();
            }
            configure(&mut row, columns);
            let data = overlay.row(slot).filter(|_| body == Body::Available);
            row.visible = data.is_some();
            if let Some(data) = data {
                caption(&mut row, "rank_text", data.rank.to_string());
                caption(&mut row, "username_text", data.username.clone());
                for (cell, &(column, _, _)) in DATA_CELLS.iter().zip(columns.iter().skip(1)) {
                    caption(&mut row, cell, format::cell(column, data, now_ms, text));
                }
            }
            self.figures.push(data.map(|d| d.figure.clone()).unwrap_or_default());
            list.children.push(row);
        }
    }

    fn choices(&mut self, d: &LeaderboardDescriptor, overlay: &Overlay) {
        let choices = &d.choices;
        let height = self.choice.rect.h;
        if let Some(list) = self.window.root.find_mut(CHOICES) {
            list.children.clear();
            for (i, choice) in choices.iter().enumerate() {
                let mut row = self.choice.clone();
                row.name = format!("{CHOICE_PREFIX}{i}").into();
                row.color = Some(if self.hovered_choice == Some(i) { CHOICE_HOVER } else { CHOICE_NORMAL });
                let selected = overlay.selected.as_deref() == Some(choice.variable_id.as_str());
                caption(&mut row, "choice_text", choice.display_name.clone());
                caption(&mut row, "selected_choice_text", choice.display_name.clone());
                show(&mut row, "choice_selection", selected);
                show(&mut row, "choice_text", !selected);
                show(&mut row, "selected_choice_text", selected);
                list.children.push(row);
            }
            list.rect.h = choices.len() as i32 * height;
        }
        let list_height = choices.len() as i32 * height;
        if let Some(dropdown) = self.window.root.find_mut(DROPDOWN) {
            dropdown.rect.h = list_height + DROPDOWN_EXTRA;
            dropdown.visible = self.dropdown && choices.len() > 1;
        }
    }

    fn title(&mut self, d: &LeaderboardDescriptor, overlay: &Overlay) {
        let many = d.choices.len() > 1;
        let mut title = d.title.clone();
        if many && let Some(choice) = d.choices.iter().find(|c| overlay.selected.as_deref() == Some(c.variable_id.as_str())) {
            title.push_str(": ");
            title.push_str(&choice.display_name);
        }
        if !many {
            self.dropdown = false;
        }
        caption(&mut self.window.root, "title_text", title);
        show(&mut self.window.root, "choice_toggle", many);
    }
}

fn configure(row: &mut Node, columns: &[(Column, &str, i32)]) {
    let first = columns.first().map_or(0, |c| c.2);
    let mut x = RANK_GUTTER;
    if let Some(profile) = row.find_mut("profile_region") {
        profile.rect.x = x;
        profile.rect.w = first;
        let width = profile.rect.w;
        if let Some(name) = profile.find_mut("username_text") {
            name.rect.w = (width - name.rect.x - USERNAME_RIGHT_GAP).max(0);
        }
    }
    x += first;
    for (i, cell) in DATA_CELLS.iter().enumerate() {
        let Some(node) = row.find_mut(cell) else { continue };
        let column = i + 1;
        node.visible = column < columns.len();
        if !node.visible {
            node.caption.clear();
            continue;
        }
        node.rect.x = x + CELL_PADDING / 2;
        node.rect.w = (columns[column].2 - CELL_PADDING).max(0);
        x += columns[column].2;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path(p: &[&str]) -> Vec<String> {
        p.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn clicks_resolve_to_pager_choices_and_profiles() {
        assert_eq!(classify(&path(&["panel", "pager_container", "next_button"])), Some(Action::Next));
        assert_eq!(classify(&path(&["panel", "choice_dropdown", "choice_list", "choice_2", "choice_text"])), Some(Action::Choice(2)));
        assert_eq!(classify(&path(&["panel", "rows_list", "row_4", "profile_region", "username_text"])), Some(Action::Profile(4)));
        assert_eq!(classify(&path(&["panel", "choice_toggle", "choice_triangle"])), Some(Action::ToggleChoices));
        assert_eq!(classify(&path(&["panel", "title_text"])), None);
    }

    #[test]
    fn data_cells_follow_the_column_widths() {
        let cell = |name: &str| Node { name: name.into(), rect: ui::skin::Rect::new(0, 4, 78, 4), ..Node::default() };
        let profile = Node {
            name: "profile_region".into(),
            children: vec![Node { name: "username_text".into(), rect: ui::skin::Rect::new(31, 4, 126, 18), ..Node::default() }],
            ..Node::default()
        };
        let mut row = Node { children: vec![profile, cell("data_cell_1"), cell("data_cell_2"), cell("data_cell_3")], ..Node::default() };
        configure(&mut row, &[(Column::Username, "Name", 170), (Column::Value, "Points", 70)]);
        assert_eq!(row.find("profile_region").map(|n| (n.rect.x, n.rect.w)), Some((38, 170)));
        assert_eq!(row.find("username_text").map(|n| n.rect.w), Some(136));
        assert_eq!(row.find("data_cell_1").map(|n| (n.rect.x, n.rect.w, n.visible)), Some((211, 64, true)));
        assert_eq!(row.find("data_cell_2").map(|n| n.visible), Some(false));
    }
}
