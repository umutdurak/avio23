//! Reference solution for the Avio23 fuel-management assignment.
//!
//! This crate exists for one purpose: to run the assignment's controller
//! inside a real ARINC 653 partition on the full Avio23 stack, without
//! touching the student starter kit.
//!
//! The starter kit (`../starter`) is where students work. Its
//! `src/controller.rs` contains the `TODO(student)` bodies. This crate holds
//! a *solved* copy of that same file, and re-exports the plant-facing types
//! from the starter so there is exactly one definition of each.
//!
//! ## Demo a student's submission
//!
//! ```text
//! cp path/to/student/src/controller.rs assignment/solution/src/controller.rs
//! cd ../.. && docker compose build builder && docker compose up
//! ```
//!
//! `controller.rs` uses only `crate::{FuelSensors, FuelActuators,
//! FuelIndicators, Tank}` and the two constants, all re-exported below, so a
//! student file compiles here unchanged.
//!
//! The live partition that runs [`Controller`] is
//! `implementation/cpm_f/src/bin/fuel_controller.rs`.

pub mod controller;

pub use controller::{select_fill_tank, select_source_tank, Controller};
pub use fuel_controller_starter::{
    FuelActuators, FuelIndicators, FuelParameters, FuelSensors, Tank, IMBALANCE_LIMIT_L,
    MAJOR_FRAME_S, VALVE_COOLDOWN_S,
};
pub use fuel_controller_starter::scenario;

/// Let the starter's scenario runner replay this controller, so the reference
/// solution is graded by exactly the same scenarios as a student submission.
impl fuel_controller_starter::Control for Controller {
    fn step(&mut self, sensors: FuelSensors, t_s: f32) -> (FuelActuators, FuelIndicators) {
        Controller::step(self, sensors, t_s)
    }

    fn current_source(&self) -> Tank {
        Controller::current_source(self)
    }
}
