//! Everything a client shows as text around the world: chat, titles, the tab
//! list's header, scoreboards, teams and boss bars.

use std::collections::HashMap;

use anyhow::Result;
use valence::prelude::*;
use valence::protocol::decode::PacketFrame;
use valence::protocol::packets::play::boss_bar_s2c::BossBarAction;
use valence::protocol::packets::play::scoreboard_objective_update_s2c::{
    ObjectiveMode, ObjectiveRenderType,
};
use valence::protocol::packets::play::scoreboard_player_update_s2c::ScoreboardPlayerUpdateAction;
use valence::protocol::packets::play::team_s2c::{
    CollisionRule, Mode, NameTagVisibility, TeamColor, TeamFlags,
};
use valence::protocol::packets::play::*;
use valence::protocol::{Encode, Packet, PacketEncoder, VarInt};

use super::table::*;
use super::tables::Out;
use super::text;

/// Teams, players on the sidebar, and objectives had short names for long.
const OLD_NAME: usize = 16;
const OLD_ENTRY: usize = 40;

struct Objective {
    title: Text,
    render: ObjectiveRenderType,
    sidebar: bool,
}

pub(in crate::net) struct Ui {
    table: &'static Table,
    objectives: HashMap<String, Objective>,
}

impl Ui {
    pub fn new(table: &'static Table) -> Self {
        Self {
            table,
            objectives: HashMap::new(),
        }
    }

    /// Translates a packet if it is one of these, and says whether it was.
    pub fn packet(&mut self, frame: &PacketFrame, encoder: &mut PacketEncoder) -> Result<bool> {
        let table = self.table;
        match frame.id {
            GameMessageS2c::ID => {
                let p = frame.decode::<GameMessageS2c<'_>>()?;
                message(table, &p.chat, p.overlay, encoder)?;
            }
            OverlayMessageS2c::ID => {
                let p = frame.decode::<OverlayMessageS2c<'_>>()?;
                if table.protocol < V1_17 {
                    message(table, &p.action_bar_text, true, encoder)?;
                } else {
                    table.write(encoder, Out::ActionBar, |out| {
                        table.text(&p.action_bar_text, out)
                    })?;
                }
            }
            TitleS2c::ID => {
                let p = frame.decode::<TitleS2c<'_>>()?;
                title(table, Out::Title, 0, &p.title_text, encoder)?;
            }
            SubtitleS2c::ID => {
                let p = frame.decode::<SubtitleS2c<'_>>()?;
                title(table, Out::Subtitle, 1, &p.subtitle_text, encoder)?;
            }
            TitleFadeS2c::ID => title_times(table, frame.decode::<TitleFadeS2c>()?, encoder)?,
            ClearTitleS2c::ID => clear_titles(table, frame.decode::<ClearTitleS2c>()?, encoder)?,
            PlayerListHeaderS2c::ID => {
                let p = frame.decode::<PlayerListHeaderS2c<'_>>()?;
                table.write(encoder, Out::ListHeader, |out| {
                    table.text(&p.header, out)?;
                    table.text(&p.footer, out)
                })?;
            }
            TeamS2c::ID => team(table, frame.decode::<TeamS2c<'_>>()?, encoder)?,
            BossBarS2c::ID => boss_bar(table, frame.decode::<BossBarS2c<'_>>()?, encoder)?,
            ScoreboardObjectiveUpdateS2c::ID => {
                self.objective(frame.decode::<ScoreboardObjectiveUpdateS2c<'_>>()?, encoder)?
            }
            ScoreboardDisplayS2c::ID => {
                self.display(frame.decode::<ScoreboardDisplayS2c<'_>>()?, encoder)?
            }
            ScoreboardPlayerUpdateS2c::ID => score(
                table,
                frame.decode::<ScoreboardPlayerUpdateS2c<'_>>()?,
                encoder,
            )?,
            _ => return Ok(false),
        }
        Ok(true)
    }

    fn objective(
        &mut self,
        p: ScoreboardObjectiveUpdateS2c<'_>,
        encoder: &mut PacketEncoder,
    ) -> Result<()> {
        let name = p.objective_name;
        let (action, value) = match p.mode {
            ObjectiveMode::Create {
                objective_display_name,
                render_type,
            } => (0u8, Some((objective_display_name, render_type))),
            ObjectiveMode::Remove => (1, None),
            ObjectiveMode::Update {
                objective_display_name,
                render_type,
            } => (2, Some((objective_display_name, render_type))),
        };
        let Some((title, render)) = value else {
            self.objectives.remove(name);
            return self.table.write(encoder, Out::Objective, |out| {
                old_name(self.table, name, out)?;
                action.encode(out)
            });
        };
        let sidebar = action == 2 && self.objectives.get(name).is_some_and(|known| known.sidebar);
        let objective = Objective {
            title: title.into_owned(),
            render,
            sidebar,
        };
        self.send_objective(name, action, &objective, encoder)?;
        self.objectives.insert(name.to_owned(), objective);
        Ok(())
    }

    fn send_objective(
        &self,
        name: &str,
        action: u8,
        objective: &Objective,
        encoder: &mut PacketEncoder,
    ) -> Result<()> {
        let table = self.table;
        table.write(encoder, Out::Objective, |out| {
            old_name(table, name, out)?;
            action.encode(&mut *out)?;
            if table.protocol < V1_13 {
                text::legacy(&objective.title, 32).encode(&mut *out)?;
                let hearts = objective.render == ObjectiveRenderType::Hearts;
                return (if hearts { "hearts" } else { "integer" }).encode(out);
            }
            table.text(&objective.title, out)?;
            VarInt(objective.render as i32).encode(&mut *out)?;
            if table.protocol >= V1_20_3 {
                // A blank number format hides the red numbers of a sidebar.
                objective.sidebar.encode(&mut *out)?;
                if objective.sidebar {
                    VarInt(0).encode(out)?;
                }
            }
            Ok(())
        })
    }

    fn display(&mut self, p: ScoreboardDisplayS2c<'_>, encoder: &mut PacketEncoder) -> Result<()> {
        let table = self.table;
        let mut slot = Vec::new();
        p.position.encode(&mut slot)?;
        table.write(encoder, Out::DisplayObjective, |out| {
            out.extend_from_slice(&slot);
            old_name(table, p.score_name, out)
        })?;
        // The sidebar, and the one of each team color.
        if table.protocol < V1_20_3 || !matches!(slot[..], [1] | [3..=18]) {
            return Ok(());
        }
        let Some(mut objective) = self.objectives.remove(p.score_name) else {
            return Ok(());
        };
        if !objective.sidebar {
            objective.sidebar = true;
            self.send_objective(p.score_name, 2, &objective, encoder)?;
        }
        self.objectives.insert(p.score_name.to_owned(), objective);
        Ok(())
    }
}

/// Releases before 1.18 refuse longer names.
fn old_name(table: &Table, name: &str, out: &mut Vec<u8>) -> Result<()> {
    if table.protocol < V1_18 {
        return text::clip(name, OLD_NAME).encode(out);
    }
    name.encode(out)
}

fn entry(table: &Table, name: &str, out: &mut Vec<u8>) -> Result<()> {
    if table.protocol < V1_18 {
        return text::clip(name, OLD_ENTRY).encode(out);
    }
    name.encode(out)
}

fn message(table: &Table, text: &Text, overlay: bool, encoder: &mut PacketEncoder) -> Result<()> {
    if table.protocol < V1_19 {
        return table.write(encoder, Out::Chat, |out| {
            // 1.8 only reads formatting codes above the hotbar.
            if overlay && table.protocol == V1_8 {
                Text::text(text.to_legacy_lossy()).encode(&mut *out)?;
            } else {
                table.text(text, out)?;
            }
            (1 + u8::from(overlay)).encode(&mut *out)?;
            if table.protocol >= V1_16 {
                Uuid::nil().encode(out)?; // Not from a player.
            }
            Ok(())
        });
    }
    table.write(encoder, Out::SystemChat, |out| {
        table.text(text, out)?;
        if table.protocol < V1_19_1 {
            // Positions in the bundled chat registry: system and game_info.
            return VarInt(1 + i32::from(overlay)).encode(out);
        }
        overlay.encode(out)
    })
}

/// Until 1.16.5 one packet held every part of a title, told apart by a number.
fn title(
    table: &Table,
    packet: Out,
    action: i32,
    text: &Text,
    encoder: &mut PacketEncoder,
) -> Result<()> {
    if table.protocol >= V1_17 {
        return table.write(encoder, packet, |out| table.text(text, out));
    }
    table.write(encoder, Out::OldTitle, |out| {
        VarInt(action).encode(&mut *out)?;
        table.text(text, out)
    })
}

/// 1.11 put the action bar into the list of title actions.
fn title_action(table: &Table, action: i32) -> i32 {
    action + i32::from(table.protocol >= V1_11)
}

fn title_times(table: &Table, p: TitleFadeS2c, encoder: &mut PacketEncoder) -> Result<()> {
    let out_packet = if table.protocol >= V1_17 {
        Out::TitleTimes
    } else {
        Out::OldTitle
    };
    table.write(encoder, out_packet, |out| {
        if table.protocol < V1_17 {
            VarInt(title_action(table, 2)).encode(&mut *out)?;
        }
        p.fade_in.encode(&mut *out)?;
        p.stay.encode(&mut *out)?;
        p.fade_out.encode(out)
    })
}

fn clear_titles(table: &Table, p: ClearTitleS2c, encoder: &mut PacketEncoder) -> Result<()> {
    if table.protocol >= V1_17 {
        return table.write(encoder, Out::ClearTitles, |out| p.reset.encode(out));
    }
    table.write(encoder, Out::OldTitle, |out| {
        VarInt(title_action(table, 3 + i32::from(p.reset))).encode(out)
    })
}

struct Team<'a> {
    display: &'a Text,
    flags: TeamFlags,
    visibility: NameTagVisibility,
    collision: CollisionRule,
    color: TeamColor,
    prefix: &'a Text,
    suffix: &'a Text,
}

fn team(table: &Table, p: TeamS2c<'_>, encoder: &mut PacketEncoder) -> Result<()> {
    let (action, settings, members) = match &p.mode {
        Mode::CreateTeam {
            team_display_name,
            friendly_flags,
            name_tag_visibility,
            collision_rule,
            team_color,
            team_prefix,
            team_suffix,
            entities,
        } => (
            0i8,
            Some(Team {
                display: team_display_name,
                flags: *friendly_flags,
                visibility: *name_tag_visibility,
                collision: *collision_rule,
                color: *team_color,
                prefix: team_prefix,
                suffix: team_suffix,
            }),
            Some(entities),
        ),
        Mode::RemoveTeam => (1, None, None),
        Mode::UpdateTeamInfo {
            team_display_name,
            friendly_flags,
            name_tag_visibility,
            collision_rule,
            team_color,
            team_prefix,
            team_suffix,
        } => (
            2,
            Some(Team {
                display: team_display_name,
                flags: *friendly_flags,
                visibility: *name_tag_visibility,
                collision: *collision_rule,
                color: *team_color,
                prefix: team_prefix,
                suffix: team_suffix,
            }),
            None,
        ),
        Mode::AddEntities { entities } => (3, None, Some(entities)),
        Mode::RemoveEntities { entities } => (4, None, Some(entities)),
    };
    table.write(encoder, Out::Team, |out| {
        old_name(table, p.team_name, out)?;
        action.encode(&mut *out)?;
        if let Some(team) = &settings {
            team_settings(table, team, out)?;
        }
        if let Some(members) = members {
            VarInt(members.len() as i32).encode(&mut *out)?;
            for member in members {
                entry(table, member, out)?;
            }
        }
        Ok(())
    })
}

fn team_settings(table: &Table, team: &Team, out: &mut Vec<u8>) -> Result<()> {
    let protocol = table.protocol;
    let color = team.color as i32;
    let colored = color < 16;
    let (visibility, visibility_name) = match team.visibility {
        NameTagVisibility::Always => (0, "always"),
        NameTagVisibility::Never => (1, "never"),
        NameTagVisibility::HideForOtherTeams => (2, "hideForOtherTeams"),
        NameTagVisibility::HideForOwnTeam => (3, "hideForOwnTeam"),
    };
    let (collision, collision_name) = match team.collision {
        CollisionRule::Always => (0, "always"),
        CollisionRule::Never => (1, "never"),
        CollisionRule::PushOtherTeams => (2, "pushOtherTeams"),
        CollisionRule::PushOwnTeam => (3, "pushOwnTeam"),
    };
    let mut flags = Vec::new();
    team.flags.encode(&mut flags)?;
    if protocol < V1_13 {
        text::legacy(team.display, 32).encode(&mut *out)?;
        // Names take their color from the end of the prefix on these releases.
        let code = char::from_digit(color as u32, 16).filter(|_| colored);
        let code = code.map_or_else(String::new, |code| format!("§{code}"));
        let room = OLD_NAME - code.chars().count();
        (text::legacy(team.prefix, room) + &code).encode(&mut *out)?;
        text::legacy(team.suffix, OLD_NAME).encode(&mut *out)?;
        out.extend_from_slice(&flags);
        visibility_name.encode(&mut *out)?;
        if protocol >= V1_9 {
            collision_name.encode(&mut *out)?;
        }
        return (if colored { color as i8 } else { -1 }).encode(out);
    }
    table.text(team.display, out)?;
    if protocol >= V26_2 {
        table.text(team.prefix, out)?;
        table.text(team.suffix, out)?;
        VarInt(visibility).encode(&mut *out)?;
        VarInt(collision).encode(&mut *out)?;
        colored.encode(&mut *out)?;
        if colored {
            VarInt(color).encode(&mut *out)?;
        }
        out.extend_from_slice(&flags);
        return Ok(());
    }
    out.extend_from_slice(&flags);
    if protocol >= V1_21_5 {
        VarInt(visibility).encode(&mut *out)?;
        VarInt(collision).encode(&mut *out)?;
    } else {
        visibility_name.encode(&mut *out)?;
        collision_name.encode(&mut *out)?;
    }
    VarInt(color).encode(&mut *out)?;
    table.text(team.prefix, out)?;
    table.text(team.suffix, out)
}

fn boss_bar(table: &Table, p: BossBarS2c<'_>, encoder: &mut PacketEncoder) -> Result<()> {
    // 1.8 has no boss bar. A wither could stand in for one, but would be seen.
    if table.protocol < V1_9 {
        return Ok(());
    }
    table.write(encoder, Out::BossBar, |out| {
        p.id.encode(&mut *out)?;
        match &p.action {
            BossBarAction::Add {
                title,
                health,
                color,
                division,
                flags,
            } => {
                VarInt(0).encode(&mut *out)?;
                table.text(title, out)?;
                health.encode(&mut *out)?;
                color.encode(&mut *out)?;
                division.encode(&mut *out)?;
                flags.encode(out)
            }
            BossBarAction::UpdateTitle(title) => {
                VarInt(3).encode(&mut *out)?;
                table.text(title, out)
            }
            other => other.encode(out),
        }
    })
}

fn score(
    table: &Table,
    p: ScoreboardPlayerUpdateS2c<'_>,
    encoder: &mut PacketEncoder,
) -> Result<()> {
    let (objective, value) = match p.action {
        ScoreboardPlayerUpdateAction::Update {
            objective_name,
            objective_score,
        } => (objective_name, Some(objective_score)),
        ScoreboardPlayerUpdateAction::Remove { objective_name } => (objective_name, None),
    };
    if table.protocol < V1_20_3 {
        return table.write(encoder, Out::Score, |out| {
            entry(table, p.entity_name, out)?;
            VarInt(i32::from(value.is_none())).encode(&mut *out)?;
            old_name(table, objective, out)?;
            if let Some(value) = value {
                value.encode(out)?;
            }
            Ok(())
        });
    }
    match value {
        Some(value) => table.write(encoder, Out::Score, |out| {
            p.entity_name.encode(&mut *out)?;
            objective.encode(&mut *out)?;
            value.encode(&mut *out)?;
            false.encode(&mut *out)?; // No separate display name.
            false.encode(out) // No custom number format.
        }),
        None => table.write(encoder, Out::ResetScore, |out| {
            p.entity_name.encode(&mut *out)?;
            true.encode(&mut *out)?;
            objective.encode(out)
        }),
    }
}
