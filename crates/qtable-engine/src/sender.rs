//! Address resolution, typed OSC packets, and synchronous UDP output.

use std::cell::Cell;
use std::collections::HashMap;
use std::io;
use std::net::{SocketAddr, ToSocketAddrs, UdpSocket};
use std::time::{Duration, Instant};

use rosc::{OscMessage, OscPacket, OscType};

use crate::meter::MeterTap;
pub use crate::model::resolve_address;
use crate::model::{
    Draw, Event, Expression, HitMessage, HitValues, MessageArgument, OscArgument, ReadReference,
    Rgba, Track, TrackId, TriggerEncoding,
};
use crate::sent::{MessageKind, SentTap};
use crate::source::Source;

/// Build one immediate OSC message; timing belongs to the scheduler.
///
/// A hit without arguments goes out as its event's `trigger` says: nothing after the type tag
/// comma (Bare), one `N` (Nil) or one `I` (Impulse). `N` and `I` are argument tags, not an empty
/// list, so a receiver that wants one does not take the bare message. A hit that holds
/// arguments has none of these: a signature such as `fI` is a different message, and
/// validation keeps the two apart.
pub fn event_packet(event: &Event, trigger: TriggerEncoding, resolved_address: &str) -> OscPacket {
    packet(
        event.arguments.iter().map(osc_type).collect(),
        trigger,
        resolved_address,
    )
}

/// The packet one send of `message` makes at `resolved_address`, carrying `own` (the hit's
/// arguments, or a fire's current values) where its values live on each hit, else its owner's; an
/// argument that takes a variable carries the variable's value (`HitMessage::filled`).
/// A clip's message lane has a Bare trigger, so an empty one sends a bare bang. A lane's
/// expressions are drawn as their values go into the packet, with no list between; `draw`
/// works out their key, and is called once at the first expression, never for a constant lane.
/// The Surface values in them are read by `read`. Where an expression has no value on this send, in
/// the address or an argument (a reference that reads nothing, a division by 0), there is no
/// packet, so the send carries nothing (its hit is consumed on time, as a hit that doesn't resolve
/// is); `no_value` then holds the expression, for its caller to report. It is set only on that path, so a send with every value pays
/// nothing for it.
pub(crate) fn hit_packet<'a>(
    message: &HitMessage<'a>,
    own: &[OscArgument],
    resolved_address: &str,
    draw: impl FnOnce() -> Draw,
    read: ReadReference,
    no_value: &Cell<Option<&'a Expression>>,
) -> Option<OscPacket> {
    if let Some(expression) = message.unaddressed {
        no_value.set(Some(expression));
        return None;
    }
    let args = match message.values {
        HitValues::OnHit(_) => {
            let mut args: Vec<_> = own.iter().map(osc_type).collect();
            message.fill(&mut args, osc_type);
            args
        }
        HitValues::OnEvent(arguments) => arguments.iter().map(osc_type).collect(),
        HitValues::OnLane(arguments) => {
            let mut draw = Some(draw);
            let mut drawn = None;
            arguments
                .iter()
                .map(|argument| {
                    Some(match argument {
                        MessageArgument::Int(value) => OscType::Int(*value),
                        MessageArgument::Float(value) => OscType::Float(*value),
                        MessageArgument::String(value) => OscType::String(value.clone()),
                        MessageArgument::Bool(value) => OscType::Bool(*value),
                        MessageArgument::Colour(value) => osc_colour(*value),
                        MessageArgument::Expr(expression) => {
                            let value = match expression.reference() {
                                Some(reference) => read(reference).and_then(|read| read.value),
                                None => {
                                    let key = drawn.get_or_insert_with(|| {
                                        draw.take().map_or_else(Draw::default, |draw| draw())
                                    });
                                    expression.evaluate_with(key, read)
                                }
                            };
                            osc_type(&value.or_else(|| {
                                no_value.set(Some(expression));
                                None
                            })?)
                        }
                    })
                })
                .collect::<Option<_>>()?
        }
    };
    Some(packet(args, message.trigger, resolved_address))
}

fn packet(args: Vec<OscType>, trigger: TriggerEncoding, resolved_address: &str) -> OscPacket {
    let args = if args.is_empty() {
        match trigger {
            TriggerEncoding::Bare => Vec::new(),
            TriggerEncoding::Nil => vec![OscType::Nil],
            TriggerEncoding::Impulse => vec![OscType::Inf],
        }
    } else {
        args
    };
    OscPacket::Message(OscMessage {
        addr: resolved_address.to_owned(),
        args,
    })
}

/// One argument as OSC carries it.
pub(crate) fn osc_type(argument: &OscArgument) -> OscType {
    match argument {
        OscArgument::Int(value) => OscType::Int(*value),
        OscArgument::Float(value) => OscType::Float(*value),
        OscArgument::String(value) => OscType::String(value.clone()),
        OscArgument::Bool(value) => OscType::Bool(*value),
        OscArgument::Colour(value) => osc_colour(*value),
    }
}

pub(crate) fn osc_colour(Rgba([red, green, blue, alpha]): Rgba) -> OscType {
    OscType::Color(rosc::OscColor {
        red,
        green,
        blue,
        alpha,
    })
}

/// A socket bound once, with resolved endpoints retained for its lifetime.
///
/// Each entry remembers the host and port it was resolved for, so editing a
/// output cannot reuse its former endpoint. The resolver thread re-looks-up cached hostnames on a slow timer
/// and calls `insert_resolved` again when an address changes.
/// `send()` never resolves; endpoints arrive through `prepare`, `resolve_literal`
/// or `insert_resolved`.
/// No threads or receiver-specific timing protocols are involved.
struct ResolvedEndpoint {
    host: String,
    port: u16,
    address: SocketAddr,
}

pub struct OscSender {
    socket: UdpSocket,
    outputs: HashMap<TrackId, ResolvedEndpoint>,
    /// Where a copy of each sent message goes for readers, once the scheduler gives it one.
    tap: Option<SentTap>,
    /// The meters' summary of each message sent; always on.
    meter: Option<MeterTap>,
    /// Test only: every datagram handed to the socket, by output, for a test that compares what
    /// two runs send byte for byte.
    #[cfg(test)]
    pub(crate) wire: Option<Vec<(TrackId, Vec<u8>)>>,
    /// Test only: every send fails, as on a network that has gone.
    #[cfg(test)]
    pub(crate) fails: bool,
}

impl OscSender {
    /// Bind an ephemeral IPv4 socket, supporting unicast and broadcast.
    pub fn new() -> io::Result<Self> {
        Self::bind("0.0.0.0:0")
    }

    /// Bind a chosen interface/address family once. Use `[::]:0` for IPv6.
    /// Outputs must resolve to the bound socket's address family.
    pub fn bind(address: impl ToSocketAddrs) -> io::Result<Self> {
        let socket = UdpSocket::bind(address)?;
        // SO_BROADCAST only permits broadcast destinations and leaves unicast
        // sends alone, so one setting at bind serves a mixed fan-out without
        // a setsockopt per packet.
        socket.set_broadcast(true)?;
        Ok(Self {
            socket,
            outputs: HashMap::new(),
            tap: None,
            meter: None,
            #[cfg(test)]
            wire: None,
            #[cfg(test)]
            fails: false,
        })
    }

    /// Copy each message sent from now on to `tap`, while it is switched on.
    pub(crate) fn set_tap(&mut self, tap: SentTap) {
        self.tap = Some(tap);
    }

    /// Summarise each message sent from now on for the meters, on every send.
    pub(crate) fn set_meter(&mut self, meter: MeterTap) {
        self.meter = Some(meter);
    }

    /// Hand the meters' readers what was summarised since the last publish (see `crate::meter`).
    /// `send_due`: a send falls due within a millisecond, so the copy waits if it can.
    pub(crate) fn publish_meter(&mut self, now: Instant, send_due: bool) {
        if let Some(meter) = &mut self.meter {
            meter.publish(now, send_due);
        }
    }

    /// Tell the meters `count` sends of `track` to `output` were dropped as too late.
    pub(crate) fn record_dropped(&mut self, output: TrackId, track: Option<TrackId>, count: u64) {
        if let Some(meter) = &mut self.meter {
            meter.record_dropped(output, track, count);
        }
    }

    /// Whether a copy of what is sent would be taken now.
    #[cfg(test)]
    #[inline]
    pub(crate) fn tapped(&self) -> bool {
        self.tap.as_ref().is_some_and(SentTap::is_on)
    }

    /// Resolve and cache an output's endpoint, blocking on DNS if needed.
    /// Never call this from the scheduler or UI thread; the resolver thread and
    /// tests use it. `send()` only uses endpoints already cached.
    pub fn prepare(&mut self, output: &Track) -> io::Result<SocketAddr> {
        if let Some(address) = self.cached(output) {
            return Ok(address);
        }
        let destination = output
            .destination()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "track is not an output"))?;
        let ipv4 = self.socket.local_addr()?.is_ipv4();
        let address = (destination.host.as_str(), destination.port)
            .to_socket_addrs()?
            .find(|address| address.is_ipv4() == ipv4)
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::AddrNotAvailable,
                    "output has no address matching the sender socket family",
                )
            })?;
        self.insert_resolved(output, address);
        Ok(address)
    }

    fn cached(&self, output: &Track) -> Option<SocketAddr> {
        let destination = output.destination()?;
        // Keyed by id so the per-send lookup allocates nothing.
        self.outputs
            .get(&output.id)
            .filter(|entry| entry.host == destination.host && entry.port == destination.port)
            .map(|entry| entry.address)
    }

    /// Whether `send()` has an endpoint for this output.
    pub fn is_resolved(&self, output: &Track) -> bool {
        self.cached(output).is_some()
    }

    /// Cache the endpoint when the host is an IP literal of the socket's family.
    /// This involves no DNS, so it is safe on any thread. Returns whether the
    /// output is now resolved.
    pub fn resolve_literal(&mut self, output: &Track) -> bool {
        if self.is_resolved(output) {
            return true;
        }
        let Some(destination) = output.destination() else {
            return false;
        };
        let Ok(ip) = destination.host.parse::<std::net::IpAddr>() else {
            return false;
        };
        let ipv4 = self.socket.local_addr().is_ok_and(|a| a.is_ipv4());
        if ip.is_ipv4() != ipv4 {
            return false;
        }
        self.insert_resolved(output, SocketAddr::new(ip, destination.port));
        true
    }

    /// Cache an endpoint resolved elsewhere (the resolver thread). True where the output had another.
    pub fn insert_resolved(&mut self, output: &Track, address: SocketAddr) -> bool {
        let Some(destination) = output.destination() else {
            return false;
        };
        let before = self.outputs.insert(
            output.id,
            ResolvedEndpoint {
                host: destination.host.clone(),
                port: destination.port,
                address,
            },
        );
        before.is_some_and(|before| before.address != address)
    }

    /// Encode and send a packet, returning the datagram's byte count.
    /// Never resolves: an output without a cached endpoint fails with
    /// `AddrNotAvailable`, so the realtime thread cannot block on DNS.
    /// Encoding and UDP errors propagate to the scheduler.
    pub fn send(&mut self, output: &Track, packet: &OscPacket) -> io::Result<usize> {
        self.send_timed(output, packet, None)
    }

    /// `send`, adding the time spent encoding and in the socket call to `timing`.
    pub(crate) fn send_timed(
        &mut self,
        output: &Track,
        packet: &OscPacket,
        timing: Option<&mut SendTiming>,
    ) -> io::Result<usize> {
        self.send_from(output, packet, MessageKind::Event, timing, &mut |_| None)
    }

    /// `send_timed`, also naming the source behind each message for the tap and the meters, and
    /// the `kind` the send site gives every message of the packet (a frame's are parameters, a
    /// clip hit's events). `source_of(n)` is asked about the packet's n-th message (bundles
    /// unpacked in order), only after the packet has gone; a message it names none for is
    /// the Output's own.
    pub(crate) fn send_from(
        &mut self,
        output: &Track,
        packet: &OscPacket,
        kind: MessageKind,
        timing: Option<&mut SendTiming>,
        source_of: &mut dyn FnMut(usize) -> Option<Source>,
    ) -> io::Result<usize> {
        if !output.mixer.active {
            return Ok(0);
        }
        let began = timing.is_some().then(Instant::now);
        let bytes = rosc::encoder::encode(packet)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error))?;
        let address = self.cached(output).ok_or_else(|| {
            io::Error::new(io::ErrorKind::AddrNotAvailable, "output is unresolved")
        })?;
        let encoded = began.map(|_| Instant::now());
        #[cfg(test)]
        if self.fails {
            return Err(io::Error::from(io::ErrorKind::NetworkUnreachable));
        }
        #[cfg(test)]
        if let Some(wire) = &mut self.wire {
            wire.push((output.id, bytes.clone()));
        }
        let sent = self.socket.send_to(&bytes, address);
        if let (Some(timing), Some(began), Some(encoded)) = (timing, began, encoded) {
            timing.encode += encoded - began;
            timing.socket += encoded.elapsed();
            timing.packets += 1;
        }
        // The packet has left: what readers want of it costs the next send, never this one.
        if sent.is_ok() {
            match (&self.tap, &mut self.meter) {
                (Some(tap), Some(meter)) if tap.is_on() => {
                    tap.record(output.id, kind, packet, source_of);
                    // The tap asked each message's track once; the meter asks again.
                    meter.record(output.id, kind, packet, source_of);
                }
                (Some(tap), None) if tap.is_on() => tap.record(output.id, kind, packet, source_of),
                (_, Some(meter)) => meter.record(output.id, kind, packet, source_of),
                _ => {}
            }
        }
        sent
    }
}

/// Diagnostic totals across a frame's packets. `socket` ends when `send_to` returns,
/// which bounds submission to the kernel, not network departure.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SendTiming {
    /// Encoding plus endpoint lookup.
    pub encode: Duration,
    pub socket: Duration,
    pub packets: usize,
}

/// Messages in a planned packet, including a block's dispatch container.
pub(crate) fn packet_message_count(packet: &OscPacket) -> u64 {
    match packet {
        OscPacket::Message(_) => 1,
        OscPacket::Bundle(b) => b.content.iter().map(packet_message_count).sum(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{OscAddress, UdpMode};

    #[test]
    fn prepared_send_reuses_cache_and_serves_both_modes() {
        let receiver = UdpSocket::bind("127.0.0.1:0").unwrap();
        let mut output = Track::new_output(
            TrackId(201),
            "cached",
            "127.0.0.1",
            receiver.local_addr().unwrap().port(),
        );
        let mut sender = OscSender::new().unwrap();
        let address = sender.prepare(&output).unwrap();
        assert_eq!(address, receiver.local_addr().unwrap());
        // An unresolvable host can only send successfully through the cache.
        output.destination_mut().unwrap().host = "cached.invalid".into();
        sender.insert_resolved(&output, address);
        let packet = OscPacket::Message(OscMessage {
            addr: "/test".into(),
            args: vec![],
        });
        for mode in [
            UdpMode::Unicast,
            UdpMode::Broadcast,
            UdpMode::Broadcast,
            UdpMode::Unicast,
        ] {
            output.destination_mut().unwrap().mode = mode;
            assert_eq!(sender.send(&output, &packet).unwrap(), 12);
            // Set once at bind; sends never change it.
            assert!(sender.socket.broadcast().unwrap());
        }
    }

    #[test]
    fn editing_a_output_does_not_reuse_its_former_endpoint() {
        let mut sender = OscSender::new().unwrap();
        let mut output = Track::new_output(TrackId(201), "moved", "127.0.0.1", 9000);
        assert!(sender.resolve_literal(&output));
        output.destination_mut().unwrap().port = 9001;
        assert!(!sender.is_resolved(&output));
        output.destination_mut().unwrap().port = 9000;
        output.destination_mut().unwrap().host = "127.0.0.2".into();
        assert!(!sender.is_resolved(&output));
        assert!(sender.resolve_literal(&output));
        assert!(sender.is_resolved(&output));
    }

    #[test]
    fn resolves_boundary_slashes_and_root() {
        for (prefix, suffix, expected) in [
            ("", "/play", "/play"),
            ("", "play", "/play"),
            ("/main", "/play", "/main/play"),
            ("/main/", "/play", "/main/play"),
            ("/main", "play", "/main/play"),
            ("/main/", "play", "/main/play"),
            ("/", "/play", "/play"),
            ("", "/", "/"),
            ("/", "/", "/"),
            ("/main", "/", "/main/"),
            ("/main", "/a//b", "/main/a//b"),
        ] {
            assert_eq!(
                resolve_address(prefix, &OscAddress::Relative(suffix.into())),
                expected
            );
        }
    }

    #[test]
    fn absolute_override_ignores_prefix() {
        for prefix in ["", "/main", "/main/", "/"] {
            for address in ["/other/play", "/"] {
                assert_eq!(
                    resolve_address(prefix, &OscAddress::Absolute(address.into())),
                    address
                );
            }
        }
    }
}
