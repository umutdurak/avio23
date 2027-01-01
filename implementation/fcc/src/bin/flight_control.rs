//! The altitude-hold law in a partition of the IMA module.
//!
//! This is the same law that `osavi` runs in a partition of its bare-metal kernel and that the
//! NUCLEO board runs under Sophron; here it has a 3 ms window at 12 ms of a 40 ms major frame, a
//! sampling port instead of a shared variable, and fifteen other partitions on the same aircraft.
//!
//! The law does not know how often it is called: it measures the time since the call before, so a
//! window that runs late makes the integral advance by the time that actually passed. A link that
//! publishes nothing leaves the port invalid, and a law that cannot justify its command returns
//! the elevator to neutral and says that it is stale.

use a653rs::partition;
use a653rs::prelude::PartitionExt;
use a653rs_linux::partition::ApexLogger;
use hil::law::{AltitudeHold, DEFAULT_TARGET_FT, ELEVATOR_LIMIT_DEG, NEUTRAL_ELEVATOR_DEG};
use hil::{LawCommand, PlantState, MODE_NOMINAL, MODE_STALE};
use log::{info, LevelFilter};
use std::time::Instant;

/// The throttle that the demonstration holds. The law of the state of the aircraft is the
/// elevator; the throttle is the part of the flight that the exercise does not control.
const THROTTLE: f32 = 0.5;

fn main() {
    ApexLogger::install_panic_hook();
    ApexLogger::install_logger(LevelFilter::Info).unwrap();
    info!("Starting Flight Control Partition");
    flight_control::Partition.run()
}

#[partition(a653rs_linux::partition::ApexLinuxPartition)]
mod flight_control {
    use super::*;
    use a653rs_postcard::prelude::*;

    #[sampling_in(name = "plant_state", msg_size = "1KB", refresh_period = "80ms")]
    struct PlantStatePort;

    #[sampling_out(name = "law_cmd", msg_size = "1KB")]
    struct LawCmdPort;

    #[start(cold)]
    fn cold_start(mut ctx: start::Context) {
        ctx.create_plant_state_port().unwrap();
        ctx.create_law_cmd_port().unwrap();
        ctx.create_run_app().unwrap().start().unwrap();
    }

    #[start(warm)]
    fn warm_start(ctx: start::Context) {
        cold_start(ctx)
    }

    #[periodic(
        period = "40ms",
        time_capacity = "Infinite",
        stack_size = "100KB",
        base_priority = 10,
        deadline = "Soft"
    )]
    fn run_app(ctx: run_app::Context) {
        info!("Started Flight Control Loop");

        let mut law = AltitudeHold::new();
        let mut last_call = Instant::now();
        let mut state = PlantState::default();
        let mut mode = MODE_STALE;
        let mut elevator = NEUTRAL_ELEVATOR_DEG;
        let mut cycles: u32 = 0;

        loop {
            let now = Instant::now();
            let dt_s = now.duration_since(last_call).as_secs_f32();
            last_call = now;

            // A valid port means that the link published the state in the frame before this one.
            // An invalid one means that no plant has been heard for a refresh period, and a law
            // with no state does not keep a command that it cannot justify.
            match ctx
                .plant_state_port
                .as_ref()
                .unwrap()
                .recv_type::<PlantState>()
            {
                Ok((valid, published)) if valid == a653rs::bindings::Validity::Valid => {
                    state = published;
                    elevator = law.step(state.altitude_ft, state.vs_fpm, DEFAULT_TARGET_FT, dt_s);
                    mode = MODE_NOMINAL;
                }
                _ => {
                    if mode != MODE_STALE {
                        info!("Flight control: no state from the link, the law goes neutral");
                    }
                    law.reset();
                    elevator = NEUTRAL_ELEVATOR_DEG;
                    mode = MODE_STALE;
                }
            }

            let command = LawCommand {
                elevator_deg: elevator.clamp(-ELEVATOR_LIMIT_DEG, ELEVATOR_LIMIT_DEG),
                throttle: THROTTLE,
                mode,
            };
            let _ = ctx.law_cmd_port.as_ref().unwrap().send_type(command);

            if cycles % 25 == 0 {
                info!(
                    "flight_control: alt {:.0} ft, vs {:.0} fpm, target {:.0} ft -> elevator {:.2} deg, integral {:.0}, mode {}",
                    state.altitude_ft, state.vs_fpm, DEFAULT_TARGET_FT, command.elevator_deg,
                    law.integral(), if mode == MODE_NOMINAL { "nominal" } else { "stale" }
                );
            }
            cycles = cycles.wrapping_add(1);
            ctx.periodic_wait().unwrap();
        }
    }
}
