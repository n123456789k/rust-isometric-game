use proto::messages::{
    BadgePart, BadgeSetting, GroupColor, GroupDetails, GroupEditorData, GroupEntry, GroupMember, GroupMemberUpdate, GroupMembers,
    GroupType, MemberRank, MembershipStatus, RoomGroup, write_group_badges,
};
use proto::wire::Reader;

use super::room::Sink;

pub(super) const USER_ID: i32 = 1;
pub(super) const USER_NAME: &str = "Demo";
pub(super) const USER_FIGURE: &str = "hr-115-42.hd-195-19.ch-3030-82.lg-275-1408.sh-295-62";
pub const DEMO_GROUP_ID: i32 = 7;
pub const DEMO_GROUP_NAME: &str = "Pixel Builders";
const PAGE_SIZE: usize = 14;
const LEVEL_ADMINS: i32 = 1;
const LEVEL_PENDING: i32 = 2;
const LEVEL_BLOCKED: i32 = 3;
const FIGURES: [&str; 3] = [
    "hr-515-33.hd-600-1.ch-635-70.lg-716-66-62.sh-735-68",
    "hr-893-45.hd-180-2.ch-210-66.lg-270-82.sh-290-80",
    "hr-545-40.hd-600-10.ch-665-73.lg-695-73.sh-725-62",
];
const NAMES: [&str; 18] = [
    "Alma", "Nico", "Vera", "Bruno", "Clara", "Dario", "Elena", "Fabio", "Gala", "Hugo", "Irene", "Jon", "Kira", "Luca", "Mara", "Nora",
    "Oscar", "Paula",
];

pub const HANDLED: [&str; 13] = [
    "GetGroupDetails",
    "JoinGroup",
    "GetGuildMembers",
    "GetMemberGuildItemCount",
    "KickMember",
    "AddAdminRightsToMember",
    "RemoveAdminRightsFromMember",
    "ApproveMembershipRequest",
    "RejectMembershipRequest",
    "UnblockGroupMember",
    "GetGuildEditorData",
    "GetGroupBadges",
    "DeactivateGuild",
];

pub(super) struct DemoGroup {
    pub(super) details: GroupDetails,
    pub(super) members: Vec<GroupMember>,
    pub(super) badge: Vec<BadgeSetting>,
    pub(super) colors: (i32, i32),
    pub(super) rights_level: i32,
}

pub struct DemoGroups {
    pub(super) groups: Vec<DemoGroup>,
}

pub(super) fn member(rank: MemberRank, user_id: i32, name: &str, figure: &str) -> GroupMember {
    GroupMember { rank, user_id, name: name.into(), figure: figure.into(), member_since: "03-04-2021".into(), invitation_id: 0 }
}

pub(super) fn details(id: i32, name: &str, kind: GroupType, badge: &str, room: (i32, &str), owner: &str) -> GroupDetails {
    GroupDetails {
        group_id: id,
        is_guild: true,
        kind,
        name: name.into(),
        description: format!("{name} is an invented demo group with its own base room, members and badge."),
        badge_code: badge.into(),
        room_id: room.0,
        room_name: room.1.into(),
        status: MembershipStatus::NotMember,
        total_members: 0,
        favourite: false,
        creation_date: "12-03-2021".into(),
        is_owner: false,
        is_admin: false,
        owner_name: owner.into(),
        open_details: false,
        members_can_decorate: true,
        pending_member_count: 0,
        has_board: false,
    }
}

impl Default for DemoGroups {
    fn default() -> Self {
        let mut builders = vec![member(MemberRank::Owner, USER_ID, USER_NAME, USER_FIGURE)];
        builders.extend(NAMES.iter().enumerate().map(|(i, name)| {
            let rank = match i {
                0 => MemberRank::Admin,
                16 | 17 => MemberRank::Pending,
                15 => MemberRank::Blocked,
                _ => MemberRank::Member,
            };
            member(rank, i as i32 + 2, name, FIGURES[i % FIGURES.len()])
        }));
        let owls = vec![member(MemberRank::Owner, 3, "Nico", FIGURES[1]), member(MemberRank::Member, 4, "Vera", FIGURES[2])];
        Self {
            groups: vec![
                DemoGroup {
                    details: details(DEMO_GROUP_ID, DEMO_GROUP_NAME, GroupType::Regular, "b01014s01024", (1, "Demo room"), USER_NAME),
                    members: builders,
                    badge: settings(&[(1, 1, 4), (21, 2, 4)]),
                    colors: (1, 1),
                    rights_level: 0,
                },
                DemoGroup {
                    details: details(8, "Night Owls", GroupType::Exclusive, "b02034s02044", (3, "Pixel cafe"), "Nico"),
                    members: owls,
                    badge: settings(&[(2, 3, 4), (22, 4, 4)]),
                    colors: (2, 2),
                    rights_level: 1,
                },
            ],
        }
    }
}

pub fn room_group(room_id: i32) -> Option<RoomGroup> {
    DemoGroups::default().groups.into_iter().find(|g| g.details.room_id == room_id).map(|g| RoomGroup {
        id: g.details.group_id,
        name: g.details.name,
        badge: g.details.badge_code,
    })
}

pub(super) fn settings(list: &[(i32, i32, i32)]) -> Vec<BadgeSetting> {
    list.iter().map(|&(part_id, color_id, position)| BadgeSetting { part_id, color_id, position }).collect()
}

fn editor_data() -> GroupEditorData {
    let part = |id: i32, file: &str| BadgePart { id, file_name: file.into(), mask_file_name: String::new() };
    let colors = |list: &[(i32, u32)]| list.iter().map(|&(id, color)| GroupColor { id, color }).collect::<Vec<_>>();
    GroupEditorData {
        base_parts: vec![part(1, "base_basic_1.gif"), part(2, "base_basic_5.gif"), part(3, "base_advanced_1.gif")],
        layer_parts: vec![part(21, "symbol_alligator.gif"), part(22, "symbol_star_1.gif")],
        badge_colors: colors(&[
            (1, 0xFFD601),
            (2, 0xEC7600),
            (3, 0x84DE00),
            (4, 0x1F8BD8),
            (5, 0xE8E8E8),
            (6, 0xD02020),
            (7, 0x7A3FB0),
            (8, 0x2E2E2E),
            (9, 0x58C7C2),
            (10, 0xF38BC1),
        ]),
        primary_colors: colors(&[(1, 0xFFD601), (2, 0x1F8BD8), (3, 0xD02020), (4, 0x84DE00), (5, 0x7A3FB0), (6, 0x2E2E2E)]),
        secondary_colors: colors(&[(1, 0xE8E8E8), (2, 0x84DE00), (3, 0x2E2E2E), (4, 0xEC7600), (5, 0x58C7C2), (6, 0xF38BC1)]),
    }
}

impl DemoGroup {
    pub(super) fn view(&self) -> GroupDetails {
        let mine = self.members.iter().find(|m| m.user_id == USER_ID);
        let status = match mine.map(|m| m.rank) {
            Some(MemberRank::Pending) => MembershipStatus::Pending,
            Some(MemberRank::Blocked) | None => MembershipStatus::NotMember,
            Some(_) => MembershipStatus::Member,
        };
        let is_owner = mine.is_some_and(|m| m.is_owner());
        GroupDetails {
            status,
            is_owner,
            is_admin: is_owner || mine.is_some_and(|m| m.is_admin()),
            total_members: self.members.iter().filter(|m| m.is_member() && !m.is_blocked()).count() as i32,
            pending_member_count: if is_owner { self.members.iter().filter(|m| m.rank == MemberRank::Pending).count() as i32 } else { 0 },
            ..self.details.clone()
        }
    }

    fn page(&self, page: i32, filter: &str, level: i32) -> GroupMembers {
        let filter = filter.to_lowercase();
        let matching: Vec<&GroupMember> = self
            .members
            .iter()
            .filter(|m| match level {
                LEVEL_ADMINS => m.is_owner() || m.is_admin(),
                LEVEL_PENDING => m.rank == MemberRank::Pending,
                LEVEL_BLOCKED => m.is_blocked(),
                _ => m.is_member() && !m.is_blocked(),
            })
            .filter(|m| m.name.to_lowercase().contains(&filter))
            .collect();
        let pages = matching.len().div_ceil(PAGE_SIZE).max(1);
        let page = (page.max(0) as usize).min(pages - 1);
        GroupMembers {
            group_id: self.details.group_id,
            group_name: self.details.name.clone(),
            base_room_id: self.details.room_id,
            badge_code: self.details.badge_code.clone(),
            total_entries: matching.len() as i32,
            entries: matching.iter().skip(page * PAGE_SIZE).take(PAGE_SIZE).map(|m| (*m).clone()).collect(),
            allowed_to_manage: self.view().is_admin,
            page_size: PAGE_SIZE as i32,
            page_index: page as i32,
            search_type: level,
            name_filter: filter,
        }
    }
}

pub(super) fn int(r: &mut Reader) -> i32 {
    r.int().unwrap_or(0)
}

impl DemoGroups {
    pub fn entries_for(&self, user_id: i32, favourite: i32) -> Vec<GroupEntry> {
        self.groups
            .iter()
            .filter(|g| g.members.iter().any(|m| m.user_id == user_id && m.is_member() && !m.is_blocked()))
            .map(|g| GroupEntry {
                group_id: g.details.group_id,
                name: g.details.name.clone(),
                badge_code: g.details.badge_code.clone(),
                favourite: g.details.group_id == favourite,
                owner_id: g.members.iter().find(|m| m.is_owner()).map_or(0, |m| m.user_id),
                ..GroupEntry::default()
            })
            .collect()
    }

    pub(super) fn find(&mut self, id: i32) -> Option<&mut DemoGroup> {
        self.groups.iter_mut().find(|g| g.details.group_id == id)
    }

    fn set_rank(&mut self, out: &mut impl Sink, group_id: i32, user_id: i32, rank: MemberRank) -> Result<(), String> {
        let Some(group) = self.find(group_id) else { return Ok(()) };
        let Some(m) = group.members.iter_mut().find(|m| m.user_id == user_id) else { return Ok(()) };
        m.rank = rank;
        let update = GroupMemberUpdate { group_id, member: m.clone() };
        out.send("GuildMembershipUpdated", |w| update.write(w))?;
        out.send("GroupDetailsChanged", |w| {
            w.int(group_id);
        })
    }

    fn remove(&mut self, out: &mut impl Sink, group_id: i32, user_id: i32, block: bool) -> Result<(), String> {
        let Some(group) = self.find(group_id) else { return Ok(()) };
        match group.members.iter_mut().find(|m| m.user_id == user_id) {
            Some(m) if block => m.rank = MemberRank::Blocked,
            _ => group.members.retain(|m| m.user_id != user_id),
        }
        out.send("GuildMembershipRejected", |w| {
            w.int(group_id).int(user_id);
        })?;
        out.send("GroupDetailsChanged", |w| {
            w.int(group_id);
        })
    }

    pub fn handle(&mut self, out: &mut impl Sink, name: &str, r: &mut Reader) -> Result<(), String> {
        match name {
            "GetGroupDetails" => {
                let id = int(r);
                let open = r.bool().unwrap_or(false);
                let Some(group) = self.find(id) else { return Ok(()) };
                let details = GroupDetails { open_details: open, ..group.view() };
                out.send("GroupDetails", |w| details.write(w))
            }
            "JoinGroup" => {
                let id = int(r);
                let Some(group) = self.find(id) else { return Ok(()) };
                let rank = if group.details.kind == GroupType::Exclusive { MemberRank::Pending } else { MemberRank::Member };
                group.members.retain(|m| m.user_id != USER_ID);
                group.members.push(member(rank, USER_ID, USER_NAME, USER_FIGURE));
                let details = group.view();
                out.send("GroupDetails", |w| details.write(w))
            }
            "GetGuildMembers" => {
                let (id, page) = (int(r), int(r));
                let filter = r.string().unwrap_or_default();
                let level = int(r);
                let Some(group) = self.find(id) else { return Ok(()) };
                let data = group.page(page, &filter, level);
                out.send("GuildMembers", |w| data.write(w))
            }
            "GetMemberGuildItemCount" => {
                let (_, user) = (int(r), int(r));
                out.send("GuildMemberFurniCountInHQ", |w| {
                    w.int(user).int(0);
                })
            }
            "KickMember" => {
                let (group, user) = (int(r), int(r));
                let block = r.bool().unwrap_or(false);
                self.remove(out, group, user, block)
            }
            "AddAdminRightsToMember" => {
                let (group, user) = (int(r), int(r));
                self.set_rank(out, group, user, MemberRank::Admin)
            }
            "RemoveAdminRightsFromMember" | "ApproveMembershipRequest" | "UnblockGroupMember" => {
                let (group, user) = (int(r), int(r));
                self.set_rank(out, group, user, MemberRank::Member)
            }
            "RejectMembershipRequest" => {
                let (group, user) = (int(r), int(r));
                self.remove(out, group, user, false)
            }
            "GetGuildEditorData" => out.send("GuildEditorData", |w| editor_data().write(w)),
            "GetGroupBadges" => {
                let badges: Vec<(i32, String)> = self.groups.iter().map(|g| (g.details.group_id, g.details.badge_code.clone())).collect();
                out.send("GroupBadges", |w| write_group_badges(w, &badges))
            }
            "DeactivateGuild" => {
                let id = int(r);
                self.groups.retain(|g| g.details.group_id != id);
                out.send("GroupDeactivated", |w| {
                    w.int(id);
                })
            }
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn member_pages_filter_by_level_and_name() {
        let groups = DemoGroups::default();
        let builders = &groups.groups[0];
        let all = builders.page(0, "", 0);
        assert_eq!((all.total_entries, all.entries.len(), all.total_pages()), (16, 14, 2));
        assert_eq!(builders.page(5, "", 0).page_index, 1);
        assert_eq!(builders.page(0, "", LEVEL_PENDING).total_entries, 2);
        assert_eq!(builders.page(0, "ALM", 0).entries[0].name, "Alma");
        let view = builders.view();
        assert!(view.is_owner && view.status == MembershipStatus::Member && view.pending_member_count == 2);
        assert_eq!(room_group(1).map(|g| g.id), Some(7));
    }
}
