//! Fuel controller — reference solution.
//!
//! This is the *solved* twin of `assignment/starter/src/controller.rs`. It is
//! what the tutor runs inside the live `fuel_controller` partition, and it is
//! the file to overwrite when demoing a student submission.
//!
//! # The idea in one paragraph
//!
//! The plant burns fuel only from the tank the pump valve is connected to. So
//! burning the **fuller** tank closes an imbalance and burning the emptier one
//! opens it. The controller therefore drains one tank until the gap reaches the
//! 10 L limit (a little short of it, to leave margin), then switches to the
//! other tank, which is now the fuller one — and the gap closes again. The
//! result is a slow bang-bang oscillation between roughly −9 L and +9 L, with
//! the 0.8 s cooldown preventing chatter near the limit.

use crate::{FuelActuators, FuelIndicators, FuelSensors, Tank};

/// How close to the empty mark a tank has to be before the controller stops
/// caring about balance and simply keeps the engine fed.
const EMPTY_L: f32 = 0.5;

/// Switch this far *before* the limit, so sensor noise and a frame of latency
/// cannot push the true imbalance over 10 L.
const DEADBAND_L: f32 = 1.0;

/// Holds the controller's state between frames.
///
/// Avio23 invokes `step` every 40 ms (one major frame). The state struct
/// remembers which tank the valve is currently connected to and when it
/// last switched, so your `select_source_tank` function gets the
/// `seconds_since_switch` value pre-computed.
pub struct Controller {
    current_source: Tank,
    current_fill: Tank,
    last_switch_time_s: f32,
    refueling: bool,
}

impl Default for Controller {
    fn default() -> Self {
        Self::new()
    }
}

impl Controller {
    pub fn new() -> Self {
        Self {
            current_source: Tank::Left,
            current_fill: Tank::Right,
            last_switch_time_s: f32::NEG_INFINITY,
            refueling: false,
        }
    }

    /// One control tick. Reads sensors, decides actuator state,
    /// computes indicators. Called every 40 ms by the test bench
    /// and by the real `fuel_controller` partition.
    pub fn step(&mut self, sensors: FuelSensors, t_s: f32) -> (FuelActuators, FuelIndicators) {
        let seconds_since_switch = if self.last_switch_time_s.is_finite() {
            t_s - self.last_switch_time_s
        } else {
            f32::INFINITY
        };

        let new_source = select_source_tank(
            sensors.left_liters,
            sensors.right_liters,
            self.current_source,
            seconds_since_switch,
        );

        if new_source != self.current_source {
            self.current_source = new_source;
            self.last_switch_time_s = t_s;
        }

        let new_fill = select_fill_tank(
            sensors.left_liters,
            sensors.right_liters,
            self.current_fill,
            seconds_since_switch,
        );
        self.current_fill = new_fill;

        let actuators = FuelActuators {
            pump_source: self.current_source,
            fill_target: self.current_fill,
            refueling_active: self.refueling,
        };

        let total = sensors.left_liters.max(0.0) + sensors.right_liters.max(0.0);
        let time_until_empty_s = if sensors.fuel_flow_lps > 1e-3 {
            total / sensors.fuel_flow_lps
        } else {
            f32::INFINITY
        };
        let indicators = FuelIndicators {
            total_fuel_liters: total,
            time_until_empty_s,
        };

        (actuators, indicators)
    }

    /// Test-bench / refueling control hook. Not part of the student task.
    pub fn set_refueling(&mut self, on: bool) {
        self.refueling = on;
    }

    /// Read-only accessor for tests.
    pub fn current_source(&self) -> Tank {
        self.current_source
    }
}

// ============================================================
//                     STUDENT FUNCTIONS
// ============================================================

/// Decide which tank the fuel pump valve should draw from on this tick.
///
/// # Inputs
/// - `left_liters`           — current fuel quantity, left tank
/// - `right_liters`          — current fuel quantity, right tank
/// - `current_source`        — tank the valve is connected to right now
/// - `seconds_since_switch`  — elapsed time since the last valve change
///                              (`f32::INFINITY` on the very first call)
///
/// # Requirements (from the assignment spec)
/// 1. `|left_liters - right_liters|` must stay ≤ 10.0 L at all times.
/// 2. You **must not** switch tanks unless `seconds_since_switch >= 0.8`.
/// 3. When one tank is empty, draw from the other regardless of the
///    imbalance constraint (engine starvation > balance).
///
/// This function is invoked every 40 ms (one major frame).
pub fn select_source_tank(
    left_liters: f32,
    right_liters: f32,
    current_source: Tank,
    seconds_since_switch: f32,
) -> Tank {
    // NaN from a failed sensor must never panic or stall the valve: fall back
    // to the tank we are already drawing from.
    if left_liters.is_nan() || right_liters.is_nan() {
        return current_source;
    }

    // Requirement 3: starvation outranks balance. If the tank we are on is
    // dry, move — the cooldown does not apply to a dry tank.
    match current_source {
        Tank::Left if left_liters <= EMPTY_L && right_liters > EMPTY_L => return Tank::Right,
        Tank::Right if right_liters <= EMPTY_L && left_liters > EMPTY_L => return Tank::Left,
        _ => {}
    }

    // Requirement 2: no valve movement inside the cooldown window.
    if seconds_since_switch < crate::VALVE_COOLDOWN_S {
        return current_source;
    }

    // Requirement 1: burn the fuller tank once the band is nearly used up.
    // Sign check: drawing from Left makes `left - right` fall, so Left is the
    // side that needs relief when the imbalance reaches the negative limit.
    let imbalance = left_liters - right_liters;
    match current_source {
        Tank::Left if imbalance <= -(crate::IMBALANCE_LIMIT_L - DEADBAND_L) => Tank::Right,
        Tank::Right if imbalance >= crate::IMBALANCE_LIMIT_L - DEADBAND_L => Tank::Left,
        _ => current_source,
    }
}

/// (Bonus) Decide which tank the fill valve should route refuel into.
///
/// Same signature shape as `select_source_tank`. Only graded if you tackle
/// Bonus 2. Refuel adds fuel instead of removing it, so the filler goes to
/// the *emptier* tank to close the gap.
pub fn select_fill_tank(
    left_liters: f32,
    right_liters: f32,
    current_target: Tank,
    seconds_since_switch: f32,
) -> Tank {
    if left_liters.is_nan() || right_liters.is_nan() {
        return current_target;
    }
    if seconds_since_switch < crate::VALVE_COOLDOWN_S {
        return current_target;
    }

    match current_target {
        Tank::Left if right_liters < left_liters - DEADBAND_L => Tank::Right,
        Tank::Right if left_liters < right_liters - DEADBAND_L => Tank::Left,
        _ => current_target,
    }
}

// ============================================================
//                          TESTS
// ============================================================
// `cargo test` from this directory. The full scenario replay lives in the
// starter kit (`../starter/tests/grader.rs`) and is what the tutor grades with.

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn balanced_tanks_do_not_force_a_switch() {
        assert_eq!(
            select_source_tank(250.0, 250.0, Tank::Left, 0.1),
            Tank::Left
        );
    }

    #[test]
    fn empty_left_must_use_right() {
        assert_eq!(
            select_source_tank(0.0, 200.0, Tank::Left, f32::INFINITY),
            Tank::Right,
            "controller must abandon an empty tank"
        );
    }

    #[test]
    fn empty_tank_overrides_the_cooldown() {
        assert_eq!(
            select_source_tank(0.0, 200.0, Tank::Left, 0.0),
            Tank::Right,
            "a dry tank must beat the 0.8 s cooldown"
        );
    }

    #[test]
    fn fullness_switch_waits_for_the_limit() {
        // 5 L apart is inside the band: hold position.
        assert_eq!(
            select_source_tank(245.0, 250.0, Tank::Left, 100.0),
            Tank::Left
        );
        // 9 L below the other tank while drawing from the left: switch.
        assert_eq!(
            select_source_tank(241.0, 250.0, Tank::Left, 100.0),
            Tank::Right
        );
    }

    #[test]
    fn switch_direction_follows_the_source_tank() {
        // Drawing from the right tank makes `left - right` rise, so the
        // switch happens on the positive side.
        assert_eq!(
            select_source_tank(250.0, 241.0, Tank::Right, 100.0),
            Tank::Left
        );
        // ... and the mirror image must not switch.
        assert_eq!(
            select_source_tank(241.0, 250.0, Tank::Right, 100.0),
            Tank::Right
        );
    }

    #[test]
    fn nan_readings_hold_the_valve() {
        assert_eq!(
            select_source_tank(f32::NAN, 250.0, Tank::Left, 100.0),
            Tank::Left
        );
        assert_eq!(
            select_source_tank(250.0, f32::NAN, Tank::Right, 100.0),
            Tank::Right
        );
    }

    #[test]
    fn refuel_goes_to_the_emptier_tank() {
        assert_eq!(
            select_fill_tank(200.0, 250.0, Tank::Right, 100.0),
            Tank::Left
        );
        assert_eq!(
            select_fill_tank(250.0, 250.0, Tank::Right, 100.0),
            Tank::Right
        );
    }
}
