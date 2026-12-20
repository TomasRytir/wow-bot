//! Validate bounded model proposals over a developer-owned synthetic fixture.
//! This module has no transport, runtime registration, or execution path.
use super::{emit, need, read_json};
use anyhow::{Context, Result, ensure};
use clap::ArgMatches;
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::Path;
use wow_domain::{
    ActionId, ActivationStage, EntityId, GameplayCommand, MissionRevision, MovementEpoch,
    OwnershipGeneration, PermissionRevision, PermissionSet, PlanOrigin, ProposedAction,
    StateRevision, TaskId, ValidationOutcome, ValidityStamp, Vec3, WorkerGeneration,
};
use wow_engine::action::{ActionValidator, ValidationContext};
use wow_state::{AuthoritativeState, Snapshot, inventory::InventoryItemInstance};

const VERSION: u8 = 1;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Fixture {
    version: u8,
    revision: u64,
    in_world: bool,
    stage: Stage,
    #[serde(default)]
    desynchronized: bool,
    #[serde(default)]
    allow_movement: bool,
    #[serde(default)]
    allow_cast: bool,
    #[serde(default)]
    allow_item: bool,
    #[serde(default)]
    known_spells: Vec<u32>,
    #[serde(default)]
    backpack: Vec<Slot>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Stage {
    Observe,
    Maintain,
    Move,
    Act,
}

impl From<Stage> for ActivationStage {
    fn from(stage: Stage) -> Self {
        match stage {
            Stage::Observe => Self::Observe,
            Stage::Maintain => Self::Maintain,
            Stage::Move => Self::Move,
            Stage::Act => Self::Act,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Slot {
    item: u32,
    guid: u64,
    slot: u8,
    count: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Proposal {
    version: u8,
    observed_revision: u64,
    action: PreviewAction,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
enum PreviewAction {
    MoveTo { x: f32, y: f32, z: f32 },
    StopMovement {},
    CastSelf { spell: u32 },
    UseBackpackItem { item: u32, guid: u64, slot: u8 },
}

impl PreviewAction {
    fn command(self) -> Result<GameplayCommand> {
        Ok(match self {
            Self::MoveTo { x, y, z } => {
                ensure!(
                    [x, y, z].into_iter().all(f32::is_finite),
                    "invalid_coordinates"
                );
                GameplayCommand::MoveTo(Vec3::new(x, y, z))
            }
            Self::StopMovement {} => GameplayCommand::StopMovement,
            Self::CastSelf { spell } => {
                ensure!(spell != 0, "invalid_spell");
                GameplayCommand::Cast {
                    spell,
                    target: None,
                }
            }
            Self::UseBackpackItem { item, guid, slot } => {
                ensure!(item != 0 && guid != 0, "invalid_item");
                GameplayCommand::UseItemInstance {
                    item,
                    item_guid: EntityId(guid),
                    backpack_slot: slot,
                    spell: 0,
                    target: None,
                    cast_count: 0,
                }
            }
        })
    }
}

fn stamp(revision: u64) -> ValidityStamp {
    ValidityStamp {
        state: StateRevision(revision),
        mission: MissionRevision(1),
        permission: PermissionRevision(1),
        worker: WorkerGeneration(1),
        ownership: OwnershipGeneration(1),
        movement: MovementEpoch(1),
    }
}

fn preview(fixture: Fixture, proposal: Proposal) -> Result<Value> {
    ensure!(
        fixture.version == VERSION && proposal.version == VERSION,
        "unsupported_preview_version"
    );
    ensure!(
        fixture.known_spells.len() <= 1024 && fixture.backpack.len() <= 256,
        "fixture_too_large"
    );

    if matches!(proposal.action, PreviewAction::UseBackpackItem { .. }) && !fixture.allow_item {
        return Ok(result(
            "rejected",
            json!({"code":"item_preview_not_enabled"}),
        ));
    }

    let mut state = AuthoritativeState {
        revision: StateRevision(fixture.revision),
        ..Default::default()
    };
    state.session.in_world = fixture.in_world;
    state.desync.suspect = fixture.desynchronized;
    state.capabilities.spells.extend(fixture.known_spells);
    let mut occupied = std::collections::HashSet::new();
    for slot in fixture.backpack {
        ensure!(
            slot.item != 0 && slot.guid != 0 && slot.count != 0,
            "invalid_backpack_fixture"
        );
        let guid = EntityId(slot.guid);
        ensure!(
            occupied.insert(slot.slot) && !state.inventory.instances.contains_key(&guid),
            "duplicate_backpack_fixture"
        );
        state.inventory.instances.insert(
            guid,
            InventoryItemInstance {
                item: slot.item,
                guid,
                backpack_slot: slot.slot,
                count: slot.count,
            },
        );
    }
    let mut permissions = PermissionSet::empty();
    permissions.set(PermissionSet::MOVE, fixture.allow_movement);
    permissions.set(PermissionSet::COMBAT, fixture.allow_cast);

    let outcome = ActionValidator::validate(
        &Snapshot::from_state(&state),
        ValidationContext {
            current: stamp(fixture.revision),
            stage: fixture.stage.into(),
            permissions,
            bank_keep_item_ids: Vec::new(),
            auto_professions_enabled: false,
            battleground_pvp_authorized: false,
            fresh_group_loot_rolls: Vec::new(),
        },
        ProposedAction {
            id: ActionId(1),
            task: TaskId(1),
            origin: PlanOrigin::Llm,
            stamp: stamp(proposal.observed_revision),
            command: proposal.action.command()?,
        },
    );
    Ok(match outcome {
        ValidationOutcome::Sendable(_) => result("would_accept", Value::Null),
        ValidationOutcome::Rejected(f) => {
            result("rejected", json!({"code":f.code,"retryable":f.retryable}))
        }
        ValidationOutcome::NeedsMovement(_) => result("needs_movement", Value::Null),
        ValidationOutcome::NeedsFacing(_) => result("needs_facing", Value::Null),
        ValidationOutcome::NeedsLineOfSight(_) => result("needs_line_of_sight", Value::Null),
    })
}

fn result(outcome: &str, detail: Value) -> Value {
    json!({"format_version": VERSION, "mode":"offline_fixture", "outcome":outcome, "detail":detail, "dispatched":false})
}

pub fn schema() -> Value {
    json!({
        "format_version": VERSION,
        "topic":"debug.action_preview",
        "mode":"offline_fixture", "requires_offline":true,
        "proposal":{"version":VERSION,"observed_revision": "fixture revision", "action":"one of the typed actions"},
        "actions":{
            "move_to":["x","y","z"],
            "stop_movement":[],
            "cast_self":["spell"],
            "use_backpack_item":["item","guid","slot"]
        },
        "required_fixture_fields":["version","revision","in_world","stage"],
        "optional_fixture_fields":["desynchronized","allow_movement","allow_cast","allow_item","known_spells","backpack"],
        "dispatch":false,
    })
}

pub fn run(args: &ArgMatches) -> Result<()> {
    ensure!(args.get_flag("offline"), "invalid_arguments");
    let fixture = serde_json::from_value(read_json(Path::new(need(args, "fixture")?))?)
        .context("invalid_debug_fixture")?;
    let proposal = serde_json::from_value(read_json(Path::new(need(args, "input")?))?)
        .context("invalid_debug_proposal")?;
    emit(args, &preview(fixture, proposal)?)
}
