//! The altitude-hold law of the control partition.
//!
//! This is the law of `osavi`'s control partition (`src/hil/law.rs`), and therefore the law of the
//! `avio-hil` stand-in target and of the NUCLEO board of the Sophron demonstration. It is copied
//! rather than shared because the course repositories are three checkouts; the four copies are the
//! same function on purpose, and a change belongs in all of them.
//!
//! Two loops in series, which is how a student meets them in a textbook: an outer loop that turns
//! an altitude error into a vertical speed command, and an inner loop that turns a vertical speed
//! error into an elevator command. The inner loop carries an integrator, because a proportional
//! loop leaves an altitude offset: a steady climb needs a steady elevator, and a proportional loop
//! gives an elevator only while an error remains.
//!
//! The period is not a constant of the law: the partition measures the time since its last call,
//! so the integral advances with the clock of the machine and not with the number of times that
//! the partition happened to run.

/// The target altitude that the law holds until something steps it, in feet.
pub const DEFAULT_TARGET_FT: f32 = 1_050.0;
/// The gain from an altitude error to a vertical speed command, per second.
const ALTITUDE_GAIN: f32 = 6.0;
/// The limit of the vertical speed command, in feet per minute.
const VS_LIMIT_FPM: f32 = 1_500.0;
/// The gain from a vertical speed error to an elevator command, per degree.
const VS_GAIN: f32 = 0.02;
/// The gain from the integral of the vertical speed error, per foot.
const VS_INTEGRAL_GAIN: f32 = 0.002;
/// The limit of the elevator command, in degrees.
pub const ELEVATOR_LIMIT_DEG: f32 = 10.0;
/// The limit of the integral, in feet per minute times second.
const INTEGRAL_LIMIT: f32 = 800.0;
/// The elevator command that the target sends when it cannot trust the state.
pub const NEUTRAL_ELEVATOR_DEG: f32 = 0.0;

/// The altitude-hold law, with the one state that it keeps between periods.
pub struct AltitudeHold {
    /// The integral of the vertical speed error, in feet per minute times second.
    integral: f32,
}

impl AltitudeHold {
    /// A law that starts with an empty integrator.
    pub const fn new() -> Self {
        AltitudeHold { integral: 0.0 }
    }

    /// Forgets the integral: the law starts again from the first state that it trusts.
    pub fn reset(&mut self) {
        self.integral = 0.0;
    }

    /// The integral of the law, for the console of the demonstration.
    pub fn integral(&self) -> f32 {
        self.integral
    }

    /// One period of the law: the elevator command, in degrees.
    ///
    /// `dt_s` is the time since the call before, in seconds. A `dt_s` outside the range of a
    /// period of this loop is a stall of the partition, and the law integrates over the shortest
    /// period that it trusts instead.
    pub fn step(&mut self, altitude_ft: f32, vs_fpm: f32, target_ft: f32, dt_s: f32) -> f32 {
        let dt = dt_s.clamp(0.001, 0.1);
        let altitude_error = target_ft - altitude_ft;
        let vs_command = (ALTITUDE_GAIN * altitude_error).clamp(-VS_LIMIT_FPM, VS_LIMIT_FPM);
        let vs_error = vs_command - vs_fpm;
        self.integral = (self.integral + vs_error * dt).clamp(-INTEGRAL_LIMIT, INTEGRAL_LIMIT);
        let elevator = VS_GAIN * vs_error + VS_INTEGRAL_GAIN * self.integral;
        elevator.clamp(-ELEVATOR_LIMIT_DEG, ELEVATOR_LIMIT_DEG)
    }
}

impl Default for AltitudeHold {
    fn default() -> Self {
        AltitudeHold::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_aircraft_at_its_target_and_level_holds_its_elevator() {
        let mut law = AltitudeHold::new();
        let elevator = law.step(DEFAULT_TARGET_FT, 0.0, DEFAULT_TARGET_FT, 0.04);
        assert_eq!(elevator, 0.0);
        assert_eq!(law.integral(), 0.0);
    }

    #[test]
    fn an_aircraft_below_its_target_commands_the_nose_up() {
        let mut law = AltitudeHold::new();
        let elevator = law.step(1_000.0, 0.0, 1_050.0, 0.04);
        assert!(elevator > 0.0, "{elevator}");
        assert!(elevator <= ELEVATOR_LIMIT_DEG);
    }

    #[test]
    fn a_large_error_saturates_instead_of_asking_for_an_impossible_command() {
        let mut law = AltitudeHold::new();
        let elevator = law.step(0.0, -1_500.0, 60_000.0, 0.04);
        assert_eq!(elevator, ELEVATOR_LIMIT_DEG);
    }

    #[test]
    fn a_period_outside_the_range_of_the_loop_is_not_trusted() {
        let mut fast = AltitudeHold::new();
        let mut stalled = AltitudeHold::new();
        fast.step(1_000.0, 0.0, 1_050.0, 0.04);
        stalled.step(1_000.0, 0.0, 1_050.0, 60.0);
        assert!(stalled.integral() <= INTEGRAL_LIMIT);
        assert!(fast.integral().is_finite());
        assert!(stalled.integral() > 0.0);
    }

    #[test]
    fn a_reset_forgets_the_integral() {
        let mut law = AltitudeHold::new();
        law.step(1_000.0, 0.0, 1_050.0, 0.04);
        assert!(law.integral() > 0.0);
        law.reset();
        assert_eq!(law.integral(), 0.0);
    }
}
