# Architecture

A guide for changing the game. [Gameplay](gameplay.md) says how it plays.

| Path | Holds |
| --- | --- |
| `src/main.rs` | Start-up from `RUSTBED_ADDR` and `RUSTBED_DEV` |
| `src/config.rs` | `Settings`, `Gameplay` and their commented default files |
| `src/map.rs` | `Map`, `Base`, `Region`, `Blocks`: a map as plain data |
| `src/arena.rs` | `Mode`, `TeamColor`, the generated maps and the lobby |
| `src/game.rs` | `GamePlugin`, `GameSet`, the list of feature plugins |
| `src/game/` | One module for each feature, listed below |
| `src/net*` | The network and the protocol translators |

## Modules

| Module | Does |
| --- | --- |
| `matches` | `Match`, `Phase`, `Team`, `Maps`; countdown, start, results, removal |
| `queue` | `JoinQueue` and `/play`: finds or creates a match |
| `player` | `Player`, `Life`, `PlayerQuery`; world changes, spawn, death, respawn, falls, `/lobby` |
| `combat` | `Hurt`, damage, melee, blocking |
| `blocks` | Placing, digging, block predicates |
| `physics` | Line of sight, box collision, player box |
| `items` | Inventory arithmetic, starting kit, item tags |
| `shop`, `upgrades` | Menus, `BuyRequest`, `OpenShop`, products and prices |
| `generators`, `drops` | Resource sites; items on the ground |
| `events` | The match timeline |
| `signals` | The typed events of what happened |
| `ui`, `chat`, `sounds` | Sidebar and action bar; chat lines; sounds |
| `npc` | Lobby guides and shop keepers |
| `commands` | The command registry |
| `stats` | `Profile`, kept per player |
| `timer` | `Timer`, a deadline in ticks |
| `projectiles`, `chests`, `hologram` | Empty plugins, to be filled |

Each module has a `plugin` function. `GamePlugin` adds them all in one list.

## A tick

Systems in `Update` go into one of the `GameSet`s, which run in this order.

| Set | For |
| --- | --- |
| `Input` | Packets to requests; disconnects and joins |
| `Act` | Commands, queue, shops, attacks |
| `Simulate` | Generators, items, falls, timeline |
| `Damage` | `combat` applies every `Hurt` |
| `Lifecycle` | Arrivals and respawns (`player::LifeSystems`), then match phases |
| `Present` | Sidebar, chat, sounds, keepers |

Systems of one set run in any order unless you say `.before` or `.after`.
Placing and digging run in `EventLoopUpdate`, once for each packet, before
`Update`.

## Matches

- A match is one entity with `Match`, `ChunkLayer` and `EntityLayer`. Its id,
  `MatchId`, is also what `EntityLayerId` of everything inside it names.
- Never key anything by `Mode`: several matches of a mode run at once.
- Membership is `Player::match_id`; `Match::roster` lists the members.
  `Player::team` is set at the start. `Player::seat()` gives both, and
  `alive()` only while the player is in the game.
- Phases: `Waiting`, `Countdown`, `Playing`, `Results`, `Closing`. An empty
  waiting match closes. Matches that start take everyone in the roster.
- On removal every non-player entity in the match's world is marked
  `Despawned`. Give an entity `MatchScoped(id)` if it belongs to a match but is
  in no world (a chest inventory, say).
- Never `despawn` an entity that is in a world. Insert `Despawned`.
- `matches::create(world, mode)` makes an empty match, for tests and tools.

A player who changes world (`player::set_layer`) gets the respawn packet after
the teleports of that tick, so place them on the next tick. `Life::Joining`,
`Arriving` and `Spawning` do that. A start moves players within one world, so
they are placed at once.

## Damage and death

Send `combat::Hurt { victim, attacker, cause, amount, knockback }`. Never
change `Player::health` to damage someone. Spawn protection, the hurt window,
void credit, the health packet and death follow from it (`Cause::Void` ignores
protection). `player::die` is the only way to die.

## Events

Read these instead of editing the code that causes them (`game/signals.rs`):
`MatchCreated`, `PlayerJoinedMatch`, `PlayerLeft`, `CountdownStarted`,
`CountdownCancelled`, `CountdownTick`, `MatchStarted`, `PlayerHurt`,
`PlayerDied` (killer, assists, final kill), `PlayerRespawned`, `BedBroken`,
`TeamEliminated`, `MatchEnded`, `Purchased`, `UpgradeBought`,
`PurchaseRefused`, `ItemPickedUp`, `BlockPlaced`, `BlockBroken`,
`TimelineReached`, `TrapTriggered` (nothing sends it yet).

`PlayerRespawned` is only for coming back after a death. `PlayerLeft` covers
`/lobby`, switching queues and disconnecting, not the return after results.

## Maps

A `Map` has its name, modes, bases (spawn and yaw, bed, shop, upgrades, forge,
team chest, ender chest), diamond and emerald sites, waiting spawn and area,
spectator spawn, build box, void height, protected places and blocks. A team's
number is its place in `bases`. Read all positions from the map.

- `Map::layer` builds a match's world. It adds one empty chunk around the build
  box, every block and every spawn. Clients draw a chunk and the players in it
  only if all eight neighbors exist, so keep that rule.
- Blocks in `waiting_area` are removed at the start.
- `arena::maps()` returns the built-in maps: `eight`, `four`, `two`. Another
  source replaces what `matches::plugin` puts into `Maps`.
- `arena::MAX_VIEW` is the view distance limit that the adapters use. It fits
  the built-in maps.
- New blocks and items also need an entry in the protocol tables (see
  [Add a Minecraft release](../README.md#add-a-minecraft-release)).

## Configuration

`Settings` and `Gameplay` are resources with today's values as defaults. Read
them; do not add constants for anything a host may want to change. When you add
a field, add it to the commented file in `config.rs` too: a test compares them.
Nothing reads files yet. Insert a resource before or after `GamePlugin` to
change it. The shop menus are built once at start-up from `Gameplay`.

`development` in `GamePlugin` makes two players enough, whatever
`minimum_players` says.

## Add a command

Register it in your module's plugin and read the events with its name.

```rust
app.add_command(CommandSpec {
    name: "kick",
    usage: "/kick <player>",
    permission: Permission::Admin,
    args: Args::Word("player"),
});
```

```rust
for command in invoked.read().filter(|c| c.name == "kick") {
    // command.sender is Sender::Console or Sender::Player(entity).
    replies.send(Reply::new(command.sender, "Kicked."));
}
```

`Args` is `Nothing`, `Word`, `Text` (one word or more) or `Choices`.
The command tree, permissions and the list of commands follow. A console sends
`ConsoleCommand { sender: Sender::Console, text }`, without the slash. Tab
completion for 1.8 is still a fixed list in `src/net/legacy/mod.rs`.

## Tests

Each module's tests are in `src/game/<module>/tests.rs`. Start with
`use crate::game::support::*;`.

| Helper | Does |
| --- | --- |
| `setup(development)`, `tick(app, n)` | A game; run ticks |
| `connect(app, name)`, `queue(client, mode)`, `command(client, line)` | A mock client |
| `solo(app)` | Two players in a running Solo match, with their bases |
| `match_of(app, mode)`, `round(app, mode)`, `arena_layer(app, mode)`, `set_block` | The oldest match of a mode |
| `base_of(mode, team)`, `player(app, entity)` | A map's base; a `Player` |
| `give`, `item`, `move_player` | Inventory and position |
| `place`, `dig_block`, `attack`, `click` | What a client does |
| `record::<E>(app)`, `recorded::<E>(app)` | Keep events of a type |
| `heard`, `corrections`, `thrown` | What a client got; thrown items |

A mock client never confirms a teleport, so move players with `move_player`.

Run `cargo test --locked --bin rustbed <name>` for one test.
