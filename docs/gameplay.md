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
- Right-click the Item Shop or Team Upgrades villager at your base. Use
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

## Sounds

The server plays the sounds that a client does not make by itself:

- Blocks that other players place and break, and hits on other players.
- Picking up an item, buying, and a refused purchase.
- The last five seconds of the countdown, the start, a respawn, a kill, a
  destroyed bed, and winning or losing.

Your own blocks and footsteps come from your client. 1.8 is an exception: it
leaves the sounds of placing a block and picking up an item to the server, so
the 1.8 adapter adds them. Footsteps of other players are not sent.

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

The scoreboard shows each team's bed state and time remaining. The last
surviving team wins. A round ends in a draw if every team is eliminated or
25 minutes elapse with more than one team alive. After results, everyone returns
to the lobby to pick a mode, and the match and its arena are removed. Falling
into the void within 10 seconds of a hit counts as a kill for the attacker.
