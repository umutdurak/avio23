//! The wire of the flight control computer: the plant on one side, the law on the other.
//!
//! This partition owns both ends of the wire that no other partition can see: the datagrams of the
//! workstation that runs the plant, and the AFDX message that carries the state of the aircraft to
//! the IOM. It has no opinion about the law, and it does not know what an elevator is: it decodes
//! a frame, reads the command that the law published, and answers the frame that asked.
//!
//! The geometry is the geometry of the `osavi` kernel demonstration, with a different isolation
//! mechanism underneath: two partitions, one sampling port each way, one exchange per major frame.
//! The command of frame *n* goes out in frame *n + 1*, because the law runs after the link in the
//! schedule — a one-frame delay that is a property of the schedule, not an accident of this code.

use a653rs::partition;
use a653rs::prelude::PartitionExt;
use a653rs_linux::partition::ApexLogger;
use hil::frame::{Frame, LinkStats, FRAME_LEN_MAX, KIND_STATE};
use hil::{LawCommand, PlantState, NO_COMMAND};
use log::{info, warn, LevelFilter};
use std::net::{SocketAddr, ToSocketAddrs, UdpSocket};
use std::time::{Duration, Instant};

/// Where the IOM listens for the state of the plant.
const IOM_ADDR: &str = "172.20.0.2:49000";
/// The address that overrides the one the datagrams come from, when a deployment needs it.
///
/// It has to be a numeric address: a partition runs in a network namespace of its own, where the
/// resolver of the container is not reachable, so a name here would fail at start with nothing to
/// fall back on. The usual case is no override at all: a solicited link answers where the question
/// came from.
const PEER_VARIABLE: &str = "HIL_PEER";

fn main() {
    ApexLogger::install_panic_hook();
    ApexLogger::install_logger(LevelFilter::Info).unwrap();
    info!("Starting HIL Link Partition");
    hil_link::Partition.run()
}

#[partition(a653rs_linux::partition::ApexLinuxPartition)]
mod hil_link {
    use super::*;
    use a653rs_postcard::prelude::*;

    #[sampling_out(name = "plant_state", msg_size = "1KB")]
    struct PlantStatePort;

    // The refresh period is what a653rs uses to report the port invalid; the link reads the
    // message either way, because a law that skipped one activation has still published a command
    // that the plant can hold.
    #[sampling_in(name = "law_cmd", msg_size = "1KB", refresh_period = "80ms")]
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
        info!("Started HIL Link Loop");

        let plant: UdpSocket =
            a653rs_linux::partition::ApexLinuxPartition::get_udp_socket("0.0.0.0:49010")
                .unwrap()
                .expect("Could not get the plant socket from the hypervisor config");
        plant.set_nonblocking(true).unwrap();

        let iom: UdpSocket =
            a653rs_linux::partition::ApexLinuxPartition::get_udp_socket("0.0.0.0:49005")
                .unwrap()
                .expect("Could not get the IOM socket from the hypervisor config");
        iom.set_nonblocking(true).unwrap();

        // The plant of the workstation asks first, so the link learns where it is from the
        // datagram that it receives. A deployment that wants a fixed address sets HIL_PEER to a
        // numeric one.
        let fixed_peer: Option<SocketAddr> = std::env::var(PEER_VARIABLE)
            .ok()
            .and_then(|address| address.parse().ok());
        let mut learned_peer: Option<SocketAddr> = None;
        if std::env::var(PEER_VARIABLE).is_ok() && fixed_peer.is_none() {
            warn!(
                "HIL link: {PEER_VARIABLE} is not a numeric address; answering where the frames come from instead"
            );
        }
        info!("HIL link: waiting for the plant to speak first");

        let mut buffer = [0u8; FRAME_LEN_MAX];
        let mut stats = LinkStats::new();
        let mut state = PlantState::default();
        let mut command = NO_COMMAND;
        let mut seq: u32 = 0;
        let started = Instant::now();
        let mut last_report = Instant::now();
        let mut reported_frames = 0u64;
        let mut silence_announced = false;
        let mut sent: u64 = 0;

        loop {
            // 1. Everything the plant said since the last frame. A datagram is whole or it is not
            // a frame, so nothing is held over between frames.
            let mut heard = 0u32;
            loop {
                match plant.recv_from(&mut buffer) {
                    Ok((size, from)) => {
                        if fixed_peer.is_none() && learned_peer.is_none() {
                            info!("HIL link: the plant is at {from}");
                        }
                        if fixed_peer.is_none() {
                            learned_peer = Some(from);
                        }
                        if let Some(frame) = stats.on_datagram(&buffer[..size]) {
                            match PlantState::from_frame(&frame) {
                                Some(decoded) => {
                                    state = decoded;
                                    heard = heard.saturating_add(1);
                                }
                                None => warn!(
                                    "HIL link: a frame of {} signals is not a plant state",
                                    frame.count
                                ),
                            }
                        }
                    }
                    Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                    Err(e) => {
                        warn!("HIL link: cannot read the plant socket: {e}");
                        break;
                    }
                }
            }

            if heard > 0 {
                // 2. The state goes two ways: through a sampling port to the law in this node, and
                // over AFDX to the IOM, which is what every other domain of the module senses.
                let _ = ctx.plant_state_port.as_ref().unwrap().send_type(state);
                if let Ok(bytes) = postcard::to_allocvec(&state) {
                    if let Err(e) = iom.send_to(&bytes, IOM_ADDR) {
                        warn!("HIL link: cannot send the state to the IOM: {e}");
                    }
                }
            }

            // 3. One answer for one request: the command that the law published in the frame
            // before this one. Every datagram that was heard is answered, including the first ones
            // of a boot, before the law has run: a target that goes quiet is indistinguishable
            // from a dead link to the plant, and the law is the one that says, in the mode it
            // publishes, that its command is stale. The validity of the port is deliberately not
            // consulted — a law that skips one activation has still published a command that the
            // plant can hold, and the next frame carries the newer one.
            //
            // Two requests can land in one window when the clocks of the two ends drift apart, so
            // the link answers each of them instead of dropping one answer per cycle.
            if let Ok((_validity, published)) =
                ctx.law_cmd_port.as_ref().unwrap().recv_type::<LawCommand>()
            {
                command = published;
            }
            if heard > 0 {
                if let Some(peer) = fixed_peer.or(learned_peer) {
                    for _ in 0..heard {
                        let mut frame = Frame::new(KIND_STATE);
                        frame.seq = seq;
                        seq = seq.wrapping_add(1);
                        frame.t_us = started.elapsed().as_micros() as u32;
                        command.push_into(&mut frame);
                        let mut out = [0u8; FRAME_LEN_MAX];
                        if let Some(length) = frame.encode(&mut out) {
                            match plant.send_to(&out[..length], peer) {
                                Ok(_) => sent = sent.wrapping_add(1),
                                Err(e) => warn!("HIL link: cannot answer the plant: {e}"),
                            }
                        }
                    }
                }
            }

            // 4. Once a second, the health of the wire. The frame counters are the evidence that
            // the loop is running at the rate of the schedule and not skipping frames.
            if last_report.elapsed() >= Duration::from_secs(1) {
                last_report = Instant::now();
                let age = stats
                    .age()
                    .map(|age| format!("{:.2} s", age.as_secs_f32()))
                    .unwrap_or_else(|| "never".to_string());
                info!(
                    "HIL link: {} frames in, {sent} out, {} errors, {} gaps, last {age}; alt {:.0} ft, ias {:.1} kt",
                    stats.frames,
                    stats.crc_errors,
                    stats.gaps,
                    state.altitude_ft,
                    state.ias_kt
                );
                // A stack that runs without a plant is the normal case of the
                // classroom, so silence is announced once and then counted.
                if stats.frames == reported_frames {
                    if !silence_announced {
                        if stats.frames == 0 {
                            info!("HIL link: no plant yet, waiting for a frame");
                        } else {
                            warn!("HIL link: the plant has said nothing for a second");
                        }
                        silence_announced = true;
                    }
                } else {
                    silence_announced = false;
                }
                reported_frames = stats.frames;
            }

            ctx.periodic_wait().unwrap();
        }
    }
}
