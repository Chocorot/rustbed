# Architecture

A guide for changing the game. [Gameplay](gameplay.md) says how it plays.

| Path | Holds |
| --- | --- |
| `src/main.rs` | The command line |
| `src/server/` | Hosting: data folder, config files, console, admin commands, saving, logs, stop |
| `src/config.rs` | `Settings`, `Gameplay` and their commented default files |
| `src/map.rs` | `Map`, `Base`, `Region`, `Blocks`: a map as plain data |
| `src/arena.rs` | `Mode`, `TeamColor`, the generated maps and the lobby |
| `src/game.rs` | `GamePlugin`, `GameSet`, the list of feature plugins |
| `src/game/` | One module for each feature, listed below |
| `src/net*` | The network and the protocol translators |
| `tools/release.sh` | Builds the downloads into `dist/` |

## Modules

| Module | Does |
| --- | --- |
| `matches` | `Match`, `Phase`, `Team`, `Maps`; countdown, start, results, removal |
| `queue` | `JoinQueue` and `/play`: finds or creates a match |
| `player` | `Player`, `Life`, `PlayerQuery`; world changes, spawn, death, respawn, falls, `/lobby` |
| `combat` | `Hurt`, damage, armor, melee, knockback, natural healing |
| `blocks`, `mining` | Placing, digging, block predicates; breaking times |
| `physics` | Line of sight, ray casts, box collision, player box |
| `motion` | `Trail`: where a player was, their speed, AFK |
| `items` | Inventory arithmetic, starting kit, item tags |
| `shop`, `upgrades` | Menus, `BuyRequest`, `OpenShop`, products and prices |
| `generators`, `drops` | Resource sites; items on the ground |
| `effects` | `ApplyEffect`, and the potion effects each player has |
| `projectiles` | Bow, fireball, TNT, pearl, egg, snowball: `Flight` |
| `explosions` | `Blasts`: push, damage and broken blocks |
| `spectate` | The hidden layer of the dead, and the spectator items |
| `reconnect` | Kept seats, `/rejoin` |
| `events` | The match timeline |
| `signals` | The typed events of what happened |
| `ui`, `chat`, `sounds` | Sidebar and action bar; chat lines; sounds |
| `npc` | Lobby guides and shop keepers |
| `commands` | The command registry |
| `stats` | `Profile`, kept per player |
| `timer` | `Timer`, a deadline in ticks |
| `chests`, `hologram` | Empty plugins, to be filled |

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

## Items and movement

- `drops::spawn(commands, id, position, stack, until)`: with `until` the item
  falls; without it, it is a generator's, stays and is split among teammates.
  `drops::toss` also takes a speed. A moving item is sent its speed and its
  position only now and then, as clients simulate it.
- Speeds in the game are in blocks per tick; `Velocity` and
  `Client::set_velocity` want blocks per second (times 20).
- `motion::Trail::velocity` estimates a player's speed; clients do not tell it.
- Push a player only through `Hurt::knockback` or an explosion.
- Change what a player has through `effects::ApplyEffect`; take effects away
  with `Effects::remove` or `clear`.
- To blow something up, push a `Blast` onto `explosions::Blasts`.
- A spectator has the `spectate::Spectator` component, or is
  `Life::Respawning`. Their entity is in another layer: leave them out of
  anything that the living can touch.

## Events

Read these instead of editing the code that causes them (`game/signals.rs`):
`MatchCreated`, `PlayerJoinedMatch`, `PlayerLeft`, `CountdownStarted`,
`CountdownCancelled`, `CountdownTick`, `MatchStarted`, `PlayerHurt`,
`PlayerDied` (killer, assists, final kill), `PlayerRespawned`, `BedBroken`,
`TeamEliminated`, `MatchEnded`, `Purchased`, `UpgradeBought`,
`PurchaseRefused`, `ItemPickedUp`, `BlockPlaced`, `BlockBroken`,
`RespawnCountdown` (each second), `ArrowHit` (the victim's health),
`ProjectileLaunched`, `ProjectileLanded`, `Exploded`, `AfkChanged`,
`SeatReserved` and `PlayerRejoined` (`old` is the entity that left),
`TimelineReached` and `TrapTriggered` (nothing sends these yet), `Reloaded`,
`Stopping`.

`PlayerRespawned` is only for coming back after a death. `PlayerLeft` covers
`/lobby`, switching queues and disconnecting, not the return after results. A
disconnect during a match can keep the seat: it is then in `Match::away`, the
player is not in `roster`, and their team counts as alive until the time is up.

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
a field, add it to the commented file in `config.rs` (a test compares them) and,
if some values would break the game, a range in `server/config_file.rs`.

`server::run` inserts both from the files before `GamePlugin`. `reload` replaces
them and sends `Reloaded`: whatever you build once from them must be rebuilt on
that event, as the shop menus are. The address needs a restart.

`development` in `GamePlugin` makes two players enough, whatever
`minimum_players` says.

## Hosting

`HostPlugin` adds the admin commands and the stop, after `GamePlugin`. Game
tests run without it, so take its resources as `Option<Res<_>>` in the game.

| Resource | Use |
| --- | --- |
| `server::DataDir` | `maps()`, `players()`, `matches()`, `data()`, `logs()` |
| `server::Saver` | `save`, `save_json`, `append_json`, `flush`: atomic writes on one thread, in order |
| `server::Gate` | MOTD, player limit, bans; shared with the network |
| `server::Shutdown` | `stopping()` is true once a stop has begun |

- Save with `Saver`; never write a data file in a system. Load with
  `server::save::load_json`, which moves a damaged file aside. An error from it
  means: do not save over the file. Call `Saver::flush` first if the file may
  just have been saved.
- On `Stopping`, players are still in the world: save what you hold. They are
  disconnected on the next tick, which makes matches report `PlayerLeft` and
  results. Do not count those; check `Shutdown::stopping()`.
- The server flushes the saver before it exits. A second Ctrl-C does not.
- Log with `tracing`; it reaches the console and `logs/`. Never log addresses of
  players or tokens at `info`.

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

`Args` is `Nothing`, `Word`, `Text` (one word or more) or `Choices` (which also
takes nothing). The command tree, permissions and the list of commands follow.
The console sends `ConsoleCommand { sender: Sender::Console, text }`, without
the slash. `Permission::Admin` is the console and `Settings::admins`, which holds
the admins of `config.toml` and of `data/ops.json`. The admin commands are in
`server/admin.rs`. Tab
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
| `stand` | A mock client on the ground, else digging is slow |
| `record::<E>(app)`, `recorded::<E>(app)` | Keep events of a type |
| `heard`, `corrections`, `thrown` | What a client got; thrown items |

A mock client never confirms a teleport, so move players with `move_player`.

Run `cargo test --locked --bin rustbed <name>` for one test.
