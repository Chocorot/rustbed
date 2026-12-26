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

A change of a match map counts for matches made after it.
