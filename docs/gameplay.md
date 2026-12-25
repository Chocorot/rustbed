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

## Resources

- Iron and gold spawn at each active team's forge every 1 and 4 seconds (teams
  of three or four: 0.65 and 3 seconds). At most 48 iron and 16 gold lie there.
- Diamonds spawn on side islands every 30 seconds, at tier II every 23 and at
  tier III every 12. At most 4 lie at a site.
- Emeralds spawn at mid every 65, 50 and 35 seconds by tier (teams of three or
  four: 56, 40 and 28). At most 2 lie at a site.
- The timeline raises the tiers. Every site counts for itself.
- Picked-up resources are not shared with teammates.

All of these are settings in `gameplay.toml`, as are all prices below.

## Item shop

Right-click the Item Shop villager at your base, or use `/shop` near it.
`/buy <item>` buys without the menu, also near the keeper. Prices show green if you can afford them,
red with what you still need otherwise.

| Click | Does |
| --- | --- |
| Left or right | Buys |
| Number key 1 to 9 | Buys into that hotbar slot. What was there moves to another slot; with no room, nothing is bought |
| Shift-click | Adds the item to your Quick Buy page, or removes it |

Shift-click something on the Quick Buy page to free its place. Quick Buy is
saved with your profile. A better sword replaces the worse one, and blocks fill
stacks you already have.

Where two prices are given, they are for Solo and Doubles, then for 3s, 4s and
4v4.

| Item | Cost | `/buy` |
| --- | --- | --- |
| 16 team wool | 4 iron | `wool` |
| 16 hardened clay | 12 iron | `clay` |
| 4 blast-proof glass | 12 iron | `glass` |
| 12 end stone | 24 iron | `end_stone` |
| 8 ladders | 4 iron | `ladder` |
| 16 oak planks | 4 gold | `wood` |
| 4 obsidian | 4 emeralds | `obsidian` |
| Stone sword | 10 iron | `stone_sword`, `sword` |
| Iron sword | 7 gold | `iron_sword` |
| Diamond sword | 3 / 4 emeralds | `diamond_sword` |
| Knockback stick | 5 gold | `stick` |
| Chainmail armor | 40 iron | `chain_armor` |
| Iron armor | 12 gold | `iron_armor` |
| Diamond armor | 6 emeralds | `diamond_armor` |
| Shears | 20 iron | `shears` |
| Pickaxe: wooden, iron, golden, diamond | 10 iron, 10 iron, 3 gold, 6 gold | `pickaxe` |
| Axe: wooden, stone, iron, diamond | 10 iron, 10 iron, 3 gold, 6 gold | `axe` |
| 8 arrows | 2 gold | `arrows` |
| Bow | 12 gold | `bow` |
| Bow with Power I | 20 gold | `power_bow` |
| Bow with Power I and Punch I | 6 emeralds | `punch_bow` |
| Speed II for 45 s | 1 emerald | `speed` |
| Jump Boost V for 45 s | 1 emerald | `jump` |
| Invisibility for 30 s | 2 emeralds | `invisibility` |
| Golden apple | 3 gold | `golden_apple` |
| Bed bug | 30 iron | `bedbug` |
| Dream defender | 120 iron | `dream_defender` |
| Fireball | 40 iron | `fireball` |
| TNT | 4 / 8 gold | `tnt` |
| Ender pearl | 4 emeralds | `ender_pearl` |
| Water bucket | 3 gold | `water_bucket` |
| Bridge egg | 2 / 1 emeralds | `bridge_egg` |
| Magic milk | 4 gold | `magic_milk` |
| 4 sponges | 3 gold | `sponge` |
| Compact pop-up tower | 24 iron | `popup_tower` |
| Player tracker | 2 emeralds | `compass` |

Arrows, bows, fireballs, TNT, ender pearls, bridge eggs and thrown snowballs are
sold here; their flight and blasts belong to the combat side. A bed bug only
hatches once a snowball can land.

## Gear

- You always have leather armor in your team's color. Bought armor changes the
  leggings and boots, and is kept for the match.
- Shears, pickaxe and axe are kept too. A death lowers each tool one tier, never
  below the first. A new match starts from nothing.
- Armor cannot be taken off. The wooden sword is there when you have no other
  sword. It, shears and tools cannot be dropped or put in chests.

## Team upgrades

Right-click the Team Upgrades villager. They are bought with diamonds, count for
the whole team and last for the match.

| Upgrade | Cost, Solo and Doubles | Cost, teams | `/buy` |
| --- | --- | --- | --- |
| Sharpened Swords (swords and axes) | 4 | 8 | `sharpness` |
| Protection I, II, III, IV | 2, 4, 8, 16 | 5, 10, 20, 30 | `protection` |
| Haste I, II | 2, 4 | 4, 6 | `haste` |
| Iron, Golden, Emerald, Molten Forge | 2, 4, 6, 8 | 4, 8, 12, 16 | `forge` |
| Heal Pool | 1 | 3 | `heal_pool` |
| Dragon Buff (for sudden death) | 5 | 5 | `dragon_buff` |

The forge tiers make iron and gold at 150%, 200%, 200% and 300% of the plain
speed. From the Emerald Forge on, the base also makes an emerald every 60
seconds. The Heal Pool gives Regeneration I within 12 blocks of your bed.

## Traps

A team can queue three traps: the first costs 1 diamond, the second 2, the third
4. An enemy within 12 blocks of your bed sets off the next one. After that no
trap goes off for 30 seconds.

| Trap | Does | `/buy` |
| --- | --- | --- |
| It's a Trap! | Blindness and Slowness for 8 s | `its_a_trap` |
| Counter-Offensive | Speed II and Jump Boost II for 15 s to teammates near the base | `counter_offensive` |
| Alarm | Ends the intruder's invisibility | `alarm_trap` |
| Miner Fatigue | Mining Fatigue for 10 s | `miner_fatigue` |

Magic milk keeps you from setting off traps for 30 seconds.

## Chests

Right-click the chests at a base.

- The **team chest** is shared by the team. Enemies can open it only once the
  team is eliminated.
- The **ender chest** holds your own items, whichever ender chest you open. Its
  contents are lost when you are eliminated or leave.
- Hit a chest while holding iron, gold, diamonds or emeralds to put them in.

## Utility items

- **Golden apple, potions, milk:** hold right-click for 1.6 seconds. The apple
  gives Regeneration II for 5 s and Absorption for 2 minutes.
- **Water bucket:** right-click a block. The water does not flow, and goes after
  5 seconds. It breaks a fall.
- **Sponge:** removes placed water within 3 blocks.
- **Pop-up tower:** right-click the ground. A small wool tower with a door facing
  you and a ladder is built, one at a time for each player. Protected and taken
  places are left out.
- **Bed bug:** a silverfish for 15 s, where your snowball lands. Up to 5.
- **Dream defender:** an iron golem for 4 minutes. Up to 3.
  Both chase the nearest enemy, show their time left and can be killed.
- **Player tracker:** right-click, pick a team, and the compass points at its
  nearest player.

## Moving and dropping items

- All window controls work on every release: shift-click, number keys, dragging,
  double-click, and the drop key. Shop items cannot be moved out, and your own
  items cannot be put in. The offhand key does nothing in a shop.
- Closing a window returns the item on the cursor and any in the crafting slots
  to your inventory. What does not fit is dropped.
- A dropped item lands up to two blocks ahead of you, and anyone can pick it up
  after two seconds. It disappears after five minutes. A dropped shield returns
  to you.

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
