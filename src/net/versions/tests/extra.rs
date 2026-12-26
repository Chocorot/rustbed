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

/// The number of the client's own entity.
fn me(protocol: i32) -> i32 {
    if protocol < V26_2 {
        0
    } else {
        i32::MAX
    }
}

/// A component as its text, with `/color` for one that has a color.
fn styled(protocol: i32, body: &mut Body) -> Result<String> {
    let (text, color) = if protocol < V1_20_3 {
        let value: Json = serde_json::from_str(&body.string()?)?;
        let text = value.as_str().or_else(|| value["text"].as_str());
        let color = value["color"].as_str().map(str::to_owned);
        (text.context("no text")?.to_owned(), color)
    } else {
        match body.nbt()? {
            Value::String(text) => (text, None),
            Value::Compound(value) => {
                let Some(Value::String(text)) = value.get("text") else {
                    bail!("component without text: {value:?}");
                };
                let color = match value.get("color") {
                    Some(Value::String(color)) => Some(color.clone()),
                    _ => None,
                };
                (text.clone(), color)
            }
            other => bail!("text is {other:?}"),
        }
    };
    Ok(color.map_or(text.clone(), |color| format!("{text}/{color}")))
}

fn position(protocol: i32, body: &mut Body) -> Result<[i64; 3]> {
    let packed = body.i64()?;
    Ok(if protocol < V1_14 {
        [packed >> 38, packed << 26 >> 52, packed << 38 >> 38]
    } else {
        [packed >> 38, packed << 52 >> 52, packed << 26 >> 38]
    })
}

fn names(body: &mut Body) -> Result<Vec<String>> {
    (0..body.count()?).map(|_| body.string()).collect()
}

pub(super) fn describe(protocol: i32, packet: Out, body: &mut Body) -> Result<String> {
    Ok(match packet {
        Out::OldTitle => match (body.var()?, protocol >= V1_11) {
            (0, _) => format!("title {}", styled(protocol, body)?),
            (1, _) => format!("subtitle {}", styled(protocol, body)?),
            (2, false) | (3, true) => times(body)?,
            (3, false) | (4, true) => "clear false".into(),
            (4, false) | (5, true) => "clear true".into(),
            (action, _) => bail!("title action {action}"),
        },
        Out::Title => format!("title {}", styled(protocol, body)?),
        Out::Subtitle => format!("subtitle {}", styled(protocol, body)?),
        Out::TitleTimes => times(body)?,
        Out::ClearTitles => format!("clear {}", body.bool()?),
        Out::ListHeader => {
            let header = styled(protocol, body)?;
            format!("header {header} | {}", styled(protocol, body)?)
        }
        Out::Team => team(protocol, body)?,
        Out::BossBar => boss(protocol, body)?,
        Out::BlockEvent => {
            let at = position(protocol, body)?;
            let (action, value) = (body.u8()?, body.u8()?);
            format!("block event {at:?} {action} {value} {}", body.var()?)
        }
        Out::BlockBreak => {
            let id = body.var()?;
            let at = position(protocol, body)?;
            format!("breaking {id} {at:?} {}", body.u8()?)
        }
        Out::Particle => particle(protocol, body)?,
        Out::Effect => {
            let entity = body.var()?;
            let effect = if protocol < V1_18_2 {
                body.i8()?.into()
            } else {
                body.var()?
            };
            let amplifier = if protocol >= V1_20_5 {
                body.var()?
            } else {
                body.i8()?.into()
            };
            let duration = body.var()?;
            let hidden = if protocol < V1_9 {
                body.bool()?
            } else {
                match body.u8()? {
                    6 => false,
                    4 => true, // The icon alone.
                    flags => bail!("effect flags {flags}"),
                }
            };
            let hidden = if hidden { " hidden" } else { "" };
            if (V1_19..V1_20_5).contains(&protocol) {
                ensure!(!body.bool()?, "effect factor");
            }
            format!("effect {entity} {effect} {amplifier} {duration}{hidden}")
        }
        Out::RemoveEffect => {
            let entity = body.var()?;
            let effect = if protocol < V1_18_2 {
                body.i8()?.into()
            } else {
                body.var()?
            };
            format!("no effect {entity} {effect}")
        }
        Out::Experience => {
            let bar = body.f32()?;
            format!("experience {bar} {} {}", body.var()?, body.var()?)
        }
        Out::Camera => format!("camera {}", body.var()?),
        Out::Passengers if protocol < V1_9 => {
            let (rider, vehicle) = (body.i32()?, body.i32()?);
            ensure!(!body.bool()?, "a leash");
            format!("attach {rider} {vehicle}")
        }
        Out::Passengers => {
            let vehicle = body.var()?;
            let riders: Vec<_> = (0..body.count()?)
                .map(|_| body.var())
                .collect::<Result<_>>()?;
            format!("passengers {vehicle} {riders:?}")
        }
        Out::Cooldown => {
            let item = if protocol >= V1_21_2 {
                body.string()?
            } else {
                body.var()?.to_string()
            };
            format!("cooldown {item} {}", body.var()?)
        }
        Out::Time => {
            let age = body.i64()?;
            let time = if protocol < V1_21_2 {
                body.i64()?
            } else if protocol < V26_1 {
                let time = body.i64()?;
                if body.bool()? {
                    time
                } else {
                    -time
                }
            } else {
                ensure!(body.var()? == 1 && body.var()? == 0, "which clock");
                let time = body.get::<valence::protocol::VarLong>()?.0;
                ensure!(body.f32()? == 0.0, "part of a tick");
                match body.f32()? {
                    1.0 => time,
                    0.0 => -time,
                    rate => bail!("clock rate {rate}"),
                }
            };
            format!("time {age} {time}")
        }
        Out::SpawnGlobal => {
            let id = body.var()?;
            ensure!(body.u8()? == 1, "not lightning");
            let at = if protocol < V1_9 {
                [body.i32()?, body.i32()?, body.i32()?].map(|part| f64::from(part) / 32.0)
            } else {
                body.xyz()?
            };
            format!("bolt {id} {at:?}")
        }
        other => bail!("no reader for {other:?}"),
    })
}

fn times(body: &mut Body) -> Result<String> {
    Ok(format!(
        "times {} {} {}",
        body.i32()?,
        body.i32()?,
        body.i32()?
    ))
}

fn team(protocol: i32, body: &mut Body) -> Result<String> {
    let name = body.string()?;
    let mode = body.i8()?;
    let mut said = format!("team {name} {mode}");
    if matches!(mode, 0 | 2) {
        let settings = if protocol < V1_13 {
            let title = body.string()?;
            let (prefix, suffix) = (body.string()?, body.string()?);
            let flags = body.u8()?;
            let visibility = body.string()?;
            if protocol >= V1_9 {
                let collision = body.string()?;
                ensure!(matches!(&*collision, "never" | "always"), "collision");
            }
            let color = body.i8()?;
            format!("{title} '{prefix}' '{suffix}' {flags} {visibility} {color}")
        } else {
            let title = styled(protocol, body)?;
            let (flags, visibility, color, prefix, suffix);
            if protocol >= V26_2 {
                prefix = styled(protocol, body)?;
                suffix = styled(protocol, body)?;
                visibility = body.var()?.to_string();
                ensure!(body.var()? <= 1, "collision");
                color = if body.bool()? { body.var()? } else { -1 };
                flags = body.u8()?;
            } else {
                flags = body.u8()?;
                if protocol >= V1_21_5 {
                    visibility = body.var()?.to_string();
                    ensure!(body.var()? <= 1, "collision");
                } else {
                    visibility = body.string()?;
                    let collision = body.string()?;
                    ensure!(matches!(&*collision, "never" | "always"), "collision");
                }
                color = body.var()?;
                prefix = styled(protocol, body)?;
                suffix = styled(protocol, body)?;
            }
            format!("{title} '{prefix}' '{suffix}' {flags} {visibility} {color}")
        };
        said += &format!(" {settings}");
    }
    if matches!(mode, 0 | 3 | 4) {
        said += &format!(" {:?}", names(body)?);
    }
    Ok(said)
}

fn boss(protocol: i32, body: &mut Body) -> Result<String> {
    body.uuid()?;
    Ok(match body.var()? {
        0 => {
            let title = styled(protocol, body)?;
            let health = body.f32()?;
            let (color, division) = (body.var()?, body.var()?);
            format!("boss {title} {health} {color} {division} {}", body.u8()?)
        }
        1 => "no boss".into(),
        other => bail!("boss action {other}"),
    })
}

fn particle(protocol: i32, body: &mut Body) -> Result<String> {
    let mut id = 0;
    if protocol >= V26_3 {
        // The ID and the data come first.
        id = body.var()?;
        let data = data(protocol, id, body)?;
        body.bool()?; // Long distance.
        ensure!(!body.bool()?, "particle setting");
        let at = body.xyz()?;
        let offset = [body.f32()?, body.f32()?, body.f32()?];
        ensure!(body.take(12).is_ok(), "speed");
        let count = body.var()?;
        ensure!(body.var()? == 0, "randomization");
        let _ = offset;
        return Ok(format!("particle {id} {at:?} x{count}{data}"));
    }
    if protocol < V1_19 {
        id = body.i32()?;
    } else if protocol < V1_20_5 {
        id = body.var()?;
    }
    body.bool()?; // Long distance.
    if protocol >= V1_21_4 {
        ensure!(!body.bool()?, "forced");
    }
    let at = if protocol < V1_15 {
        [body.f32()?, body.f32()?, body.f32()?].map(f64::from)
    } else {
        body.xyz()?
    };
    body.take(16)?; // Offset and speed.
    let count = body.i32()?;
    if protocol >= V1_20_5 {
        id = body.var()?;
    }
    let data = data(protocol, id, body)?;
    Ok(format!("particle {id} {at:?} x{count}{data}"))
}

/// What follows a particle, for the ones the test sends.
fn data(protocol: i32, id: i32, body: &mut Body) -> Result<String> {
    let (dust, crack) = if protocol < V1_13 {
        (30, 37)
    } else {
        (since(known::DUST, protocol), since(known::CRACK, protocol))
    };
    if id == crack {
        return Ok(format!(" of {}", body.var()?));
    }
    // Old releases color their dust with the spread instead.
    if id != dust || protocol < V1_13 {
        return Ok(String::new());
    }
    if protocol >= V1_21_2 {
        let color = body.i32()?;
        return Ok(format!(" rgb {color:06x} {}", body.f32()?));
    }
    let color = [body.f32()?, body.f32()?, body.f32()?];
    Ok(format!(" rgb {color:?} {}", body.f32()?))
}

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
    let chest = super::super::super::clicks::chest_title("Chest");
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

/// 1.8 joins outside the harness, so its overlays are read from the adapter.
#[test]
fn overlays_reach_a_1_8_client() {
    let mut play = super::super::super::legacy::Play::default();
    let mut said = |packet: PacketFrame| -> Vec<String> {
        let mut encoder = PacketEncoder::new();
        play.clientbound(packet, &mut encoder).unwrap();
        let mut decoder = PacketDecoder::new();
        decoder.queue_bytes(encoder.take());
        std::iter::from_fn(|| decoder.try_next_packet().unwrap())
            .map(|frame| {
                let packet = [
                    Out::OldTitle,
                    Out::ListHeader,
                    Out::Team,
                    Out::Effect,
                    Out::Passengers,
                    Out::SpawnGlobal,
                    Out::BlockBreak,
                    Out::Particle,
                ]
                .into_iter()
                .find(|packet| OLDEST.clientbound[*packet as usize] == frame.id)
                .unwrap_or_else(|| panic!("packet {}", frame.id));
                let mut body = Body(&frame.body);
                let line = describe(47, packet, &mut body).unwrap();
                body.done().unwrap();
                line
            })
            .collect()
    };
    fn frame<P: Packet + Encode>(packet: &P) -> PacketFrame {
        let mut body = Vec::new();
        packet.encode(&mut body).unwrap();
        PacketFrame {
            id: P::ID,
            body: body.as_slice().into(),
        }
    }
    let title = TitleS2c {
        title_text: Cow::Owned("Go".color(Color::RED)),
    };
    assert_eq!(said(frame(&title)), ["title Go/red"]);
    let times = TitleFadeS2c {
        fade_in: 1,
        stay: 2,
        fade_out: 3,
    };
    assert_eq!(said(frame(&times)), ["times 1 2 3"]);
    assert_eq!(
        said(frame(&ClearTitleS2c { reset: false })),
        ["clear false"]
    );
    let team = TeamS2c {
        team_name: "red",
        mode: TeamMode::CreateTeam {
            team_display_name: Cow::Owned("Red".into_text()),
            friendly_flags: TeamFlags::new(),
            name_tag_visibility: NameTagVisibility::Never,
            collision_rule: CollisionRule::Never,
            team_color: TeamColor::Red,
            team_prefix: Cow::Owned("A very long prefix".into_text()),
            team_suffix: Cow::Owned("".into_text()),
            entities: vec!["one"],
        },
    };
    assert_eq!(
        said(frame(&team)),
        ["team red 0 Red 'A very long pr§c' '' 0 never 12 [\"one\"]"]
    );
    let effect = EntityStatusEffectS2c {
        entity_id: VarInt(4),
        effect_id: VarInt(1),
        amplifier: 0,
        duration: VarInt(20),
        flags: Flags::new().with_show_particles(true),
        factor_codec: None,
    };
    assert_eq!(said(frame(&effect)), ["effect 4 1 0 20"]);
    let riding = |riders: &'static [VarInt]| EntityPassengersSetS2c {
        entity_id: VarInt(9),
        passengers: Cow::Borrowed(riders),
    };
    assert_eq!(said(frame(&riding(&[VarInt(4)]))), ["attach 4 9"]);
    assert_eq!(said(frame(&riding(&[]))), ["attach 4 -1"]);
    let flame = ParticleS2c {
        particle: Cow::Owned(Particle::Flame),
        long_distance: false,
        position: DVec3::new(1.0, 65.0, 2.0),
        offset: Vec3::ZERO,
        max_speed: 0.0,
        count: 2,
    };
    assert_eq!(said(frame(&flame)), ["particle 26 [1.0, 65.0, 2.0] x2"]);
}
