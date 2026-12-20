use proto::messages::{
    ENTITY_TYPE_USER, INSPECTION_TYPE_FURNI, INSPECTION_TYPE_USER, LOG_LIST_TYPE_ROOM, ChestItemType, PermanentVariables, TextConnector,
    VARIABLE_ACTION_CREATE, VARIABLE_ACTION_DELETE, VariableHolders, VariableOwner, VariableOwnersPage, VariableStorage, WiredErrorData,
    WiredLogEntry, WiredLogPage, WiredObjectInspection, WiredRoomSettings, WiredRoomStats, WiredTransactionDetails, WiredTransactionInfo,
    WiredTransactionLogList, WiredVariable, TRADE_REQUIREMENT_COIN, TRADE_REQUIREMENT_FURNI, TRANSACTION_SUCCESS_REWARD, TradeRequirementNode, TradeRequirementRule, WiredTransactionSuccess, WiredVariablesDiffs, parse_variable_hashes, write_all_variable_holders, write_wired_error_logs,
};
use proto::wire::Reader;

use super::room::Sink;

pub const HASH: i32 = 4242;
const DEMO_FIGURE: &str = "hr-115-42.hd-195-19.ch-3030-82.lg-275-1408.sh-295-62";
const REWARD_COMMAND: &str = ":reward";
const REWARD_LATER_COMMAND: &str = ":reward_later";
const REWARD_COINS: i32 = 15;
const COMPOSERS: [&str; 16] = [
    "WiredGetRoomLogs",
    "WiredGetVariableOwnersPage",
    "WiredGetUserPermanentVariables",
    "WiredSetUserPermanentVariable",
    "WiredGetRoomStats",
    "WiredGetErrorLogs",
    "WiredClearErrorLogs",
    "WiredGetRoomSettings",
    "WiredSetRoomSettings",
    "WiredGetAllVariablesHash",
    "WiredGetAllVariablesDiffs",
    "WiredGetVariablesForObject",
    "WiredSetObjectVariableValue",
    "WiredGetAllVariableHolders",
    "WiredTransactionGetRoomLogs",
    "WiredTransactionGetLogDetails",
];

fn variable(id: &str, name: &str, kind: i32, target: i32, availability: i32) -> WiredVariable {
    WiredVariable {
        id: id.into(),
        variable_type: kind,
        name: name.into(),
        availability,
        target,
        can_create_and_delete: kind == 0,
        has_value: true,
        can_write_value: kind == 0,
        ..WiredVariable::default()
    }
}

fn variables() -> Vec<WiredVariable> {
    let mut mood = variable("11", "mood", 0, 1, 10);
    mood.text_connector = Some(TextConnector {
        values: vec![(0, "calm".into()), (1, "happy".into()), (2, "angry".into())],
        fallback: Some("unknown".into()),
    });
    let mut position = variable("-3", "@position", 1, 0, 0);
    position.text_connector = Some(TextConnector::default());
    vec![
        variable("10", "points", 0, 1, 10),
        mood,
        variable("12", "door.locked", 0, 0, 1),
        variable("13", "round", 0, -10, 10),
        position,
        variable("-4", "@state", 1, 0, 0),
    ]
}

pub struct DemoWiredMenu {
    settings: WiredRoomSettings,
    errors: Vec<WiredErrorData>,
    values: Vec<((i32, i32), String, i32)>,
    furni: Vec<ChestItemType>,
}

impl Default for DemoWiredMenu {
    fn default() -> Self {
        Self {
            furni: Vec::new(),
            settings: WiredRoomSettings { modify_permission_mask: 1 << 1, read_permission_mask: 1 << 1, timezone: "Europe/London".into() },
            errors: vec![
                WiredErrorData {
                    error_id: 1,
                    error_name: "EXECUTION_CAP".into(),
                    category: "Action".into(),
                    throw_count: 3,
                    ms_since_last_occurrence: 95_000,
                },
                WiredErrorData {
                    error_id: 4,
                    error_name: "RECURSION_LIMIT".into(),
                    category: "Trigger".into(),
                    throw_count: 1,
                    ms_since_last_occurrence: 7_200_000,
                },
            ],
            values: vec![
                ((INSPECTION_TYPE_USER, 0), "10".into(), 120),
                ((INSPECTION_TYPE_USER, 0), "11".into(), 1),
                ((INSPECTION_TYPE_USER, 2), "10".into(), 35),
                ((INSPECTION_TYPE_FURNI, 1001), "12".into(), 1),
                ((INSPECTION_TYPE_FURNI, 1001), "-3".into(), 0x0906),
                ((INSPECTION_TYPE_FURNI, 1001), "-4".into(), 0),
                ((-10, 0), "13".into(), 5),
            ],
        }
    }
}

impl DemoWiredMenu {
    pub fn handles(name: &str) -> bool {
        COMPOSERS.contains(&name)
    }

    pub fn set_stock(&mut self, stock: &[super::stock::Stocked]) {
        self.furni = stock
            .iter()
            .filter(|s| !s.guild)
            .take(3)
            .map(|s| ChestItemType { is_wall_item: s.wall, type_id: s.kind.id, legacy_poster_id: String::new() })
            .collect();
    }

    pub fn command(&self, out: &mut impl Sink, text: &str) -> Result<bool, String> {
        let open_by_default = match text.trim() {
            REWARD_COMMAND => true,
            REWARD_LATER_COMMAND => false,
            _ => return Ok(false),
        };
        let mut nodes = vec![TradeRequirementNode { kind: TRADE_REQUIREMENT_COIN, amount: REWARD_COINS, item_type: None }];
        nodes.extend(self.furni.iter().enumerate().map(|(i, item)| TradeRequirementNode {
            kind: TRADE_REQUIREMENT_FURNI,
            amount: i as i32 + 1,
            item_type: Some(item.clone()),
        }));
        let success = WiredTransactionSuccess {
            success_type: TRANSACTION_SUCCESS_REWARD,
            reward_contents: Some(TradeRequirementRule { nodes }),
            reward_text: Some(String::new()),
            open_by_default,
        };
        out.send("WiredTransactionSuccess", |w| success.write(w))?;
        Ok(true)
    }

    pub fn reply(&mut self, out: &mut impl Sink, name: &str, r: &mut Reader) -> Result<(), String> {
        match name {
            "WiredGetRoomStats" => {
                let stats = WiredRoomStats {
                    execution_cost: 18.0,
                    execution_cost_cap: 100.0,
                    is_heavy: false,
                    floor_item_count: 24,
                    floor_item_cap: 2500,
                    wall_item_count: 3,
                    wall_item_cap: 500,
                    permanent_furni_variables: 1,
                    max_permanent_furni_variables: 20,
                    permanent_user_variables: 2,
                    max_permanent_user_variables: 20,
                    permanent_global_variables: 1,
                    max_permanent_global_variables: 20,
                };
                out.send("WiredRoomStats", |w| stats.write(w))
            }
            "WiredGetErrorLogs" => out.send("WiredErrorLogs", |w| write_wired_error_logs(w, &self.errors)),
            "WiredClearErrorLogs" => {
                self.errors.clear();
                Ok(())
            }
            "WiredGetRoomSettings" => out.send("WiredRoomSettings", |w| self.settings.write(w)),
            "WiredSetRoomSettings" => {
                self.settings = WiredRoomSettings::parse(r).map_err(|e| e.to_string())?;
                Ok(())
            }
            "WiredGetAllVariablesHash" => out.send("WiredAllVariablesHash", |w| {
                w.int(HASH);
            }),
            "WiredGetAllVariablesDiffs" => {
                let known = parse_variable_hashes(r).unwrap_or_default();
                let diffs = WiredVariablesDiffs {
                    all_variables_hash: HASH,
                    is_last_chunk: true,
                    removed: vec![],
                    added_or_updated: variables()
                        .into_iter()
                        .filter(|v| !known.iter().any(|(id, _)| *id == v.id))
                        .map(|v| (v, 1))
                        .collect(),
                };
                out.send("WiredAllVariablesDiffs", |w| diffs.write(w))
            }
            "WiredGetVariablesForObject" => {
                let (kind, id) = (r.int().unwrap_or(0), r.int().unwrap_or(0));
                let key = (kind, if kind == -10 { 0 } else { id });
                let values = self.values.iter().filter(|(k, _, _)| *k == key).map(|(_, v, value)| (v.clone(), *value)).collect();
                let data = WiredObjectInspection {
                    kind,
                    object_id: if kind == INSPECTION_TYPE_FURNI { id } else { 0 },
                    user_index: if kind == INSPECTION_TYPE_USER { id } else { 0 },
                    values,
                    configured_in_wireds: (kind == INSPECTION_TYPE_FURNI).then(|| vec![1002]),
                };
                out.send("WiredVariablesForObject", |w| data.write(w))
            }
            "WiredSetObjectVariableValue" => {
                let (target, object, id, value, action) = (
                    r.int().unwrap_or(0),
                    r.int().unwrap_or(0),
                    r.string().unwrap_or_default(),
                    r.int().unwrap_or(0),
                    r.int().unwrap_or(0),
                );
                let key = (target, if target == -10 { 0 } else { object });
                self.values.retain(|(k, v, _)| !(*k == key && *v == id && action == VARIABLE_ACTION_DELETE));
                match self.values.iter_mut().find(|(k, v, _)| *k == key && *v == id) {
                    Some(entry) => entry.2 = value,
                    None if action == VARIABLE_ACTION_CREATE => self.values.push((key, id, value)),
                    None => {}
                }
                Ok(())
            }
            "WiredGetAllVariableHolders" => {
                let id = r.string().unwrap_or_default();
                let Some(variable) = variables().into_iter().find(|v| v.id == id) else { return Ok(()) };
                let holders = self.values.iter().filter(|(_, v, _)| *v == id).map(|((_, object), _, value)| (*object, *value)).collect();
                out.send("WiredAllVariableHolders", |w| write_all_variable_holders(w, &VariableHolders { variable, holders }))
            }
            "WiredGetRoomLogs" => {
                let (page, size, level, source, query) = (
                    r.int().unwrap_or(1),
                    r.int().unwrap_or(50),
                    r.int().unwrap_or(-1),
                    r.int().unwrap_or(-1),
                    r.string().unwrap_or_default(),
                );
                let all: Vec<WiredLogEntry> = (0..60)
                    .map(|i| WiredLogEntry {
                        id: 1000 - i,
                        level: (i % 4) as i8,
                        source: (i % 2) as i8,
                        message: format!("Demo log line {}", 60 - i),
                        timestamp: 0,
                        timestamp_text: format!("2026-01-01 12:{:02}:00", (60 - i) % 60),
                    })
                    .filter(|e| {
                        (level < 0 || i32::from(e.level) == level)
                            && (source < 0 || i32::from(e.source) == source)
                            && e.message.contains(query.as_str())
                    })
                    .collect();
                let total = all.len() as i32;
                let entries = all.into_iter().skip(((page.max(1) - 1) * size) as usize).take(size as usize).collect();
                let result = WiredLogPage {
                    total_entries: total,
                    current_page: page,
                    amount: size,
                    entries,
                    level_filter: level,
                    source_filter: source,
                    query: (!query.is_empty()).then_some(query),
                };
                out.send("WiredRoomLogs", |w| result.write(w))
            }
            "WiredGetVariableOwnersPage" => {
                let (id, page, size, sort, user_type) = (
                    r.string().unwrap_or_default(),
                    r.int().unwrap_or(1),
                    r.int().unwrap_or(50),
                    r.int().unwrap_or(0),
                    r.int().unwrap_or(-1),
                );
                let owners = self
                    .values
                    .iter()
                    .filter(|((kind, _), v, _)| *kind == INSPECTION_TYPE_USER && *v == id)
                    .map(|((_, index), _, value)| VariableOwner {
                        entity_type: ENTITY_TYPE_USER,
                        entity_id: 100 + index,
                        entity_name: "Demo".into(),
                        storage: VariableStorage {
                            variable_id: None,
                            value: *value,
                            creation_time: 1,
                            creation_time_text: "2026-01-01 10:00".into(),
                            last_update_time: 2,
                            last_update_time_text: "2026-01-02 11:30".into(),
                        },
                    })
                    .filter(|o| user_type < 0 || o.entity_type == user_type)
                    .collect::<Vec<_>>();
                let list = VariableOwnersPage {
                    variable_id: id,
                    total_entries: owners.len() as i32,
                    current_page: page,
                    amount: size,
                    owners,
                    user_type_filter: user_type,
                    sort_type_filter: sort,
                };
                out.send("WiredUserVariablesList", |w| list.write(w))
            }
            "WiredGetUserPermanentVariables" => {
                let (kind, id) = (r.int().unwrap_or(1), r.int().unwrap_or(0));
                let storage = self
                    .values
                    .iter()
                    .filter(|((k, index), _, _)| *k == INSPECTION_TYPE_USER && 100 + index == id)
                    .map(|(_, v, value)| VariableStorage { variable_id: Some(v.clone()), value: *value, ..VariableStorage::default() })
                    .collect();
                let data = PermanentVariables {
                    entity_type: kind,
                    entity_id: id,
                    entity_name: "Demo".into(),
                    entity_figure: DEMO_FIGURE.into(),
                    storage,
                    ..PermanentVariables::default()
                };
                out.send("WiredUserPermanentVariables", |w| data.write(w))
            }
            "WiredSetUserPermanentVariable" => {
                let (_, id, variable, value, action) = (
                    r.int().unwrap_or(1),
                    r.int().unwrap_or(0),
                    r.string().unwrap_or_default(),
                    r.int().unwrap_or(0),
                    r.int().unwrap_or(0),
                );
                let key = (INSPECTION_TYPE_USER, id - 100);
                self.values.retain(|(k, v, _)| !(*k == key && *v == variable && action == VARIABLE_ACTION_DELETE));
                match self.values.iter_mut().find(|(k, v, _)| *k == key && *v == variable) {
                    Some(entry) => entry.2 = value,
                    None if action == VARIABLE_ACTION_CREATE => self.values.push((key, variable, value)),
                    None => {}
                }
                out.send("WiredSetUserPermanentVariableResult", |w| {
                    w.bool(true);
                })?;
                let data = PermanentVariables {
                    entity_type: 1,
                    entity_id: id,
                    entity_name: "Demo".into(),
                    entity_figure: DEMO_FIGURE.into(),
                    storage: self
                        .values
                        .iter()
                        .filter(|(k, _, _)| *k == key)
                        .map(|(_, v, value)| VariableStorage { variable_id: Some(v.clone()), value: *value, ..VariableStorage::default() })
                        .collect(),
                    ..PermanentVariables::default()
                };
                out.send("WiredUserPermanentVariables", |w| data.write(w))
            }
            "WiredTransactionGetRoomLogs" => {
                let (amount, page) = (r.int().unwrap_or(0), r.int().unwrap_or(1));
                let log = |id: i64, kind: i32, user: &str, withdraw: (i32, i32), deposit: (i32, i32)| WiredTransactionInfo {
                    transaction_id: id,
                    flat_id: 1,
                    transaction_type: kind,
                    definition_info: if id == 1 { "wf_act_give_reward 10".into() } else { String::new() },
                    user_id: id as i32,
                    user_name: user.into(),
                    timestamp: 0,
                    readable_timestamp: format!("2026-12-19 12:0{id}"),
                    chest_count: 2,
                    withdraw_furni_count: withdraw.0,
                    withdraw_coins_count: withdraw.1,
                    deposit_furni_count: deposit.0,
                    deposit_coins_count: deposit.1,
                };
                let list = WiredTransactionLogList {
                    list_type: LOG_LIST_TYPE_ROOM,
                    list_id: 1,
                    total_logs: 3,
                    current_page: page,
                    amount,
                    logs: vec![log(3, 0, "Alma", (0, 0), (2, 0)), log(2, 1, "Nico", (0, 15), (0, 0)), log(1, 2, "Demo", (1, 5), (0, 0))],
                };
                out.send("WiredTransactionLogList", |w| list.write(w))
            }
            "WiredTransactionGetLogDetails" => {
                let id = r.long().unwrap_or(1);
                let furni = |i: usize| self.furni.get(i).cloned().unwrap_or_default();
                let info = WiredTransactionInfo {
                    transaction_id: id,
                    flat_id: 1,
                    transaction_type: 2,
                    definition_info: "wf_act_give_reward 10".into(),
                    user_id: 1,
                    user_name: "Demo".into(),
                    timestamp: 0,
                    readable_timestamp: "2026-12-19 12:01".into(),
                    chest_count: 2,
                    withdraw_furni_count: 5,
                    withdraw_coins_count: 5,
                    deposit_furni_count: 2,
                    deposit_coins_count: 0,
                };
                let details = WiredTransactionDetails {
                    transaction_info: info,
                    chest_ids: vec![101, 102],
                    deposited_furnis: vec![(furni(0), 2)],
                    withdrawn_furnis: vec![(furni(1), 1), (furni(2), 4)],
                    is_incomplete_data: true,
                };
                out.send("WiredTransactionLogDetails", |w| details.write(w))
            }
            _ => Ok(()),
        }
    }
}
