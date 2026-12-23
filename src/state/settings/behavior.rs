//! Settings rows and change handlers owned by Worker B:
//! General, Online Service, Diagnostics, About (and the P1 host/notification
//! sections routed here by `section_uses_behavior`). Wave 0 stubs keep the
//! routing contract stable for parallel development.
#![allow(dead_code)]

use crate::settings::{SettingChange, SettingRowSpec, SettingsSectionId};
use crate::state::{Action, AppState};

pub fn section_rows(_state: &AppState, _section: SettingsSectionId) -> Vec<SettingRowSpec> {
    // Worker B: implement data-driven rows for the behavior-owned sections.
    Vec::new()
}

pub fn apply_change(_state: &mut AppState, _change: SettingChange) -> Vec<Action> {
    // Worker B: handle changes via `AppState::update_user_settings`.
    Vec::new()
}
