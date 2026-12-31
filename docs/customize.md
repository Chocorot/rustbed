# Making it yours

| To change | Look at |
| --- | --- |
| The lobby, NPCs, floating texts, leaderboards | [`places.toml`](#placestoml), or the [commands](#in-game) |
| What is sold, prices, upgrades, traps | [`shop.toml`](#shoptoml) |
| The server's name, sidebar, titles, chat | [`texts.toml`](#textstoml) |
| What menus show and where, the items of the waiting area | [`menus.toml`](#menustoml) |
| Sounds | [`sounds.toml`](#soundstoml) |
| Lightning, fireworks, particles | [`effects.toml`](#effectstoml) |
| Experience, levels, titles, challenges | [`rewards.toml`](#rewardstoml) |
| Game modes | [`modes.toml`](#modestoml) |
| Damage, speeds, timings, dragons, chat limits | [`gameplay.toml`](hosting.md#gameplaytoml) |
| Generators and protection of one map | [`map.toml`](maps.md#maptoml) |

What a host can change without code, file by file. Change a file, then run
`reload` in the console, or `/reload` in game as an admin. A mistake changes
nothing: the console names the file and the line, and the old values stay.

## Texts

- **Colors** start with `&`: `&a` green, `&b` aqua, `&c` red, `&d` pink, `&e`
  yellow, `&6` gold, `&7` gray, `&f` white, `&l` bold, `&o` italic, `&n`
  underlined, `&r` back to normal. All codes from `&0` to `&f` work. `&&` is a
  plain `&`.
- **Values** stand in braces, such as `{player}`. Each place below says which ones
  work there. `{{` and `}}` are plain braces.

## places.toml

One in each folder in `maps/`. It holds the characters, floating texts and
leaderboards of that world. The one in `maps/lobby/` also says where players
arrive.

```toml
# Only in a lobby: where players arrive.
spawn = { at = [0.5, 65, 4.5], yaw = 180 }

[[npc]]
id = "solo"
at = [-8.5, 65, -3.5]
yaw = 0
skin = "default:10"
lines = ["&e&lCLICK TO PLAY", "&bBed Wars Solo", "&e{players:solo} Players"]
click = { play = "solo" }

[[text]]
id = "welcome"
at = [0.5, 67, 0.5]
lines = ["&6Welcome, {player}!"]

[[board]]
id = "wins"
at = [-8.5, 65.5, -8.5]
shows = "wins"
places = 10

# Only in a lobby: whoever walks into these blocks comes out somewhere else.
[[gate]]
id = "ruins"
from = [-28, 88, -16]
to = [-28, 91, -10]
leads = { at = [0.5, 94, -97.5], yaw = 180 }
```

| Line | Means |
| --- | --- |
| `id` | Its name: small letters, digits, `_` and `-`. Two of a kind cannot share one |
| `at` | x, y and z, as F3 shows them. The feet of a character, the lowest line of a text or board |
| `yaw` | Which way it looks: 0 south, 90 west, 180 north, 270 east |
| `skin` | `default:0` to `default:17`, one of the game's own. Releases before 1.19.3 show Steve or Alex |
| `lines` | The text, from top to bottom. Up to 16 lines |
| `click` | What a right click does, see below. Without it, nothing |
| `shows` | `wins`, `final_kills`, `level`, `beds` or `kills`: the best players. `own`: the numbers of whoever looks |
| `places` | How many players a board lists, 1 to 20 |
| `from`, `to` | Two opposite corners of the blocks of a gate, both included. Whole numbers |
| `leads` | Where a gate puts players, and which way they look. Not into a gate |

| `click =` | Does |
| --- | --- |
| `{ play = "solo" }` | Opens the menu of a mode |
| `{ maps = "solo" }` | Opens the Map Selector of a mode |
| `{ bots = "solo" }` | Opens the menu of a match against bots. Only a mode without teams has them |
| `{ command = "stats" }` | Runs a command as the player who clicked, with that player's rights. `{player}` works |
| `{ message = "&eHello, {player}!" }` | Says something to that player |
| `"shop"`, `"upgrades"` | Opens the shop, in a match |

| Value in `lines` | Shows |
| --- | --- |
| `{player}` | The name of whoever looks |
| `{level}`, `{wins}`, `{kills}`, `{final_kills}`, `{beds}` | Their numbers |
| `{online}` | Players on the server |
| `{players}`, `{players:solo}` | Players in all matches, or in those of a mode, not counting matches against bots |
| `{players:bots}` | Players who play against bots |
| `{map}` | The map, in a match |

**Shopkeepers.** In a match map, signs say where they stand. An `[[npc]]` with the
id `shop` or `upgrades`, and without `at`, changes how all of them look:

```toml
[[npc]]
id = "shop"
skin = "default:3"
lines = ["&a&lBUY HERE"]
```

A change of a match map in its file counts for matches made after it. A change by
command shows in the matches that are running on it too.

### In game

Admins can do the same without opening a file. The commands work where you stand,
show at once, and are saved in the `places.toml` of that world: the lobby, or the
map of the match you are in. Comments in the file stay.

| Command | Does |
| --- | --- |
| `/npc create <id>` | Makes a character where you stand, looking where you look |
| `/npc skin <id> <player>` | Gives it a player's skin, or one of the game's own: `default:3` |
| `/npc line <id> <number> <text>` | Changes a line of its text. The number after the last adds one; `-` as the text takes one away |
| `/npc click <id> <action>` | `play <mode>`, `maps <mode>`, `bots <mode>`, `command <command>`, `message <text>`, `shop`, `upgrades` or `none` |
| `/text create <id> <text>` | Makes a floating text |
| `/text line <id> <number> <text>` | Changes a line of it, as above |
| `/board create <id> <what>` | Makes a leaderboard: `wins`, `final_kills`, `level`, `beds`, `kills` or `own` |
| `/npc`, `/text`, `/board` with `move <id>`, `remove <id>` or `list` | Brings it to you, takes it away, lists all |
| `/setspawn` | Players arrive where you stand, looking where you look. Only in the lobby |
| `/setlobby <map>` | Uses another map as the lobby |

- In a match, `/npc skin shop` and `/npc line shop` (or `upgrades`) change the look
  of the shopkeepers.
- **Skins** of players are looked up at Mojang once and then kept in the file. If
  that fails, the character keeps the skin it had and you are told. A name that you
  write into the file yourself is looked up when the file is read.
- Gates have no command: write them into the file, then `/reload`.
- In the console the commands work on the lobby, except those that need a place to
  stand.

### A lobby of your own

1. Copy a world into `maps/`, such as `maps/my_lobby/`. It needs no signs.
2. `/setlobby my_lobby`. Everyone in the old lobby comes along; matches go on.
3. Stand where players should arrive and use `/setspawn`. Then add guides:
   `/npc create solo`, `/npc click solo play solo`.

An older lobby whose file you changed keeps it, so it has no guide to the bots yet.
Stand where it should be: `/npc create bots`, `/npc click bots bots solo`, and
`/npc line bots 1 &bPlay with Bots`.

The choice is kept in `config.toml` (`lobby`). A match map can be the lobby too; it
is not played while it is. `/setlobby lobby` goes back to the included one.

## shop.toml

What the shopkeepers sell. It is beside `config.toml`; matches that are on keep
the shop they started with. A list that you leave out whole, such as every
`[[trap]]`, is as in the included file.

```toml
[[item]]
id = "strong_bricks"
category = "blocks"
name = "Strong Bricks"
text = "Harder than clay."
gives = "bricks"
amount = 8
price = "6 gold"
team_price = "8 gold"
```

| Line | Means |
| --- | --- |
| `id` | Its name in statistics and Quick Buy pages. Items, upgrades and traps cannot share one |
| `category` | The `id` of a `[[category]]`. Up to seven of them, with 21 items each |
| `name`, `text` | What the menu says. Plain letters: the menu colors them |
| `gives` | What the player gets, see below |
| `amount` | How many, 1 to 64. 1 if left out |
| `price`, `team_price` | `"4 iron"`, `"4 gold"`, `"4 diamonds"` or `"4 emeralds"`, 1 to 127. The second is for teams of three or four |
| `enchantments` | `{ knockback = 1 }`. These work: `knockback`, `sharpness`, `efficiency`, `power`, `punch` |
| `own_name = true` | The item is called `name` in the inventory too. It then does not stack with the plain one |
| `potion` | For `gives = "potion"`: `{ effect = "speed", level = 2, seconds = 45, color = "#7CAFC6" }` |

| `gives` | Is |
| --- | --- |
| `wool`, `glass` | In the team's color. Glass stands every explosion |
| `chain_armor`, `iron_armor`, `diamond_armor`, `shears` | Gear that stays after death |
| `pickaxe`, `axe` | Tools with four tiers. `price` is a list of four |
| `fireball`, `tnt`, `bridge_egg`, `ender_pearl`, `popup_tower` | As they are named |
| `bed_bug`, `dream_defender`, `player_tracker`, `magic_milk`, `water_bucket`, `golden_apple` | As they are named |
| `potion` | A drink with one effect |
| A block, by its Minecraft name | Whole blocks that every release since 1.8 has: stone, granite, diorite, andesite and polished ones, cobblestone, bricks, planks and logs of the six old woods, sandstone, terracotta, wool and stained glass of every color, quartz, prismarine, end stone, obsidian, netherrack, glowstone, sea lantern, bookshelf, dirt, clay, blocks of ore |
| Another item | Swords, pickaxes, axes and shovels of each material, `bow`, `arrow`, `iron_ingot`, `gold_ingot`, `diamond`, `emerald`, `stick`, `blaze_rod`, `bone`, `feather`, `leather`, `slime_ball`, `string`, `paper`, `flint`, `coal`, `clock` |

- Loose tools such as `iron_pickaxe` are lost at death, unlike `pickaxe`.
- Left out on purpose: blocks that fall, melt, slow players down or that old
  releases do not have.
- Effects, for potions and traps: `speed`, `slowness`, `haste`, `mining_fatigue`,
  `strength`, `jump_boost`, `regeneration`, `resistance`, `invisibility`,
  `blindness`, `poison`, `absorption`.
- An item that you take out leaves an empty place on the Quick Buy pages that had it.

**Upgrades.** `does` is one of `sharpness`, `protection` (4 levels), `haste` (5),
`forge` (4), `heal_pool` and `dragon_buff`, each once. `levels` has a price for each
level that you sell.

**Traps.** `on = "intruder"` gives the effects to the enemy, `on = "team"` to the team
near its base. `reveals = true` ends the invisibility of the intruder. `trap_prices`
says what the first, second and third trap in the queue cost; with fewer prices
fewer traps fit.

## texts.toml

What players read. It is beside `config.toml`, with every text and a comment that
names its values. A line that you leave out is as in the included file.

```toml
name = "My Server"            # what the F3 screen says

[sidebar]
title = "&b&lMY SERVER"
lobby = ["&7{date}", "", "Wins: &a{wins}", "Online: &a{online}", "", "&bmy.server.net"]

[messages]
joined_lobby = ""             # says nothing
```

| Section | Holds |
| --- | --- |
| `sidebar` | The lines at the right: in the lobby, waiting, in a match, with more than four teams, and at the end. At most 15 lines |
| `timeline` | What the sidebar calls the next step |
| `tab` | Above and below the list of players |
| `names` | How names look in the lobby, chat and the list, also of those who are out, and the mark of a bot |
| `titles` | The big words: always two texts, the second is the smaller one |
| `hotbar`, `boss_bar`, `holograms` | Above the hotbar, the bar at the top, over generators and chests |
| `boards` | The leaderboards that `places.toml` puts up |
| `chat` | How messages of players look, and why one was refused |
| `messages`, `results`, `rewards` | Who comes and goes, beds, purchases, the end of a match, what it gave |
| `deaths` | Ways to say how someone died. One is picked by chance |

- `""` shows nothing. Where one text is several lines, write a list.
- `{teams}`, `{killers}` stand for several lines, so give each a line of its own.
- Clients from 1.8 show 40 letters of a sidebar line, colors included.
- `reload` changes everything at once. The name on F3 changes when a player joins
  again.
- Not in this file: the menus, which have a [file of their own](#menustoml), the answers
  to commands, and what parties and friends are told.

## menus.toml

What the menus show, where, and what a click does. The file has each menu as it is
now, so change it there:

```toml
[play]
title = "Play {mode}"
rows = 3
fill = "black_stained_glass_pane"      # in the empty slots

[[play.item]]
slot = 13                              # 0 is the first slot of the top row
icon = "red_bed"
name = "&aPlay"
lines = ["&7Now playing: &a{players}", "", "&eClick to play!"]
click = "play"
```

| Menu | Is | `click` |
| --- | --- | --- |
| `play` | The menu of a mode | `play`, `maps`, `bots`, `rejoin`, `back`, `close` |
| `maps` | The Map Selector | `map`, `random`, `favorite`, `previous`, `next`, `back`, `close` |
| `bots` | A match against bots | `level pro`, `count 3`, `count most`, `maps`, `start`, `back`, `close` |
| `waiting` | The hotbar while you wait for a match, slots 0 to 8 | `leave` |
| `spectator` | The hotbar of who is out or only watches, slots 0 to 8 | `teleporter`, `speed`, `again`, `leave` |
| `teleporter` | The living players whom a spectator can go to | `player`, `previous`, `next`, `close` |

- `click = "command stats"` works in all of them. It runs as the player who clicked,
  with that player's rights. `{player}` works in it.
- **A menu that you write replaces the whole included one.** List all of its items. A
  menu that you leave out stays as it is.
- `click = "bots"` in the menu of a mode is a second way to the bots, beside their own
  guide.
- An item that has nothing to do is not there: `rejoin` without a match to go back to,
  `next` on the last page, `bots` in a mode with teams. Another item can have the same
  slot and shows then.
- `chosen = { icon = "lime_dye", name = "&a✔ Pro" }` is how an item looks while it is
  what the player chose: a favorite map, the level and the number of bots.
- A line whose only values are empty is left out, such as the author of a map without
  one.
- `click = "teleporter"` opens the menu with a right click, and goes to the next player
  with a left click. How far behind a player one arrives is `[spectating]` in
  [`gameplay.toml`](hosting.md#gameplaytoml).
- The shops are in [`shop.toml`](#shoptoml).

## sounds.toml

What players hear. Each line has a sound and its pitch, from 0.4 (deep) to 2 (high):

```toml
kill = "entity.experience_orb.pickup 1.5"
click = ""                    # silent
```

- The comments in the file say when each one is heard.
- Sounds that a client makes by itself, such as steps and its own blocks, cannot be
  changed.
- These sounds play on every release:

`block.wool.place`, `block.wool.break`, `block.wool.hit`, `block.wool.step`,
`block.wood.place`, `block.wood.break`, `block.wood.hit`, `block.wood.step`,
`block.stone.place`, `block.stone.break`, `block.stone.hit`, `block.stone.step`,
`block.gravel.place`, `block.gravel.break`, `block.sand.place`, `block.sand.break`,
`block.grass.place`, `block.grass.break`, `block.glass.break`, `block.anvil.land`,
`block.anvil.use`, `block.anvil.break`, `block.chest.open`, `block.ender_chest.open`,
`block.chest.close`, `block.ender_chest.close`, `block.note_block.hat`,
`block.note_block.pling`, `block.note_block.bass`, `block.note_block.harp`,
`block.note_block.basedrum`, `block.note_block.snare`, `block.lever.click`,
`ui.button.click`, `block.portal.travel`, `block.fire.extinguish`,
`entity.arrow.shoot`, `entity.egg.throw`, `entity.snowball.throw`,
`entity.ender_pearl.throw`, `entity.splash_potion.throw`, `entity.arrow.hit`,
`entity.arrow.hit_player`, `entity.blaze.death`, `entity.blaze.shoot`,
`entity.ghast.shoot`, `entity.creeper.primed`, `entity.ender_dragon.growl`,
`entity.ender_dragon.flap`, `entity.ender_dragon.death`, `entity.enderman.teleport`,
`entity.experience_orb.pickup`, `entity.generic.drink`, `entity.generic.eat`,
`entity.generic.explode`, `entity.iron_golem.death`, `entity.iron_golem.hurt`,
`entity.item.pickup`, `entity.item.break`, `entity.lightning_bolt.thunder`,
`entity.player.hurt`, `entity.player.death`, `entity.player.levelup`,
`entity.player.burp`, `entity.silverfish.death`, `entity.silverfish.hurt`,
`entity.tnt.primed`, `entity.villager.no`, `entity.villager.yes`,
`entity.villager.ambient`, `entity.firework_rocket.launch`,
`entity.firework_rocket.blast`, `entity.wither.spawn`, `item.bucket.empty`, `entity.chicken.egg`

## effects.toml

What players see when something big happens:

```toml
kill = ["crit 15"]                          # a particle, how many
final_kill = ["lightning", "flame 40 1.5"]  # and how far they spread, in blocks
win = []                                    # nothing
```

- The moments: `kill`, `final_kill`, `bed`, `win`, `level_up`.
- `lightning` is only to be seen: it hurts nobody and burns nothing. It thunders by
  itself.
- The comments in the file list the particles, which every release can show. At most
  8 effects for a moment, 200 particles each.

## rewards.toml

What a match gives: experience (`[xp]`), what a level takes (`level_costs`), titles
and daily challenges.

```toml
[[title]]
id = "bridge_king"            # for /title bridge_king
name = "&bBridge King"
text = "Win 10 matches and reach level 5"
needs = { wins = 10, level = 5 }

[[challenge]]
id = "helper"
name = "Help with 5 kills"
needs = { assists = 5 }
xp = 200
```

| `needs` | Counts |
| --- | --- |
| `games`, `wins`, `beds`, `assists` | As they are named |
| `kills`, `final_kills`, `all_kills` | Kills after which the player came back, final ones, and both |
| `streak`, `level` | The longest row of wins; the level. Only for titles |

- One `[[title]]` replaces all included ones, so copy those that you want to keep. The
  same goes for `[[challenge]]`. `title = []` at the top of the file means none.
- Up to 30 titles and 10 challenges.
- Players keep their experience when you change `level_costs`: their level is worked
  out again from it.
- Keep an `id` when you change a name. A title that is gone is no longer shown, and is
  back if you bring it back.

## modes.toml

The game modes. This file needs a restart, not only a `reload`.

```toml
[[mode]]
id = "1v1"
name = "1v1"
teams = 2
players = 1
```

| Line | Means |
| --- | --- |
| `id` | What players type, as in `/play 1v1`. Statistics are kept by it, so keep it once the mode was played |
| `name` | What players see. Plain letters |
| `words` | More words for it, such as `["duel"]` |
| `teams` | 2 to 8. The mode is played on maps with as many bases |
| `players` | In each team, 1 to 16 |
| `prices` | `"price"` or `"team_price"`: which line of `shop.toml` counts. Left out: `team_price` from three players on |

- `1v1` and `2v2` are in the file behind a `#`. They can use the four included maps
  with two bases at once.
- Give a new mode a guide in the lobby: `/npc create duel`, then
  `/npc click duel play 1v1`.
- Up to 9 modes. Take out those that you do not want: their guides must go too, with
  `/npc remove`.
- A map with a list of `modes` in its `map.toml` is only for those. The lists that
  Rustbed itself wrote there before keep nothing out.
- Team generators have the faster speeds from three players a team on, whatever
  `prices` says.
- A mode waits for a full match unless `minimum_players` in `config.toml` has its `id`.
