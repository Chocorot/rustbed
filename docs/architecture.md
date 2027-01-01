# Architecture

A guide for changing the game. [Gameplay](gameplay.md) says how it plays.

| Path | Holds |
| --- | --- |
| `src/lib.rs`, `src/main.rs` | The game as a library, and the program |
| `src/server/` | The data folder, config files, commands for hosts, and `start.rs`: as a mode of Rustgate, or alone |
| `src/config.rs`, `src/config/` | `Settings`, `Gameplay`, `Shop` and their commented default files |
| `src/map.rs` | `Map`, `Base`, `Region`, `Blocks`: a map as plain data |
| `src/arena.rs` | `Mode`, `TeamColor`, the plain maps and lobby for tests |
| `src/template.rs` | `Template`: a text of the host, with `&` colors and `{values}`, checked once |
| `src/maps/` | Reading, checking and listing [maps](maps.md) |
| `tools/make_maps.py` | Builds the included maps made for Rustbed |
| `tools/convert_pgm.py` | Turns the Overcast Community's maps into included ones |
| `src/game.rs` | `GamePlugin`, `GameSet`, the list of feature plugins |
| `src/game/` | One module for each feature, listed below |
| `src/releases.rs`, `src/releases/` | Tests: clients of every release play on a whole server |
| `feed/` | What a [program that plays bots](feed.md) is told. A crate of its own, under MIT or Apache-2.0 |
| `tools/release.sh` | Builds the downloads into `dist/` |
| `.github/workflows/test.yml` | Runs the tests on GitHub, for pushes to `master` and pull requests |

## Rustbed and Rustgate

Rustbed is a mode of [Rustgate](https://github.com/Chocorot/rustgate), which has the network,
the translation for each release, accounts, bans, admins, parties and friends. What any mode
can use, such as characters, holograms, the tab list, worlds and commands, is in its
[SDK](https://github.com/Chocorot/rustgate/blob/master/docs/sdk.md). This repo has Bed Wars only.

| Started | What happens |
| --- | --- |
| By a Rustgate loader | `Extension::run` connects to it. The network settings of `config.toml` do nothing |
| By hand | `server/start.rs` runs a loader inside the same program, with the settings of `config.toml`. It also starts what is in `extensions/` |

- The game cannot tell the two apart. Both end in `server::furnish`.
- It speaks 1.20.1 and nothing else. When something looks wrong on another release only, look in
  Rustgate first.
- Several modules of `src/game/` are the Bed Wars half of a module of the SDK with the same name,
  and pass on the rest of it: `npc`, `hologram`, `tab`, `teams`, `lobby`, `party`.

## Modules

| Module | Does |
| --- | --- |
| `matches` | `Match`, `Phase`, `Team`, `Maps`; countdown, start, results, removal |
| `queue` | `JoinQueue` and `/play`: finds or creates a match. `PlayBots` makes a private one, and `bots` brings the bots |
| `player` | `Player`, `Life`, `PlayerQuery`; world changes, spawn, death, respawn, falls, `/lobby` |
| `combat` | `Hurt`, damage, armor, melee, knockback, natural healing |
| `blocks`, `mining` | Placing, digging, block predicates; breaking times |
| `sky` | The clock of every client stands still at noon |
| `motion` | `Trail`: where a player was, their speed, AFK |
| `items` | Inventory arithmetic, item tags, and `Gear`: what a player keeps and wears (`outfit`) |
| `shop`, `upgrades` | Menus, `BuyRequest`, `OpenShop`; `shop::free` is the ops' `/items` |
| `traps` | Queued traps going off |
| `chests` | Team and ender chests, and the guard over clicks in them |
| `operator` | What ops do to players: lightning and sudden death |
| `water` | Water from buckets: `Waters` of a match, flowing and draining; sponges |
| `utility`, `tower`, `mobs` | Food and drink, tracker; pop-up tower; bed bug and dream defender |
| `generators`, `drops` | Resource sites; items on the ground |
| `effects` | `ApplyEffect`, and the potion effects each player has |
| `projectiles` | Bow, fireball, TNT, pearl, egg, snowball: `Flight` |
| `explosions` | `Blasts`: push, damage and broken blocks |
| `spectate` | The hidden layer of the dead, the spectator items and the way to a player, and `/spectate` for ops |
| `reconnect` | Leaving a match, kept seats, `/rejoin` |
| `events` | The match timeline |
| `signals` | The typed events of what happened |
| `ui`, `titles` | Sidebar and action bar (`ShowActionBar`); titles (`ShowTitle`) |
| `tab`, `teams` | Tab list; name colors, health under names |
| `chat`, `sounds` | Chat, routing and announcements; sounds, particles, fireworks |
| `party` | Parties as matches see them: who comes along, and who shares a team (`Parties::teams`) |
| `travel` | Coming from another mode and going back to it |
| `bots` | Brings bots into matches. `bots::feed` tells their program what happens, see [feed](feed.md) |
| `lobby` | The world of the lobby, and changing it while people play |
| `scenery` | Puts up what `places.toml` says: characters, texts, boards, keepers |
| `npc` | What a click on a character does |
| `map_menu` | Menus of the lobby guides: modes, maps, bots; the items of the waiting area |
| `menu` | Draws what `menus.toml` says; the module whose menu it is says what a click does |
| `hologram`, `leaderboard` | Floating text; the lobby boards |
| `dragons` | Sudden death dragons and their boss bar |
| `format` | Color codes, cleaning of names and text, clock and date |
| `stats` | `Profile`, kept per player; `/stats`, `/title`, and what `forget` deletes |
| `records` | `MatchLog` of each match, one line per finished match, `/report` |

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
| `Present` | Counting, then everything that players see and hear |

`Present` runs in three steps, `LookSet`: `Count` (match log, profiles), `Build`
(characters, holograms, what to show) and `Show` (packets to clients).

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
- `matches::create(world, mode)` makes an empty match, for tests.

A player who changes world (`player::set_layer`) gets the respawn packet after
the teleports of that tick, so place them on the next tick. `Life::Joining`,
`Arriving` and `Spawning` do that. A start moves players within one world, so
they are placed at once.

## Items, menus and chests

- What is sold is data: `config::Shop`, read from `src/config/shop.toml` unless the
  host has a file of their own. `Store` holds the shop for new matches; a match
  keeps the one it began with in `Match::shop`, so places in its lists stay true.
- A new kind of goods is a `Goods` and a name in `config::shop::special`. A block
  that can be sold is in `items::placed_block`: every release must have it, and
  `mining` must know its hardness, or clients dig faster than the server allows.
- Every player has a menu entity of their own (`shop::Menu`), filled each tick.
- Slots, icons and words of the other menus are data: `config::Menus`, from
  `src/config/menus.toml`. Each item says what a click does (`Does`). For a new one,
  add it to `Does`, to the list of its menu in `config/menus.rs`, and to the module
  that owns the menu, which also says when it has nothing to do.
- Gear is not handed out at spawn by a call: `items` repairs the inventory of
  every living player each tick. Bound items carry the `rustbed:"bound"` tag.
- Move items with `items::store_stack`, which keeps their data.
- Each viewer of a chest has a window of their own; `chests::Chest` holds the
  truth. After each packet the guard compares totals per kind of item with what
  there was before, and reverts clicks that would make or lose any, including
  two viewers taking the same stack. A vetoed click's drop is cancelled through
  `chests::Vetoed`.
- `generators::Sites`, a component of the match, has the tier and the tick of the
  next item of each site.

## Damage and death

Send `combat::Hurt { victim, attacker, cause, amount, knockback }`. Never
change `Player::health` to damage someone. Spawn protection, the hurt window,
void credit, the health packet and death follow from it. `Cause::Void` and
`Cause::Operator` ignore protection. `player::die` is the only way to die.

Learned the hard way:

- A client that hits while sprinting stops sprinting at once, often in the same
  tick. `combat::swings` therefore notes the sprint in `EventLoopUpdate`, packet
  by packet. Reading sprint events in `Update` loses it.
- Vanilla measures a fall up to the last height in the air, not to the ground, and
  a tick may bring several moves. `player::follow_falls` reads each of them.
- 26.4.1 crashes on F3 if the server never told its name. It is sent before the
  world (`versions::config`) and on joining.
- Rays count a block's face as part of the block. The middle of an explosion must
  be a little in front of what it hit, or `exposure` is zero and nobody is pushed.

## Showing things

- Texts that players read are in `src/config/texts.toml`, not in the code. Each has a
  name in `config::Say`, with the values it may use: `texts.say(Say::MsgRejoin,
  &[("seconds", &left)])`. A new one needs a line in both files. An empty result is
  a text that the host does not want: send nothing. Menus, answers to commands,
  parties and friends still have their words in the code.
- `titles::ShowTitle::new(player, texts.pair(say, values))`, sent as an event.
- Sounds are `config::Cue`s, from `src/config/sounds.toml`. One that is made there must
  be in `loader/src/net/legacy/sounds.rs` of Rustgate, which knows what every release can play.
- What is seen of a kill, a bed or a win is a `config::Moment`, from
  `src/config/effects.toml`.
- When a default file changes after a release, add the `fingerprint` of the old one to
  `FORMER` in `server/folder.rs`, or hosts who changed nothing keep the old defaults.
- `ui::ShowActionBar { player, priority, text, ticks }`: a lower `Priority`
  does not replace a higher one that still shows.
- `hologram::spawn(commands, layer, bottom, lines)` returns an entity; change
  its `Hologram::lines`, or `hologram::remove` it. One in a match goes with the
  match. `hologram::personal::{show, rename, hide}` is for one client
  only; hide it before a world change, as some clients keep it.
- Generator signs read tier and countdown from `generators::Sites`.
- Send packets only when something changed. The release tests compare what
  arrives exactly.

### Tab list and characters

- Valence is built without its `network` and `testing`: Rustgate has its own of both.
  They would bring back `rsa` 0.9, which leaks the key of the login through timing
  (CVE-2023-49092). `cargo tree -i rsa` must show only 0.10 or newer.
- Valence's own player list is off (`manage_clients = false`); `tab` of the SDK sends each
  client the entries of its world only. A client draws no player without an
  entry, so characters are listed with `listed: false`, which the loader turns into
  an add and a later removal before 1.19.3. Entries are written in `Update`, so
  they arrive before the entity. The list of a world is worked out once and has a
  version, so a viewer who holds that version costs nothing: comparing everyone with
  everyone, each tick, is what stops a full lobby.
- An entry carries the `Properties` of the player's profile, which is the skin.
- `teams` mirrors the teams each client holds and sends only differences; 1.8
  fails on removing a member from a team it is not in.
- `npc` characters are `Player` entities. With a player's skin their entry has the
  `textures` property as Mojang signed it. Without one a client picks a default
  skin from the UUID, so `npc::skin_uuid` chooses it. The table
  of the eighteen skins since 1.19.3 is not verified against a client.

### Characters, texts and boards

- `maps::places::Places` is what a `places.toml` says. `Lobby::places` and
  `Map::places` hold it. `scenery` copies it into the `Scenery` of a world (a match,
  or the layer of the lobby) and replaces only what differs, at once, whenever a
  `Scenery` or the `Lobby` changes. So to change what stands somewhere, change
  those; never spawn a character yourself.
- `Places::gates` are not scenery: `player::pass_gates` reads them from the `Lobby`.
- A text with a value of the viewer, such as `{player}`, is sent to each client as
  its own entities. One without is a normal `Hologram`.
- `server/editor.rs` has the commands for all this. They change the text of the file
  through `maps::Draft`, which keeps comments, and read it again before it is saved.
- A click that runs a command sends `ConsoleCommand` with the player as sender, so
  it has that player's rights. Keep it that way.
- A `places.toml` ends with a digest of itself. While it fits, the file is as
  Rustbed wrote it, and an update may replace the map (`places::untouched`).

## Items and movement

- `drops::spawn(commands, id, position, stack, ready)`: the item can be picked up
  from the tick `ready`. `drops::toss` also takes a speed. `drops::generate` is
  for what a generator made (`Drop::site`): it does not disappear, and teammates
  who stand there each get the full amount. A moving item is sent its speed and its
  position only now and then, as clients simulate it.
- Speeds in the game are in blocks per tick; `Velocity` and
  `Client::set_velocity` want blocks per second (times 20).
- `motion::Trail::velocity` estimates a player's speed; clients do not tell it.
- Valence can send an entity's move before the entity itself when both happen in
  one tick, as at a respawn. `order.rs` of the SDK puts them in order for every release.
- Everyone in a world is told of each move in it, so the cost of a crowd grows with
  the square of its size. `crowd` of the SDK therefore sets a `Pace` on each
  client of a `Crowded` layer: in a lobby with more than 30 players a move is heard each 3 ticks, above
  150 each 4 and above 400 each 6. `pace.rs` keeps the newest move until then,
  and gives it to the game before anything else that the client does. In a match the
  pace is always 1. Do not expect a `MovementEvent` each tick in the lobby.
- A client before 1.14 loses a player who is shown again in the tick in which the
  chunk they stood in went away: two players who change worlds together would not
  see each other. `net/again.rs` of the loader holds the player back until the client has done a
  tick, which it proves by answering a question and then moving.
- Valence leaves open when its `update_equipment` runs, and Bevy sorts what is open anew
  at each start of the program. Too early, a new entity has no number yet and nobody
  sees what it wears; too late, a change is thrown away, and a debug build stops with
  `!self.is_ready`. `equipment.rs` of the SDK gives it its place. A system of ours that writes
  into an `EntityLayer` in `PostUpdate` needs the same: after `InitEntitiesSet` and before
  `UpdateLayersPreClientSet`.
- Valence sends `LoadEntityForClientEvent`, and with it all that an entity wears, only when
  the client itself moves or changes layers. To a client who stands still, an enemy who
  walked into view wore and held nothing. `equipment::tell_of_arrivals` sends the event when
  the entity comes to the client: into view, or into a layer that the client sees. A respawn
  never needed it: death empties the inventory, so the new outfit is a change that everyone
  near is told of. Armor hidden by invisibility stays hidden, as `effects` empties the
  `Equipment` itself.
- With a window open, Valence does not send the armor slots. `items::maintain`
  sends the player's own window whole instead.
- Push a player only through `Hurt::knockback` or an explosion.
- Change what a player has through `effects::ApplyEffect`; take effects away
  with `Effects::remove` or `clear`.
- To blow something up, push a `Blast` onto `explosions::Blasts`.
- A spectator has the `spectate::Spectator` component, or is
  `Life::Respawning`. Their entity is in another layer: leave them out of
  anything that the living can touch.
- No client says "left click with this item": it swings the arm, and does so for some
  right clicks, for a drop, and all the time while the button is down.
  `spectate::use_items` tells these apart.
- An op who only watches (`Player::watching`) has no team and is in
  `Match::watchers`, not in `roster`. Send what everyone in a match sees or hears
  to `Match::audience()`, which has both; count players with `roster`.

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
`TimelineReached`, `TrapTriggered`, `ChestOpened`, `ChestClosed`, `Reloaded`,
`Stopping`.

`PlayerRespawned` is only for coming back after a death. `PlayerLeft` covers
`/lobby`, switching queues and disconnecting, not the return after results.
`reconnect::Departures` handles `/lobby` and disconnecting during a match alike:
the kill of a fight, the dropped resources and the kept seat. The seat is then in
`Match::away`, the player is not in `roster`, and their team counts as alive
until the time is up. After `/lobby` the leaver is still connected, so a
`PlayerDied` victim may be in the lobby. A test that ends a match by leaving
calls `leaving_is_final` first.

## Maps

A `Map` has its name and title, modes, bases (spawn and yaw, bed, shop,
upgrades, forges, team chest, ender chest), diamond and emerald sites, waiting
spawn and area, spectator spawn, build box, void height, protected zones,
blocks and block entities. A team's number is its place in `bases`. Read all
positions from the map. `Lobby` is the same idea for the lobby. What a host adds is
in `places`.

- `GamePlugin` alone plays the plain maps of `arena.rs`, which the tests use.
  `maps::HostedMaps`, added after it, replaces them with those in
  `maps::MapsDir` (`maps` by default), after writing the included ones there.
- Send `maps::ReloadMaps` to read the folder again. Running matches keep their
  `Arc<Map>`. If the blocks of the lobby changed, or `Settings::lobby` names another
  one, everyone in it moves to a new world. A `places.toml` with a mistake changes
  nothing.
- Send `lobby::NewLobby` to change the lobby. Read `Layers::lobby` when you need it;
  do not keep it, as it changes.
- A file from a stranger must never stop the server: every size is limited,
  links are not followed, and a broken map is skipped with its reason.
- `worlds/world.rs` of the SDK reads both palette forms: `Name` and `Properties`, and the
  26.x one with bare names or `id` and `properties`. There a missing property
  means the newest release's default, which for standing signs and banners is
  rotation 8, not 0.
- `Chunks::layer` builds a world with one empty chunk around everything.
  Clients draw a chunk and the players in it only if all eight neighbors exist,
  so keep that rule. A map's chunks are prepared once and copied per match.
- Blocks in `waiting_area` are removed at the start.
- `arena::MAX_VIEW` is the view distance limit that the adapters use.
- New blocks and items also need an entry in the protocol tables of Rustgate (see
  [Add a Minecraft release](https://github.com/Chocorot/rustgate/blob/master/docs/releases.md#add-a-minecraft-release)).
- A match is made with its map and keeps it.

## Configuration

`Settings` and `Gameplay` are resources with today's values as defaults. Read
them; do not add constants for anything a host may want to change. When you add
a field, add it to the commented file in `config.rs` (a test compares them) and,
if some values would break the game, a range in `server/config_file.rs`. The sections
of `config/rules.rs` have their ranges beside them. What stays in the code protects the
server or the clients, such as packet limits, or belongs to the look of the shop.

`Store`, `Menus`, `Texts`, `Sounds`, `Visuals` and `Rewards` hold the other files. The modes are not a
resource: `arena::Mode` is a small value that points to one, and `Mode::all()` has
those of `modes.toml` from the start to the end of the program. `Mode::Solo` and the
others are the included ones, for tests. Compare with `==`, not in a `match`.

`server::furnish` inserts all from the files before `GamePlugin`. `reload` replaces
them, but not the modes, and sends `Reloaded`: whatever you build once from them must be rebuilt on
that event. The address needs a restart.

`development` in `GamePlugin` makes two players enough, whatever
`minimum_players` says.

## Hosting

`HostPlugin` adds the commands for matches and `reload`, after `GamePlugin`. Game
tests run without it, so take its resources as `Option<Res<_>>` in the game.

| Resource | Use |
| --- | --- |
| `server::DataDir` | `maps()`, `players()`, `matches()`, `data()`, `logs()` |
| `server::Saver` | `save`, `save_json`, `append_json`, `flush`: atomic writes on one thread, in order |
| `rustgate_sdk::gate::Gate` | Asks the loader: send a player to another mode, kick, say where they are |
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
app.add_command(
    CommandSpec::new("kick", Permission::Admin, Args::PlayerText("reason", false))
        .aliases(&[("boot", "")]),
);
```

```rust
for command in invoked.read().filter(|c| c.name == "kick") {
    // command.sender is Sender::Console or Sender::Player(entity).
    replies.send(Reply::new(command.sender, "Kicked."));
}
```

- `Args` says what may follow: nothing, a word, a text, one of some words, a
  player, subcommands (`Words`), or a word with more after it (`Then`). The usage line, the check, the command tree
  and Tab all follow from it, so the handler only sees lines that fit.
- An alias is `(name, word)`: `("pc", "chat")` makes `/pc hi` mean `/party chat
  hi`. The handler always gets the real name.
- `Permission::Player` is everyone but the console. `Permission::Admin` is the
  console and `Settings::admins`: the admins of `config.toml` and of
  `data/ops.json`. Rustbed's own admin commands are in `server/admin.rs` and
  `server/editor.rs`; `kick`, `ban`, `op`, `stop` and the like are in the loader.
- Answer a mistake with `Reply::error`, which is red. `Reply::button` adds a word
  that runs a command when it is clicked.
- The console sends `ConsoleCommand { sender: Sender::Console, text }`, without
  the slash. It gets replies without colors.
- **Tab.** Clients since 1.13 complete from the command tree and ask only for
  players' names. Older ones ask for every word. The loader turns both into
  `RequestCommandCompletionsC2s`, which the SDK answers.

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
| `heard`, `said`, `corrections`, `thrown` | What a client got; thrown items |
| `chat`, `hush`, `drop_into_void`, `timeline` | Say something; forget packets; die; move timeline steps |
| `Folder`, `hosted`, `tick_until` | A data folder, a game that saves into it, waiting for its threads |

`src/game/soak.rs` lets eight players do anything on an included map and checks
that nothing panics or stays behind. To time a tick with it, run
`cargo test --release --lib soak -- --ignored --nocapture`.

A mock client never confirms a teleport, so move players with `move_player`.

Tests with bots call `stand_in(app)`: its bots only confirm teleports and stand still. A test
of what the loader is told uses `overhear(app)`, and `hear(app, message)` lets it speak.

Run `cargo test --locked --lib <name>` for one test. The tick time of
eight full matches, with and without what players see:
`cargo test --release --locked --lib -- --ignored --nocapture tick_time`.

On a Mac, a panic in a debug build shows its own file and line, but the rest of
the backtrace has no line numbers: `split-debuginfo` is off in `Cargo.toml`,
because each build otherwise leaves 256 object files in `target/` that nothing
deletes. For a full backtrace, put `CARGO_PROFILE_DEV_SPLIT_DEBUGINFO=unpacked
RUST_BACKTRACE=1` before the `cargo test` command.
