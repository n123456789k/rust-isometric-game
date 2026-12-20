mod achievements;
mod badges;
mod builders_club;
mod catalog;
mod chat;
mod clothing;
mod effects;
mod floor_plan;
mod friends;
mod group_forums;
mod group_manage;
mod groups;
mod habbicons;
mod help;
mod inventory;
mod landing;
mod leaderboard;
mod marketplace;
mod messenger;
mod names;
mod navigator;
mod notices;
mod objects;
mod offers;
mod pet_info;
mod pets;
mod preferences;
mod profile;
mod quests;
mod room;
mod room_events;
mod room_settings;
mod sound;
mod stickies;
mod trading;
mod units;
mod users;
mod vault;
mod wired;

pub use achievements::*;
pub use badges::*;
pub use builders_club::*;
pub use catalog::*;
pub use chat::*;
pub use clothing::*;
pub use effects::*;
pub use floor_plan::*;
pub use friends::*;
pub use group_forums::*;
pub use group_manage::*;
pub use groups::*;
pub use habbicons::*;
pub use help::*;
pub use inventory::*;
pub use landing::*;
pub use leaderboard::*;
pub use marketplace::*;
pub use messenger::*;
pub use names::*;
pub use navigator::*;
pub use notices::*;
pub use objects::*;
pub use offers::*;
pub use pet_info::*;
pub use pets::*;
pub use preferences::*;
pub use profile::*;
pub use quests::*;
pub use room::*;
pub use room_events::*;
pub use room_settings::*;
pub use sound::*;
pub use stickies::*;
pub use trading::*;
pub use units::*;
pub use users::*;
pub use vault::*;
pub use wired::*;

pub(crate) fn float(s: &str) -> f64 {
    s.trim().parse().unwrap_or(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::Reader;
    use crate::wire::Writer;

    fn body(f: impl FnOnce(&mut Writer)) -> Vec<u8> {
        let mut out = Vec::new();
        let mut w = Writer::begin(&mut out, 0);
        f(&mut w);
        w.finish();
        out[6..].to_vec()
    }

    #[test]
    fn stuff_values_keep_their_typed_payload() {
        let ints = body(|w| {
            w.int(5).int(3).int(1).int(140).int(200);
        });
        let data = StuffData::parse(&mut Reader::new(&ints)).unwrap();
        assert_eq!((data.state.as_str(), data.values.int(1)), ("1", Some(140)));
        let votes = body(|w| {
            w.int(3).str("1").int(42);
        });
        assert_eq!(StuffData::parse(&mut Reader::new(&votes)).unwrap().values, StuffValues::VoteResult(42));
        let map = body(|w| {
            w.int(1).int(2).str("imageUrl").str("https://example.test/a.png").str("state").str("0");
        });
        assert_eq!(StuffData::parse(&mut Reader::new(&map)).unwrap().values.get("imageUrl"), Some("https://example.test/a.png"));
    }

    #[test]
    fn floor_heightmap_carries_area_hides_and_item_states_their_flags() {
        let b = body(|w| {
            w.bool(false).int(-1).str("x0\r").int(1).int(9).bool(true).int(1).int(2).int(3).int(4).bool(true).int(-1).int(-1).float(0.0);
        });
        let m = FloorHeightMap::parse(&mut Reader::new(&b)).unwrap();
        assert_eq!(m.area_hides, vec![AreaHide { furni_id: 9, on: true, root_x: 1, root_y: 2, width: 3, length: 4, invert: true }]);
        let states = body(|w| {
            w.bool(true).bool(false).bool(false).bool(true);
        });
        assert!(ConfigurationItemStates::parse(&mut Reader::new(&states)).unwrap().invisible_furni);
        let short = body(|w| {
            w.bool(false);
        });
        assert!(!ConfigurationItemStates::parse(&mut Reader::new(&short)).unwrap().invisible_furni);
    }

    #[test]
    fn floor_object_with_map_stuff_and_serial() {
        let b = body(|w| {
            w.int(0);
            w.int(1).int(7).int(30).int(3).int(4).int(10).str("1.5").str("1.0").int(0);
            w.int(1 | 256).int(1).str("state").str("2").int(5).int(100);
            w.int(-1).int(0).int(9);
        });
        let objs = parse_objects(&mut Reader::new(&b)).unwrap();
        assert_eq!(objs.len(), 1);
        let o = &objs[0];
        assert_eq!((o.id, o.type_id, o.x, o.y, o.direction, o.z), (7, 30, 3, 4, 90, 1.5));
        assert_eq!(o.data.state, "2");
        assert_eq!(o.data.unique_serial, Some((5, 100)));
        assert_eq!(o.owner_id, 9);
    }

    #[test]
    fn furniture_aliases_in_order() {
        let b = body(|w| {
            w.int(2).str("chair_a").str("chair_b").str("lamp_a").str("lamp_b");
        });
        let m = FurnitureAliases::parse(&mut Reader::new(&b)).unwrap();
        assert_eq!(m.aliases, vec![("chair_a".into(), "chair_b".into()), ("lamp_a".into(), "lamp_b".into())]);
    }

    #[test]
    fn statuses_resolve_the_object_posture_like_the_reference() {
        let update = |status: &str| {
            let b = body(|w| {
                w.int(1).int(3).int(5).int(6).str("0.0").int(2).int(2).int(0).str(status).int(0);
            });
            parse_statuses(&mut Reader::new(&b)).unwrap().remove(0).posture_update
        };
        let set = |p: &str, q: &str| PostureUpdate::Set { posture: p.into(), parameter: q.into() };
        assert_eq!(update("/mv 6,7,0.0/sit 0.5 1/"), set("sit", "0.5"));
        assert_eq!(update("/sit 0.5/mv 6,7,0.0/"), set("mv", "6,7,0.0"));
        assert_eq!(update("/swim 1/"), set("float", "1"));
        assert_eq!(update("/swim 1/mv 1,2,0/"), set("mv", "1,2,0"));
        assert_eq!(update("/gst sml/"), PostureUpdate::Keep);
        assert_eq!(update("/gst sml/flatctrl 4/"), PostureUpdate::Default);
        assert_eq!(update("/eat/gst joy/"), set("eat", ""));
        assert_eq!(update("//"), PostureUpdate::Default);
    }

    #[test]
    fn user_status_walk_and_sit() {
        let b = body(|w| {
            w.int(1).int(3).int(5).int(6).str("0.0").int(2).int(2).int(0).str("/mv 6,7,0.0/sit 0.5 1/").int(0);
        });
        let s = &parse_statuses(&mut Reader::new(&b)).unwrap()[0];
        assert_eq!((s.index, s.x, s.y, s.body), (3, 5, 6, 90));
        assert_eq!(s.target, Some((6, 7, 0.0)));
        assert_eq!(s.posture, Some(("sit".to_string(), 0.5)));
        assert!(s.sit_can_stand_up);
    }

    #[test]
    fn friend_fragment_and_update() {
        let friend = |w: &mut Writer, id: i32, name: &str| {
            w.int(id).str(name).int(1).bool(true).bool(true).str("hd-180-1").int(0).str("motto").str("").str("");
            w.bool(false).bool(false).bool(false).short(0);
        };
        let b = body(|w| {
            w.int(1).int(0).int(2);
            friend(w, 5, "Ana");
            friend(w, 6, "Leo");
        });
        let f = parse_friend_fragment(&mut Reader::new(&b)).unwrap();
        assert_eq!((f.total, f.friends.len(), f.friends[1].name.as_str()), (1, 2, "Leo"));
        let b = body(|w| {
            w.int(1).int(3).str("cat");
            w.int(2).int(-1).int(5).int(1);
            friend(w, 7, "Eva");
        });
        let changes = parse_friend_update(&mut Reader::new(&b)).unwrap();
        assert_eq!(changes[0], FriendChange::Removed(5));
        assert!(matches!(&changes[1], FriendChange::Added(f) if f.id == 7 && f.online));
    }

    #[test]
    fn navigator_blocks_round_trip_guest_rooms() {
        let room = GuestRoom {
            id: 7,
            name: "Lobby".into(),
            owner_id: 1,
            owner_name: "Demo".into(),
            door: DoorMode::Doorbell,
            users: 3,
            max_users: 25,
            description: "hi".into(),
            trade_mode: 2,
            score: 5,
            ranking: 0,
            category: 1,
            tags: vec!["rust".into()],
            thumbnail: None,
            group: Some(RoomGroup { id: 4, name: "G".into(), badge: "b0".into() }),
            ad: None,
            show_owner: true,
            allow_pets: false,
        };
        let b = body(|w| {
            w.str("hotel_view").str("owner:demo").int(1);
            w.str("popular").str("").int(1).bool(false).int(0).int(1);
            room.write(w);
        });
        let results = parse_search_results(&mut Reader::new(&b)).unwrap();
        assert_eq!((results.code.as_str(), results.filter.as_str()), ("hotel_view", "owner:demo"));
        let block = &results.blocks[0];
        assert_eq!((block.action, block.view), (BlockAction::ShowMore, ViewMode::Rows));
        assert_eq!(block.rooms[0], room);
    }

    #[test]
    fn inventory_items_round_trip() {
        let chair = InventoryItem {
            id: -11,
            wall: false,
            ref_id: 11,
            type_id: 30,
            category: 1,
            data: StuffData { state: "0".into(), unique_serial: None, chest_name: String::new(), values: Default::default() },
            recyclable: true,
            tradeable: true,
            groupable: true,
            sellable: false,
            expires_in: -1,
            rent_started: false,
            flat_id: -1,
            extra: 0,
        };
        let poster = InventoryItem {
            id: 12,
            wall: true,
            type_id: 4001,
            category: 6,
            data: StuffData { state: "13".into(), unique_serial: None, chest_name: String::new(), values: Default::default() },
            ..chair.clone()
        };
        let b = body(|w| {
            w.int(1).int(0).int(2);
            chair.write(w);
            poster.write(w);
        });
        let list = parse_furni_list(&mut Reader::new(&b)).unwrap();
        assert_eq!((list.total, list.items.len()), (1, 2));
        assert_eq!(list.items[0], chair);
        assert_eq!(list.items[1], poster);
        assert!(!list.items[0].rented());
    }

    #[test]
    fn catalog_index_and_page_round_trip() {
        let leaf = CatalogNode {
            visible: true,
            icon: 7,
            page_id: 12,
            page_name: "chairs".into(),
            localization: "Chairs".into(),
            offer_ids: vec![100],
            children: vec![],
        };
        let index = CatalogIndex {
            root: CatalogNode {
                visible: true,
                icon: 0,
                page_id: -1,
                page_name: "root".into(),
                localization: String::new(),
                offer_ids: vec![],
                children: vec![leaf],
            },
            new_additions: false,
            catalog_type: "NORMAL".into(),
        };
        let b = body(|w| index.write(w));
        assert_eq!(parse_catalog_index(&mut Reader::new(&b)).unwrap(), index);
        let page = CatalogPage {
            page_id: 12,
            catalog_type: "NORMAL".into(),
            layout: "default_3x3".into(),
            images: vec!["header".into()],
            texts: vec!["Sit down".into()],
            offers: vec![CatalogOffer {
                id: 100,
                localization: "chair_norja".into(),
                rent: false,
                credits: 3,
                points: 0,
                points_type: 0,
                silver: 0,
                giftable: true,
                products: vec![CatalogProduct { kind: "s".into(), class_id: 30, extra: String::new(), count: 1, limited: None }],
                club_level: 0,
                bundle_allowed: true,
                preview_image: String::new(),
            }],
            offer_id: -1,
            season_currency_as_credits: false,
            front_page: vec![
                FrontPageItem {
                    position: 0,
                    name: "Sale".into(),
                    image: "a.png".into(),
                    target: FrontPageTarget::Page("chairs".into()),
                    expires_in: -1,
                },
                FrontPageItem {
                    position: 1,
                    name: "Chair".into(),
                    image: "b.png".into(),
                    target: FrontPageTarget::Offer(100),
                    expires_in: 60,
                },
            ],
        };
        let b = body(|w| page.write(w));
        assert_eq!(parse_catalog_page(&mut Reader::new(&b)).unwrap(), page);
        let offer = CatalogOffer { silver: 0, preview_image: String::new(), ..page.offers[0].clone() };
        let b = body(|w| offer.write_purchased(w));
        assert_eq!(parse_purchased_offer(&mut Reader::new(&b)).unwrap(), offer);
        let short = NotEnoughBalance { credits: true, points: false, points_type: Some(5) };
        let b = body(|w| short.write(w));
        assert_eq!(parse_not_enough_balance(&mut Reader::new(&b)).unwrap(), short);
    }

    #[test]
    fn a_pet_with_a_short_posture_keeps_the_room_units() {
        let b = body(|w| {
            w.int(2);
            w.int(42).str("Neo").str("hi").str("hd-180-1").int(0).int(3).int(4).str("0.0").int(2).int(1);
            w.str("M").int(0).int(0).str("").str("").int(10).bool(false).str("").str("").int(0).int(-1).int(0);
            w.int(7).str("Rex").str("").str("1 2 3").int(1).int(5).int(5).str("0.0").int(4).int(2);
            w.int(1).int(42).str("Neo").int(0);
            for _ in 0..6 {
                w.bool(false);
            }
            w.int(1).short(-1).short(-1);
        });
        let units = parse_units(&mut Reader::new(&b)).unwrap();
        assert_eq!(units.iter().map(|u| u.kind).collect::<Vec<_>>(), vec![UnitKind::User, UnitKind::Pet]);
    }

    #[test]
    fn user_units_carry_worn_collectibles_and_badges_rank_after_the_moderator_flag() {
        let b = body(|w| {
            w.int(2);
            w.int(7).str("Ana").str("hello").str("hd-180-1").int(4).int(3).int(5).str("0.0").int(4).int(1);
            w.str("f").int(0).int(0).str("").str("").int(100).bool(false).str("").str("ha-1001-1").int(2).int(3).int(17).int(500).int(4).int(1).int(10).int(5).int(2);
            w.int(9).str("Robot").str("").str("hd-180-1").int(5).int(6).int(7).str("0.0").int(2).int(4);
            w.str("m").int(7).str("Ana").int(2).short(1).short(2);
        });
        let units = parse_units(&mut Reader::new(&b)).unwrap();
        assert_eq!(
            units.iter().map(|u| (u.name.as_str(), u.kind)).collect::<Vec<_>>(),
            vec![("Ana", UnitKind::User), ("Robot", UnitKind::RentableBot)]
        );
        let ana = &units[0];
        assert_eq!(ana.collectibles.figure, "ha-1001-1");
        assert_eq!(ana.collectibles.items.iter().map(|c| (c.set_id, c.serial_number, c.series_size)).collect::<Vec<_>>(), vec![(3, 17, 500), (4, 1, 10)]);
        assert_eq!(ana.badges_rank, 5);
    }

    #[test]
    fn user_unit() {
        let b = body(|w| {
            w.int(1);
            w.int(42).str("Neo").str("hi").str("hd-180-1").int(0).int(3).int(4).str("0.0").int(2).int(1);
            w.str("M").int(0).int(0).str("").str("").int(10).bool(false).str("").str("").int(0).int(-1).int(0);
        });
        let u = &parse_units(&mut Reader::new(&b)).unwrap()[0];
        assert_eq!((u.web_id, u.name.as_str(), u.kind, u.direction), (42, "Neo", UnitKind::User, 90));
    }
}
