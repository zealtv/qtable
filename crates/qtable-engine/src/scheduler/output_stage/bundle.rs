use rosc::{OscBundle, OscError, OscMessage, OscPacket, OscType};

pub(crate) const MTU: usize = 1472;
pub(crate) const HEADER_SIZE: usize = 16;
const ELEMENT_SIZE: usize = 4;

/// What `message` adds to a bundle: its encoding and the element's size field. Counted without
/// encoding for the four argument types qtable sends; any other is encoded to measure it.
pub(crate) fn element_size(message: &OscMessage) -> Result<usize, OscError> {
    fn padded(bytes: usize) -> usize {
        bytes.div_ceil(4) * 4
    }
    let mut size = padded(message.addr.len() + 1) + padded(message.args.len() + 2);
    for argument in &message.args {
        size += match argument {
            OscType::Int(_) | OscType::Float(_) => 4,
            OscType::Bool(_) => 0,
            OscType::String(text) => padded(text.len() + 1),
            _ => {
                let packet = OscPacket::Message(message.clone());
                return Ok(ELEMENT_SIZE + rosc::encoder::encode(&packet)?.len());
            }
        };
    }
    Ok(ELEMENT_SIZE + size)
}

pub(crate) struct Packed {
    pub(crate) packets: Vec<OscPacket>,
    pub(crate) oversize: usize,
}

/// Whether a bundle that holds `size` bytes should close before `parts`, which a processor made of one
/// message: they don't fit it together, and would fit an empty one. Parts too large for any one bundle go
/// as messages of their own would.
pub(crate) fn wants_another<'a>(
    parts: impl IntoIterator<Item = &'a OscMessage>,
    size: usize,
    mtu: usize,
) -> bool {
    let whole = parts.into_iter().fold(0_usize, |whole, part| {
        whole.saturating_add(element_size(part).unwrap_or(usize::MAX))
    });
    size.saturating_add(whole) > mtu && HEADER_SIZE.saturating_add(whole) <= mtu
}

/// Greedy, immediate bundles in input priority order. Messages too large for
/// an empty bundle go alone, even when the plain message itself exceeds MTU. `joined` says of each
/// message whether a processor made it of the same one as the message before it, false past its end:
/// such messages share a bundle where one can hold them (decided 2026-12-29).
pub(crate) fn pack(
    messages: impl Into<Vec<OscMessage>>,
    joined: &[bool],
    mtu: usize,
) -> Result<Packed, OscError> {
    let joins = |index: usize| joined.get(index).copied().unwrap_or(false);
    let mut packed = Packed {
        packets: Vec::new(),
        oversize: 0,
    };
    let mut content = Vec::new();
    let mut size = HEADER_SIZE;
    let mut messages = messages.into().into_iter();
    let mut index = 0;
    loop {
        if !joins(index) && joins(index + 1) && !content.is_empty() {
            let parts = 1 + (index + 1..).take_while(|next| joins(*next)).count();
            if wants_another(messages.as_slice().iter().take(parts), size, mtu) {
                flush(&mut packed.packets, &mut content);
                size = HEADER_SIZE;
            }
        }
        let Some(message) = messages.next() else {
            break;
        };
        index += 1;
        let packet = OscPacket::Message(message);
        let element_size = ELEMENT_SIZE + rosc::encoder::encode(&packet)?.len();
        if size + element_size > mtu {
            flush(&mut packed.packets, &mut content);
            size = HEADER_SIZE;
        }
        if HEADER_SIZE + element_size > mtu {
            packed.packets.push(packet);
            packed.oversize += 1;
        } else {
            content.push(packet);
            size += element_size;
        }
    }
    flush(&mut packed.packets, &mut content);
    Ok(packed)
}

fn flush(packets: &mut Vec<OscPacket>, content: &mut Vec<OscPacket>) {
    if !content.is_empty() {
        packets.push(OscPacket::Bundle(OscBundle {
            timetag: (0, 1).into(),
            content: std::mem::take(content),
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(key: i32, bytes: usize) -> OscMessage {
        OscMessage {
            addr: "/test".into(),
            args: vec![OscType::Int(key), OscType::Blob(vec![0; bytes])],
        }
    }

    #[test]
    fn the_model_states_the_same_datagram_limit() {
        // The Particles device warns about a frame message against this limit.
        assert_eq!(MTU, crate::model::DATAGRAM_LIMIT);
    }

    fn encoded_size(packet: &OscPacket) -> usize {
        rosc::encoder::encode(packet).unwrap().len()
    }

    fn assert_bundle(packet: &OscPacket, mtu: usize) {
        let OscPacket::Bundle(bundle) = packet else {
            panic!("expected a bundle");
        };
        assert_eq!(bundle.timetag, (0, 1).into());
        assert!(!bundle.content.is_empty());
        assert!(encoded_size(packet) <= mtu);
    }

    #[test]
    fn element_size_counts_what_the_encoder_writes() {
        let cases = [
            OscMessage {
                addr: "/a".into(),
                args: vec![],
            },
            OscMessage {
                addr: "/pt/update".into(),
                args: vec![
                    OscType::Int(3),
                    OscType::Float(0.5),
                    OscType::Bool(true),
                    OscType::String("abc".into()),
                    OscType::String("abcd".into()),
                    OscType::Bool(false),
                ],
            },
            OscMessage {
                addr: "/xyz".into(),
                args: vec![OscType::Blob(vec![1, 2, 3])],
            },
        ];
        for message in cases {
            let encoded = encoded_size(&OscPacket::Message(message.clone()));
            assert_eq!(
                element_size(&message).unwrap(),
                encoded + ELEMENT_SIZE,
                "{message:?}"
            );
        }
    }

    #[test]
    fn exactly_full_bundle_and_one_byte_over_limit() {
        let small = message(1, 0);
        let small_size = encoded_size(&OscPacket::Message(small.clone())) + ELEMENT_SIZE;
        let empty_size = encoded_size(&OscPacket::Message(message(2, 0))) + ELEMENT_SIZE;
        let large = message(2, MTU - HEADER_SIZE - small_size - empty_size);
        let packed = pack([small.clone(), large.clone()], &[], MTU).unwrap();
        assert_eq!(packed.packets.len(), 1);
        assert_eq!(encoded_size(&packed.packets[0]), MTU);
        assert_bundle(&packed.packets[0], MTU);
        assert_eq!(packed.oversize, 0);

        // OSC sizes are multiples of four; lower the limit one byte to cross it.
        let packed = pack([small, large], &[], MTU - 1).unwrap();
        assert_eq!(packed.packets.len(), 2);
        assert_eq!(packed.oversize, 0);
        for packet in &packed.packets {
            assert_bundle(packet, MTU - 1);
        }
    }

    #[test]
    fn oversize_messages_go_alone_without_reordering() {
        let messages = [message(1, 0), message(2, MTU), message(3, 0)];
        let packed = pack(messages.clone(), &[], MTU).unwrap();
        assert_eq!(packed.packets.len(), 3);
        assert_eq!(packed.oversize, 1);
        assert_bundle(&packed.packets[0], MTU);
        assert_eq!(packed.packets[1], OscPacket::Message(messages[1].clone()));
        assert!(encoded_size(&packed.packets[1]) > MTU);
        assert_bundle(&packed.packets[2], MTU);
        assert_eq!(flatten(packed.packets), messages);
    }

    #[test]
    fn message_that_only_exceeds_bundle_overhead_goes_plain() {
        let base = encoded_size(&OscPacket::Message(message(1, 0)));
        let message = message(1, MTU - base);
        assert_eq!(encoded_size(&OscPacket::Message(message.clone())), MTU);
        let packed = pack([message.clone()], &[], MTU).unwrap();
        assert_eq!(packed.packets, [OscPacket::Message(message)]);
        assert_eq!(packed.oversize, 1);
    }

    fn flatten(packets: Vec<OscPacket>) -> Vec<OscMessage> {
        packets
            .into_iter()
            .flat_map(|packet| match packet {
                OscPacket::Message(message) => vec![message],
                OscPacket::Bundle(bundle) => bundle
                    .content
                    .into_iter()
                    .map(|packet| {
                        let OscPacket::Message(message) = packet else {
                            panic!("nested bundle");
                        };
                        message
                    })
                    .collect(),
            })
            .collect()
    }

    #[test]
    fn priority_order_survives_multiple_bundles() {
        let messages: Vec<_> = (0..20).rev().map(|key| message(key, 100)).collect();
        let packed = pack(messages.clone(), &[], MTU).unwrap();
        assert!(packed.packets.len() > 1);
        for packet in &packed.packets {
            assert_bundle(packet, MTU);
        }
        assert_eq!(flatten(packed.packets), messages);
    }

    #[test]
    fn parts_of_one_message_share_a_bundle_where_one_can_hold_them() {
        // Three to a bundle, so the second pair would straddle two.
        let messages: Vec<_> = (0..6).map(|key| message(key, 400)).collect();
        let joined = [false, true, false, true, false, true];
        let sizes = |packed: &Packed| -> Vec<usize> {
            let bundles = packed.packets.iter().map(|packet| match packet {
                OscPacket::Bundle(bundle) => bundle.content.len(),
                OscPacket::Message(_) => 1,
            });
            bundles.collect()
        };
        let packed = pack(messages.clone(), &[], MTU).unwrap();
        assert_eq!(sizes(&packed), [3, 3]);
        let packed = pack(messages.clone(), &joined, MTU).unwrap();
        assert_eq!(sizes(&packed), [2, 2, 2]);
        assert_eq!(flatten(packed.packets), messages);
        // A message on its own still fills the room a pair left.
        let packed = pack(messages.clone(), &[false, true, false, false, true], MTU).unwrap();
        assert_eq!(sizes(&packed), [3, 3]);
        // Parts that no bundle holds together fill the one that is open, as any messages do.
        let packed = pack(
            messages.clone(),
            &[false, false, true, true, true, true],
            MTU,
        )
        .unwrap();
        assert_eq!(sizes(&packed), [3, 3]);
        assert_eq!(flatten(packed.packets), messages);
    }

    #[test]
    fn one_message_round_trips_with_immediate_timetag() {
        let message = message(7, 3);
        let packed = pack([message.clone()], &[], MTU).unwrap();
        assert_eq!(packed.packets.len(), 1);
        let bytes = rosc::encoder::encode(&packed.packets[0]).unwrap();
        let (rest, decoded) = rosc::decoder::decode_udp(&bytes).unwrap();
        assert!(rest.is_empty());
        assert_bundle(&decoded, MTU);
        assert_eq!(flatten(vec![decoded]), [message]);
    }

    #[test]
    fn empty_input_produces_no_packet() {
        let packed = pack([], &[], MTU).unwrap();
        assert!(packed.packets.is_empty());
        assert_eq!(packed.oversize, 0);
    }
}
