//! The frame of the hardware-in-the-loop link, byte for byte the frame of `avio-hil` and `r-sim`.
//!
//! This is a copy of the codec of `avio-hil/proto` (MIT), not a dependency: a module builds from
//! a single checkout and the course repository stays standalone. The reference vector in
//! `the_layout_matches_the_reference_bytes` is the vector of that repository, so the copies cannot
//! drift apart in silence.
//!
//! ```text
//!  0  u8  0xA6   magic
//!  1  u8  0x53   magic
//!  2  u8  1      version
//!  3  u8  kind   1 = state, other values are reserved
//!  4  u32 seq    sender's frame counter, modulo 2^32
//!  8  u32 t_us   sender's time in microseconds
//! 12  u8  count  signals, at most 32
//! 13  u8  0      reserved
//! 14  4*count   f32 signals, little-endian
//! ..  u16 flags  reserved, 0
//! ..  u16 crc    CRC-16/CCITT-FALSE over every byte before it
//! ```
//!
//! One datagram carries one whole frame, so a read of the link is a read of a datagram: nothing
//! here holds bytes over from one read to the next.

use std::collections::VecDeque;
use std::time::Instant;

/// The first magic byte of a frame.
pub const MAGIC_0: u8 = 0xA6;
/// The second magic byte of a frame.
pub const MAGIC_1: u8 = 0x53;
/// The version of the layout of a frame.
pub const VERSION: u8 = 1;
/// The kind of a frame that carries a state.
pub const KIND_STATE: u8 = 1;
/// The most signals that a frame carries.
pub const MAX_SIGNALS: usize = 32;
/// The length of the header of a frame.
pub const HEADER_LEN: usize = 14;
/// The length of the longest frame.
pub const FRAME_LEN_MAX: usize = HEADER_LEN + 4 * MAX_SIGNALS + 4;

/// Gives the length of a frame of `count` signals.
pub const fn frame_len(count: usize) -> usize {
    HEADER_LEN + 4 * count + 4
}

/// Gives the CRC-16/CCITT-FALSE of `bytes`, which is the CRC of the link.
pub fn crc16(bytes: &[u8]) -> u16 {
    let mut crc: u16 = 0xFFFF;
    for byte in bytes {
        crc ^= u16::from(*byte) << 8;
        let mut bit = 0;
        while bit < 8 {
            crc = if crc & 0x8000 != 0 {
                (crc << 1) ^ 0x1021
            } else {
                crc << 1
            };
            bit += 1;
        }
    }
    crc
}

/// A state that a frame carries.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    /// The sender's frame counter.
    pub seq: u32,
    /// The sender's time in microseconds.
    pub t_us: u32,
    /// The kind of the frame.
    pub kind: u8,
    /// The reserved flags of the frame.
    pub flags: u16,
    /// The number of signals in `values`.
    pub count: u8,
    /// The signals of the frame, in the order of the configuration.
    pub values: [f32; MAX_SIGNALS],
}

impl Frame {
    /// Gives the kind of `kind` with no signal.
    pub const fn new(kind: u8) -> Frame {
        Frame {
            seq: 0,
            t_us: 0,
            kind,
            flags: 0,
            count: 0,
            values: [0.0; MAX_SIGNALS],
        }
    }

    /// Gives the signals of the frame.
    pub fn signals(&self) -> &[f32] {
        &self.values[..usize::from(self.count)]
    }

    /// Gives the signals of the frame for change.
    pub fn signals_mut(&mut self) -> &mut [f32] {
        let count = usize::from(self.count);
        &mut self.values[..count]
    }

    /// Appends a signal, and tells whether the frame had room for it.
    pub fn push(&mut self, value: f32) -> bool {
        if usize::from(self.count) == MAX_SIGNALS {
            return false;
        }
        self.values[usize::from(self.count)] = value;
        self.count += 1;
        true
    }

    /// Writes the bytes of the frame into `out`, and gives their length.
    ///
    /// Gives `None` when `out` is too short for the frame.
    pub fn encode(&self, out: &mut [u8]) -> Option<usize> {
        let count = usize::from(self.count);
        let length = frame_len(count);
        if count > MAX_SIGNALS || out.len() < length {
            return None;
        }
        out[0] = MAGIC_0;
        out[1] = MAGIC_1;
        out[2] = VERSION;
        out[3] = self.kind;
        out[4..8].copy_from_slice(&self.seq.to_le_bytes());
        out[8..12].copy_from_slice(&self.t_us.to_le_bytes());
        out[12] = self.count;
        out[13] = 0;
        for index in 0..count {
            let at = HEADER_LEN + 4 * index;
            out[at..at + 4].copy_from_slice(&self.values[index].to_le_bytes());
        }
        let flags_at = HEADER_LEN + 4 * count;
        out[flags_at..flags_at + 2].copy_from_slice(&self.flags.to_le_bytes());
        let crc_at = flags_at + 2;
        let crc = crc16(&out[..crc_at]);
        out[crc_at..crc_at + 2].copy_from_slice(&crc.to_le_bytes());
        Some(length)
    }

    /// Reads the frame of `bytes`, when they hold exactly one whole frame and the CRC holds.
    pub fn decode(bytes: &[u8]) -> Option<Frame> {
        if bytes.len() < HEADER_LEN + 4 {
            return None;
        }
        if bytes[0] != MAGIC_0 || bytes[1] != MAGIC_1 || bytes[2] != VERSION {
            return None;
        }
        let count = usize::from(bytes[12]);
        if count > MAX_SIGNALS || bytes.len() != frame_len(count) {
            return None;
        }
        let crc_at = bytes.len() - 2;
        let expected = u16::from_le_bytes([bytes[crc_at], bytes[crc_at + 1]]);
        if crc16(&bytes[..crc_at]) != expected {
            return None;
        }
        let mut frame = Frame::new(bytes[3]);
        frame.seq = u32::from_le_bytes(bytes[4..8].try_into().ok()?);
        frame.t_us = u32::from_le_bytes(bytes[8..12].try_into().ok()?);
        frame.count = bytes[12];
        let flags_at = crc_at - 2;
        frame.flags = u16::from_le_bytes([bytes[flags_at], bytes[flags_at + 1]]);
        for (index, slot) in frame.values.iter_mut().take(count).enumerate() {
            let at = HEADER_LEN + 4 * index;
            *slot = f32::from_le_bytes(bytes[at..at + 4].try_into().ok()?);
        }
        Some(frame)
    }
}

/// Counts the frames and the faults of a link that carries one frame per datagram.
///
/// It is not a stream decoder on purpose: a datagram is whole or it is not a frame, so nothing is
/// held over and a fault costs the datagram that carried it. That is the difference between this
/// link and the serial one of the board, and it is worth the few lines.
#[derive(Debug, Default)]
pub struct LinkStats {
    /// The number of datagrams that decoded.
    pub frames: u64,
    /// The number of datagrams that did not decode.
    pub crc_errors: u64,
    /// The number of frames whose sequence number skipped at least one value.
    pub gaps: u64,
    last_seq: Option<u32>,
    last_at: Option<Instant>,
}

impl LinkStats {
    /// Gives empty counters.
    pub fn new() -> LinkStats {
        LinkStats::default()
    }

    /// Reads one datagram and updates the counters.
    pub fn on_datagram(&mut self, bytes: &[u8]) -> Option<Frame> {
        let Some(frame) = Frame::decode(bytes) else {
            self.crc_errors += 1;
            return None;
        };
        self.frames += 1;
        if let Some(last) = self.last_seq {
            if frame.seq != last.wrapping_add(1) {
                self.gaps += 1;
            }
        }
        self.last_seq = Some(frame.seq);
        let now = Instant::now();
        self.last_at = Some(now);
        Some(frame)
    }

    /// Gives the time since the last frame that decoded, when one has.
    pub fn age(&self) -> Option<std::time::Duration> {
        self.last_at.map(|at| at.elapsed())
    }

    /// Gives the sequence number of the last frame that decoded.
    pub fn last_seq(&self) -> Option<u32> {
        self.last_seq
    }
}

/// A stream decoder, for a link that gives bytes instead of datagrams.
///
/// The module reads datagrams and never needs this; it is here because the frame is the frame of
/// three repositories, and a reader of one of them should not have to write the other half.
#[derive(Debug, Default)]
pub struct Decoder {
    buffer: VecDeque<u8>,
    counters: LinkStats,
}

impl Decoder {
    /// Gives an empty decoder.
    pub fn new() -> Decoder {
        Decoder::default()
    }

    /// Gives the counters of the frames that came out of it.
    pub fn counters(&self) -> &LinkStats {
        &self.counters
    }

    /// Collects the bytes of a stream and yields the frames in it, resynchronising after a fault.
    pub fn push(&mut self, bytes: &[u8]) -> Vec<Frame> {
        self.buffer.extend(bytes);
        let mut frames = Vec::new();
        loop {
            if self.buffer.len() < HEADER_LEN {
                return frames;
            }
            if self.buffer[0] != MAGIC_0 || self.buffer[1] != MAGIC_1 {
                self.buffer.pop_front();
                self.counters.crc_errors += 1;
                continue;
            }
            let count = usize::from(self.buffer[12]);
            if count > MAX_SIGNALS {
                self.buffer.pop_front();
                self.counters.crc_errors += 1;
                continue;
            }
            let length = frame_len(count);
            if self.buffer.len() < length {
                return frames;
            }
            let whole: Vec<u8> = self.buffer.iter().take(length).copied().collect();
            match Frame::decode(&whole) {
                Some(frame) => {
                    self.buffer.drain(..length);
                    self.counters.frames += 1;
                    if let Some(last) = self.counters.last_seq {
                        if frame.seq != last.wrapping_add(1) {
                            self.counters.gaps += 1;
                        }
                    }
                    self.counters.last_seq = Some(frame.seq);
                    self.counters.last_at = Some(Instant::now());
                    frames.push(frame);
                }
                None => {
                    self.buffer.pop_front();
                    self.counters.crc_errors += 1;
                    self.counters.last_at = Some(Instant::now());
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame() -> Frame {
        let mut frame = Frame::new(KIND_STATE);
        frame.seq = 7;
        frame.t_us = 1_234_567;
        frame.flags = 0;
        for value in [35_000.0, -120.5, 250.25, 2.5, -1.5, 0.75] {
            assert!(frame.push(value));
        }
        frame
    }

    #[test]
    fn a_frame_round_trips() {
        let mut bytes = [0u8; FRAME_LEN_MAX];
        let length = frame().encode(&mut bytes).expect("the frame encodes");
        assert_eq!(length, 42);
        assert_eq!(Frame::decode(&bytes[..length]), Some(frame()));
    }

    #[test]
    fn the_crc_of_a_frame_holds_the_known_vector() {
        // CRC-16/CCITT-FALSE of "123456789" is 0x29B1.
        assert_eq!(crc16(b"123456789"), 0x29B1);
    }

    #[test]
    fn the_layout_matches_the_reference_bytes() {
        // The bytes that `avio-hil/proto` writes for the same frame: the two repositories must
        // agree, or a target and a plant speak different protocols.
        let mut bytes = [0u8; FRAME_LEN_MAX];
        let length = frame().encode(&mut bytes).expect("the frame encodes");
        let reference = [
            0xA6, 0x53, 0x01, 0x01, 0x07, 0x00, 0x00, 0x00, 0x87, 0xD6, 0x12, 0x00, 0x06, 0x00,
            0x00, 0xB8, 0x08, 0x47, 0x00, 0x00, 0xF1, 0xC2, 0x00, 0x40, 0x7A, 0x43, 0x00, 0x00,
            0x20, 0x40, 0x00, 0x00, 0xC0, 0xBF, 0x00, 0x00, 0x40, 0x3F, 0x00, 0x00, 0x87, 0xD2,
        ];
        assert_eq!(&bytes[..length], &reference[..]);
    }

    #[test]
    fn a_frame_with_a_flipped_byte_is_refused() {
        let mut bytes = [0u8; FRAME_LEN_MAX];
        let length = frame().encode(&mut bytes).expect("the frame encodes");
        bytes[20] ^= 0x01;
        assert_eq!(Frame::decode(&bytes[..length]), None);
    }

    #[test]
    fn a_socket_that_says_nothing_ages() {
        let mut stats = LinkStats::new();
        assert_eq!(stats.age(), None);
        let mut bytes = [0u8; FRAME_LEN_MAX];
        let length = frame().encode(&mut bytes).expect("the frame encodes");
        stats
            .on_datagram(&bytes[..length])
            .expect("the frame decodes");
        assert_eq!(stats.frames, 1);
        assert!(stats.age().expect("there was a frame").as_secs() < 1);
    }

    #[test]
    fn a_datagram_that_does_not_decode_is_a_crc_error() {
        let mut stats = LinkStats::new();
        assert!(stats.on_datagram(&[0xA6, 0x53, 0x01]).is_none());
        assert_eq!(stats.frames, 0);
        assert_eq!(stats.crc_errors, 1);
    }

    #[test]
    fn a_skipped_sequence_number_is_a_gap() {
        let mut stats = LinkStats::new();
        let mut first = Frame::new(KIND_STATE);
        first.seq = 10;
        first.push(1.0);
        let mut third = Frame::new(KIND_STATE);
        third.seq = 12;
        third.push(3.0);
        let mut bytes = [0u8; FRAME_LEN_MAX];
        let length = first.encode(&mut bytes).expect("the frame encodes");
        stats
            .on_datagram(&bytes[..length])
            .expect("the frame decodes");
        let length = third.encode(&mut bytes).expect("the frame encodes");
        stats
            .on_datagram(&bytes[..length])
            .expect("the frame decodes");
        assert_eq!(stats.frames, 2);
        assert_eq!(stats.gaps, 1);
    }

    #[test]
    fn a_stream_decoder_waits_for_the_tail_of_a_frame() {
        let mut bytes = [0u8; FRAME_LEN_MAX];
        let length = frame().encode(&mut bytes).expect("the frame encodes");
        let mut decoder = Decoder::new();
        assert!(decoder.push(&bytes[..17]).is_empty());
        let frames = decoder.push(&bytes[17..length]);
        assert_eq!(frames, std::vec![frame()]);
    }
}
