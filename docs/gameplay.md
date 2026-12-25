# Gameplay

Pick a mode from the lobby guides or use a [queue command](../README.md#play).
You join the open match of that mode, or a new one, and wait on a platform above
its arena. You cannot fall from it for good: you are put back. `/lobby` or the
bed item leaves.

Maps of a mode take turns. A lobby guide lets you pick a random map or a certain
one, and shows how many wait on each. In the waiting area the paper item opens a
vote when there are several maps: five seconds before the start the most voted
one wins, and everyone is moved to it. A tie keeps the map. A chosen map is not
voted on. See [maps](maps.md) for the maps and how to make your own.

Once the match has enough players, a 10-second countdown begins. Leaving before
the start cancels it if too few remain. At the start the platform disappears and
everyone in the match is sent to their base. Several matches of a mode can run at
once. A match that is full or has started takes no one else; the next player
starts a new one.

Solo and Doubles use eight-base maps: Amber Orchard and Dune Ruins. 3s and 4s
use four-base maps: Frost Harbor and Glowcap Hollow. 4v4 uses Sky Temple and
Neon District. All have a central island and diamond side islands.

## Resources and shops

- Iron and gold spawn at each active team's forge every 1 and 4 seconds.
- Diamonds spawn on side islands every 30 seconds. Emeralds spawn at mid every
  60 seconds. Uncollected resources accumulate up to a limit at each site.
- Right-click the Item Shop or Team Upgrades keeper at your base. Use
  `/shop` to open the item shop or `/buy <item>` as a shortcut at the
  corresponding shopkeeper.

| Item | Cost | Shortcut |
| --- | --- | --- |
| 16 team wool | 4 iron | `/buy wool` |
| 16 hardened clay | 12 iron | `/buy clay` |
| 16 oak planks | 4 gold | `/buy wood` |
| 4 obsidian | 4 emeralds | `/buy obsidian` |
| Stone sword | 10 iron | `/buy stone_sword` |
| Iron sword | 7 gold | `/buy iron_sword` |
| Shears | 20 iron | `/buy shears` |
| Wooden pickaxe | 10 iron | `/buy pickaxe` |
| Diamond pickaxe | 12 gold | `/buy diamond_pickaxe` |
| Iron Forge | 2 diamonds | `/buy forge` |
| Sharpened Swords | 4 diamonds | `/buy sharpness` |

Any color of wool can be placed, from either hand. When the server refuses a
block, for example because a player stands there, the item returns to the stack.

## Moving and dropping items

- All window controls work on every release: shift-click, number keys, dragging,
  double-click, and the drop key. In a shop, a left click or shift-click buys.
  Shop items cannot be moved out, and your own items cannot be put in.
- Closing a window returns the item on the cursor and any in the crafting slots
  to your inventory. What does not fit is dropped.
- A dropped item lands up to two blocks ahead of you, and anyone can pick it up
  after two seconds. It disappears after five minutes. A dropped shield returns
  to you.

## Upgrades

Iron Forge doubles the team's iron and gold production. Sharpened Swords adds
damage to the team's sword hits. Both upgrades last for the match.

## What you see

- **Sidebar.** In the lobby: your level, wins, streak and the players online.
  While waiting: map, players and the countdown. In a match: the next event and
  its time, each team (`✔` bed stands, a number for players left without one,
  `✘` out, `YOU` for yours) and your kills, final kills and beds. With eight
  teams those three share one line. After a match: the winner and your numbers.
- **Tab list.** Only those in your world: the lobby, or your match. In a match
  names have their team's color and letter; in the lobby, level and title.
- **Above heads.** Team colors, and health under the name during a match.
  Invisible players' names are hidden from enemies. Players push each other as
  their own release does it; lobby guides and keepers never push.
- **Titles** for the countdown, the start, your death and the seconds to
  respawn, a lost bed, an eliminated team, final kills, traps, beds gone, sudden
  death and the result.
- **Above the hotbar.** Resources picked up, blocks left while building, the
  health of whoever your arrow hit, and, with a compass in hand, how far the
  nearest enemy is.
- **Floating text** over generators (tier and countdown, with a turning block),
  beds, keepers and lobby guides (with the players of each mode), and three lobby
  boards: most wins, most final kills and highest level, next to your own numbers.
- **Guides and keepers** look like players with default skins, look at you when
  you are near and swing when clicked. A skin of their own would need Mojang's
  signature.

## Chat

- In the lobby and while waiting, chat reaches those in the same place.
- In a team match, chat goes to your team; `/shout <message>` reaches everyone,
  once every 30 seconds. In Solo it reaches everyone. The eliminated talk among
  themselves.
- Sending more than three messages at once, or the same line again within five
  seconds, is refused. Messages are cut at 100 characters and color codes are
  removed.
- Deaths, destroyed beds, eliminated teams and generator upgrades are announced.
  A match ends with its three best killers.

## Sounds

The server plays the sounds that a client does not make by itself:

- Blocks that other players place and break, and hits on other players.
- Picking up an item, buying, a refused purchase, menu clicks and chests.
- The countdown, the start, a respawn, kills and final kills, your death, an
  arrow hit, a destroyed bed (worse for its owners), traps, a new level, the
  return to the lobby, a heartbeat at three hearts or less, and the result, with
  fireworks for the winners.

Your own blocks and footsteps come from your client. 1.8 is an exception: it
leaves the sounds of placing a block and picking up an item to the server, so
the 1.8 adapter adds them. Footsteps of other players are not sent.

## Timeline and dragons

| Minute | Event |
| --- | --- |
| 6, 18 | Diamond generators reach tier II, III |
| 12, 24 | Emerald generators reach tier II, III |
| 30 | All beds are destroyed |
| 40 | Sudden death: dragons |
| 50 | The match ends in a draw |

At sudden death a dragon flies for each team still in, two with the Dragon Buff,
at most 16. They circle the map, swoop at enemies of their team and tear out
blocks that players placed. A boss bar (1.9 and later) shows the time left.
`gameplay.toml` sets the minutes.

## Statistics

- `/stats` shows your numbers overall and per mode, level, titles and today's
  challenges; `/stats <player>` shows another's.
- Experience comes from playing, kills, final kills, beds and winning, with a
  bonus for the first win of a day. Leaving a running match counts as a loss.
- Titles are unlocked by achievements; `/title` lists yours, `/title <name>`
  shows one before your name, `/title none` removes it.
- Days change at midnight UTC.

## Combat and results

Start each life with a wooden sword. There is no attack charge. After taking a
hit, a player has a half-second damage window in which only the extra damage
from a stronger hit applies. Sprint hits increase knockback.

To block, hold your sword and keep right-click held.

| Java release | What blocks |
| --- | --- |
| 1.8 | The sword itself |
| 1.9 and later | The shield that every life starts with in the offhand. Leave it there |

On every release, blocking reduces melee damage by the 1.8 sword-blocking rules.

Arena structures are permanent. Players can mine placed blocks and destroy
either half of an enemy bed. Falling far enough causes fall damage and falling
into the void is lethal. Dying with an intact bed starts a five-second respawn.
Dying after bed loss is a final death. A respawn already earned before the bed
break still completes. Disconnecting or using `/lobby` forfeits the match.

The last surviving team wins. A round ends in a draw if every team is eliminated
or the time is up with more than one team alive. After results, everyone returns
to the lobby to pick a mode, and the match and its arena are removed. Falling
into the void within 10 seconds of a hit counts as a kill for the attacker.
