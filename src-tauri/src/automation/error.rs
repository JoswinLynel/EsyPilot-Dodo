//! The typed errors every automation call returns, readable by the person and, later, by the model.
use serde::Serialize;

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", content = "detail")]
pub enum ToolError {
    NotFound(String),
    /// The element changed or went away since it was read, and could not be found again for certain.
    Stale(String),
    Disabled(String),
    Timeout(String),
    AppNotResponding(String),
    /// Not allowed: no permission, or it needs the person's approval.
    Denied(String),
    /// The window runs with higher rights than EsyPilot; it can be neither read nor driven.
    Elevated(String),
    /// The action ran but its effect could not be confirmed.
    Unverified(String),
    /// The person (or another program) brought another window to the front, so input stopped.
    ForegroundChanged(String),
    /// Input that was not EsyPilot's own (the person, or another program) arrived while it typed or clicked, so it stopped.
    PersonActed(String),
    /// EsyPilot could not confirm that its keyboard and mouse watch works, so it did not type or click, or stopped.
    CannotWatch(String),
    PasswordField(String),
    Failed(String),
}

const UIA_E_ELEMENTNOTENABLED: i32 = 0x8004_0200u32 as i32;
const UIA_E_ELEMENTNOTAVAILABLE: i32 = 0x8004_0201u32 as i32;
const UIA_E_TIMEOUT: i32 = 0x8013_1505u32 as i32;
const RPC_E_DISCONNECTED: i32 = 0x8001_0108u32 as i32;
/// HRESULT_FROM_WIN32(ERROR_TIMEOUT): what UI Automation returns when its connection timeout fires.
const WIN32_TIMEOUT: i32 = 0x8007_05B4u32 as i32;

impl From<windows::core::Error> for ToolError {
    fn from(e: windows::core::Error) -> Self {
        match e.code().0 {
            UIA_E_TIMEOUT | WIN32_TIMEOUT => ToolError::AppNotResponding(format!("the app did not answer in time ({e})")),
            UIA_E_ELEMENTNOTAVAILABLE | RPC_E_DISCONNECTED => ToolError::Stale(format!("the element is no longer there ({e})")),
            UIA_E_ELEMENTNOTENABLED => ToolError::Disabled(format!("the control is disabled ({e})")),
            _ => ToolError::Failed(e.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_errors_become_typed_errors() {
        let of = |code: u32| ToolError::from(windows::core::Error::from_hresult(windows::core::HRESULT(code as i32)));
        assert!(matches!(of(0x8007_05B4), ToolError::AppNotResponding(_)));
        assert!(matches!(of(0x8013_1505), ToolError::AppNotResponding(_)));
        assert!(matches!(of(0x8004_0201), ToolError::Stale(_)));
        assert!(matches!(of(0x8004_0200), ToolError::Disabled(_)));
        assert!(matches!(of(0x8000_4005), ToolError::Failed(_)));
    }
}
