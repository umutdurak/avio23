//! `fuel_controller` — the assignment's fourth CPM-F partition.
//!
//! This is the *demo* partition: it runs the reference solution
//! (`assignment/solution`) inside a real ARINC 653 partition, on the same
//! sampling ports a student's configuration declares. It exists so that the
//! last slide of the session is not a laptop test bench but the full stack:
//!
//! ```text
//! cargo test                      # in assignment/starter — the graded part
//! docker compose up               # here — the same logic, in a partition
//! ```
//!
//! ## What the partition does per major frame
//!
//! 1. Read `iom_to_fuel`: the gateway's view of both wing tanks in **kg**.
//! 2. Convert to litres (the unit the assignment works in) and derive the
//!    burn rate from the frame-to-frame change of the total.
//! 3. One `Controller::step` — the same call the offline bench makes.
//! 4. Publish `ctrl_to_iom`: which tank the pump valve draws from, which
//!    tank the fill valve targets, and the refueling indicator.
//!
//! The gateway reads that port next frame and forwards it to the IOM, which
//! prints it in the telemetry block. The partition never touches the network.

use a653rs::partition;
use a653rs::prelude::PartitionExt;
use a653rs_linux::partition::ApexLogger;
use cpm_f::{CpiomFToIom, IomToCpiomF, FUEL_DENSITY_KG_PER_L};
use fuel_controller_solution::{Controller, FuelSensors, Tank, MAJOR_FRAME_S};
use log::{info, LevelFilter};

fn main() {
    ApexLogger::install_panic_hook();
    ApexLogger::install_logger(LevelFilter::Info).unwrap();
    info!("Starting Fuel Controller Partition (assignment reference solution)");
    fuel_controller_partition::Partition.run()
}

/// Wire code for a tank: 0 means "this sender does not report the field".
fn tank_code(tank: Tank) -> u8 {
    match tank {
        Tank::Left => 1,
        Tank::Right => 2,
    }
}

#[partition(a653rs_linux::partition::ApexLinuxPartition)]
mod fuel_controller_partition {
    use super::*;
    use a653rs::bindings::Validity;
    use a653rs_postcard::prelude::*;

    #[sampling_in(name = "iom_to_fuel", msg_size = "1KB", refresh_period = "40ms")]
    struct IomToFuelPort;

    #[sampling_out(name = "ctrl_to_iom", msg_size = "1KB")]
    struct CtrlToIomPort;

    #[start(cold)]
    fn cold_start(mut ctx: start::Context) {
        ctx.create_iom_to_fuel_port().unwrap();
        ctx.create_ctrl_to_iom_port().unwrap();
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
        info!("Started Fuel Controller App");

        let mut controller = Controller::new();
        let mut frame: u32 = 0;
        let mut last_total_kg: Option<f32> = None;

        loop {
            if let Ok((valid, data)) = ctx
                .iom_to_fuel_port
                .as_ref()
                .unwrap()
                .recv_type::<IomToCpiomF>()
            {
                if valid == Validity::Valid {
                    let total_kg = data.left_tank_kg + data.right_tank_kg;

                    // The plant reports mass; the controller thinks in litres.
                    // Burn rate is the frame-to-frame mass loss, converted.
                    let flow_lps = match last_total_kg {
                        Some(previous) => {
                            ((previous - total_kg).max(0.0) / FUEL_DENSITY_KG_PER_L) / MAJOR_FRAME_S
                        }
                        None => 0.0,
                    };
                    last_total_kg = Some(total_kg);

                    let sensors = FuelSensors {
                        left_liters: data.left_tank_kg / FUEL_DENSITY_KG_PER_L,
                        right_liters: data.right_tank_kg / FUEL_DENSITY_KG_PER_L,
                        fuel_flow_lps: flow_lps,
                    };

                    let (actuators, indicators) =
                        controller.step(sensors, frame as f32 * MAJOR_FRAME_S);

                    let cmd = CpiomFToIom {
                        pump_source: tank_code(actuators.pump_source),
                        fill_target: tank_code(actuators.fill_target),
                        refueling_active: actuators.refueling_active,
                        ..Default::default()
                    };
                    ctx.ctrl_to_iom_port
                        .as_ref()
                        .unwrap()
                        .send_type(cmd)
                        .unwrap();

                    // Once per second is plenty for a classroom log.
                    if frame % 25 == 0 {
                        info!(
                            "fuel_controller: pump={:?} fill={:?} left={:.0} L right={:.0} L flow={:.2} L/s tte={:.0} s",
                            actuators.pump_source,
                            actuators.fill_target,
                            sensors.left_liters,
                            sensors.right_liters,
                            sensors.fuel_flow_lps,
                            indicators.time_until_empty_s
                        );
                    }
                }
            }

            frame = frame.wrapping_add(1);
            ctx.periodic_wait().unwrap();
        }
    }
}
