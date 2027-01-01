//! The reference solution must pass the same scenarios the tutor grades with.
//!
//! Run from this directory:
//!
//! ```text
//! cargo test --release -- --nocapture
//! ```

use fuel_controller_solution::scenario::{self, Scenario};
use fuel_controller_solution::Controller;

fn replay(name: &'static str, scenario: &Scenario) -> scenario::ScenarioResult {
    let r = scenario::run_with(scenario, &mut Controller::new(), false, false);
    println!(
        "scenario '{}' — {} violation(s), {} switch(es), final L/R = {:.1}/{:.1}",
        name,
        r.violations.len(),
        r.switch_count,
        r.final_left,
        r.final_right
    );
    for v in r.violations.iter().take(5) {
        println!("  {}", v);
    }
    r
}

#[test]
fn symmetric_burn_stays_in_balance() {
    let r = replay("symmetric_burn", &Scenario::symmetric_burn());
    assert!(r.passed(), "symmetric burn must pass");
}

#[test]
fn asymmetric_start_stays_in_balance() {
    let r = replay("asymmetric_start", &Scenario::asymmetric_start());
    assert!(r.passed(), "asymmetric start must pass");
}

#[test]
fn noisy_sensors_stay_in_balance() {
    let r = replay("noisy_sensors", &Scenario::noisy_sensors());
    assert!(r.passed(), "noisy sensors must pass");
}

#[test]
fn valve_does_not_chatter() {
    // Bonus 1 asks for fewer than 60 switches over a 600 s scenario.
    let r = replay("symmetric_burn", &Scenario::symmetric_burn());
    assert!(
        r.switch_count < 60,
        "hysteresis: {} switches is chatter",
        r.switch_count
    );
}
