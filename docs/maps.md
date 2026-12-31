# Maps

A map is a normal Minecraft Java world with a few signs in it. Build it in
Minecraft, copy the world folder into `maps/`, and Rustbed plays it. Rustbed
only reads your world. It adds two files: `map.toml` for its settings, and
`places.toml` for characters, texts and boards.

## Make a map

1. In Minecraft Java (1.18 or newer), choose **Create New World**, Creative,
   cheats on. Under **World** pick **Superflat**, **Customize**, **Presets**,
   **The Void**. An empty world keeps the map small and quick to load.
2. Build near the middle (x 0, z 0), between heights 0 and 255. Heights around
   64 are usual.
3. Build one team island per team: 2 to 8 of them, all alike. In creative,
   F3 shows where you are. A copy tool such as a structure block or WorldEdit
   saves time.
4. On every team island:
   - a **bed**;
   - a **chest** and an **ender chest**;
   - the `[spawn]`, `[generator]`, `[shop]` and `[upgrades]` signs below.
5. Add diamond and emerald generators, a waiting platform high above the middle,
   a `[center]` sign and two `[corner]` signs.
6. Leave the world (**Save and Quit**). Copy its folder from your `saves` folder
   into `maps/`, and give the folder the name of the map, with only letters,
   digits, `_`, `-` and `.`.
7. In the server console, or in game as an admin, run `map check <name>`.
   Fix what it lists, copy again, and run `map reload`.

## Signs

Write the kind on line 1 and the team or detail on line 2. Capitals and spaces
do not matter. Standing signs and wall signs work. The signs vanish in the game.

Teams: `red`, `blue`, `green`, `yellow`, `aqua`, `white`, `pink`, `gray`.

| Line 1 | Line 2 | Marks |
| --- | --- | --- |
| `[spawn]` | team | Where the team appears |
| `[generator]` | team | Where the team's iron and gold appear. Several are allowed |
| `[generator]` | `diamond` or `emerald` | A diamond or emerald generator |
| `[shop]` | team, or empty | The item shop keeper. Empty means the closest team |
| `[upgrades]` | team, or empty | The upgrades keeper |
| `[waiting]` | | Where queued players stand |
| `[center]` | | Where spectators are put |
| `[corner]` | | Two of them: opposite corners of where players may build |

**Which way they look.** A player at `[spawn]` and a keeper at `[shop]` look the
way the sign's writing looks. When you place a standing sign it faces you, so
stand on the side you want them to look towards.

**Where to put them.** A sign stands where the player, keeper or item will be:
on top of a floor block, with air above it.

**Left and right.** Players expect the item shop on their left and the upgrades
on their right, as they stand at their spawn.

**Beds and chests need no sign.** Each belongs to the team whose spawn is
closest, within 32 blocks. The color of the bed does not matter. A normal or
trapped chest is the team chest; an ender chest is the private one.

**Waiting platform.** Build it high above the arena, not touching anything else,
and put `[waiting]` on it. Every block joined to it disappears at the start.
Give it a wall two blocks high without gaps, corners too. Without a platform,
Rustbed builds a plain one.

**Corners.** Put the first sign at the lowest height where players may build and
the second at the highest, in opposite corners. If both are at about the same
height, the heights are taken from the spawns.

## map.toml

Written the first time the map loads. Change it in any text editor, then
`map reload`.

```toml
name = "Sky Temple"        # what players see
author = "you"
modes = []                 # such as ["solo"]; empty: all that fit

[protection]               # nothing can be placed this many blocks around
spawn = 5
generator = 5              # a base's iron and gold
shop = 2                   # both keepers
diamond = 3
emerald = 3
bed_free = 4               # always open around a bed, so it can be covered

[generators]               # how fast they are, in ticks (20 a second)
iron_ticks = 20
gold_ticks = 80
diamond_ticks = 600
emerald_ticks = 1300       # and more: the written file lists them all
```

**Each map has its own settings.** A change in one map never changes another,
also while both are being played. `map reload` applies it to matches made after
it.

- **Protection** counts in a circle, and as far up and down. From 0 (only the
  place itself) to 32. It keeps out blocks, TNT, water, pop-up towers and bridge
  eggs. A line that is missing has the number above.
- **Generators** take any line of `[generators]` in `gameplay.toml`. A line that
  is missing takes the one of `gameplay.toml`.
- A `map.toml` from before these sections stays as it is. Copy the sections from
  an included map, such as `maps/sky_temple/map.toml`.
- `map check` names a wrong line. That line is not used; the others are.

With `modes` empty, the number of teams decides: 8 teams play Solo and Doubles,
4 teams 3v3v3v3 and 4v4v4v4, 2 teams 4v4, and any [mode of your own](customize.md#modestoml)
with that many teams. The `maps` setting can limit which
maps are in use.

## places.toml

Characters, floating texts and leaderboards of your own, and the look of the
shopkeepers. The signs still place spawns, shops and generators.
[Making it yours](customize.md#placestoml) explains it.

## Choosing a map in game

Maps of a mode take turns. A lobby guide opens a small menu: play on any map, or
open the **Map Selector**.

- Each map shows its author (`author` in its `map.toml`), its open games, the
  players waiting and how often you played it.
- Click a map to play it. Right-click it to make it a favorite: favorites have a
  star and come first the next time the menu opens.
- Below the maps are a random map, a random favorite, and arrows for more pages.
- A host can change these menus in [`menus.toml`](customize.md#menustoml).

A match keeps its map from the moment it is made. In the waiting area the bed item
leaves; it cannot be moved or thrown away.

## The lobby

The lobby is a map too, in `maps/lobby/`. What stands in it is in its
[`places.toml`](customize.md#placestoml): where players arrive, the guides, the
texts and the boards. Change that file, then `reload`.

A lobby without that file gets one at the first start, made from the signs in its
world. After that the signs do nothing:

| Line 1 | Line 2 | Marks |
| --- | --- | --- |
| `[lobby]` | | Where players arrive. Needed if there is no `places.toml` |
| `[play]` | The `id` of a mode, such as `solo` | A guide for that mode |
| `[stats]` | | Where players see their own numbers |
| `[board]` | | A leaderboard. Three of them: wins, final kills, level |

The included lobby is **Asterfall**, five islands around a basilica. Four colored
gates at its plaza lead to the outer islands, and the end of the jump course beside
the ruins leads back to the start. They are the `[[gate]]` entries of its
`places.toml`. To pack another version of it into the program, change
`tools/lobby/` if something stands elsewhere and give the zipped world to:

```sh
python3 -I tools/pack_lobby.py Asterfall-Java.zip
```

Without a world, `python3 -I tools/pack_lobby.py` keeps the blocks that are packed and
takes only `tools/lobby/` again.

Data packs of a world do nothing in Rustbed, so the packer leaves them out. It also
puts the world 32 blocks lower, so heights are 32 less than in Asterfall's own
guide: old releases draw their clouds at height 128, before the eyes of whoever
stands at 120. Keep that in mind for a high lobby or map of your own.

Asterfall's open trapdoors, except the arms of its benches, face the block they
should lie against, so in Minecraft they float: the panel is at the side *behind*
where a trapdoor faces. The packer turns them. If a later Asterfall has them right,
take `turn_trapdoors` out of the packer.

Releases before 1.17 have no copper, deepslate or cherry trees and show the
nearest blocks they have.

Changed blocks of the lobby apply after a `reload`, which sends everyone in it to
its start. `/setlobby <map>` uses [another map](customize.md#a-lobby-of-your-own).

## The included maps

Rustbed brings 23 maps and the lobby, and writes each into `maps/` if its
folder is not there. A newer Rustbed replaces them only if they are still exactly
as it wrote them, so you can open them in Minecraft and change them, or change
their `map.toml` or `places.toml`. Delete a
folder to get the original back at the next start. A `places.toml` that nobody changed
is replaced also when the blocks stay the same, so new guides of the lobby appear.

A new line for every map goes into `src/maps/settings.toml`, which the server and
the tools add to a new `map.toml`.

When an included map changes, add the old digest to `EARLIER` in
`src/maps/library.rs`, or hosts keep the old one.

### Made for Rustbed

| Folder | Teams | Theme |
| --- | ---: | --- |
| `amber_orchard` | 8 | Autumn garden around a giant maple |
| `dune_ruins` | 8 | Stepped pyramid in the sand |
| `frost_harbor` | 4 | Lighthouse and jetties in the ice |
| `glowcap_hollow` | 4 | Giant mushrooms |
| `sky_temple` | 2 | Domed temple among clouds |
| `neon_district` | 2 | Towers and rings of light |
| `cinder_crater` | 2 | A volcano with a way through its crater |
| `windmill_fields` | 2 | Tulip fields and two mills on a canal |

`python3 tools/make_maps.py` builds them again from `tools/mapmaker/`, into
`src/maps/included/`, which is packed into the program. `--render DIR` draws
pictures, and `--world DIR` writes them as world folders. Names after it build
only those maps.

### From the Overcast Community

These are changed versions of maps from
[CommunityMaps](https://github.com/OvercastCommunity/CommunityMaps), under
[CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/), not under the
license of Rustbed. Each folder has a `CREDITS.txt` with the authors, the
contributors, the source and what was changed. **Keep that file** when you share
such a map, and share your changes under the same license.

| Folder | Teams | Authors | Theme |
| --- | ---: | --- | --- |
| `above_the_clouds` | 8 | Cazadorian, Mewzzy, Tundren, Zero_Frosty | Tower blocks with roof gardens |
| `arid` | 8 | Mewzzy, Tundren | Domes around a sandstone court |
| `kaia` | 8 | Obelistics | Overgrown ruins on sand |
| `spore` | 8 | Mewzzy, Tundren | Giant mushrooms on mycelium |
| `ayutthaya` | 4 | Zero_Frosty | Temple ruins and pools |
| `bodiam_castle` | 4 | _Pear, Santiagx, _iMan, Wesdial | Castle with a moat |
| `grand_enterprise` | 4 | Technodono, Obelistics | Office tower and streets |
| `imperium` | 4 | Mewzzy, Tundren | Roman halls and a great temple |
| `karesansui` | 4 | Cazadorian, Zero_Frosty | Japanese houses and gardens |
| `riptide` | 4 | Cazadorian, Mewzzy, Tundren, Zero_Frosty | Pirate ships around a wheel |
| `rizz` | 4 | Strangey | White villas with pools |
| `sagojn` | 4 | zzuf | Stone courts between cliffs |
| `savoy` | 4 | Zero_Frosty, Tundren | Castles with pointed roofs |
| `somnosphere` | 4 | Cazadorian, Tundren | White halls with colored lines |
| `undergrowth` | 4 | Zero_Frosty, Tundren, Mewzzy | Jungle around a sinkhole |

In `arid`, `kaia` and `spore` the far bases are more than 200 blocks apart, so
`map check` warns about it. They are played anyway.

`tools/convert_pgm.py` converts them. It reads a copy of the folder
`other/bedwars` of that repository, and `--commit` is the commit of the copy:

```sh
python3 -I tools/convert_pgm.py bedwars --commit a39ab026682f71eada13a42288a9655e9a1a27db
```

It takes the spawns, beds, shops, generators and bounds from `map.xml`, and the
blocks from the 1.8 world (`tools/mapmaker/legacy.py`). It also:

- moves the map to x 0, z 0, because the dragons of sudden death fly there;
- uses the platform of the observers as the waiting area if it floats alone above
  the map, with barriers around it, or else builds one;
- puts the upgrades on the right of the spawn if both keepers were on the left;
- leaves out what lies outside the playing field;
- prints what it had to move, and what a team cannot reach or has further away
  than the others.

Jump pads and other actions of `map.xml` do nothing in Rustbed. Look at the
pictures of `--render DIR` before you add another map to `MAPS` in the script and
to `INCLUDED` in `src/maps/library.rs`.

## Schematics

A Sponge schematic (`.schem`, version 2 or 3, as WorldEdit saves it) also works.
Put it in `maps/name.schem`, or in a folder `maps/name/` to have a `map.toml`.
The signs in it work as in a world. Its lowest block is put at height 40,
centred on x 0, z 0, so it may be up to 216 blocks high.

## Map check

`map check <name>` reads the map again and lists what is missing or doubtful,
with coordinates. An **ERROR** means the map is not used; a **warning** means it
is played anyway. `map list` shows every map and whether it loaded.

| It says | Do this |
| --- | --- |
| needs 2 to 8 teams | Add or remove `[spawn]` signs |
| has no bed | Place a bed within 32 blocks of the spawn |
| share the bed | Give every team its own bed |
| has no `[shop]` / `[generator]` sign | Add the sign for that team |
| is inside a block / over the void | Move the sign onto a floor with air above |
| map.toml: ... is not used | Correct that line, or delete it |
| outside the build box | Move the `[corner]` signs further out |
| platform ... is joined to the map | Separate the waiting platform from everything |
| players see only ... blocks far | Make the map narrower than 512 blocks |
| became ... | A block from a newer Minecraft was replaced by a similar one |

## Troubleshooting

- **saved by a Minecraft older than 1.18**: in a newer Minecraft, select the
  world, choose **Edit**, **Optimize World**, and copy it again. Opening it only
  upgrades the chunks you walk past.
- **no blocks found**: the world was copied while it was open, or you built in
  the Nether or the End. Only the overworld is read.
- **packed with LZ4**: a server saved the world with
  `region-file-compression=lz4`. Set it to `deflate` and save again.
- **it is a link**: copy the folder itself; links are not followed.
- A block looks different on an old client: releases that lack a block show a
  similar one.

## Limits

- Heights 0 to 255, because 1.8 clients see no others. Blocks outside are
  reported and not seen by them.
- At most 640 blocks wide, 4 million blocks and 4096 chunks with blocks. Keep it
  under 512 blocks wide so players see all of it.
- Entities (armor stands, item frames, paintings, animals) are not loaded.
- Chest contents are not loaded. Signs, banners and heads keep their look;
  which releases draw them depends on the network translators.
- Water and lava are kept but do not flow.
