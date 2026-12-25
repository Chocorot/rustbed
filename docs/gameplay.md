# Gameplay

Pick a mode from the lobby guides or use a [queue command](../README.md#play).
You join the open match of that mode, or a new one, and wait on a platform above
its arena. You cannot fall from it for good: you are put back. `/lobby` leaves.

Once the match has enough players, a 10-second countdown begins. Leaving before
the start cancels it if too few remain. At the start the platform disappears and
everyone in the match is sent to their base. Several matches of a mode can run at
once. A match that is full or has started takes no one else; the next player
starts a new one.

Solo and Doubles use eight-base arenas. 3s and 4s use four-base arenas. 4v4 has
two opposing bases. All arenas have a central island and diamond side islands.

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
- A dropped item flies where you look, keeps your speed, then falls, slides and
  stops at walls. Anyone can pick it up after two seconds. Equal stacks that
  lie together join into one. It disappears after five minutes, or in the void.
  A dropped shield returns to you.
- Teammates who stand together at a generator each get what one of them picks
  up from it.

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

## Combat

Start each life with a wooden sword. There is no attack charge; the numbers
follow Java 1.8. After taking a hit, a player has a half-second damage window in
which only the extra damage from a stronger hit applies.

- A hit pushes the victim away and up, and keeps half of the speed they had.
- A sprint or a Knockback enchantment pushes farther. A sprint counts for one
  hit: start it again for the next.
- A hit while falling is critical and does half as much again.
- Armor, Protection, Resistance and Sharpness count as in 1.8.
- A high ping gets a little help: a hit counts if it reaches where the victim
  was a moment ago.
- One health point comes back every four seconds.
- Spawn protection ends as soon as you attack, shoot or throw.

To block, hold your sword and keep right-click held.

| Java release | What blocks |
| --- | --- |
| 1.8 | The sword itself |
| 1.9 and later | The shield that every life starts with in the offhand. Leave it there |

On every release, blocking reduces melee damage by the 1.8 sword-blocking rules.

## Things that fly

| Item | Right click |
| --- | --- |
| Bow (needs arrows) | Hold to draw, let go to shoot. Power, Punch and Flame work |
| Fireball (fire charge) | Flies straight and explodes. Half a second between two |
| TNT | Place it: it is lit at once and explodes after 2.6 seconds |
| Ender pearl | Takes you where it lands, for some health |
| Bridge egg (egg) | Lays a bridge of your wool along its flight |
| Snowball | Pushes who it hits |

Explosions throw players and break only blocks that players placed; beds and
glass stay, and glass shields what is behind it. Your own explosion hurts you
little and teammates not at all, so it can carry you (a fireball or TNT jump).
The fall after it does half damage.

The shop does not sell these items yet.

## Dying

- With your bed standing you respawn after five seconds, and watch from above
  the map meanwhile.
- Your iron, gold, diamonds and emeralds go to whoever killed you. Without a
  killer they drop where you died, or are lost in the void. A hit within the
  last ten seconds counts.
- After your bed is gone a death is final. You can then fly over the match,
  unseen and unable to touch anything. Your items: a teleporter to a player, a
  flying speed setting, play again, and back to the lobby.
- If you disconnect while your bed stands, you have three minutes to come back:
  join again or use `/rejoin`. A team whose players are all away that long is
  out. Disconnecting during a fight counts as being killed. `/lobby` gives up your
  place for good.

## Blocks and falls

Arena structures are permanent. Players can mine placed blocks and destroy
either half of an enemy bed. Blocks take as long as in Minecraft: the right tool,
Efficiency and Haste are faster; water and being in the air are slower. Falling
more than three blocks hurts, unless water, a ladder, a vine or a cobweb stops
you. Falling into the void is lethal.

## Results

A respawn already earned before the bed breaks still completes. The scoreboard
shows each team's bed state and time remaining. The last surviving team wins. A
round ends in a draw if every team is eliminated or 25 minutes elapse with more
than one team alive. After results, everyone returns to the lobby to pick a
mode, and the match and its arena are removed.
