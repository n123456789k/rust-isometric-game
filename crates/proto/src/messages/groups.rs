use crate::wire::{Reader, WireResult, Writer};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupType {
    Regular,
    Exclusive,
    Private,
    Large,
    LargeExclusive,
    Other(i32),
}

impl GroupType {
    pub fn from_wire(value: i32) -> Self {
        match value {
            0 => Self::Regular,
            1 => Self::Exclusive,
            2 => Self::Private,
            3 => Self::Large,
            4 => Self::LargeExclusive,
            other => Self::Other(other),
        }
    }

    pub fn to_wire(self) -> i32 {
        match self {
            Self::Regular => 0,
            Self::Exclusive => 1,
            Self::Private => 2,
            Self::Large => 3,
            Self::LargeExclusive => 4,
            Self::Other(other) => other,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MembershipStatus {
    NotMember,
    Member,
    Pending,
    Other(i32),
}

impl MembershipStatus {
    pub fn from_wire(value: i32) -> Self {
        match value {
            0 => Self::NotMember,
            1 => Self::Member,
            2 => Self::Pending,
            other => Self::Other(other),
        }
    }

    pub fn to_wire(self) -> i32 {
        match self {
            Self::NotMember => 0,
            Self::Member => 1,
            Self::Pending => 2,
            Self::Other(other) => other,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupDetails {
    pub group_id: i32,
    pub is_guild: bool,
    pub kind: GroupType,
    pub name: String,
    pub description: String,
    pub badge_code: String,
    pub room_id: i32,
    pub room_name: String,
    pub status: MembershipStatus,
    pub total_members: i32,
    pub favourite: bool,
    pub creation_date: String,
    pub is_owner: bool,
    pub is_admin: bool,
    pub owner_name: String,
    pub open_details: bool,
    pub members_can_decorate: bool,
    pub pending_member_count: i32,
    pub has_board: bool,
}

impl GroupDetails {
    pub fn parse(r: &mut Reader) -> WireResult<Self> {
        Ok(Self {
            group_id: r.int()?,
            is_guild: r.bool()?,
            kind: GroupType::from_wire(r.int()?),
            name: r.string()?,
            description: r.string()?,
            badge_code: r.string()?,
            room_id: r.int()?,
            room_name: r.string()?,
            status: MembershipStatus::from_wire(r.int()?),
            total_members: r.int()?,
            favourite: r.bool()?,
            creation_date: r.string()?,
            is_owner: r.bool()?,
            is_admin: r.bool()?,
            owner_name: r.string()?,
            open_details: r.bool()?,
            members_can_decorate: r.bool()?,
            pending_member_count: r.int()?,
            has_board: r.bool()?,
        })
    }

    pub fn write(&self, w: &mut Writer) {
        w.int(self.group_id).bool(self.is_guild).int(self.kind.to_wire()).str(&self.name).str(&self.description).str(&self.badge_code);
        w.int(self.room_id).str(&self.room_name).int(self.status.to_wire()).int(self.total_members).bool(self.favourite);
        w.str(&self.creation_date).bool(self.is_owner).bool(self.is_admin).str(&self.owner_name).bool(self.open_details);
        w.bool(self.members_can_decorate).int(self.pending_member_count).bool(self.has_board);
    }

    pub fn joining_allowed(&self) -> bool {
        self.status == MembershipStatus::NotMember && matches!(self.kind, GroupType::Regular | GroupType::LargeExclusive)
    }

    pub fn request_membership_allowed(&self) -> bool {
        self.status == MembershipStatus::NotMember && self.kind == GroupType::Exclusive
    }

    pub fn leave_allowed(&self) -> bool {
        self.is_guild && !self.is_owner && self.status == MembershipStatus::Member
    }
}

pub fn parse_group_badges(r: &mut Reader) -> WireResult<Vec<(i32, String)>> {
    (0..r.int()?.max(0)).map(|_| Ok((r.int()?, r.string()?))).collect()
}

pub fn write_group_badges(w: &mut Writer, badges: &[(i32, String)]) {
    w.int(badges.len() as i32);
    for (id, code) in badges {
        w.int(*id).str(code);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemberRank {
    Owner,
    Admin,
    Member,
    Pending,
    Blocked,
    Invited,
    Other(i32),
}

impl MemberRank {
    pub fn from_wire(value: i32) -> Self {
        match value {
            0 => Self::Owner,
            1 => Self::Admin,
            2 => Self::Member,
            3 => Self::Pending,
            4 => Self::Blocked,
            5 => Self::Invited,
            other => Self::Other(other),
        }
    }

    pub fn to_wire(self) -> i32 {
        match self {
            Self::Owner => 0,
            Self::Admin => 1,
            Self::Member => 2,
            Self::Pending => 3,
            Self::Blocked => 4,
            Self::Invited => 5,
            Self::Other(other) => other,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupMember {
    pub rank: MemberRank,
    pub user_id: i32,
    pub name: String,
    pub figure: String,
    pub member_since: String,
    pub invitation_id: i32,
}

impl GroupMember {
    pub fn parse(r: &mut Reader) -> WireResult<Self> {
        let rank = MemberRank::from_wire(r.int()?);
        let (user_id, name, figure, member_since) = (r.int()?, r.string()?, r.string()?, r.string()?);
        let invitation_id = if rank == MemberRank::Invited { r.int()? } else { 0 };
        Ok(Self { rank, user_id, name, figure, member_since, invitation_id })
    }

    pub fn write(&self, w: &mut Writer) {
        w.int(self.rank.to_wire()).int(self.user_id).str(&self.name).str(&self.figure).str(&self.member_since);
        if self.rank == MemberRank::Invited {
            w.int(self.invitation_id);
        }
    }

    pub fn is_admin(&self) -> bool {
        self.rank == MemberRank::Admin
    }

    pub fn is_owner(&self) -> bool {
        self.rank == MemberRank::Owner
    }

    pub fn is_member(&self) -> bool {
        matches!(self.rank, MemberRank::Owner | MemberRank::Admin | MemberRank::Member)
    }

    pub fn is_blocked(&self) -> bool {
        self.rank == MemberRank::Blocked
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemberSearch {
    All,
    Admins,
    Pending,
    Blocked,
}

impl MemberSearch {
    pub const ALL: [MemberSearch; 4] = [Self::All, Self::Admins, Self::Pending, Self::Blocked];

    pub fn to_wire(self) -> i32 {
        match self {
            Self::All => 0,
            Self::Admins => 1,
            Self::Pending => 2,
            Self::Blocked => 3,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupMembers {
    pub group_id: i32,
    pub group_name: String,
    pub base_room_id: i32,
    pub badge_code: String,
    pub total_entries: i32,
    pub entries: Vec<GroupMember>,
    pub allowed_to_manage: bool,
    pub page_size: i32,
    pub page_index: i32,
    pub search_type: i32,
    pub name_filter: String,
}

impl GroupMembers {
    pub fn parse(r: &mut Reader) -> WireResult<Self> {
        let (group_id, group_name, base_room_id, badge_code, total_entries) = (r.int()?, r.string()?, r.int()?, r.string()?, r.int()?);
        let entries = (0..r.int()?.max(0)).map(|_| GroupMember::parse(r)).collect::<WireResult<_>>()?;
        Ok(Self {
            group_id,
            group_name,
            base_room_id,
            badge_code,
            total_entries,
            entries,
            allowed_to_manage: r.bool()?,
            page_size: r.int()?,
            page_index: r.int()?,
            search_type: r.int()?,
            name_filter: r.string()?,
        })
    }

    pub fn write(&self, w: &mut Writer) {
        w.int(self.group_id).str(&self.group_name).int(self.base_room_id).str(&self.badge_code).int(self.total_entries);
        w.int(self.entries.len() as i32);
        for e in &self.entries {
            e.write(w);
        }
        w.bool(self.allowed_to_manage).int(self.page_size).int(self.page_index).int(self.search_type).str(&self.name_filter);
    }

    pub fn total_pages(&self) -> i32 {
        ((self.total_entries as f64 / self.page_size as f64).ceil() as i32).max(1)
    }

    pub fn limit_page(&self, page: i32) -> i32 {
        let pages = (self.total_entries as f64 / self.page_size as f64).ceil() as i32;
        page.min(pages - 1).max(0)
    }

    pub fn user(&self, user_id: i32) -> Option<&GroupMember> {
        self.entries.iter().find(|e| e.user_id == user_id)
    }

    pub fn update(&mut self, member: GroupMember) {
        match self.entries.iter_mut().find(|e| e.user_id == member.user_id) {
            Some(existing) => *existing = member,
            None => self.entries.push(member),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupMemberUpdate {
    pub group_id: i32,
    pub member: GroupMember,
}

impl GroupMemberUpdate {
    pub fn parse(r: &mut Reader) -> WireResult<Self> {
        Ok(Self { group_id: r.int()?, member: GroupMember::parse(r)? })
    }

    pub fn write(&self, w: &mut Writer) {
        w.int(self.group_id);
        self.member.write(w);
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BadgePart {
    pub id: i32,
    pub file_name: String,
    pub mask_file_name: String,
}

impl BadgePart {
    fn parse(r: &mut Reader) -> WireResult<Self> {
        Ok(Self { id: r.int()?, file_name: r.string()?, mask_file_name: r.string()? })
    }

    fn write(&self, w: &mut Writer) {
        w.int(self.id).str(&self.file_name).str(&self.mask_file_name);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GroupColor {
    pub id: i32,
    pub color: u32,
}

impl GroupColor {
    fn parse(r: &mut Reader) -> WireResult<Self> {
        let id = r.int()?;
        let color = u32::from_str_radix(r.str()?.trim(), 16).unwrap_or(0);
        Ok(Self { id, color })
    }

    fn write(&self, w: &mut Writer) {
        w.int(self.id).str(&format!("{:06x}", self.color));
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GroupEditorData {
    pub base_parts: Vec<BadgePart>,
    pub layer_parts: Vec<BadgePart>,
    pub badge_colors: Vec<GroupColor>,
    pub primary_colors: Vec<GroupColor>,
    pub secondary_colors: Vec<GroupColor>,
}

fn list<T>(r: &mut Reader, item: fn(&mut Reader) -> WireResult<T>) -> WireResult<Vec<T>> {
    (0..r.int()?.max(0)).map(|_| item(r)).collect()
}

impl GroupEditorData {
    pub fn parse(r: &mut Reader) -> WireResult<Self> {
        Ok(Self {
            base_parts: list(r, BadgePart::parse)?,
            layer_parts: list(r, BadgePart::parse)?,
            badge_colors: list(r, GroupColor::parse)?,
            primary_colors: list(r, GroupColor::parse)?,
            secondary_colors: list(r, GroupColor::parse)?,
        })
    }

    pub fn write(&self, w: &mut Writer) {
        for parts in [&self.base_parts, &self.layer_parts] {
            w.int(parts.len() as i32);
            for p in parts {
                p.write(w);
            }
        }
        for colors in [&self.badge_colors, &self.primary_colors, &self.secondary_colors] {
            w.int(colors.len() as i32);
            for c in colors {
                c.write(w);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(f: impl FnOnce(&mut Writer)) -> Vec<u8> {
        let mut buf = Vec::new();
        let mut w = Writer::begin(&mut buf, 1);
        f(&mut w);
        w.finish();
        buf[6..].to_vec()
    }

    fn details() -> GroupDetails {
        GroupDetails {
            group_id: 12,
            is_guild: true,
            kind: GroupType::Exclusive,
            name: "Pixel Club".into(),
            description: "A test group".into(),
            badge_code: "b05114s19134".into(),
            room_id: 3,
            room_name: "Club room".into(),
            status: MembershipStatus::NotMember,
            total_members: 7,
            favourite: false,
            creation_date: "1-1-2020".into(),
            is_owner: false,
            is_admin: false,
            owner_name: "Owner".into(),
            open_details: true,
            members_can_decorate: true,
            pending_member_count: 2,
            has_board: false,
        }
    }

    #[test]
    fn group_details_round_trip_and_membership_rules() {
        let d = details();
        assert_eq!(GroupDetails::parse(&mut Reader::new(&body(|w| d.write(w)))).unwrap(), d);
        assert!(d.request_membership_allowed() && !d.joining_allowed() && !d.leave_allowed());
        let open = GroupDetails { kind: GroupType::LargeExclusive, ..d.clone() };
        assert!(open.joining_allowed());
        let member = GroupDetails { status: MembershipStatus::Member, ..d };
        assert!(member.leave_allowed() && !member.joining_allowed());
        assert!(!GroupDetails { is_owner: true, ..member }.leave_allowed());
    }

    #[test]
    fn members_page_round_trip_and_paging() {
        let member =
            |rank, id| GroupMember { rank, user_id: id, name: format!("user{id}"), figure: "hd-180-1".into(), member_since: "x".into(), invitation_id: 0 };
        let page = GroupMembers {
            group_id: 4,
            group_name: "G".into(),
            base_room_id: 9,
            badge_code: "b0101".into(),
            total_entries: 30,
            entries: vec![member(MemberRank::Owner, 1), member(MemberRank::Pending, 2), GroupMember { invitation_id: 77, ..member(MemberRank::Invited, 3) }],
            allowed_to_manage: true,
            page_size: 14,
            page_index: 0,
            search_type: 0,
            name_filter: String::new(),
        };
        let mut parsed = GroupMembers::parse(&mut Reader::new(&body(|w| page.write(w)))).unwrap();
        assert_eq!(parsed, page);
        assert_eq!((parsed.total_pages(), parsed.limit_page(5), parsed.limit_page(-1)), (3, 2, 0));
        assert!(!parsed.user(2).unwrap().is_member());
        assert!(!parsed.user(3).unwrap().is_member());
        parsed.update(member(MemberRank::Admin, 2));
        assert!(parsed.user(2).unwrap().is_admin());
        let update = GroupMemberUpdate { group_id: 4, member: member(MemberRank::Blocked, 3) };
        assert_eq!(GroupMemberUpdate::parse(&mut Reader::new(&body(|w| update.write(w)))).unwrap(), update);
    }

    #[test]
    fn editor_data_and_badges_round_trip() {
        let data = GroupEditorData {
            base_parts: vec![BadgePart { id: 1, file_name: "base_basic_1.gif".into(), mask_file_name: String::new() }],
            layer_parts: vec![BadgePart { id: 20, file_name: "symbol_a.gif".into(), mask_file_name: "symbol_a_mask.gif".into() }],
            badge_colors: vec![GroupColor { id: 1, color: 0xff_d3_01 }],
            primary_colors: vec![GroupColor { id: 2, color: 0x00_11_22 }],
            secondary_colors: vec![],
        };
        assert_eq!(GroupEditorData::parse(&mut Reader::new(&body(|w| data.write(w)))).unwrap(), data);
        let badges = vec![(4, "b0101".to_string()), (5, "b0202".to_string())];
        assert_eq!(parse_group_badges(&mut Reader::new(&body(|w| write_group_badges(w, &badges)))).unwrap(), badges);
    }
}
