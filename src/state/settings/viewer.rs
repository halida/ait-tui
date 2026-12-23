//! Settings rows and change handlers owned by Worker C:
//! Appearance (non-theme fields), Editor & Viewer, and the read-only Shortcuts
//! section. Wave 0 stubs keep the routing contract stable for parallel work.
#![allow(dead_code)]

use crate::settings::{SettingChange, SettingRowSpec, SettingsSectionId};
use crate::state::{Action, AppState};

pub fn section_rows(_state: &AppState, _section: SettingsSectionId) -> Vec<SettingRowSpec> {
    // Worker C: implement data-driven rows for the viewer-owned sections.
    Vec::new()
}

pub fn apply_change(_state: &mut AppState, _change: SettingChange) -> Vec<Action> {
    // Worker C: handle changes via `AppState::update_user_settings`.
    Vec::new()
}
