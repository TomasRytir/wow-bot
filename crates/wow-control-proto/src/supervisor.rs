use serde::{Deserialize, Serialize};
use wow_domain::{LaneId, Mission, PauseReasons, WorkerGeneration};
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum SupervisorCommand {
    StartLane(LaneId),
    StopLane(LaneId),
    ReplaceMission {
        lane: LaneId,
        mission: Mission,
    },
    SetPause {
        lane: LaneId,
        reasons: PauseReasons,
    },
    UpdatePause {
        lane: LaneId,
        set: PauseReasons,
        clear: PauseReasons,
    },
    Shutdown,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum WorkerEvent {
    Ready {
        lane: LaneId,
        generation: WorkerGeneration,
    },
    Heartbeat {
        lane: LaneId,
        generation: WorkerGeneration,
    },
    Failed {
        lane: LaneId,
        generation: WorkerGeneration,
        reason: String,
    },
    Stopped {
        lane: LaneId,
        generation: WorkerGeneration,
    },
}

/// One bounded JSON request per local connection. No gameplay packets or arbitrary chat.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OperatorRequest {
    pub version: u8,
    pub operation: OperatorOperation,
    pub selector: Option<String>,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OperatorOperation {
    Status,
    Pause,
    Resume,
    Auto,
    Manual,
    Quest,
    Clear,
}
