use crate::core::types::{TokenCounts, ToolId};
use serde::{Deserialize, Serialize};

pub const APPROVAL_GRACE_MS: f64 = 3_000.0;
/// For tools that run inside the agent's own process, which never get a child to show they run.
pub const IN_PROCESS_APPROVAL_GRACE_MS: f64 = 20_000.0;
pub const STUCK_AFTER_MS: f64 = 300_000.0;
pub const LONG_TOOL_STUCK_AFTER_MS: f64 = 1_800_000.0;
pub const IDLE_AFTER_MS: f64 = 1_800_000.0;
pub const TIMELINE_KEPT: usize = 20;
/// The tools whose sessions the collector follows.
pub const AGENT_TOOLS: [ToolId; 4] = [
    ToolId::Claude,
    ToolId::Codex,
    ToolId::Opencode,
    ToolId::Gemini,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AgentState {
    Approve,
    YourTurn,
    Stuck,
    Working,
    Idle,
    Background,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Outcome {
    Pending,
    Done { took_ms: Option<f64> },
    Failed,
    Subagent { calls: Option<u32> },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCall {
    pub at: f64,
    pub name: String,
    pub arg: Option<String>,
    pub outcome: Outcome,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentSession {
    /// `"<tool>:<session id>"`.
    pub id: String,
    pub tool: ToolId,
    pub project: String,
    pub cwd: String,
    pub branch: Option<String>,
    pub title: Option<String>,
    pub model: Option<String>,
    pub state: AgentState,
    pub state_since: f64,
    pub doing: Option<ToolCall>,
    /// Tokens in the window and the window's size.
    pub context: Option<(f64, f64)>,
    pub tokens: TokenCounts,
    pub cost: Option<f64>,
    pub started_at: f64,
    /// The last `TIMELINE_KEPT` calls.
    pub timeline: Vec<ToolCall>,
    pub timeline_hidden: bool,
    /// The agent's process and when it started (epoch ms), to tell it from a later reuse of the pid.
    #[serde(default)]
    pub pid: u32,
    #[serde(default)]
    pub start_ms: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FinishedSession {
    pub id: String,
    pub tool: ToolId,
    pub project: String,
    pub finished_at: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentsSnapshot {
    pub sessions: Vec<AgentSession>,
    pub finished_today: Vec<FinishedSession>,
    pub taken_at: f64,
}
