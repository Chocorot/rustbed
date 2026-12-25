//! What an independent check against the official jars, their data reports and
//! minecraft-data found. The numbers and keys here come from those sources.

use valence::nbt::compound;
use valence::protocol::packets::play::chunk_data_s2c::ChunkDataBlockEntity;
use valence::protocol::packets::play::command_tree_s2c::{
    Node, NodeData, Parser, StringArg, Suggestion,
};

use super::super::Play;
use super::*;

/// Every release that is translated, 1.8 first.
fn releases() -> impl Iterator<Item = &'static Table> {
    std::iter::once(&OLDEST)
        .chain(Table::all())
        .filter(|table| table.protocol != V1_20)
}

fn framed<P: Packet + Encode>(packet: &P) -> PacketFrame {
    let mut body = Vec::new();
    packet.encode(&mut body).unwrap();
    PacketFrame {
        id: P::ID,
        body: body.as_slice().into(),
    }
}

/// What a client of this release gets for one packet of the game.
fn translate<P: Packet + Encode>(table: &'static Table, packet: &P) -> Vec<(i32, Vec<u8>)> {
    let frame = framed(packet);
    let mut encoder = PacketEncoder::new();
    if table.protocol == V1_8 {
        crate::net::legacy::Play::default()
            .clientbound(frame, &mut encoder)
            .unwrap();
    } else {
        Play::new(table, true)
            .clientbound(frame, &mut encoder)
            .unwrap();
    }
    let mut decoder = PacketDecoder::new();
    decoder.queue_bytes(encoder.take());
    let mut found = Vec::new();
    while let Some(packet) = decoder.try_next_packet().unwrap() {
        found.push((packet.id, packet.body.to_vec()));
    }
    found
}

/// The blocks of the test chunk, at x 0 and up, y 0, z 0.
fn blocks() -> Vec<BlockState> {
    vec![
        BlockState::CHEST,
        BlockState::OAK_SIGN,
        BlockState::PLAYER_HEAD.set(PropName::Rotation, PropValue::_4),
        BlockState::LIME_BANNER,
        BlockState::RED_BED,
        BlockState::BARREL,
        BlockState::WATER,
        BlockState::LAVA,
        BlockState::OAK_FENCE.set(PropName::Waterlogged, PropValue::True),
        BlockState::KELP,
        BlockState::OAK_HANGING_SIGN,
    ]
}

/// Block entities as the game keeps them, in the form of 1.20.1.
fn kept(block: BlockState) -> Compound {
    let side = |first: &str| {
        let line = |text: &str| format!(r#"{{"text":"{text}"}}"#);
        compound! {
            "messages" => List::String(vec![line(first), line("b"), line(""), line("")]),
            "color" => "red",
            "has_glowing_text" => Value::Byte(1),
        }
    };
    match block.to_kind() {
        BlockKind::OakSign | BlockKind::OakHangingSign => compound! {
            "front_text" => side("a"),
            "back_text" => side(""),
            "is_waxed" => Value::Byte(1),
        },
        BlockKind::PlayerHead => {
            let texture = compound! { "Value" => "dGV4", "Signature" => "c2ln" };
            compound! { "SkullOwner" => compound! {
                "Id" => Value::IntArray(vec![1, 2, 3, 4]),
                "Properties" => compound! { "textures" => List::Compound(vec![texture]) },
            } }
        }
        BlockKind::LimeBanner => compound! { "Patterns" => List::Compound(vec![
            compound! { "Pattern" => "ts", "Color" => 14 },
            compound! { "Pattern" => "pig", "Color" => 0 },
        ]) },
        _ => Compound::new(),
    }
}

fn with_chunk<R>(run: impl FnOnce(&ChunkDataS2c<'_>) -> R) -> R {
    let placed = blocks();
    let mut data = Vec::new();
    for section in 0..24 {
        if section != 4 {
            0i16.encode(&mut data).unwrap();
            data.extend([0, 0, 0]); // Air.
        } else {
            (placed.len() as i16).encode(&mut data).unwrap();
            data.push(4);
            VarInt(placed.len() as i32 + 1).encode(&mut data).unwrap();
            data.push(0);
            for block in &placed {
                VarInt(block.to_raw().into()).encode(&mut data).unwrap();
            }
            VarInt(256).encode(&mut data).unwrap();
            let mut words = [0u64; 256];
            for index in 0..placed.len() {
                words[index / 16] |= (index as u64 + 1) << (index % 16 * 4);
            }
            for word in words {
                word.encode(&mut data).unwrap();
            }
        }
        data.extend([0, 0, 0]); // Biomes.
    }
    let entities = placed
        .iter()
        .enumerate()
        .filter(|(_, block)| block.block_entity_kind().is_some())
        .map(|(x, block)| ChunkDataBlockEntity {
            packed_xz: (x as i8) << 4,
            y: 0,
            kind: block.block_entity_kind().unwrap(),
            data: Cow::Owned(kept(*block)),
        })
        .collect();
    let mut heightmaps = Compound::new();
    heightmaps.insert("MOTION_BLOCKING", Value::LongArray(vec![0; 37]));
    run(&ChunkDataS2c {
        pos: ChunkPos::new(1, 2),
        heightmaps: Cow::Owned(heightmaps),
        blocks_and_biomes: &data,
        block_entities: Cow::Owned(entities),
        sky_light_mask: Cow::Borrowed(&[]),
        block_light_mask: Cow::Borrowed(&[]),
        empty_sky_light_mask: Cow::Borrowed(&[]),
        empty_block_light_mask: Cow::Borrowed(&[]),
        sky_light_arrays: Cow::Borrowed(&[]),
        block_light_arrays: Cow::Borrowed(&[]),
    })
}

/// What the client learns about the block at this x: the type number (1.18 and
/// later) or the name (before), and the data.
type Told = (String, Compound);

fn compound_of(value: Value) -> Compound {
    match value {
        Value::Compound(compound) => compound,
        other => panic!("not a compound: {other:?}"),
    }
}

/// The block entities by their x, and the two counts of a 26.x section.
type Chunk = (HashMap<i32, Told>, Option<(i16, i16)>);

/// Reads the block entities of a chunk and, for 26.x, the counts of the section
/// that holds the blocks.
fn read(table: &'static Table, packets: &[(i32, Vec<u8>)]) -> Result<Chunk> {
    let protocol = table.protocol;
    let mut told = HashMap::new();
    let mut counts = None;
    let named = |told: &mut HashMap<i32, Told>, mut data: Compound| {
        let (Some(Value::String(id)), Some(Value::Int(x))) = (data.remove("id"), data.remove("x"))
        else {
            panic!("no id or x: {data:?}");
        };
        assert_eq!(data.remove("y"), Some(Value::Int(0)));
        assert_eq!(data.remove("z"), Some(Value::Int(32)));
        told.insert(x - 16, (id, data));
    };
    for (id, bytes) in packets {
        let mut body = Body(bytes);
        let chunk = match protocol {
            V1_8 => *id == 0x21,
            _ => *id == table.clientbound(Out::Chunk).unwrap(),
        };
        if protocol < V1_9_3 {
            let (sign, data) = if protocol == V1_8 {
                (0x33, 0x35)
            } else {
                (0x46, 0x09)
            };
            if *id != sign && *id != data {
                continue;
            }
            let position = body.get::<u64>()?;
            let x = (position >> 38) as i32 - 16;
            if *id == sign {
                let lines: Result<Vec<_>> = (0..4).map(|_| body.string()).collect();
                let mut told_lines = Compound::new();
                told_lines.insert("lines", List::String(lines?));
                told.insert(x, ("sign packet".into(), told_lines));
            } else {
                let action = body.u8()?;
                told.insert(x, (format!("action {action}"), body.named_nbt()?));
            }
            body.done()?;
        } else if chunk && protocol < V1_18 {
            body.take(8)?;
            if protocol < V1_17 {
                body.bool()?;
                if (V1_16..V1_16_2).contains(&protocol) {
                    body.bool()?;
                }
                body.var()?;
            } else {
                body.count()?;
                body.i64()?;
            }
            if protocol >= V1_14 {
                body.named_nbt()?;
            }
            if protocol >= V1_16_2 {
                for _ in 0..body.count()? {
                    body.var()?;
                }
            } else if protocol >= V1_15 {
                body.take(4096)?;
            }
            let length = body.count()?;
            body.take(length)?;
            for _ in 0..body.count()? {
                named(&mut told, body.named_nbt()?);
            }
            body.done()?;
        } else if chunk {
            body.take(8)?;
            if protocol >= V1_21_5 {
                for _ in 0..body.count()? {
                    body.var()?;
                    let words = body.count()?;
                    body.take(words * 8)?;
                }
            } else if protocol >= V1_20_2 {
                body.nbt()?;
            } else {
                body.named_nbt()?;
            }
            let length = body.count()?;
            let mut data = Body(body.take(length)?);
            if protocol >= V26_1 {
                for _ in 0..4 {
                    // Four empty sections of air.
                    assert_eq!((data.i16()?, data.i16()?), (0, 0));
                    data.take(if protocol < V1_21_5 { 6 } else { 4 })?;
                }
                counts = Some((data.i16()?, data.i16()?));
            }
            for _ in 0..body.count()? {
                let x = i32::from(body.u8()? >> 4);
                assert_eq!(body.i16()?, 0);
                let kind = body.var()?.to_string();
                let data = if protocol >= V1_20_2 {
                    compound_of(body.nbt()?)
                } else {
                    body.named_nbt()?
                };
                told.insert(x, (kind, data));
            }
        }
    }
    Ok((told, counts))
}

fn get<'a>(data: &'a Compound, path: &str) -> Option<&'a Value> {
    let mut parts = path.split('.');
    let mut value = data.get(parts.next()?)?;
    for part in parts {
        let Value::Compound(inner) = value else {
            return None;
        };
        value = inner.get(part)?;
    }
    Some(value)
}

fn text(value: &str) -> Value {
    Value::String(value.into())
}

#[test]
fn every_release_gets_the_block_entities_of_a_map() {
    for table in releases() {
        let protocol = table.protocol;
        let packets = with_chunk(|chunk| translate(table, chunk));
        let (told, counts) = read(table, &packets).unwrap_or_else(|e| panic!("{protocol}: {e:#}"));
        // minecraft:block_entity_type in the order each jar registers it.
        let shift = match protocol {
            ..=760 => 0,
            761..=767 => 1,
            _ => 2,
        };
        let kind = |x: i32| told.get(&x).map(|(kind, _)| kind.as_str());
        let data = |x: i32| &told[&x].1;
        let number = |n: i32| Some(n.to_string());
        if protocol >= V1_18 {
            let expected = [
                (0, number(1)),
                (1, number(7)),
                (2, number(14 + shift)),
                (3, number(18 + shift)),
                (4, (protocol < V26_2).then(|| (23 + shift).to_string())),
                (5, None),
                (10, number(if protocol >= V1_19_3 { 8 } else { 7 })),
            ];
            for (x, expected) in expected {
                assert_eq!(kind(x), expected.as_deref(), "{protocol} at {x}");
            }
        } else if protocol >= V1_9_3 {
            let new = protocol >= V1_11;
            assert_eq!(kind(1), Some(if new { "minecraft:sign" } else { "Sign" }));
            assert_eq!(kind(2), Some(if new { "minecraft:skull" } else { "Skull" }));
            assert_eq!(
                kind(3),
                Some(if new { "minecraft:banner" } else { "Banner" })
            );
            assert_eq!(kind(4), (protocol >= V1_12).then_some("minecraft:bed"));
        } else {
            assert_eq!(kind(1), Some("sign packet"), "{protocol}");
            assert_eq!(kind(2), Some("action 4"), "{protocol}");
            assert_eq!(kind(3), Some("action 6"), "{protocol}");
        }

        // Signs.
        let line = r#"{"text":"a"}"#;
        if protocol < V1_9_3 {
            let Some(Value::List(List::String(lines))) = data(1).get("lines") else {
                panic!("{protocol}: no sign lines");
            };
            assert_eq!(lines[0], line);
        } else if protocol < 763 {
            assert_eq!(get(data(1), "Text1"), Some(&text(line)), "{protocol}");
            assert_eq!(get(data(1), "Color"), Some(&text("red")), "{protocol}");
        } else {
            let Some(Value::List(List::String(lines))) = get(data(1), "front_text.messages") else {
                panic!("{protocol}: no sign messages");
            };
            // From 1.21.5 a string is shown as it is, not read as JSON.
            let expected = if protocol >= V1_21_5 { "a" } else { line };
            assert_eq!(lines[0], expected, "{protocol}");
        }

        // Heads: `Owner` until 1.15, `SkullOwner` until 1.20.4, then `profile`.
        let owner = match protocol {
            ..V1_16 => "Owner",
            V1_16..V1_20_5 => "SkullOwner",
            _ => "profile",
        };
        let owner = compound_of(data(2)[owner].clone());
        if protocol < V1_16 {
            let id = text("00000001-0000-0002-0000-000300000004");
            assert_eq!(owner.get("Id"), Some(&id), "{protocol}");
        }
        if protocol >= V1_20_5 {
            let Some(Value::List(List::Compound(properties))) = owner.get("properties") else {
                panic!("{protocol}: no properties");
            };
            assert_eq!(properties[0].get("name"), Some(&text("textures")));
            assert_eq!(properties[0].get("value"), Some(&text("dGV4")));
        }
        if protocol < V1_13 {
            assert_eq!(data(2).get("SkullType"), Some(&Value::Byte(3)));
            assert_eq!(data(2).get("Rot"), Some(&Value::Byte(4)));
        }

        // Banners. Before 1.13 the colours count the other way, from black.
        let (key, patterns) = if protocol >= V1_20_5 {
            ("patterns", data(3).get("patterns"))
        } else {
            ("Patterns", data(3).get("Patterns"))
        };
        let Some(Value::List(List::Compound(patterns))) = patterns else {
            panic!("{protocol}: no {key}");
        };
        // The piglin pattern came in 1.16; an unknown one breaks old clients.
        assert_eq!(patterns.len(), if protocol >= V1_16 { 2 } else { 1 });
        if protocol >= V1_20_5 {
            assert_eq!(
                patterns[0].get("pattern"),
                Some(&text("minecraft:stripe_top"))
            );
            assert_eq!(patterns[0].get("color"), Some(&text("red")));
        } else {
            let color = if protocol < V1_13 { 1 } else { 14 };
            assert_eq!(patterns[0].get("Pattern"), Some(&text("ts")), "{protocol}");
            assert_eq!(
                patterns[0].get("Color"),
                Some(&Value::Int(color)),
                "{protocol}"
            );
        }
        let base = (protocol < V1_13).then_some(Value::Int(10)); // Lime.
        assert_eq!(data(3).get("Base"), base.as_ref(), "{protocol}");

        // 26.x counts fluids: water, lava, a waterlogged fence and kelp.
        if protocol >= V26_1 {
            assert_eq!(counts, Some((blocks().len() as i16, 4)), "{protocol}");
        }
    }
}

/// 26.4 gave each kind of text argument its own number and numbers the
/// suggestions too (`SerializableArgumentTypes`, `SerializableSuggestionTypes`).
#[test]
fn commands_of_26_4_number_their_arguments_and_suggestions() {
    for table in Table::all().iter().filter(|table| table.protocol >= V26_4) {
        for (arg, number) in [
            (StringArg::SingleWord, 62),
            (StringArg::QuotablePhrase, 42),
            (StringArg::GreedyPhrase, 20),
        ] {
            let tree = CommandTreeS2c {
                commands: vec![Node {
                    children: vec![],
                    data: NodeData::Argument {
                        name: "a".into(),
                        parser: Parser::String(arg),
                        suggestion: Some(Suggestion::SummonableEntities),
                    },
                    executable: true,
                    redirect_node: None,
                }],
                root_index: VarInt(0),
            };
            let packets = translate(table, &tree);
            // One node: an executable argument with suggestions.
            let expected = vec![1, 0x16, 0, 1, b'a', number, 2, 0];
            assert_eq!(packets[0].1, expected, "{}", table.protocol);
        }
    }
}

/// Data that travels for a sign, head or banner needs such a block under it
/// (minecraft-data 1.12: sign 63 and 68, head 144, banner 176 and 177).
#[test]
fn old_releases_stand_the_right_block_under_block_entity_data() {
    for table in releases().filter(|table| table.protocol < V1_13) {
        for raw in 0..=BlockState::max_raw() {
            let block = BlockState::from_raw(raw).unwrap();
            let name = block.to_kind().to_str();
            let expected: &[i32] = match block.block_entity_kind() {
                Some(_) if name.ends_with("_sign") => &[63, 68],
                Some(_) if name.ends_with("banner") => &[176, 177],
                Some(_) if name.ends_with("_head") || name.ends_with("_skull") => &[144],
                _ => continue,
            };
            let id = table.state(block) >> 4;
            assert!(expected.contains(&id), "{}: {name} {id}", table.protocol);
        }
    }
}

#[test]
fn every_release_hears_a_view_distance_of_16() {
    let packet = ChunkLoadDistanceS2c {
        view_distance: VarInt(16),
    };
    for table in releases().filter(|table| table.protocol >= V1_14) {
        let packets = translate(table, &packet);
        assert_eq!(packets[0].1, [16], "{}", table.protocol);
    }
}

/// A client may send anything. Every packet number of every release gets noise,
/// long counts and short bodies, and none of it may bring the server down.
#[test]
fn noise_from_a_client_is_an_error_and_never_a_panic() {
    let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
    let mut next = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    for table in releases() {
        let mut new = Play::new(table, true);
        let mut old = crate::net::legacy::Play::default();
        let mut send = |id: i32, body: &[u8]| {
            let frame = PacketFrame {
                id,
                body: body.into(),
            };
            let mut encoder = PacketEncoder::new();
            let _ = if table.protocol == V1_8 {
                old.serverbound(frame, &mut encoder)
            } else {
                new.serverbound(frame, &mut encoder)
            };
        };
        for id in 0..80 {
            for round in 0..300 {
                let length = (next() % 48) as usize;
                let mut body: Vec<u8> = (0..length).map(|_| next() as u8).collect();
                match round % 4 {
                    // Small numbers reach deeper into a packet.
                    0 => body.iter_mut().for_each(|byte| *byte &= 3),
                    // A count of two billion, somewhere in the packet.
                    1 => {
                        let at = next() as usize % (length + 1);
                        body.splice(at..at, [0xff, 0xff, 0xff, 0xff, 0x07]);
                    }
                    2 => body.fill(0xff),
                    _ => {}
                }
                send(id, &body);
            }
        }
    }
}

/// Any slot, button and mode in any order, with a full window open, on every
/// release: a click may be refused but never overflows or leaves the window.
#[test]
fn any_run_of_clicks_keeps_the_server_up() {
    let wool = ItemStack::new(ItemKind::RedWool, 64, None);
    let open = OpenScreenS2c {
        window_id: VarInt(1),
        window_type: WindowType::Generic9x3,
        window_title: Cow::Owned(crate::net::clicks::chest_title("Chest")),
    };
    let contents = |window_id, slots: usize| InventoryS2c {
        window_id,
        state_id: VarInt(0),
        slots: Cow::Owned(vec![wool.clone(); slots]),
        carried_item: Cow::Owned(wool.clone()),
    };
    let mut seed = 0x2545_f491_4f6c_dd1d_u64;
    let mut next = move |limit: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % limit
    };
    for table in releases() {
        let mut new = Play::new(table, true);
        let mut old = crate::net::legacy::Play::default();
        let mut encoder = PacketEncoder::new();
        let mut hear = |frame: PacketFrame, encoder: &mut PacketEncoder| {
            if table.protocol == V1_8 {
                old.clientbound(frame, encoder).unwrap();
            } else {
                new.clientbound(frame, encoder).unwrap();
            }
        };
        hear(framed(&contents(0, 46)), &mut encoder);
        hear(framed(&open), &mut encoder);
        hear(framed(&contents(1, 63)), &mut encoder);
        let id = match table.protocol {
            V1_8 => 0x0e,
            _ => (0..80)
                .find(|id| table.serverbound(*id) == Some(In::Click))
                .unwrap(),
        };
        for _ in 0..3_000 {
            let window = next(2) as u8;
            let slot = match next(8) {
                0 => -999,
                1 => next(1 << 16) as i16,
                _ => next(65) as i16 - 1,
            };
            let button = match next(2) {
                0 => next(12) as i8,
                _ => next(256) as i8,
            };
            let mode = next(8) as i32;
            let mut body = vec![window];
            if table.protocol >= V1_17_1 {
                body.push(0); // Revision.
            }
            slot.encode(&mut body).unwrap();
            button.encode(&mut body).unwrap();
            if table.protocol < V1_17 {
                1i16.encode(&mut body).unwrap();
            }
            body.push(mode as u8);
            let frame = PacketFrame {
                id,
                body: body.as_slice().into(),
            };
            let _ = if table.protocol == V1_8 {
                old.serverbound(frame, &mut encoder)
            } else {
                new.serverbound(frame, &mut encoder)
            };
            encoder.take();
        }
    }
}

/// What stands in for a low block should be low too, or players hang in the air
/// over it (minecraft-data 1.12: slabs are 44, with data 5 for stone brick and
/// 6 for nether brick).
#[test]
fn low_blocks_stay_low_on_old_releases() {
    for table in releases().filter(|table| table.protocol < V1_13) {
        for (block, data) in [(BlockState::CAMPFIRE, 6), (BlockState::SCULK_SENSOR, 5)] {
            assert_eq!(table.state(block), 44 << 4 | data, "{}", table.protocol);
        }
    }
}
