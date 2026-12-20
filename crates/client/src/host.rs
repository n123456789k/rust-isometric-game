use std::path::PathBuf;
use std::sync::Arc;

use assets::gamedata::Gamedata;
use framework::Host;
use proto::protocol::Protocol;
use proto::session::Credentials;
use render::{DrawList, TexRect};

use ui::edit::{Editor, FieldLayout, Key, Modifiers as EditModifiers, Outcome, Rules, Selection};

use crate::content::ClientContent;
use crate::editing::FieldId;
use crate::engine::assets::AssetStore;
use crate::engine::net::Endpoint;
use crate::engine::pick::{Hit, Target};
use crate::engine::text::TextCache;
use crate::modules::game_avatar::Units;
use crate::modules::game_furni::FurniRegistry;
use crate::modules::game_room::RoomView;
use crate::modules::game_settings::Preferences;
use crate::modules::game_sound::{SoundRequest, SoundStatus};
use crate::notification::{HelpRequest, Notification};
use crate::view::Painter;

pub struct Client;

impl Host for Client {
    type State = State;
    type Event = Event;
    type Output = Frame;
}

pub type Ctx<'a> = framework::Ctx<'a, Client>;
pub type Modules = framework::Modules<Client>;

#[derive(Debug, Clone)]
pub enum Event {
    Connected,
    Authenticated { account_id: i32 },
    Disconnected { reason: String },
    ServerDisconnect { reason: i32 },
    LocalServer { url: String },
    TicketRequired,
    TicketEntered { environment: String, ticket: String },
    ExitRequested,
    WiredVariablesReady,
    HighScoreDisplay { id: i32, show: bool },
    HotelViewReady,
    Press { x: f32, y: f32 },
    Click { x: f32, y: f32 },
    DoubleClick { x: f32, y: f32 },
    Release { x: f32, y: f32 },
    Hover { x: f32, y: f32 },
    Wheel { steps: i32, x: f32, y: f32 },
    Zoom { level: i32 },
    Drag { dx: f32, dy: f32 },
    Text { line: String, shift: bool },
    Submit { focus: Focus },
    FocusNext { owner: &'static str, field: &'static str, backward: bool },
    Cancel { focus: Focus },
    Toolbar(ToolbarIcon),
    Progression(ProgressionItem),
    OpenCatalogPage(String),
    NavigatorSearch { code: &'static str },
    NavigatorSearchFilter { code: &'static str, filter: String },
    RoomSessionStarted { room_id: i32 },
    RoomEntered { room_id: i32 },
    DoorbellRequested { room_id: i32, room_name: String },
    RoomLeft,
    ToggleChatHistory,
    ToggleSettings,
    ToggleRoomInfo,
    TileClicked { x: i32, y: i32 },
    Selected(Option<Target>),
    StickieDataReceived { id: i32 },
    SpamWallPostItRequested { item_id: i32, location: String, object_type: String },
    Alert(Alert),
    Confirmed(ConfirmAction),
    Dismissed(ConfirmAction),
    FlyToIcon(Box<Flight>),
    ShowAchievements { category: Option<String> },
    Sound(SoundRequest),
    FriendList(FriendListAction),
    AskForFriend { id: i32, name: String },
    GroupBadgeImage { code: String },
    Messenger(MessengerAction),
    FriendOnline { id: i32, online: bool },
    Conversations { open: usize, unread: bool },
    Notify(Notification),
    Help(HelpRequest),
    WiredUserClickHandled { index: i32, open_menu: bool },
    WiredAchievementsUpdated,
    WiredSafetyWarning,
    FurnitureLabelSettings { furni_id: i32 },
    AreaHideRequested { furni_id: i32 },
    OpenCatalogOffer { offer_id: i32 },
    OpenBuilderCatalogOffer { offer_id: i32 },
    ToggleBuilderCatalog,
    EarningsIndicator(bool),
    ClientLink(String),
    ClientLinkAbove { link: String, anchor: ui::skin::Rect },
    RentConfirmation { furni_id: i32, buyout: bool },
    WiredMenu(crate::modules::game_wired::menu::MenuLink),
    UseHabbicon { room_index: i32, habbicon_id: i32 },
    WiredMenuButtonChanged,
    OpenAvatarEditor,
    OpenFloorPlanEditor,
    StartNameChange,
    ClothingFurniUsed { furni_id: i32 },
    PetUpdateRequested { pet_id: i32 },
    PetTraining { open: bool },
    SendChat(String),
    StartRoomCreation,
    GroupCreated { group_id: i32 },
    OpenGroupMembers { group_id: i32 },
    ShowGroupBadgeInfo { group_id: i32 },
    EditRoomSettings { flat_id: i32, group_id: i32 },
    RequestEffects,
    SelectAvatarEffect(i32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FriendListAction {
    Toggle,
    OpenSearch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MessengerAction {
    Start(i32),
    Toggle,
    Close(i32),
}

#[derive(Debug, Clone)]
pub struct Flight {
    pub icon: ToolbarIcon,
    pub from: (i32, i32),
    pub image: Vec<render::Quad>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AlertKind {
    Alert,
    ModalAlert,
    Confirm,
    Simple { subtitle: String },
    ConfirmThen(ConfirmAction),
    AlertThen(ConfirmAction),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfirmAction {
    ReplenishRespect,
    IgnoreUser(i32),
    WiredRollback,
    WiredDeleteAllHolders,
    WiredLockAllChests,
    BlockUser(i32),
    UnblockUser(i32),
    FindFriends,
    PurchaseNameChange,
    ReleaseNameReservation(i32),
    MarketplaceRecallAll,
    MarketplaceMarkAsSeen(i32),
    PrivateMarketplaceRecall(Option<i32>),
    MarketplaceOffer,
    MarketplaceRelease,
    CompostPlant(i32),
    GroupManageAlertClosed,
    BuildersClubPlacement,
    ClaimIncomeReward(i8),
    DownloadTranslation(crate::translation::Pair),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alert {
    pub kind: AlertKind,
    pub title: String,
    pub summary: String,
}

#[derive(Debug, Clone, Default)]
pub struct Settings {
    pub ticket: Option<String>,
    pub hotel: Option<String>,
    pub fingerprint: Option<String>,
    pub variables: Vec<String>,
    pub gamedata: String,
    pub client_assets: String,
    pub demo: bool,
    pub ask_ticket: bool,
    pub stats: bool,
    pub cache_dir: Option<PathBuf>,
}

pub enum NetCommand {
    Connect { endpoint: Endpoint, protocol: Arc<Protocol>, credentials: Credentials },
    Disconnect,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Link {
    #[default]
    Offline,
    Connecting,
    Handshaking,
    Online,
}

#[derive(Default)]
pub struct Net {
    pub commands: Vec<NetCommand>,
    pub link: Link,
    pub account_id: i32,
    pub latency_ms: Option<u32>,
    pub hotel: Option<String>,
}

#[derive(Debug, Clone, Copy)]
pub struct Screen {
    pub width: u32,
    pub height: u32,
    pub zoom: u32,
    pub room_zoom: u32,
    pub room_scale: f32,
    pub room_level: i32,
    pub white: TexRect,
    pub camera: [f32; 2],
    pub fullscreen: bool,
}

impl Default for Screen {
    fn default() -> Self {
        Self {
            width: 0,
            height: 0,
            zoom: 1,
            room_zoom: 1,
            room_scale: 1.0,
            room_level: NORMAL_ROOM_LEVEL,
            white: TexRect::default(),
            camera: [0.0, 0.0],
            fullscreen: false,
        }
    }
}

pub const ROOM_ZOOM_SCALES: [f32; 6] = [0.5, 1.0, 2.0, 4.0, 8.0, 16.0];
pub const MAX_ROOM_LEVEL: i32 = ROOM_ZOOM_SCALES.len() as i32 - 1;
pub const NORMAL_ROOM_LEVEL: i32 = 1;

impl Screen {
    pub fn set_room_level(&mut self, level: i32) {
        self.room_level = level.clamp(0, MAX_ROOM_LEVEL);
        self.set_room_scale(ROOM_ZOOM_SCALES[self.room_level as usize]);
    }

    pub fn set_room_scale(&mut self, scale: f32) {
        self.room_scale = scale;
        self.room_zoom = (scale as u32).max(1);
    }

    pub fn size(&self) -> (i32, i32) {
        (self.width as i32, self.height as i32)
    }

    pub fn center(&self) -> [f32; 2] {
        [((self.width / 2) as f32 + self.camera[0]).round(), ((self.height / 2) as f32 + self.camera[1]).round()]
    }

    pub fn unzoom(&self, x: f32, y: f32) -> (f32, f32) {
        let c = self.center();
        let z = self.room_scale;
        (c[0] + (x - c[0]) / z, c[1] + (y - c[1]) / z)
    }

    pub fn room_point(&self, x: f32, y: f32) -> (f64, f64) {
        let c = self.center();
        let z = self.room_scale;
        (((x - c[0]) / z) as f64, ((y - c[1]) / z) as f64)
    }

    pub fn logical(&self, physical: (f32, f32)) -> (f32, f32) {
        let z = self.zoom.max(1) as f32;
        ((physical.0 / z).floor(), (physical.1 / z).floor())
    }
}

#[derive(Clone)]
pub struct Boot {
    pub protocol: Arc<Protocol>,
    pub gamedata: Arc<Gamedata>,
    pub content: Arc<ClientContent>,
}

pub struct State {
    pub settings: Settings,
    pub net: Net,
    pub screen: Screen,
    pub assets: AssetStore,
    pub boot: Option<Boot>,
    pub views: crate::views::Views,
    pub local_server: Option<String>,
    pub room: Option<RoomView>,
    pub units: Units,
    pub text: TextCache,
    pub input: String,
    pub input_selection: Selection,
    pub stats: Stats,
    pub debug: bool,
    pub hits: Vec<Hit>,
    pub selected: Option<Target>,
    pub ui: ui::window::Frame,
    pub me: Option<Me>,
    pub furni: FurniRegistry,
    pub furni_filters: FurniFilters,
    pub holder_highlights: crate::holder_highlight::HolderHighlights,
    pub wired_effects: crate::wired_effects::WiredEffects,
    pub wired_environment: proto::messages::WiredEnvironment,
    pub wired_style: crate::modules::game_wired::style::StyleKind,
    pub compositions: crate::engine::compose::Compositions,
    pub furni_labels: crate::furni_labels::FurniLabels,
    pub area_selection: crate::area_selection::AreaSelection,
    pub wired_permissions: WiredPermissions,
    pub placing: Option<Placement>,
    pub placing_unit: Option<PlacingUnit>,
    pub social: crate::social::Social,
    pub hud: HudLayout,
    pub focus: Option<Focus>,
    pub loading: Loading,
    pub chat_style: ChatStyleState,
    pub modifiers: Modifiers,
    pub hover_tile: Option<(i32, i32)>,
    pub hover_wall: Option<room::scene::WallSpot>,
    pub pointer_captured: bool,
    pub extensions: crate::extensions::Extensions,
    pub sound: SoundStatus,
    pub preferences: Preferences,
    pub friends: ahash::AHashMap<i32, proto::messages::Friend>,
    pub wallet: crate::wallet::Wallet,
    pub unseen: crate::unseen::UnseenItems,
    pub habbicons: crate::habbicons::Habbicons,
    pub stacked_additions: crate::stacked_additions::StackedAdditions,
    pub chat_block: crate::chat_block::ChatBlock,
    pub exit: Option<Exit>,
    pub leaderboard_edit: Option<crate::leaderboard_edit::LeaderboardEdit>,
    pub wired_variables: crate::wired_variables::Synchronizer,
    pub wired_variable_history: crate::wired_varpick::History,
    pub avatar_effects: crate::avatar_effects::AvatarEffects,
    pub builders_club: crate::builders_club::BuildersClub,
    pub translation: crate::translation::Translation,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Exit {
    Quit,
    Login,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Modifiers {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

impl Modifiers {
    pub fn none(self) -> bool {
        !self.ctrl && !self.shift && !self.alt
    }

    pub fn only_shift(self) -> bool {
        self.shift && !self.ctrl && !self.alt
    }

    pub fn only_ctrl(self) -> bool {
        self.ctrl && !self.shift && !self.alt
    }

    pub fn only_alt(self) -> bool {
        self.alt && !self.ctrl && !self.shift
    }
}

#[derive(Debug, Default)]
pub struct FurniFilters {
    pub floor: ahash::AHashMap<i32, &'static render::Filter>,
    pub wall: ahash::AHashMap<i32, &'static render::Filter>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlacingUnit {
    pub kind: proto::messages::UnitKind,
    pub figure: String,
    pub posture: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placement {
    Move(i32),
    MoveWall(i32),
    Inventory { item: i32, type_id: i32, wall: bool },
    Pet(i32),
    Bot(i32),
    Builder { offer_id: i32, type_id: i32, wall: bool },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Insert {
    pub id: i32,
    pub type_id: i32,
    pub wall: bool,
}

impl Placement {
    pub fn insert(self) -> Option<Insert> {
        match self {
            Self::Inventory { item, type_id, wall } => Some(Insert { id: item, type_id, wall }),
            Self::Builder { offer_id, type_id, wall } => Some(Insert { id: -offer_id, type_id, wall }),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProgressionItem {
    DailyTasks,
    Quests,
    Achievements,
    Leaderboards,
    Introduction,
}

impl ProgressionItem {
    pub const ALL: [ProgressionItem; 5] = [Self::DailyTasks, Self::Quests, Self::Achievements, Self::Leaderboards, Self::Introduction];

    pub fn name(self) -> &'static str {
        match self {
            Self::DailyTasks => "dailytasks",
            Self::Quests => "quests",
            Self::Achievements => "achievements",
            Self::Leaderboards => "leaderboards",
            Self::Introduction => "introduction",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolbarIcon {
    Home,
    Navigator,
    Progression,
    Games,
    Stories,
    Catalogue,
    Builder,
    Inventory,
    MeMenu,
    WiredMenu,
    Camera,
}

impl ToolbarIcon {
    pub const ALL: [ToolbarIcon; 11] = [
        Self::Home,
        Self::Navigator,
        Self::Progression,
        Self::Games,
        Self::Stories,
        Self::Catalogue,
        Self::Builder,
        Self::Inventory,
        Self::MeMenu,
        Self::WiredMenu,
        Self::Camera,
    ];

    pub fn region(self) -> &'static str {
        match self {
            Self::Home => "HOME",
            Self::Navigator => "NAVIGATOR",
            Self::Progression => "PROGRESSION",
            Self::Games => "GAMES",
            Self::Stories => "STORIES",
            Self::Catalogue => "CATALOGUE",
            Self::Builder => "BUILDER",
            Self::Inventory => "INVENTORY",
            Self::MeMenu => "MEMENU",
            Self::WiredMenu => "WIRED_MENU",
            Self::Camera => "CAMERA",
        }
    }

    pub fn from_region(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|i| i.region() == name)
    }

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|&i| i == self).unwrap_or(0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Focus {
    pub owner: &'static str,
    pub field: &'static str,
    pub text: String,
    pub selection: Selection,
    pub tabbed: bool,
}

pub fn tab_next(order: &[&'static str], current: &str, backward: bool) -> Option<&'static str> {
    let at = order.iter().position(|f| *f == current)?;
    match backward {
        true => at.checked_sub(1).map(|i| order[i]),
        false => order.get(at + 1).copied(),
    }
}

impl Focus {
    pub fn new(owner: &'static str, field: &'static str, text: impl Into<String>) -> Self {
        let text = text.into();
        let selection = Selection::at(text.chars().count());
        Self { owner, field, text, selection, tabbed: false }
    }

    pub fn tabbed(owner: &'static str, field: &'static str, text: impl Into<String>) -> Self {
        let text = text.into();
        let selection = Selection::range(0, text.chars().count());
        Self { owner, field, text, selection, tabbed: true }
    }

    pub fn is(&self, owner: &str, field: &str) -> bool {
        self.owner == owner && self.field == field
    }

    pub fn insert(&mut self, text: &str) {
        let rules = Rules { multiline: true, ..Rules::default() };
        Editor { text: &mut self.text, selection: &mut self.selection, rules: &rules, layout: &FieldLayout::default() }.insert(text);
    }
}

#[derive(Debug, Clone, Default)]
pub struct Loading {
    pub text: String,
    pub done: usize,
    pub total: usize,
    pub visible: bool,
}

const LOADING_START: &str = "Starting";

impl Loading {
    pub fn begin(&mut self, total: usize) {
        *self = Self { text: LOADING_START.into(), done: 0, total, visible: true };
    }

    pub fn step(&mut self, text: String) {
        self.done = (self.done + 1).min(self.total);
        self.text = text;
    }

    pub fn finish(&mut self) {
        self.done = self.total;
        self.visible = false;
    }

    pub fn progress(&self) -> f32 {
        (self.done as f32 / self.total.max(1) as f32).min(1.0)
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct HudLayout {
    pub toolbar_right: i32,
    pub toolbar_area: i32,
    pub friend_bar: i32,
    pub room_tools_right: i32,
    pub icons: [Option<ui::skin::Rect>; ToolbarIcon::ALL.len()],
    pub bounce: Option<(ToolbarIcon, i32)>,
    pub chat_extra: Option<ui::skin::Rect>,
}

#[derive(Debug, Clone)]
pub struct Me {
    pub id: i32,
    pub name: String,
    pub figure: String,
    pub gender: String,
    pub club_level: i32,
    pub security_level: i32,
    pub ambassador: bool,
    pub motto: String,
    pub real_name: String,
    pub respect_left: i32,
    pub respect_replenishes_left: i32,
    pub max_respect_per_day: i32,
    pub name_change_allowed: bool,
    pub account_safety_locked: bool,
    pub pet_respect_left: i32,
}

const CLUB: i32 = 1;
const EMPLOYEE: i32 = 4;

impl Me {
    pub fn has_vip(&self) -> bool {
        self.club_level >= 2
    }

    pub fn has_club(&self) -> bool {
        self.club_level >= CLUB
    }

    pub fn is_employee(&self) -> bool {
        self.security_level >= EMPLOYEE
    }
}

#[derive(Debug, Clone)]
pub struct ChatStyleState {
    pub preferred: i32,
    pub font_mode: i32,
    pub chosen: Option<i32>,
    pub nft: Vec<i32>,
    pub purchasable: Vec<i32>,
}

impl Default for ChatStyleState {
    fn default() -> Self {
        Self { preferred: DEFAULT_CHAT_STYLE, font_mode: 0, chosen: None, nft: Vec::new(), purchasable: Vec::new() }
    }
}

const DEFAULT_CHAT_STYLE: i32 = 1;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WiredPermissions {
    pub can_modify: bool,
    pub can_read: bool,
}

impl State {
    fn room_owner_or_staff(&self) -> bool {
        let owner = self.room.as_ref().is_some_and(|r| r.rights.owner);
        let staff = self.me.as_ref().is_some_and(|m| m.is_employee());
        owner || staff
    }

    pub fn wired_read(&self) -> bool {
        self.room_owner_or_staff() || self.wired_permissions.can_read
    }

    pub fn wired_write(&self) -> bool {
        self.room_owner_or_staff() || self.wired_permissions.can_modify
    }

    pub fn editing(&mut self) -> (&mut String, &mut Selection) {
        match self.focus.as_mut() {
            Some(focus) => (&mut focus.text, &mut focus.selection),
            None => (&mut self.input, &mut self.input_selection),
        }
    }

    pub fn editing_field(&self) -> FieldId {
        self.focus.as_ref().map_or(FieldId::Chat, |f| FieldId::Focus(f.owner, f.field))
    }

    pub fn type_text(&mut self, typed: &str) -> bool {
        let field = &self.text.field;
        let (text, selection) = match self.focus.as_mut() {
            Some(focus) => (&mut focus.text, &mut focus.selection),
            None => (&mut self.input, &mut self.input_selection),
        };
        Editor { text, selection, rules: &field.rules, layout: &field.layout }.insert(typed)
    }

    pub fn edit(&mut self, key: Key, modifiers: EditModifiers) -> Outcome {
        let field = &self.text.field;
        let (text, selection) = match self.focus.as_mut() {
            Some(focus) => (&mut focus.text, &mut focus.selection),
            None => (&mut self.input, &mut self.input_selection),
        };
        Editor { text, selection, rules: &field.rules, layout: &field.layout }.key(key, modifiers)
    }

    pub fn over_ui(&self, x: f32, y: f32) -> bool {
        self.ui.covers(x as i32, y as i32)
    }
}

#[derive(Debug, Clone, Default)]
pub struct Stats {
    pub fps: f32,
    pub frame_ms: f32,
    pub quads: usize,
    pub draw_calls: usize,
    pub atlas_bytes: u64,
    pub atlas_pages: usize,
    pub gpu_ms: Option<f32>,
    pub gpu_memory: Option<u64>,
    pub adapter: String,
    pub phases: [f32; Phase::ALL.len()],
    pub top_modules: [(&'static str, f32); TOP_MODULES],
}

pub const TOP_MODULES: usize = 5;
const PHASE_SMOOTHING: f32 = 0.1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Network,
    Assets,
    Update,
    Draw,
    Compose,
    Render,
    Acquire,
}

impl Phase {
    pub const ALL: [Phase; 7] = [Phase::Network, Phase::Assets, Phase::Update, Phase::Draw, Phase::Compose, Phase::Render, Phase::Acquire];

    pub fn label(self) -> &'static str {
        match self {
            Phase::Network => "net",
            Phase::Assets => "assets",
            Phase::Update => "update",
            Phase::Draw => "draw",
            Phase::Compose => "compose",
            Phase::Render => "render",
            Phase::Acquire => "acquire",
        }
    }
}

impl Stats {
    pub fn record(&mut self, phase: Phase, start: web_time::Instant) {
        let ms = start.elapsed().as_secs_f32() * 1000.0;
        let slot = &mut self.phases[phase as usize];
        *slot += (ms - *slot) * PHASE_SMOOTHING;
    }

    pub fn rank_modules<'a>(&mut self, costs: impl Iterator<Item = (&'static str, f32)> + 'a) {
        self.top_modules = [("", 0.0); TOP_MODULES];
        for (name, cost) in costs {
            if let Some(i) = self.top_modules.iter().position(|&(_, c)| cost > c) {
                self.top_modules.copy_within(i..TOP_MODULES - 1, i + 1);
                self.top_modules[i] = (name, cost);
            }
        }
    }
}

#[derive(Default)]
pub struct Frame {
    pub painter: Painter,
    pub overlay: DrawList,
}

impl Frame {
    pub fn clear(&mut self) {
        self.painter.clear();
        self.overlay.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_moves_through_the_order_and_stops_at_its_ends() {
        let order = ["a", "b", "c"];
        assert_eq!(tab_next(&order, "a", false), Some("b"));
        assert_eq!(tab_next(&order, "c", false), None);
        assert_eq!(tab_next(&order, "b", true), Some("a"));
        assert_eq!(tab_next(&order, "a", true), None);
        assert_eq!(tab_next(&order, "x", false), None);
    }

    #[test]
    fn tabbed_focus_selects_the_whole_text() {
        let focus = Focus::tabbed("o", "f", "héllo");
        assert_eq!((focus.selection, focus.tabbed), (Selection::range(0, 5), true));
    }

    #[test]
    fn room_levels_follow_the_reference_scales() {
        let mut screen = Screen::default();
        for (level, zoom, scale) in [(0, 1, 0.5), (1, 1, 1.0), (2, 2, 2.0), (5, 16, 16.0), (9, 16, 16.0), (-3, 1, 0.5)] {
            screen.set_room_level(level);
            assert_eq!((screen.room_zoom, screen.room_scale), (zoom, scale), "level {level}");
        }
    }
}
