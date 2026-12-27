use crate::tools::PermissionLevel;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PermissionDecision {
    Allow,

    Ask,
    Deny {
        reason: String,
    },
}

#[derive(Debug, Clone, Default)]
pub struct PermissionGate {

    pub deny_ask_without_ui: bool,
}

impl PermissionGate {
    pub fn phase4_default() -> Self {
        Self {
            deny_ask_without_ui: true,
        }
    }

    pub fn phase5_default() -> Self {
        Self {
            deny_ask_without_ui: false,
        }
    }

    pub fn phase13_default() -> Self {
        Self::phase5_default()
    }

    pub fn check(&self, level: PermissionLevel, tool_name: &str) -> PermissionDecision {
        match level {
            PermissionLevel::Safe => PermissionDecision::Allow,
            PermissionLevel::Ask => {
                if self.deny_ask_without_ui {
                    PermissionDecision::Deny {
                        reason: format!(
                            "tool `{tool_name}` requires confirmation (Ask) — UI arrives later"
                        ),
                    }
                } else {
                    PermissionDecision::Ask
                }
            }
            PermissionLevel::Dangerous => PermissionDecision::Deny {
                reason: format!(
                    "tool `{tool_name}` is classified Dangerous and is blocked by default"
                ),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_allowed() {
        let gate = PermissionGate::phase5_default();
        assert_eq!(
            gate.check(PermissionLevel::Safe, "echo"),
            PermissionDecision::Allow
        );
    }

    #[test]
    fn ask_prompts_in_phase5() {
        let gate = PermissionGate::phase5_default();
        assert_eq!(
            gate.check(PermissionLevel::Ask, "write_file"),
            PermissionDecision::Ask
        );
    }

    #[test]
    fn ask_denied_without_ui() {
        let gate = PermissionGate::phase4_default();
        assert!(matches!(
            gate.check(PermissionLevel::Ask, "rm"),
            PermissionDecision::Deny { .. }
        ));
    }

    #[test]
    fn dangerous_blocked() {
        let gate = PermissionGate::phase5_default();
        assert!(matches!(
            gate.check(PermissionLevel::Dangerous, "shell"),
            PermissionDecision::Deny { .. }
        ));
    }
}
