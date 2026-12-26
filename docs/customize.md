# Making it yours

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

| `click =` | Does |
| --- | --- |
| `{ play = "solo" }` | Opens the menu of a mode |
| `{ maps = "solo" }` | Opens the Map Selector of a mode |
| `{ command = "stats" }` | Runs a command as the player who clicked, with that player's rights. `{player}` works |
| `{ message = "&eHello, {player}!" }` | Says something to that player |
| `"shop"`, `"upgrades"` | Opens the shop, in a match |

| Value in `lines` | Shows |
| --- | --- |
| `{player}` | The name of whoever looks |
| `{level}`, `{wins}`, `{kills}`, `{final_kills}`, `{beds}` | Their numbers |
| `{online}` | Players on the server |
| `{players}`, `{players:solo}` | Players in all matches, or in those of a mode |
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
| `/npc click <id> <action>` | `play <mode>`, `maps <mode>`, `command <command>`, `message <text>`, `shop`, `upgrades` or `none` |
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
- In the console the commands work on the lobby, except those that need a place to
  stand.

### A lobby of your own

1. Copy a world into `maps/`, such as `maps/my_lobby/`. It needs no signs.
2. `/setlobby my_lobby`. Everyone in the old lobby comes along; matches go on.
3. Stand where players should arrive and use `/setspawn`. Then add guides:
   `/npc create solo`, `/npc click solo play solo`.

The choice is kept in `config.toml` (`lobby`). A match map can be the lobby too; it
is not played while it is. `/setlobby lobby` goes back to the included one.
