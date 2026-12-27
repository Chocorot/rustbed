//! What happened in the game. Features subscribe to these, so that the one that
//! causes something need not know who shows, sounds or counts it.
//! `MatchId` is the entity of a match; a player is the entity of its client.

// Each event carries what a subscriber needs, whether or not one reads it yet.
#![allow(dead_code)]

use valence::entity::EntityId;
use valence::prelude::*;

use super::combat::Cause;
use super::matches::{EndReason, MatchId};
use crate::arena::Mode;
use crate::config::TimelineStep;

/// The config files were read again. Rebuild what was made from them.
#[derive(Event, Clone, Copy, Debug)]
pub struct Reloaded;

/// The server is about to stop and players are still here. Save now.
#[derive(Event, Clone, Copy, Debug)]
pub struct Stopping;

#[derive(Event, Clone, Debug)]
pub struct MatchCreated {
    pub id: MatchId,
    pub mode: Mode,
}

#[derive(Event, Clone, Debug)]
pub struct PlayerJoinedMatch {
    pub id: MatchId,
    pub player: Entity,
    pub mode: Mode,
    /// Players in the match, with this one.
    pub count: usize,
    pub capacity: usize,
}

/// Left a match of their own accord or by disconnecting, at any phase.
#[derive(Event, Clone, Debug)]
pub struct PlayerLeft {
    pub id: MatchId,
    pub player: Entity,
}

#[derive(Event, Clone, Debug)]
pub struct CountdownStarted {
    pub id: MatchId,
    pub seconds: i64,
}

#[derive(Event, Clone, Debug)]
pub struct CountdownCancelled {
    pub id: MatchId,
}

/// Each of the last five seconds before the start.
#[derive(Event, Clone, Debug)]
pub struct CountdownTick {
    pub id: MatchId,
    pub seconds: i64,
}

/// Teams are assigned from here on.
#[derive(Event, Clone, Debug)]
pub struct MatchStarted {
    pub id: MatchId,
    pub mode: Mode,
}

#[derive(Event, Clone, Debug)]
pub struct PlayerHurt {
    pub id: MatchId,
    pub victim: Entity,
    pub attacker: Option<Entity>,
    pub cause: Cause,
    /// The health actually taken.
    pub amount: f32,
    /// Not just the extra damage of a stronger hit within the hurt window.
    pub fresh: bool,
    pub lethal: bool,
}

#[derive(Event, Clone, Debug)]
pub struct PlayerDied {
    pub id: MatchId,
    pub victim: Entity,
    /// Who struck, or struck last before a fall.
    pub killer: Option<Entity>,
    pub cause: Cause,
    /// The bed was gone, so there is no respawn.
    pub final_kill: bool,
    /// Others who hurt the victim recently.
    pub assists: Vec<Entity>,
    /// Where the victim was.
    pub position: DVec3,
    /// The iron, gold, diamonds and emeralds they carried. The killer gets
    /// them; without one they drop, or are lost in the void.
    pub resources: Vec<(ItemKind, u16)>,
}

/// Each second that a player waits to come back.
#[derive(Event, Clone, Debug)]
pub struct RespawnCountdown {
    pub id: MatchId,
    pub player: Entity,
    pub seconds: i64,
}

/// An arrow of `shooter` hit `victim`, who has this much health left.
#[derive(Event, Clone, Debug)]
pub struct ArrowHit {
    pub id: MatchId,
    pub shooter: Entity,
    pub victim: Entity,
    pub health: f32,
}

/// Something was shot or thrown. Clients play no sound for others by themselves.
#[derive(Event, Clone, Debug)]
pub struct ProjectileLaunched {
    pub id: MatchId,
    pub owner: Entity,
    /// The item it was thrown as; TNT for a lit charge.
    pub item: ItemKind,
    pub position: DVec3,
}

/// A fireball or TNT went off. Its boom is already sent.
#[derive(Event, Clone, Debug)]
pub struct Exploded {
    pub id: MatchId,
    pub owner: Option<Entity>,
    pub position: DVec3,
}

/// A player has done nothing for `combat.afk_ticks`, or is back.
#[derive(Event, Clone, Debug)]
pub struct AfkChanged {
    pub player: Entity,
    pub afk: bool,
}

/// A player left a running match, by `/lobby` or by disconnecting, and their
/// place is kept. `player` is still in the world in this tick, so that what they own can be saved.
#[derive(Event, Clone, Debug)]
pub struct SeatReserved {
    pub id: MatchId,
    pub player: Entity,
    pub name: String,
}

/// A player is back in their place, as the new entity `player`.
#[derive(Event, Clone, Debug)]
pub struct PlayerRejoined {
    pub id: MatchId,
    pub player: Entity,
    /// The entity they were when they left.
    pub old: Entity,
}

/// Back after a death. The start of a match is `MatchStarted`.
#[derive(Event, Clone, Debug)]
pub struct PlayerRespawned {
    pub id: MatchId,
    pub player: Entity,
}

#[derive(Event, Clone, Debug)]
pub struct BedBroken {
    pub id: MatchId,
    pub team: usize,
    pub breaker: Entity,
}

#[derive(Event, Clone, Debug)]
pub struct TeamEliminated {
    pub id: MatchId,
    pub team: usize,
}

#[derive(Event, Clone, Debug)]
pub struct MatchEnded {
    pub id: MatchId,
    pub mode: Mode,
    pub winner: Option<usize>,
    pub reason: EndReason,
    /// Everyone still in the match, with their team.
    pub players: Vec<(Entity, usize)>,
}

#[derive(Event, Clone, Debug)]
pub struct Purchased {
    pub player: Entity,
    /// The `id` of the product.
    pub product: String,
    /// The name that players see.
    pub name: String,
}

#[derive(Event, Clone, Debug)]
pub struct UpgradeBought {
    pub id: MatchId,
    pub team: usize,
    pub player: Entity,
    pub upgrade: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    Unknown,
    TooFar,
    /// The currency, such as "Diamonds", and how much is missing.
    CannotAfford(String, u16),
    AlreadyOwned,
    NoRoom,
}

#[derive(Event, Clone, Debug)]
pub struct PurchaseRefused {
    pub player: Entity,
    pub refusal: Refusal,
}

#[derive(Event, Clone, Debug)]
pub struct ItemPickedUp {
    pub id: MatchId,
    pub player: Entity,
    /// The item entity, which clients show flying to the player.
    pub dropped: EntityId,
    pub item: ItemKind,
    pub count: i8,
    /// Some of it did not fit and stays on the ground.
    pub partial: bool,
}

#[derive(Event, Clone, Debug)]
pub struct BlockPlaced {
    pub id: MatchId,
    pub player: Entity,
    pub pos: BlockPos,
    pub block: BlockState,
}

#[derive(Event, Clone, Debug)]
pub struct BlockBroken {
    pub id: MatchId,
    pub player: Entity,
    pub pos: BlockPos,
    pub block: BlockState,
}

/// A pop-up tower got blocks here.
#[derive(Event, Clone, Debug)]
pub struct TowerGrown {
    pub id: MatchId,
    pub pos: BlockPos,
}

/// A bucket was emptied. The client of that player has played the sound.
#[derive(Event, Clone, Debug)]
pub struct WaterPoured {
    pub id: MatchId,
    pub player: Entity,
    pub pos: BlockPos,
}

#[derive(Event, Clone, Debug)]
pub struct TimelineReached {
    pub id: MatchId,
    pub step: TimelineStep,
}

#[derive(Event, Clone, Debug)]
pub struct TrapTriggered {
    pub id: MatchId,
    /// The team whose trap it was.
    pub team: usize,
    /// The name that players see.
    pub trap: String,
    pub intruder: Entity,
}

#[derive(Event, Clone, Debug)]
pub struct ChestOpened {
    pub id: MatchId,
    pub player: Entity,
    pub pos: BlockPos,
    pub ender: bool,
}

/// A player tried the chest of a team that is not out.
#[derive(Event, Clone, Debug)]
pub struct ChestLocked {
    pub player: Entity,
}

/// A player stopped looking into a chest.
#[derive(Event, Clone, Debug)]
pub struct ChestClosed {
    pub id: MatchId,
    pub pos: BlockPos,
    pub ender: bool,
}

/// A thrown or shot item has hit something.
#[derive(Event, Clone, Debug)]
pub struct ProjectileLanded {
    pub id: MatchId,
    pub owner: Entity,
    /// The item it was thrown as, such as a snowball.
    pub item: ItemKind,
    pub position: DVec3,
    pub hit: Option<Entity>,
}

pub(super) fn plugin(app: &mut App) {
    app.add_event::<Reloaded>()
        .add_event::<Stopping>()
        .add_event::<MatchCreated>()
        .add_event::<PlayerJoinedMatch>()
        .add_event::<PlayerLeft>()
        .add_event::<CountdownStarted>()
        .add_event::<CountdownCancelled>()
        .add_event::<CountdownTick>()
        .add_event::<MatchStarted>()
        .add_event::<PlayerHurt>()
        .add_event::<PlayerDied>()
        .add_event::<RespawnCountdown>()
        .add_event::<ArrowHit>()
        .add_event::<ProjectileLaunched>()
        .add_event::<Exploded>()
        .add_event::<AfkChanged>()
        .add_event::<SeatReserved>()
        .add_event::<PlayerRejoined>()
        .add_event::<PlayerRespawned>()
        .add_event::<BedBroken>()
        .add_event::<TeamEliminated>()
        .add_event::<MatchEnded>()
        .add_event::<Purchased>()
        .add_event::<UpgradeBought>()
        .add_event::<PurchaseRefused>()
        .add_event::<ItemPickedUp>()
        .add_event::<BlockPlaced>()
        .add_event::<BlockBroken>()
        .add_event::<WaterPoured>()
        .add_event::<TowerGrown>()
        .add_event::<TimelineReached>()
        .add_event::<TrapTriggered>()
        .add_event::<ChestOpened>()
        .add_event::<ChestClosed>()
        .add_event::<ChestLocked>()
        .add_event::<ProjectileLanded>();
}
