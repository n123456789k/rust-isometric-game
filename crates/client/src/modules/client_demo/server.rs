use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::time::{Duration};
use web_time::{Instant};

use proto::messages::{GiftPurchase, parse_activated_badges};
use proto::protocol::Protocol;
use proto::wire::{Deframer, Writer};
use tungstenite::handshake::server::{Request, Response};
use tungstenite::{Message, WebSocket};

use super::achievements;
use super::avatar_actions::DemoAvatarActions;
use super::badges::DemoBadges;
use super::catalog::DemoCatalog;
use super::clothing::{self, DemoClothing};
use super::earnings::{self, DemoEarnings};
use super::effects::{self, DemoEffects};
use super::floor_plan::{self, DemoFloorPlan};
use super::groups::{self, DemoGroups};
use super::habbicons::DemoHabbicons;
use super::landing::{self, DemoLanding};
use super::marketplace::DemoMarketplace;
use super::messenger::{DemoMessenger, FRIENDS};
use super::music::DemoMusic;
use super::navigator;
use super::notices;
use super::pets::DemoPets;
use super::profiles::{self, DemoProfiles};
use super::quests::DemoQuests;
use super::room::{DemoRoom, Sink};
use super::room_settings::{self, DemoRoomSettings};
use super::stickies::{self, DemoStickies};
use super::trading::DemoTrading;
use super::wired_trade::DemoWiredTrade;
use super::variable_fx::DemoVariableFx;
use super::wired_menu::DemoWiredMenu;

const TICK: Duration = Duration::from_millis(500);

pub fn spawn(
    protocol: Arc<Protocol>,
    room: DemoRoom,
    catalog: DemoCatalog,
    trading: DemoTrading,
    marketplace: DemoMarketplace,
    landing: DemoLanding,
) -> std::io::Result<String> {
    let port = std::env::var("OC_DEMO_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(0);
    let listener = TcpListener::bind(("127.0.0.1", port))?;
    let url = format!("ws://{}/websocket", listener.local_addr()?);
    std::thread::Builder::new().name("demo-hotel".into()).spawn(move || {
        for stream in listener.incoming().flatten() {
            let (protocol, room, catalog, trading, marketplace) =
                (protocol.clone(), room.clone(), catalog.clone(), trading.clone(), marketplace.clone());
            std::thread::spawn(move || {
                if let Err(e) = serve(stream, &protocol, room, catalog, trading, marketplace, landing) {
                    log::info!("demo hotel: {e}");
                }
            });
        }
    })?;
    Ok(url)
}

struct Out<'a> {
    socket: &'a mut WebSocket<TcpStream>,
    protocol: &'a Protocol,
    buf: Vec<u8>,
}

impl Sink for Out<'_> {
    fn send(&mut self, name: &str, body: impl FnOnce(&mut Writer)) -> Result<(), String> {
        let Some(id) = self.protocol.event_id(name) else {
            return Ok(());
        };
        self.buf.clear();
        let mut w = Writer::begin(&mut self.buf, id);
        body(&mut w);
        w.finish();
        self.socket.send(Message::Binary(self.buf.clone().into())).map_err(|e| e.to_string())
    }
}

fn read_timeout(error: &std::io::Error) -> bool {
    matches!(error.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut | std::io::ErrorKind::Interrupted)
        || matches!(error.raw_os_error(), Some(995 | 997))
}

fn serve(
    stream: TcpStream,
    protocol: &Protocol,
    mut room: DemoRoom,
    mut catalog: DemoCatalog,
    mut trading: DemoTrading,
    mut marketplace: DemoMarketplace,
    landing: DemoLanding,
) -> Result<(), String> {
    let subprotocol = protocol.subprotocol.clone();
    let mut socket = tungstenite::accept_hdr(stream, move |_: &Request, mut response: Response| {
        response.headers_mut().insert("Sec-WebSocket-Protocol", subprotocol.parse().expect("header value"));
        Ok(response)
    })
    .map_err(|e| e.to_string())?;
    socket.get_mut().set_read_timeout(Some(Duration::from_millis(20))).map_err(|e| e.to_string())?;
    let mut deframer = Deframer::default();
    let mut out = Out { socket: &mut socket, protocol, buf: Vec::new() };
    let mut last_tick = Instant::now();
    let mut saved = navigator::DemoNavigator::default();
    let mut badges = DemoBadges::default();
    let mut pets = DemoPets::default();
    let mut quests = DemoQuests::default();
    let mut groups = DemoGroups::default();
    let mut profiles = DemoProfiles::default();
    let music = DemoMusic::default();
    let mut wired_menu = DemoWiredMenu::default();
    wired_menu.set_stock(&room.stock);
    let mut wired_trade = DemoWiredTrade::default();
    let mut messenger = DemoMessenger::default();
    let mut room_settings = DemoRoomSettings::default();
    let mut clothing = DemoClothing::default();
    let mut habbicons = DemoHabbicons::default();
    let mut avatar_actions = DemoAvatarActions::default();
    let mut variable_fx = DemoVariableFx::default();
    let mut floor_plan = DemoFloorPlan::default();
    let mut stickies = DemoStickies::new(&room);
    let mut names = super::names::DemoNames::default();
    let mut earnings = DemoEarnings::default();
    loop {
        match out.socket.read() {
            Ok(Message::Binary(data)) => deframer.push(&data),
            Ok(Message::Close(_)) => return Ok(()),
            Ok(_) => {}
            Err(tungstenite::Error::Io(e)) if read_timeout(&e) => {}
            Err(e) => return Err(e.to_string()),
        }
        while let Some(frame) = deframer.next_frame().map_err(|e| e.to_string())? {
            let Some(name) = protocol.composer_name(frame.id) else {
                continue;
            };
            let mut r = frame.reader();
            match name {
                "SSOTicket" => {
                    out.send("AuthenticationOK", |w| {
                        w.int(1).int(0).int(1);
                    })?;
                    out.send("UserObject", |w| {
                        w.int(1).str("Demo").str("hr-115-42.hd-195-19.ch-3030-82.lg-275-1408.sh-295-62").str("M").str("").str("Demo");
                        w.bool(false).int(0).int(3).int(3).bool(false).str("").bool(true).bool(false);
                        w.bool(false).str("").int(1).int(3);
                    })?;
                    out.send("UserRights", |w| {
                        w.int(2).int(1).bool(false);
                    })?;
                    out.send("NavigatorSettings", |w| {
                        w.int(1).int(landing.room_to_enter());
                    })?;
                    achievements::send_score(&mut out)?;
                    notices::send_topics(&mut out)?;
                    out.send("UnseenItems", |w| {
                        w.int(2).int(1).int(2).int(101).int(102).int(4).int(1).int(103);
                    })?;
                    DemoClothing::send_owned_sets(&mut out)?;
                    DemoEffects::send_login(&mut out)?;
                    habbicons.send_login(&mut out)?;
                    catalog.builders.send_login(&mut out)?;
                    names.send_login(&mut out)?;
                }
                name if super::names::HANDLED.contains(&name) => names.handle(&mut out, name, &mut r)?,
                "GetBadgeLeaderboard" => super::leaderboard::handle(&mut out, &mut r)?,
                super::variable_leaderboard::REQUEST => super::variable_leaderboard::handle(&mut out, &mut r, room.overlays)?,
                name if earnings::HANDLED.contains(&name) => earnings.handle(&mut out, name, &mut r)?,
                name if clothing::HANDLED.contains(&name) => clothing.handle(&mut out, name, &mut r)?,
                name if effects::HANDLED.contains(&name) => DemoEffects::handle(&mut out, name, &mut r)?,
                name if floor_plan::HANDLED.contains(&name) => floor_plan.handle(&mut out, &mut room, name, &mut r)?,
                "CallForHelp" => notices::call_for_help(&mut out, &mut r)?,
                "CallForHelpFromIM" => notices::call_for_help_from_im(&mut out, &mut r)?,
                name if DemoMessenger::handles(name) => messenger.handle(&mut out, name, &mut r)?,
                name if DemoHabbicons::handles(name) => habbicons.handle(&mut out, name, &mut r)?,
                name if DemoTrading::handles(name) => trading.handle(&mut out, &mut room, name, &mut r)?,
                name if DemoWiredTrade::handles(name) => wired_trade.handle(&mut out, &mut room, name, &mut r)?,
                name if DemoMarketplace::handles(name) => marketplace.handle(&mut out, &mut room, &mut catalog, name, &mut r)?,
                name if stickies::HANDLED.contains(&name) => stickies.handle(&mut out, &mut room, name, &mut r)?,
                name if room_settings::HANDLED.contains(&name) => room_settings.handle(&mut out, name, &mut r, FRIENDS)?,
                "GetCreditsInfo" => {
                    catalog.send_balance(&mut out)?;
                    out.send("ActivityPoints", |w| {
                        w.int(2).int(0).int(250).int(5).int(42);
                    })?;
                }
                "NewNavigatorInit" => navigator::init(&mut out)?,
                "CreateFlat" => navigator::create_flat(&mut out, &r.string().unwrap_or_default())?,
                "ForwardToSomeRoom" => navigator::forward_to_some_room(&mut out)?,
                "GetNextTargetedOffer" => navigator::targeted_offer(&mut out)?,
                "NavigatorAddSavedSearch" => {
                    let (code, filter) = (r.string().unwrap_or_default(), r.string().unwrap_or_default());
                    saved.add(&mut out, code, filter)?;
                }
                "NavigatorDeleteSavedSearch" => saved.delete(&mut out, r.int().unwrap_or(0))?,
                "NewNavigatorSearch" => {
                    let (code, filter) = (r.string().unwrap_or_default(), r.string().unwrap_or_default());
                    saved.search(&mut out, &code, &filter)?;
                }
                "NavigatorSetSearchCodeViewMode" => saved.set_view_mode(r.string().unwrap_or_default(), r.int().unwrap_or(0)),
                "GetGuestRoom" => {
                    let (id, _, forward) = (r.int().unwrap_or(0), r.int().unwrap_or(0), r.int().unwrap_or(0));
                    navigator::guest_room_result(&mut out, id, forward == 1)?;
                }
                "GetCurrentTimingCode" => {
                    let scheduling = r.string().unwrap_or_default();
                    let code = landing::timing_code(&scheduling, &landing::now());
                    out.send("CurrentTimingCode", |w| {
                        w.str(&scheduling).str(&code);
                    })?;
                }
                "GetQuests" => quests.send_list(&mut out)?,
                "AcceptQuest" | "ActivateQuest" => quests.accept(&mut out, r.int().unwrap_or(0))?,
                "RejectQuest" => quests.reject(&mut out, r.int().unwrap_or(0))?,
                "OpenQuestTracker" => quests.open_tracker(&mut out)?,
                name if groups::HANDLED.contains(&name) => groups.handle(&mut out, name, &mut r)?,
                name if super::group_manage::HANDLED.contains(&name) => groups.manage(&mut out, name, &mut r)?,
                name if profiles::HANDLED.contains(&name) => profiles.handle(&mut out, name, &mut r, &groups)?,
                "GetBadges" => badges.send_owned(&mut out)?,
                "GetSelectedBadges" => badges.send_selected(&mut out, r.int().unwrap_or(0))?,
                "GetRelationshipStatusInfo" => badges.send_relationships(&mut out, r.int().unwrap_or(0))?,
                "GetAchievements" => achievements::send_all(&mut out)?,
                "SetActivatedBadges" => badges.wear(&mut out, parse_activated_badges(&mut r).unwrap_or_default())?,
                "GetCatalogIndex" => match r.string().unwrap_or_default().as_str() {
                    super::builders_club::CATALOG_TYPE => catalog.builders.send_index(&mut out)?,
                    _ => catalog.send_index(&mut out)?,
                },
                "GetCatalogPage" => {
                    let (page, offer) = (r.int().unwrap_or(-1), r.int().unwrap_or(-1));
                    match r.string().unwrap_or_default().as_str() {
                        super::builders_club::CATALOG_TYPE => catalog.builders.send_page(&mut out, page, offer)?,
                        _ => catalog.send_page(&mut out, page, offer)?,
                    }
                }
                name if super::builders_club::HANDLED.contains(&name) => catalog.builders.handle(&mut out, name, &mut r)?,
                "GetGiftWrappingConfiguration" => catalog.send_wrapping(&mut out)?,
                "GetBundleDiscountRuleset" => catalog.send_ruleset(&mut out)?,
                "PurchaseFromCatalogAsGift" => {
                    if let Ok(gift) = GiftPurchase::parse(&mut r) {
                        let names: Vec<&str> = FRIENDS.iter().map(|f| f.1).collect();
                        catalog.purchase_gift(&mut out, &gift, &names)?;
                    }
                }
                "RedeemVoucher" => catalog.redeem(&mut out, &r.string().unwrap_or_default())?,
                "GetProductOffer" => catalog.send_offer(&mut out, r.int().unwrap_or(-1))?,
                "PurchaseFromCatalog" => {
                    let (page, offer, _, amount) =
                        (r.int().unwrap_or(-1), r.int().unwrap_or(-1), r.string().unwrap_or_default(), r.int().unwrap_or(1));
                    catalog.purchase(&mut out, &mut room, page, offer, amount)?;
                }
                "RequestFurniInventory" | "RequestFurniInventoryWhenNotInRoom" => room.send_inventory(&mut out)?,
                "GetPetInventory" => pets.send_pets(&mut out)?,
                "GetBotInventory" => pets.send_bots(&mut out)?,
                "PlacePet" => {
                    let (id, x, y) = (r.int().unwrap_or(0), r.int().unwrap_or(0), r.int().unwrap_or(0));
                    pets.place_pet(&mut out, id, (x, y))?;
                }
                "PlaceBot" => pets.place_bot(&mut out, r.int().unwrap_or(0))?,
                "GetPetInfo" => super::pets::pet_info(&mut out, r.int().unwrap_or(0))?,
                "GetPetCommands" => super::pets::pet_commands(&mut out, r.int().unwrap_or(0))?,
                "RespectPet" => super::pets::respect(&mut out, r.int().unwrap_or(0))?,
                "MountPet" => {
                    let (id, mount) = (r.int().unwrap_or(0), r.bool().unwrap_or(false));
                    super::pets::mount(&mut out, id, mount)?;
                }
                "MoveWallItem" => {
                    let (id, location) = (r.int().unwrap_or(0), r.string().unwrap_or_default());
                    room.move_wall_item(&mut out, id, &location)?;
                }
                "PlaceObject" => room.place_from_stock(&mut out, &r.string().unwrap_or_default())?,
                "OpenFlatConnection" => {
                    let id = r.int().unwrap_or(0);
                    match navigator::entry(id) {
                        navigator::Entry::Full => {
                            out.send("CantConnect", |w| {
                                w.int(proto::messages::CANT_CONNECT_FULL);
                            })?;
                            continue;
                        }
                        navigator::Entry::Doorbell => {
                            out.send("Doorbell", |w| {
                                w.str("");
                            })?;
                            continue;
                        }
                        navigator::Entry::Enter => {}
                    }
                    room.enter(&mut out)?;
                    avatar_actions.enter(&mut out)?;
                    variable_fx.enter(&mut out)?;
                    floor_plan.enter_room(&mut out)?;
                    out.send("RoomEntryInfo", |w| {
                        w.int(id).bool(navigator::owns(id));
                    })?;
                    room.ring_doorbell(&mut out)?;
                    out.send("RoomEvent", |w| {
                        w.int(1).int(1).str("Demo").int(id).int(1).str("Pixel party").str("Bring your best hat and dance until the lights go out.");
                        w.int(10).int(110).int(1);
                    })?;
                }
                "AvatarExpression" => {
                    let kind = r.int().unwrap_or(0);
                    out.send("Expression", |w| {
                        w.int(0).int(kind);
                    })?;
                }
                "ChangePosture" => room.set_posture(&mut out, r.int().unwrap_or(0) == 1)?,
                "Sign" => room.show_sign(&mut out, r.int().unwrap_or(0))?,
                "LookTo" | "DragRotateAvatar" => {
                    let (x, y) = (r.int().unwrap_or(0), r.int().unwrap_or(0));
                    room.look_at(&mut out, x, y)?;
                }
                "Dance" => {
                    let style = r.int().unwrap_or(0);
                    out.send("Dance", |w| {
                        w.int(0).int(style);
                    })?;
                }
                "UseFurniture" => {
                    let id = r.int().unwrap_or(0);
                    if !room.wired.use_furni(&mut out, id)? {
                        room.use_furni(&mut out, id)?;
                    }
                }
                "SetFurnitureLabelData" => {
                    let (_, text) = (r.int().unwrap_or(0), r.string().unwrap_or_default());
                    room.update_label(&mut out, |l| l.text = text)?;
                }
                "SetFurnitureLabelSettings" => {
                    let (_, color, visibility, always_open) = (r.int().unwrap_or(0), r.int().unwrap_or(0), r.int().unwrap_or(0), r.bool().unwrap_or(false));
                    room.update_label(&mut out, |l| {
                        l.bubble_color = color;
                        l.visibility = visibility;
                        l.always_open = always_open;
                    })?;
                }
                "WiredClickUser" => {
                    let index = r.int().unwrap_or(-1);
                    out.send("WiredClickUserResponse", |w| {
                        w.int(index).bool(true);
                    })?;
                }
                "UpdateTrigger" | "UpdateAction" | "UpdateCondition" | "UpdateAddon" | "UpdateSelector" | "UpdateVariable" => {
                    room.wired.update(&mut out, name, &mut r)?;
                }
                "MoveObject" => {
                    let (id, x, y, dir) = (r.int().unwrap_or(0), r.int().unwrap_or(0), r.int().unwrap_or(0), r.int().unwrap_or(0));
                    room.move_furni(&mut out, id, x, y, dir)?;
                }
                "PickupObject" => {
                    let (_, id) = (r.int().unwrap_or(0), r.int().unwrap_or(0));
                    room.pickup(&mut out, id)?;
                }
                "MoveAvatar" => {
                    let (x, y) = (r.int().unwrap_or(0), r.int().unwrap_or(0));
                    room.walk_to(x, y);
                }
                "StartTyping" | "CancelTyping" => avatar_actions.own_typing(&mut out, name == "StartTyping")?,
                "Chat" | "Shout" => {
                    let text = r.string().unwrap_or_default();
                    let event = if name == "Shout" { "Shout" } else { "Chat" };
                    out.send(event, |w| {
                        w.int(0).str(&text).int(0).int(0).int(0).int(0);
                    })?;
                    if !notices::command(&mut out, &text)? && !wired_menu.command(&mut out, &text)? && !wired_trade.command(&mut out, &room, &text)? {
                        room.reply(&text, &mut out)?;
                    }
                }
                n if DemoMusic::handles(n) => music.reply(&mut out, n, &mut r)?,
                n if DemoWiredMenu::handles(n) => wired_menu.reply(&mut out, n, &mut r)?,
                _ => {}
            }
        }
        if last_tick.elapsed() >= TICK {
            last_tick = Instant::now();
            room.tick(&mut out)?;
            avatar_actions.tick(&mut out)?;
            quests.tick(&mut out)?;
            variable_fx.tick(&mut out)?;
        }
    }
}
