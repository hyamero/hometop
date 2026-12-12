use super::model::{AgentState, IDLE_AFTER_MS, LONG_TOOL_STUCK_AFTER_MS, STUCK_AFTER_MS};

#[derive(Clone, Debug, PartialEq)]
pub struct Pending {
    pub at: f64,
    /// How long the call may run without a child before it counts as waiting for approval.
    pub grace: f64,
    pub can_prompt: bool,
    pub auto_allowed: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Signals {
    pub turn_done: bool,
    pub since: f64,
    pub pending: Option<Pending>,
    pub fresh_child_since: Option<f64>,
    pub last_growth: f64,
    pub interactive: bool,
    /// The agent's own word on whether it waits for you; `None` when it gives none.
    pub says_waiting: Option<bool>,
}

/// The state a session is in at `now` and the time it began.
pub fn classify(signals: &Signals, now: f64) -> (AgentState, f64) {
    if !signals.interactive {
        return (AgentState::Background, signals.since);
    }
    if signals.turn_done {
        let state = if now - signals.since >= IDLE_AFTER_MS {
            AgentState::Idle
        } else {
            AgentState::YourTurn
        };
        return (state, signals.since);
    }
    if signals.says_waiting == Some(true) {
        return (AgentState::Approve, signals.since);
    }
    if let Some(pending) = &signals.pending {
        if let Some(child_since) = signals.fresh_child_since {
            return if now - child_since >= LONG_TOOL_STUCK_AFTER_MS {
                (AgentState::Stuck, child_since.max(signals.last_growth))
            } else {
                (AgentState::Working, child_since)
            };
        }
        let waits_for_approval =
            pending.can_prompt && !pending.auto_allowed && signals.says_waiting.is_none();
        return if waits_for_approval && now - pending.at >= pending.grace {
            (AgentState::Approve, pending.at)
        } else {
            (AgentState::Working, pending.at)
        };
    }
    if now - signals.last_growth >= STUCK_AFTER_MS {
        (AgentState::Stuck, signals.last_growth)
    } else {
        (AgentState::Working, signals.last_growth)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collectors::agents::model::{APPROVAL_GRACE_MS, IN_PROCESS_APPROVAL_GRACE_MS};

    fn busy() -> Signals {
        Signals {
            turn_done: false,
            since: 0.0,
            pending: None,
            fresh_child_since: None,
            last_growth: 0.0,
            interactive: true,
            says_waiting: None,
        }
    }

    fn pending(at: f64, can_prompt: bool, auto_allowed: bool) -> Option<Pending> {
        Some(Pending {
            at,
            grace: APPROVAL_GRACE_MS,
            can_prompt,
            auto_allowed,
        })
    }

    #[test]
    fn background_sessions_never_need_you() {
        let s = Signals {
            turn_done: true,
            since: 5.0,
            interactive: false,
            ..busy()
        };
        assert_eq!(classify(&s, 9_999_999.0), (AgentState::Background, 5.0));
    }

    #[test]
    fn your_turn_turns_idle_after_thirty_minutes_and_keeps_the_turns_end() {
        let s = Signals {
            turn_done: true,
            since: 5_000.0,
            ..busy()
        };
        assert_eq!(classify(&s, 1_804_999.0), (AgentState::YourTurn, 5_000.0));
        assert_eq!(classify(&s, 1_805_000.0), (AgentState::Idle, 5_000.0));
    }

    #[test]
    fn a_running_tool_is_only_stuck_after_thirty_minutes() {
        let s = Signals {
            pending: pending(0.0, true, false),
            fresh_child_since: Some(1_000.0),
            ..busy()
        };
        assert_eq!(classify(&s, 1_800_999.0), (AgentState::Working, 1_000.0));
        assert_eq!(classify(&s, 1_801_000.0), (AgentState::Stuck, 1_000.0));
    }

    #[test]
    fn a_stuck_tool_is_silent_since_the_last_thing_it_did() {
        let s = Signals {
            pending: pending(0.0, true, false),
            fresh_child_since: Some(1_000.0),
            last_growth: 60_000.0,
            ..busy()
        };
        assert_eq!(classify(&s, 1_801_000.0), (AgentState::Stuck, 60_000.0));
    }

    #[test]
    fn a_pending_bash_with_no_child_waits_for_approval_after_the_grace() {
        let s = Signals {
            pending: pending(10_000.0, true, false),
            last_growth: 10_000.0,
            ..busy()
        };
        assert_eq!(classify(&s, 12_999.0).0, AgentState::Working);
        assert_eq!(classify(&s, 13_000.0), (AgentState::Approve, 10_000.0));
    }

    #[test]
    fn approval_waits_for_the_calls_own_grace() {
        let s = Signals {
            pending: Some(Pending {
                at: 10_000.0,
                grace: IN_PROCESS_APPROVAL_GRACE_MS,
                can_prompt: true,
                auto_allowed: false,
            }),
            ..busy()
        };
        assert_eq!(classify(&s, 29_999.0).0, AgentState::Working);
        assert_eq!(classify(&s, 30_000.0), (AgentState::Approve, 10_000.0));
    }

    #[test]
    fn auto_allowed_or_non_prompting_tools_never_wait_for_approval() {
        for (can_prompt, auto_allowed) in [(true, true), (false, false), (false, true)] {
            let s = Signals {
                pending: pending(10_000.0, can_prompt, auto_allowed),
                last_growth: 10_000.0,
                ..busy()
            };
            assert_eq!(classify(&s, 60_000.0), (AgentState::Working, 10_000.0));
        }
    }

    #[test]
    fn the_agents_own_word_settles_approval() {
        let waiting = Signals {
            says_waiting: Some(true),
            since: 7_000.0,
            ..busy()
        };
        assert_eq!(classify(&waiting, 8_000.0), (AgentState::Approve, 7_000.0));
        let calling = Signals {
            says_waiting: Some(false),
            pending: pending(0.0, true, false),
            ..busy()
        };
        assert_eq!(classify(&calling, 60_000.0), (AgentState::Working, 0.0));
        let silent = Signals {
            says_waiting: Some(false),
            ..busy()
        };
        assert_eq!(classify(&silent, 300_000.0), (AgentState::Stuck, 0.0));
    }

    #[test]
    fn a_silent_busy_session_is_stuck_after_five_minutes() {
        let s = busy();
        assert_eq!(classify(&s, 299_999.0), (AgentState::Working, 0.0));
        assert_eq!(classify(&s, 300_000.0), (AgentState::Stuck, 0.0));
    }
}
