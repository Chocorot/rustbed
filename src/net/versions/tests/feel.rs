//! What a player would feel rather than read: hearts, armor, digging, aim and
//! items that lie still, one packet at a time on every release. The numbers come
//! from minecraft-data, the data reports and the client jars.

use valence::client::ReceivedPacket;
use valence::protocol::packets::play::entity_attributes_s2c::AttributeModifier;

use super::super::Play;
use super::*;
use crate::net::legacy;

/// Until 1.21.8 the hearts of absorption came before the skin parts.
const ABSORPTION: Since = &[
    (47, 17),
    (107, 10),
    (210, 11),
    (477, 13),
    (573, 14),
    (755, 15),
    (773, 17),
];

/// The adapter of one client, without a connection.
enum Client {
    Old(Box<legacy::Play>),
    New(Box<Play>),
}

struct Screen {
    table: &'static Table,
    client: Client,
}

type Sent = Vec<(i32, Vec<u8>)>;

/// Every release that is translated, 1.8 first.
fn screens() -> impl Iterator<Item = Screen> {
    std::iter::once(&OLDEST)
        .chain(Table::all())
        .filter(|table| table.protocol != V1_20)
        .map(|table| Screen {
            table,
            client: if table.protocol == V1_8 {
                Client::Old(Box::default())
            } else {
                Client::New(Box::new(Play::new(table, true)))
            },
        })
}

fn frames(mut encoder: PacketEncoder) -> Sent {
    let mut decoder = PacketDecoder::new();
    decoder.queue_bytes(encoder.take());
    std::iter::from_fn(|| decoder.try_next_packet().unwrap())
        .map(|packet| (packet.id, packet.body.to_vec()))
        .collect()
}

impl Screen {
    fn protocol(&self) -> i32 {
        self.table.protocol
    }

    /// What the client gets for a packet of the game.
    fn show<P: Packet + Encode>(&mut self, packet: &P) -> Sent {
        let mut body = Vec::new();
        packet.encode(&mut body).unwrap();
        let frame = PacketFrame {
            id: P::ID,
            body: body.as_slice().into(),
        };
        let mut encoder = PacketEncoder::new();
        match &mut self.client {
            Client::Old(play) => play.clientbound(frame, &mut encoder).unwrap(),
            Client::New(play) => play.clientbound(frame, &mut encoder).unwrap(),
        }
        frames(encoder)
    }

    /// What the game and the client get for a packet of the client.
    fn act(&mut self, id: i32, body: &[u8]) -> (Vec<ReceivedPacket>, Sent) {
        let frame = PacketFrame {
            id,
            body: body.into(),
        };
        let mut encoder = PacketEncoder::new();
        let packets = match &mut self.client {
            Client::Old(play) => play.serverbound(frame, &mut encoder).unwrap(),
            Client::New(play) => play.serverbound(frame, &mut encoder).unwrap(),
        };
        (packets, frames(encoder))
    }

    /// The bodies of one kind of packet among these.
    fn only(&self, sent: &Sent, packet: Out) -> Vec<Vec<u8>> {
        let id = self.table.clientbound[packet as usize];
        assert!(id >= 0, "{}: no {packet:?}", self.protocol());
        sent.iter()
            .filter(|(sent, _)| *sent == id)
            .map(|(_, body)| body.clone())
            .collect()
    }

    /// The window and number of each slot among these packets.
    fn slots(&self, sent: &Sent) -> Vec<(i8, i16)> {
        let read = |data: Vec<u8>| {
            let mut body = Body(&data);
            let window = body.i8().unwrap();
            if self.protocol() >= V1_17_1 {
                body.var().unwrap();
            }
            (window, body.i16().unwrap())
        };
        let found = self.only(sent, Out::SetSlot).into_iter().map(read);
        // Older releases get the cursor as a slot, after the whole window.
        found.filter(|slot| *slot != (-1, -1)).collect()
    }

    /// The windows that are sent whole among these packets.
    fn windows(&self, sent: &Sent) -> Vec<u8> {
        let found = self.only(sent, Out::WindowItems).into_iter();
        found.map(|data| data[0]).collect()
    }

    /// The attributes among these packets, by the name of 1.20.5 or number.
    fn attributes(&self, sent: &Sent) -> Vec<(String, f64)> {
        let mut found = Vec::new();
        for data in self.only(sent, Out::Attributes) {
            let mut body = Body(&data);
            let id = body.var().unwrap();
            assert_eq!(id, if self.protocol() < V26_2 { 0 } else { i32::MAX });
            let count = if self.protocol() < V1_17 {
                body.i32().unwrap()
            } else {
                body.var().unwrap()
            };
            for _ in 0..count {
                let name = if self.protocol() < V1_20_5 {
                    body.string().unwrap()
                } else {
                    body.var().unwrap().to_string()
                };
                found.push((name, body.f64().unwrap()));
                assert_eq!(body.count().unwrap(), 0);
            }
            body.done().unwrap();
        }
        found
    }
}

fn attribute(name: &str, value: f64) -> AttributeProperty<'static> {
    AttributeProperty {
        key: valence::Ident::new(name.to_owned()).unwrap(),
        value,
        modifiers: Vec::new(),
    }
}

fn own(properties: Vec<AttributeProperty<'static>>) -> EntityAttributesS2c<'static> {
    EntityAttributesS2c {
        entity_id: VarInt(0),
        properties,
    }
}

fn respawn() -> PlayerRespawnS2c<'static> {
    PlayerRespawnS2c {
        dimension_type_name: ident!("overworld").into(),
        dimension_name: ident!("overworld").into(),
        hashed_seed: 0,
        game_mode: GameMode::Survival,
        previous_game_mode: None.into(),
        is_debug: false,
        is_flat: true,
        copy_metadata: true,
        last_death_location: None,
        portal_cooldown: VarInt(0),
    }
}

/// 1.8 adds up the armor it wears by itself.
#[test]
fn the_armor_bar_fills_on_every_release() {
    for mut screen in screens() {
        let protocol = screen.protocol();
        let sent = screen.show(&own(vec![attribute("minecraft:generic.armor", 11.0)]));
        let expected = match protocol {
            V1_8 => Vec::new(),
            ..V1_16 => vec![("generic.armor".to_owned(), 11.0)],
            V1_16..V1_20_5 => vec![("minecraft:generic.armor".to_owned(), 11.0)],
            _ => vec![(since(known::ARMOR, protocol).to_string(), 11.0)],
        };
        assert_eq!(screen.attributes(&sent), expected, "{protocol}");
    }
}

#[test]
fn golden_hearts_show_on_every_release() {
    for mut screen in screens() {
        let protocol = screen.protocol();
        screen.show(&PlayerSpawnS2c {
            entity_id: VarInt(5),
            player_uuid: Uuid::from_u128(5),
            position: DVec3::ZERO,
            yaw: ByteAngle(0),
            pitch: ByteAngle(0),
        });
        let mut fields = vec![15, 3];
        fields.extend(4f32.to_be_bytes());
        fields.push(255);
        let sent = screen.show(&EntityTrackerUpdateS2c {
            entity_id: VarInt(5),
            tracked_values: RawBytes(&fields),
        });
        let index = since(ABSORPTION, protocol) as u8;
        let mut expected = match protocol {
            V1_8 => vec![5, 3 << 5 | index],
            ..V1_19_3 => vec![5, index, 2],
            _ => vec![5, index, 3],
        };
        expected.extend(4f32.to_be_bytes());
        expected.push(if protocol == V1_8 { 127 } else { 255 });
        assert_eq!(screen.only(&sent, Out::Metadata), [expected], "{protocol}");
    }
}

fn slot(window_id: i8, slot_idx: i16, item: ItemStack) -> ScreenHandlerSlotUpdateS2c<'static> {
    ScreenHandlerSlotUpdateS2c {
        window_id,
        state_id: VarInt(1),
        slot_idx,
        slot_data: Cow::Owned(item),
    }
}

fn chest() -> OpenScreenS2c<'static> {
    OpenScreenS2c {
        window_id: VarInt(3),
        window_type: WindowType::Generic9x3,
        window_title: Cow::Owned("Chest".into_text()),
    }
}

/// Valence numbers the offhand after the hotbar of an open window. No client has
/// that slot, and all but the oldest crash or leave over it.
#[test]
fn the_offhand_changes_while_a_chest_is_open() {
    for mut screen in screens() {
        let protocol = screen.protocol();
        screen.show(&chest());
        let sent = screen.show(&slot(3, 27 + 35, ItemStack::new(ItemKind::Stone, 1, None)));
        assert_eq!(screen.slots(&sent), [(3, 62)], "{protocol}");
        let shield = ItemStack::new(ItemKind::Shield, 1, None);
        let sent = screen.show(&slot(3, 27 + 36, shield));
        // The player's own window has the slot, and takes it at any time.
        let expected: &[_] = if protocol == V1_8 { &[] } else { &[(0, 45)] };
        assert_eq!(screen.slots(&sent), expected, "{protocol}");
    }
}

/// An item bought just before Escape: the server still writes about the shop,
/// which the client has left, and would never repeat it.
#[test]
fn an_item_that_arrives_as_the_window_closes_is_seen() {
    for mut screen in screens() {
        let protocol = screen.protocol();
        let wool = ItemStack::new(ItemKind::RedWool, 16, None);
        screen.show(&chest());
        screen.show(&slot(3, 27, wool.clone()));
        let close = if protocol == V1_8 {
            0x0d
        } else {
            screen.table.serverbound[In::CloseWindow as usize]
        };
        let (_, sent) = screen.act(close, &[3]);
        assert_eq!(
            screen.windows(&sent),
            [0],
            "{protocol}: sent too early to see"
        );
        let sent = screen.show(&slot(3, 27 + 27, wool.clone()));
        assert_eq!(screen.slots(&sent), [(0, 36)], "{protocol}: sent too late");
        // The next window may count its slots as before.
        screen.show(&OpenScreenS2c {
            window_id: VarInt(4),
            ..chest()
        });
        let sent = screen.show(&slot(4, 27, wool));
        assert_eq!(screen.slots(&sent), [(4, 27)], "{protocol}");
        // Closing the inventory itself changes nothing.
        let (_, sent) = screen.act(close, &[0]);
        assert_eq!(screen.windows(&sent), [0u8; 0], "{protocol}");
    }
}

/// The view tilts away from the blow. Older clients never learn where from.
#[test]
fn a_blow_tilts_the_view_since_1_19_4() {
    for mut screen in screens() {
        let sent = screen.show(&DamageTiltS2c {
            entity_id: VarInt(0),
            yaw: 90.0,
        });
        if screen.protocol() < V1_19_4 {
            assert!(sent.is_empty(), "{}", screen.protocol());
            continue;
        }
        let mut expected = Vec::new();
        let own = if screen.protocol() < V26_2 {
            0
        } else {
            i32::MAX
        };
        VarInt(own).encode(&mut expected).unwrap();
        90f32.encode(&mut expected).unwrap();
        assert_eq!(screen.only(&sent, Out::HurtAnimation), [expected]);
    }
}

#[test]
fn a_1_20_1_client_never_gets_a_slot_its_window_lacks() {
    use crate::net::{Session, Version};

    let mut session = Session::new(Version::Modern, true);
    let mut batch = PacketEncoder::new();
    batch.append_packet(&chest()).unwrap();
    let stone = ItemStack::new(ItemKind::Stone, 1, None);
    batch.append_packet(&slot(3, 27, stone.clone())).unwrap();
    batch.append_packet(&slot(3, 27 + 36, stone)).unwrap();
    let last = HealthUpdateS2c {
        health: 20.0,
        food: VarInt(20),
        food_saturation: 5.0,
    };
    batch.append_packet(&last).unwrap();
    let mut encoder = PacketEncoder::new();
    let mut order = crate::net::order::Order::default();
    let batch = order.arrange(batch.take(), &mut PacketDecoder::new());
    for sent in batch.unwrap() {
        session.clientbound(sent, &mut encoder).unwrap();
    }
    let sent = frames(encoder);
    let ids: Vec<_> = sent.iter().map(|(id, _)| *id).collect();
    let expected = [
        OpenScreenS2c::ID,
        ScreenHandlerSlotUpdateS2c::ID,
        ScreenHandlerSlotUpdateS2c::ID,
        HealthUpdateS2c::ID,
    ];
    assert_eq!(ids, expected);
    let offhand = ScreenHandlerSlotUpdateS2c::decode(&mut &sent[2].1[..]).unwrap();
    assert_eq!((offhand.window_id, offhand.slot_idx), (0, 45));
    assert_eq!(offhand.slot_data.item, ItemKind::Stone);
}

/// Clients from 1.21 on tell where they aim with the use itself, and no longer
/// in a movement packet just before it.
#[test]
fn a_shot_goes_where_the_client_aims() {
    for mut screen in screens().filter(|screen| screen.protocol() >= V1_21) {
        let protocol = screen.protocol();
        let id = |packet: In| screen.table.serverbound[packet as usize];
        let (look, item) = (id(In::Look), id(In::UseItem));
        let mut body = Vec::new();
        [10f32, 20.0].encode(&mut body).unwrap();
        body.push(0); // In the air.
        screen.act(look, &body);
        let mut body = vec![0, 9]; // Main hand, sequence.
        [90f32, -45.0].encode(&mut body).unwrap();
        let (packets, _) = screen.act(item, &body);
        let ids: Vec<_> = packets.iter().map(|packet| packet.id).collect();
        let expected = [LookAndOnGroundC2s::ID, PlayerInteractItemC2s::ID];
        assert_eq!(ids, expected, "{protocol}");
        let aim = LookAndOnGroundC2s::decode(&mut &packets[0].body[..]).unwrap();
        assert_eq!((aim.yaw, aim.pitch), (90.0, -45.0));
        assert!(!aim.on_ground, "{protocol}");
    }
}

/// A client gives a new item a random push of its own, unless it is told a speed.
#[test]
fn a_resting_item_does_not_hop_when_it_comes_into_view() {
    for mut screen in screens() {
        let protocol = screen.protocol();
        let sent = screen.show(&EntitySpawnS2c {
            entity_id: VarInt(9),
            object_uuid: Uuid::from_u128(9),
            kind: VarInt(EntityKind::ITEM.get()),
            position: DVec3::ZERO,
            pitch: ByteAngle(0),
            yaw: ByteAngle(0),
            head_yaw: ByteAngle(0),
            data: VarInt(0),
            velocity: Velocity([0; 3]),
        });
        let spawns = screen.only(&sent, Out::SpawnEntity);
        assert_eq!(spawns.len(), 1);
        if protocol == V1_8 {
            // Number, kind, position, angles, then whether a speed follows.
            assert_eq!(spawns[0][16..], [0, 0, 0, 1, 0, 0, 0, 0, 0, 0]);
        }
        let told = screen.only(&sent, Out::Velocity);
        if (V1_14..V1_21_9).contains(&protocol) {
            assert_eq!(told, [[9, 0, 0, 0, 0, 0, 0]], "{protocol}");
        } else {
            assert!(told.is_empty(), "{protocol}");
        }
    }
}

/// Until 1.15 a change of world makes a player with the attributes of a new one.
#[test]
fn attack_speed_outlives_a_change_of_world() {
    for mut screen in screens() {
        let protocol = screen.protocol();
        screen.show(&own(vec![
            attribute("minecraft:generic.attack_speed", 100.0),
            attribute("minecraft:generic.max_health", 20.0),
        ]));
        // A new player does not sprint, so neither may its speed.
        let mut speed = attribute("minecraft:generic.movement_speed", 0.1);
        speed.modifiers.push(AttributeModifier {
            uuid: Uuid::from_u128(1),
            amount: 0.3,
            operation: 2,
        });
        let health = attribute("minecraft:generic.max_health", 30.0);
        screen.show(&own(vec![health, speed]));
        let sent = screen.show(&respawn());
        let mut again = screen.attributes(&sent);
        again.sort_by(|a, b| a.0.cmp(&b.0));
        let name = |name: &str| format!("generic.{name}");
        let expected = match protocol {
            V1_8 => vec![(name("maxHealth"), 30.0), (name("movementSpeed"), 0.1)],
            ..V1_16 => vec![
                (name("attackSpeed"), 100.0),
                (name("maxHealth"), 30.0),
                (name("movementSpeed"), 0.1),
            ],
            _ => Vec::new(),
        };
        assert_eq!(again, expected, "{protocol}");
        if !expected.is_empty() {
            let id = screen.table.clientbound[Out::Respawn as usize];
            assert_eq!(sent[0].0, id, "{protocol}: first the respawn");
        }
    }
}

/// A teleport that only turns the head has no place that an answer could match.
#[test]
fn turning_a_1_8_player_does_not_freeze_them() {
    let mut screen = screens().next().unwrap();
    let flags = PlayerPositionLookFlags::new()
        .with_x(true)
        .with_y(true)
        .with_z(true)
        .with_y_rot(true);
    screen.show(&PlayerPositionLookS2c {
        position: DVec3::ZERO,
        yaw: 0.0,
        pitch: 60.0,
        flags,
        teleport_id: VarInt(4),
    });
    // The client walked on before the packet arrived.
    let mut body = Vec::new();
    DVec3::new(7.0, 64.0, 7.0).encode(&mut body).unwrap();
    body.push(1);
    let (packets, _) = screen.act(0x04, &body);
    assert_eq!(packets.len(), 1, "a step is no answer");
    body.pop();
    [0f32, 60.0].encode(&mut body).unwrap();
    body.push(1);
    let (packets, _) = screen.act(0x06, &body);
    let ids: Vec<_> = packets.iter().map(|packet| packet.id).collect();
    assert_eq!(ids, [TeleportConfirmC2s::ID, FullC2s::ID]);
}

#[test]
fn the_heads_of_players_have_their_owner() {
    let mut nbt = Compound::new();
    nbt.insert("SkullOwner", "Steve");
    let head = ItemStack::new(ItemKind::PlayerHead, 1, Some(nbt));
    for table in Table::all().iter().filter(|t| t.protocol >= V1_20_5) {
        let mut out = Vec::new();
        items::stack(table, &head, &mut out).unwrap();
        let mut expected = vec![1, 5]; // A name, with its length.
        expected.extend(b"Steve");
        expected.extend([0, 0]); // Neither a number nor textures.
        let found = out.windows(expected.len()).any(|part| part == expected);
        assert!(found, "{}: {out:?}", table.protocol);
    }
}

fn pickaxe(level: i16) -> ItemStack {
    let mut entry = Compound::new();
    entry.insert("id", "minecraft:efficiency");
    entry.insert("lvl", level);
    let mut nbt = Compound::new();
    nbt.insert("Enchantments", List::Compound(vec![entry]));
    ItemStack::new(ItemKind::IronPickaxe, 1, Some(nbt))
}

/// Clients from 1.21 on read Efficiency from an attribute that the server works
/// out: the level squared and one more, for the item in the hand.
#[test]
fn an_efficient_tool_digs_faster_on_every_release() {
    for mut screen in screens() {
        let protocol = screen.protocol();
        let told = |value: f64| match protocol {
            ..V1_21 => Vec::new(),
            _ => vec![(since(known::MINING, protocol).to_string(), value)],
        };
        let mut slots = vec![ItemStack::EMPTY; 46];
        slots[37] = pickaxe(3);
        let sent = screen.show(&InventoryS2c {
            window_id: 0,
            state_id: VarInt(1),
            slots: Cow::Owned(slots),
            carried_item: Cow::Owned(ItemStack::EMPTY),
        });
        assert_eq!(screen.attributes(&sent), [], "{protocol}: not in the hand");
        let held = if protocol == V1_8 {
            0x09
        } else {
            screen.table.serverbound[In::HeldSlot as usize]
        };
        let (_, sent) = screen.act(held, &[0, 1]);
        assert_eq!(screen.attributes(&sent), told(10.0), "{protocol}");
        let sent = screen.show(&slot(0, 37, pickaxe(5)));
        assert_eq!(
            screen.attributes(&sent),
            told(26.0),
            "{protocol}: a better one"
        );
        let sent = screen.show(&slot(0, 40, ItemStack::new(ItemKind::Stone, 1, None)));
        assert_eq!(screen.attributes(&sent), [], "{protocol}: nothing new");
        let sent = screen.show(&UpdateSelectedSlotS2c { slot: 2 });
        assert_eq!(screen.attributes(&sent), told(0.0), "{protocol}: put away");
        // A slot that no hotbar has must not end the server.
        screen.act(held, &[0x7f, 0xff]);
    }
}
