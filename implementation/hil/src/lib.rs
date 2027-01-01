//! The aircraft side of the course's hardware-in-the-loop link.
//!
//! The same plant, the same frame and the same law that fly against the `osavi` kernel and the
//! NUCLEO board also fly against this IMA platform, in the partitions of `fcc_node`. What changes
//! is only how much system sits under them: here the law has a window in a 40 ms major frame, a
//! sampling port instead of a shared variable, and a neighbour partition that owns the wire.
//!
//! Two pieces are copies, because the course repositories are three checkouts and a module must
//! build from one of them:
//!
//! * [`frame`] is the codec of `avio-hil/proto`, byte for byte, held there and here by the same
//!   reference vector;
//! * [`law`] is the altitude-hold law of `osavi`'s control partition (`src/hil/law.rs`).
//!
//! The copies are deliberate and tested, not drift: a change to the frame or to the law belongs in
//! every copy in the same commit.

pub mod frame;
pub mod law;

use serde::{Deserialize, Serialize};

/// The state of the plant, as one partition hands it to another.
///
/// It is the four signals of the frame in a named message, so that the rest of the module reads
/// `state.ias_kt` and not `values[3]`.
#[derive(Serialize, Deserialize, Debug, Default, Clone, Copy, PartialEq)]
pub struct PlantState {
    /// The altitude, in feet.
    pub altitude_ft: f32,
    /// The vertical speed, in feet per minute.
    pub vs_fpm: f32,
    /// The pitch angle, in degrees.
    pub pitch_deg: f32,
    /// The indicated airspeed, in knots.
    pub ias_kt: f32,
}

impl PlantState {
    /// Reads the four signals of a plant frame, in the order of the link.
    pub fn from_frame(frame: &frame::Frame) -> Option<PlantState> {
        let values = frame.signals();
        if values.len() != 4 {
            return None;
        }
        Some(PlantState {
            altitude_ft: values[0],
            vs_fpm: values[1],
            pitch_deg: values[2],
            ias_kt: values[3],
        })
    }

    /// Writes the four signals into a frame of the link.
    pub fn push_into(&self, frame: &mut frame::Frame) {
        for value in [self.altitude_ft, self.vs_fpm, self.pitch_deg, self.ias_kt] {
            frame.push(value);
        }
    }
}

/// The command of the law, as the link sends it to the plant.
#[derive(Serialize, Deserialize, Debug, Default, Clone, Copy, PartialEq)]
pub struct LawCommand {
    /// The elevator command, in degrees. Positive pitches the nose up.
    pub elevator_deg: f32,
    /// The throttle command, between zero and one.
    pub throttle: f32,
    /// The mode of the law: [`MODE_NOMINAL`] or [`MODE_STALE`].
    pub mode: f32,
}

/// The mode of a law that holds the altitude that it was given.
pub const MODE_NOMINAL: f32 = 0.0;
/// The mode of a law that has stopped receiving a plant and is flying a fixed command.
pub const MODE_STALE: f32 = 1.0;

/// The command that a link carries before the law has ever published one.
///
/// It is not a failure of the wire: the link answers every frame it hears, so the first answers of a
/// boot carry this, and a plant that has never been told a command must not be told that one is
/// nominal.
pub const NO_COMMAND: LawCommand = LawCommand {
    elevator_deg: law::NEUTRAL_ELEVATOR_DEG,
    throttle: 0.0,
    mode: MODE_STALE,
};

impl LawCommand {
    /// Reads the three signals of a command frame, in the order of the link.
    pub fn from_frame(frame: &frame::Frame) -> Option<LawCommand> {
        let values = frame.signals();
        if values.len() != 3 {
            return None;
        }
        Some(LawCommand {
            elevator_deg: values[0],
            throttle: values[1],
            mode: values[2],
        })
    }

    /// Writes the three signals into a frame of the link.
    pub fn push_into(&self, frame: &mut frame::Frame) {
        for value in [self.elevator_deg, self.throttle, self.mode] {
            frame.push(value);
        }
    }
}
