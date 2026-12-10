//! The machine's own state (R4 of `docs/prd/live-companion.md`): whether the
//! Mac is saving power or its display is asleep. Read from the system each time
//! the buffer needs it — never stored in settings, so the answer cannot drift
//! from what the Mac is actually doing.
//!
//! The buffer is what decides what the states mean (`LivePower`, in
//! `live_context.rs`); this module only reads them.

use crate::live_context::LivePower;

/// What the machine is in right now. A sleeping display wins over low power: it
/// is the stronger reason there is no screen left to capture.
#[cfg(target_os = "macos")]
pub fn current() -> LivePower {
    if core_graphics::display::CGDisplay::main().is_asleep() {
        return LivePower::Asleep;
    }
    if low_power_mode() {
        return LivePower::LowPower;
    }
    LivePower::Normal
}

/// macOS Low Power Mode (`NSProcessInfo.isLowPowerModeEnabled`, 10.15+). False
/// while the person has the setting off, which is macOS's default.
#[cfg(target_os = "macos")]
fn low_power_mode() -> bool {
    objc2_foundation::NSProcessInfo::processInfo().isLowPowerModeEnabled()
}

/// No state this build can read: the buffer runs.
#[cfg(not(target_os = "macos"))]
pub fn current() -> LivePower {
    LivePower::Normal
}
