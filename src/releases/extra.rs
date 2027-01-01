//! The packets for titles, teams, effects, windows and the entities beyond
//! players, villagers and items: readers that work from the protocol number
//! alone, so that 1.8 is checked with them too.

use valence::protocol::packets::play::boss_bar_s2c::{
    BossBarAction, BossBarColor, BossBarDivision, BossBarFlags,
};
use valence::protocol::packets::play::entity_attributes_s2c::AttributeModifier;
use valence::protocol::packets::play::entity_status_effect_s2c::Flags;
use valence::protocol::packets::play::particle_s2c::Particle;
use valence::protocol::packets::play::team_s2c::{
    CollisionRule, Mode as TeamMode, NameTagVisibility, TeamColor, TeamFlags,
};
use valence::Ident;

use super::*;

fn box_of(rows: WindowType, id: u8, title: Text) -> OpenScreenS2c<'static> {
    OpenScreenS2c {
        window_id: VarInt(id.into()),
        window_type: rows,
        window_title: Cow::Owned(title),
    }
}

/// Sends what the game uses for its overlays, effects and new entities.
pub(super) fn overlays(server: &mut Server, peer: &mut Peer, player: Entity) -> Result<()> {
    let protocol = peer.protocol;
    let before = |first: i32| protocol < first;

    server.send(
        player,
        &TitleS2c {
            title_text: Cow::Owned("Go".color(Color::RED)),
        },
    )?;
    server.send(
        player,
        &SubtitleS2c {
            subtitle_text: Cow::Owned("Soon".into_text()),
        },
    )?;
    server.send(
        player,
        &TitleFadeS2c {
            fade_in: 5,
            stay: 40,
            fade_out: 10,
        },
    )?;
    server.send(player, &ClearTitleS2c { reset: true })?;
    server.send(
        player,
        &PlayerListHeaderS2c {
            header: Cow::Owned("Top".color(Color::GOLD)),
            footer: Cow::Owned("Bottom".into_text()),
        },
    )?;
    let expected = [
        "title Go/red",
        "subtitle Soon",
        "times 5 40 10",
        "clear true",
        "header Top/gold | Bottom",
    ]
    .map(str::to_owned);
    peer.flush(server, player)
        .and_then(|said| check(&said, &expected))
        .context("titles")?;

    server.send(
        player,
        &TeamS2c {
            team_name: "red",
            mode: TeamMode::CreateTeam {
                team_display_name: Cow::Owned("Red".into_text()),
                friendly_flags: TeamFlags::new(),
                name_tag_visibility: NameTagVisibility::Never,
                collision_rule: CollisionRule::Never,
                team_color: TeamColor::Red,
                team_prefix: Cow::Owned("R ".into_text()),
                team_suffix: Cow::Owned("".into_text()),
                entities: vec!["one"],
            },
        },
    )?;
    server.send(
        player,
        &TeamS2c {
            team_name: "red",
            mode: TeamMode::AddEntities {
                entities: vec!["two"],
            },
        },
    )?;
    server.send(
        player,
        &TeamS2c {
            team_name: "red",
            mode: TeamMode::RemoveTeam,
        },
    )?;
    let created = if before(V1_13) {
        "team red 0 Red 'R §c' '' 0 never 12"
    } else if before(V1_21_5) {
        "team red 0 Red 'R ' '' 0 never 12"
    } else {
        "team red 0 Red 'R ' '' 0 1 12"
    };
    let expected = [
        format!("{created} [\"one\"]"),
        "team red 3 [\"two\"]".into(),
        "team red 1".into(),
    ];
    peer.flush(server, player)
        .and_then(|said| check(&said, &expected))
        .context("teams")?;

    // A sidebar hides its red numbers where the release can.
    server.send(
        player,
        &ScoreboardObjectiveUpdateS2c {
            objective_name: "side",
            mode: ObjectiveMode::Create {
                objective_display_name: Cow::Owned("Beds".into_text()),
                render_type: ObjectiveRenderType::Integer,
            },
        },
    )?;
    server.send(
        player,
        &ScoreboardDisplayS2c {
            position: ScoreboardPosition::Sidebar,
            score_name: "side",
        },
    )?;
    let mut expected = vec!["objective side 0 Beds".to_owned(), "display 1 side".into()];
    if !before(V1_20_3) {
        expected.push("objective side 2 Beds blank".into());
    }
    peer.flush(server, player)
        .and_then(|said| check(&said, &expected))
        .context("sidebar")?;

    let boss = |action| BossBarS2c {
        id: Uuid::from_u128(5),
        action,
    };
    server.send(
        player,
        &boss(BossBarAction::Add {
            title: Cow::Owned("Dragon".into_text()),
            health: 0.5,
            color: BossBarColor::Red,
            division: BossBarDivision::NoDivision,
            flags: BossBarFlags::new(),
        }),
    )?;
    server.send(player, &boss(BossBarAction::Remove))?;
    let expected = ["boss Dragon 0.5 2 0 0", "no boss"].map(str::to_owned);
    peer.flush(server, player)
        .and_then(|said| check(&said, &expected))
        .context("boss bar")?;

    effects(server, peer, player).context("effects")?;
    creatures(server, peer, player).context("entities")?;
    windows(server, peer, player).context("windows")
}

fn effects(server: &mut Server, peer: &mut Peer, player: Entity) -> Result<()> {
    let protocol = peer.protocol;
    let before = |first: i32| protocol < first;
    let property = |name: &str, value, modifiers| AttributeProperty {
        key: Ident::new(name.to_owned()).unwrap(),
        value,
        modifiers,
    };
    server.send(
        player,
        &EntityAttributesS2c {
            entity_id: VarInt(3),
            properties: vec![
                property("minecraft:generic.max_health", 40.0, vec![]),
                property(
                    "minecraft:generic.movement_speed",
                    0.1,
                    vec![AttributeModifier {
                        uuid: Uuid::from_u128(4),
                        amount: 0.3,
                        operation: 2,
                    }],
                ),
            ],
        },
    )?;
    let expected = ["attributes 3 [\"max_health=40\", \"movement_speed=0.1+0.3/2\"]".to_owned()];
    peer.flush(server, player)
        .and_then(|said| check(&said, &expected))
        .context("attributes")?;
    let at = BlockPos::new(-3, 66, 5);
    let wool = since(known::WOOL, protocol);
    server.send(
        player,
        &BlockEventS2c {
            position: at,
            action_id: 1,
            action_parameter: 1,
            block_type: BlockKind::Chest,
        },
    )?;
    server.send(
        player,
        &BlockBreakingProgressS2c {
            entity_id: VarInt(3),
            position: at,
            destroy_stage: 4,
        },
    )?;
    let chest = if before(V1_13) {
        54
    } else {
        since(known::CHEST, protocol)
    };
    let expected = [
        format!("block event [-3, 66, 5] 1 1 {chest}"),
        "breaking 3 [-3, 66, 5] 4".into(),
    ];
    peer.flush(server, player)
        .and_then(|said| check(&said, &expected))
        .context("block events")?;

    let burst = |particle| ParticleS2c {
        particle: Cow::Owned(particle),
        long_distance: false,
        position: DVec3::new(1.0, 65.0, 2.0),
        offset: Vec3::ZERO,
        max_speed: 0.0,
        count: 3,
    };
    server.send(player, &burst(Particle::Flame))?;
    server.send(player, &burst(Particle::Block(BlockState::RED_WOOL)))?;
    server.send(
        player,
        &burst(Particle::Dust {
            rgb: Vec3::new(1.0, 0.0, 0.0),
            scale: 1.0,
        }),
    )?;
    let at_text = "[1.0, 65.0, 2.0]";
    let (flame, crack, dust) = if before(V1_13) {
        (26, 37, 30)
    } else {
        (
            since(known::FLAME, protocol),
            since(known::CRACK, protocol),
            since(known::DUST, protocol),
        )
    };
    // Red wool is block 35 with data 14 before 1.13.
    let block = if before(V1_13) { 35 | 14 << 12 } else { wool };
    let mut expected = vec![
        format!("particle {flame} {at_text} x3"),
        format!("particle {crack} {at_text} x3 of {block}"),
    ];
    if before(V1_13) {
        expected.extend(vec![format!("particle {dust} {at_text} x0"); 3]);
    } else if before(V1_21_2) {
        expected.push(format!(
            "particle {dust} {at_text} x3 rgb [1.0, 0.0, 0.0] 1"
        ));
    } else {
        expected.push(format!("particle {dust} {at_text} x3 rgb ff0000 1"));
    }
    peer.flush(server, player)
        .and_then(|said| check(&said, &expected))
        .context("particles")?;

    server.send(
        player,
        &EntityStatusEffectS2c {
            entity_id: VarInt(0),
            effect_id: VarInt(1),
            amplifier: 1,
            duration: VarInt(600),
            flags: Flags::new().with_show_particles(true).with_show_icon(true),
            factor_codec: None,
        },
    )?;
    server.send(
        player,
        &RemoveEntityStatusEffectS2c {
            entity_id: VarInt(0),
            effect_id: VarInt(1),
        },
    )?;
    server.send(
        player,
        &ExperienceBarUpdateS2c {
            bar: 0.5,
            level: VarInt(7),
            total_xp: VarInt(100),
        },
    )?;
    server.send(
        player,
        &SetCameraEntityS2c {
            entity_id: VarInt(0),
        },
    )?;
    server.send(
        player,
        &EntityPassengersSetS2c {
            entity_id: VarInt(9),
            passengers: Cow::Borrowed(&[VarInt(0)]),
        },
    )?;
    server.send(
        player,
        &CooldownUpdateS2c {
            item_id: ItemKind::EnderPearl,
            cooldown_ticks: VarInt(20),
        },
    )?;
    server.send(
        player,
        &WorldTimeUpdateS2c {
            world_age: 10,
            time_of_day: 6000,
        },
    )?;
    let me = me(protocol);
    let speed = i32::from(before(V1_20_2));
    let pearl = if !before(V1_21_2) {
        "minecraft:ender_pearl".to_owned()
    } else if before(V1_13) {
        "368".to_owned()
    } else {
        since(known::PEARL_ITEM, protocol).to_string()
    };
    let expected = [
        format!("effect {me} {speed} 1 600"),
        format!("no effect {me} {speed}"),
        "experience 0.5 7 100".into(),
        format!("camera {me}"),
        format!("passengers 9 [{me}]"),
        format!("cooldown {pearl} 20"),
        "time 10 6000".into(),
    ];
    peer.flush(server, player)
        .and_then(|said| check(&said, &expected))
        .context("player effects")?;

    server.send(
        player,
        &ExplosionS2c {
            pos: DVec3::new(1.0, 65.0, 2.0),
            strength: 1.0,
            affected_blocks: Cow::Borrowed(&[]),
            player_motion: Vec3::new(0.5, 0.0, 0.0),
        },
    )?;
    let said = peer.flush(server, player)?;
    ensure!(
        said.len() == 3
            && said[0].starts_with("particle ")
            && said[1].starts_with("sound minecraft:entity.generic.explode ")
            && said[2] == format!("velocity {me} 4000 0 0"),
        "an explosion: {said:?}"
    );
    Ok(())
}

/// Spawns one of each new kind, which the reader checks by number.
fn creatures(server: &mut Server, peer: &mut Peer, player: Entity) -> Result<()> {
    let protocol = peer.protocol;
    let kinds = [
        (EntityKind::ARMOR_STAND, known::STAND, 78, "stand"),
        (EntityKind::ARROW, known::ARROW, 60, "arrow"),
        (EntityKind::TNT, known::TNT, 50, "tnt"),
        (EntityKind::ENDER_PEARL, known::PEARL, 65, "pearl"),
        (EntityKind::ENDER_DRAGON, known::DRAGON, 63, "dragon"),
        (EntityKind::FALLING_BLOCK, known::FALLING, 70, "falling"),
        (EntityKind::LIGHTNING, known::BOLT, 0, "bolt"),
    ];
    let mut expected = Vec::new();
    let mut ids = Vec::new();
    for (number, (kind, registry, old, name)) in kinds.into_iter().enumerate() {
        let id = 9100 + number as i32;
        ids.push(VarInt(id));
        server.send(
            player,
            &EntitySpawnS2c {
                entity_id: VarInt(id),
                object_uuid: Uuid::from_u128(id as u128),
                kind: VarInt(kind.get()),
                position: DVec3::new(1.0, 65.0, 2.0),
                pitch: ByteAngle(0),
                yaw: ByteAngle(0),
                head_yaw: ByteAngle(0),
                data: VarInt(0),
                velocity: Velocity([0; 3]),
            },
        )?;
        if name == "bolt" && protocol < V1_16 {
            expected.push(format!("bolt {id} [1.0, 65.0, 2.0]"));
            expected.push("thunder".into());
            continue;
        }
        if name == "bolt" && protocol < V1_17 {
            expected.push("thunder".into());
        }
        // Objects kept their own numbers until 1.14, mobs only until 1.13.
        let mob = name == "dragon";
        let number = if protocol < V1_13 || (protocol < V1_14 && !mob) {
            old
        } else {
            since(registry, protocol)
        };
        expected.push(format!("spawn {id} #{number} 1 65 2"));
    }
    let said = peer.flush(server, player)?;
    let said: Vec<_> = said
        .into_iter()
        .map(|line| {
            if line.contains(".thunder ") && line.contains(" 8 520 16 4 ") {
                "thunder".to_owned()
            } else {
                line.replace("villager", "kind").replace("item", "kind")
            }
        })
        .collect();
    check(&said, &expected).context("spawning")?;
    server.send(
        player,
        &EntitiesDestroyS2c {
            entity_ids: Cow::Owned(ids),
        },
    )?;
    peer.flush(server, player).map(drop)
}

/// A menu of three rows and a chest of one.
fn windows(server: &mut Server, peer: &mut Peer, player: Entity) -> Result<()> {
    server.send(
        player,
        &box_of(WindowType::Generic9x3, 7, "Maps".into_text()),
    )?;
    server.send(
        player,
        &InventoryS2c {
            window_id: 7,
            state_id: VarInt(1),
            slots: Cow::Owned(vec![ItemStack::EMPTY; 27]),
            carried_item: Cow::Owned(ItemStack::EMPTY),
        },
    )?;
    let chest = rustgate_sdk::link::marks::chest_title("Chest");
    server.send(player, &box_of(WindowType::Generic9x1, 8, chest))?;
    server.send(player, &CloseScreenS2c { window_id: 8 })?;
    let said = peer.flush(server, player)?;
    ensure!(said.len() >= 4, "{said:?}");
    ensure!(said[0] == "open 7 Maps x27", "{said:?}");
    ensure!(said[1].starts_with("contents 7/63 ["), "{said:?}");
    ensure!(said.contains(&"open 8 Chest x9".to_owned()), "{said:?}");
    ensure!(said.last() == Some(&"close 8".to_owned()), "{said:?}");
    Ok(())
}
