use ui::window::Window;

use super::texts::Texts;
use crate::dropdown::{self, DropPopup, Menus};
use crate::translation::{Language, Model, Settings, Translation};

pub const VIEW: &str = "translate_panel";
const READ_MENU: &str = "read_language";
const SEND_MENU: &str = "send_language";
const POWER: &str = "power";
const POWER_LABEL: &str = "power_label";
const INCOMING: &str = "incoming";
const OUTGOING: &str = "outgoing";
const INCOMING_SECTION: &str = "incoming_section";
const OUTGOING_SECTION: &str = "outgoing_section";
const STATUS: &str = "status";
const CLOSE: &str = "header_button_close";

pub fn captions(texts: &Texts) -> [(&'static str, String); 6] {
    [
        ("translate_frame", texts.title.to_string()),
        (POWER_LABEL, texts.off.to_string()),
        ("incoming_label", texts.incoming.to_string()),
        ("outgoing_label", texts.outgoing.to_string()),
        ("read_label", texts.read.to_string()),
        ("send_label", texts.send.to_string()),
    ]
}

pub enum Click {
    Close,
    Menu(&'static str),
    Changed(Settings),
    Nothing,
}

pub struct Panel {
    pub window: Window,
    pub popup: Option<DropPopup>,
    pub drag: Option<(i32, i32)>,
    settings: Settings,
    revision: Option<u32>,
}

impl Menus for Panel {
    const MENUS: &'static [&'static str] = &[READ_MENU, SEND_MENU];

    fn window(&self) -> &Window {
        &self.window
    }

    fn window_mut(&mut self) -> &mut Window {
        &mut self.window
    }
}

impl Panel {
    pub fn new(mut window: Window, texts: &Texts, settings: Settings) -> Self {
        dropdown::populate(&mut window, READ_MENU, texts.names(), settings.read.index() as i32);
        dropdown::populate(&mut window, SEND_MENU, texts.names(), settings.send.index() as i32);
        let mut panel = Self { window, popup: None, drag: None, settings, revision: None };
        panel.show(texts);
        panel
    }

    fn show(&mut self, texts: &Texts) {
        let s = self.settings;
        for section in [INCOMING_SECTION, OUTGOING_SECTION] {
            if let Some(node) = self.window.node_mut(section) {
                crate::windows::disable_section(node, !s.enabled);
            }
        }
        self.window.select(POWER, s.enabled);
        if s.enabled {
            self.window.select(INCOMING, s.incoming);
            self.window.select(OUTGOING, s.outgoing);
        }
        if let Some(label) = self.window.node_mut(POWER_LABEL) {
            label.caption = (if s.enabled { texts.on } else { texts.off }).to_string();
        }
    }

    fn status(&self, texts: &Texts, translation: &Translation) -> String {
        if !self.settings.enabled {
            return texts.disabled.to_string();
        }
        let mut models: Vec<_> = translation.models().collect();
        models.sort_by_key(|(_, m)| match m {
            Model::Consent => 0,
            Model::Loading => 1,
            Model::Failed(_) => 2,
            Model::Declined => 3,
            Model::Ready => 4,
        });
        match models.first() {
            Some((pair, model)) => texts.model(*pair, model),
            None => texts.idle.to_string(),
        }
    }

    pub fn sync(&mut self, texts: &Texts, translation: &Translation) {
        if self.revision == Some(translation.revision()) {
            return;
        }
        self.revision = Some(translation.revision());
        self.settings = translation.settings();
        self.show(texts);
        let status = self.status(texts, translation);
        if let Some(node) = self.window.node_mut(STATUS)
            && node.caption != status
        {
            node.caption = status;
        }
        let origin = self.window.origin;
        self.window.arrange();
        self.window.origin = origin;
    }

    pub fn picked(&mut self, menu: &str, index: usize) -> Option<Settings> {
        let language = Language::from_index(index)?;
        if !self.select(menu, index) || !self.settings.enabled {
            return None;
        }
        match menu {
            READ_MENU => Some(Settings { read: language, ..self.settings }),
            SEND_MENU => Some(Settings { send: language, ..self.settings }),
            _ => None,
        }
    }

    pub fn click(&self, path: &[String]) -> Click {
        if let Some(menu) = self.menu_at(path).filter(|_| self.settings.enabled) {
            return Click::Menu(menu);
        }
        let s = self.settings;
        match path.last().map(String::as_str) {
            Some(CLOSE) => Click::Close,
            Some(POWER) => Click::Changed(Settings { enabled: !s.enabled, ..s }),
            Some(INCOMING) if s.enabled => Click::Changed(Settings { incoming: !s.incoming, ..s }),
            Some(OUTGOING) if s.enabled => Click::Changed(Settings { outgoing: !s.outgoing, ..s }),
            _ => Click::Nothing,
        }
    }
}
