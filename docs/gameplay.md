# Gameplay

| Mode | Teams × players | Command |
| --- | ---: | --- |
| Solo | 8 × 1 | `/play solo` |
| Doubles | 8 × 2 | `/play doubles` |
| 3s | 4 × 3 | `/play 3s` |
| 4s | 4 × 4 | `/play 4s` |
| 4v4 | 2 × 4 | `/play 4v4` |

- Collect iron and gold at your base. Right-click a shopkeeper to buy supplies
  or upgrades.
- Bridge to side islands for diamonds and to mid for emeralds. Defend your
  bed, destroy enemy beds, and be the last surviving team.
- `/lobby` (or `/l`) leaves a queue or a match. The match goes on.
- Left or disconnected? Use `/rejoin` within three minutes, while your bed stands.

## Joining a match

Pick a mode from the lobby guides or use its command.
You join the open match of that mode, or a new one, and wait on a platform above
its arena. You cannot fall from it for good: you are put back. `/lobby` or the
bed item leaves.

Maps of a mode take turns. A lobby guide opens a menu to play on any map, to pick
one in the Map Selector, or to rejoin the match you left. The selector shows how
many wait on each map; right-click one to make it a favorite.
See [maps](maps.md) for the maps and how to make your own.

**Play with Bots** has a guide of its own, in front of the others. Choose a level
(Noob, Pro, YouTuber or a mix), how many bots, and a map; your last choice is kept. Or
type `/playbots noob`, `pro` or `youtuber`. The match is yours and your party's: nobody from the queue gets into it, it starts after 5
seconds, and it changes no statistics. Bots carry **[BOT]** in the list of players.
A bot leaves as soon as it is out for good, and all do when the last person does,
without a line in chat. A server has bots only with a [program that plays
them](hosting.md#bots).

Once the match has enough players, a 10-second countdown begins. Leaving before
the start cancels it if too few remain. At the start the platform disappears and
everyone in the match is sent to their base. Several matches of a mode can run at
once. A match that is full or has started takes no one else; the next player
starts a new one.

Solo and Doubles use maps with eight bases, 3s and 4s with four, and 4v4 with two:
see [the included maps](maps.md#the-included-maps). All have a central island and
diamond side islands.

## Resources

- Iron and gold spawn at each active team's forge every 1 and 4 seconds (teams
  of three or four: 0.65 and 3 seconds). At most 48 iron and 16 gold lie there.
- Diamonds spawn on side islands every 30 seconds, at tier II every 23 and at
  tier III every 12. At most 4 lie at a site.
- Emeralds spawn at mid every 65, 50 and 35 seconds by tier (teams of three or
  four: 56, 40 and 28). At most 2 lie at a site.
- The timeline raises the tiers. Every site counts for itself.

All of these are settings in `gameplay.toml`. What the shops sell, and for how much,
is in [`shop.toml`](customize.md#shoptoml); below is the included shop.

## Item shop

Right-click any Item Shop keeper, at your base or another team's.

| Click | Does |
| --- | --- |
| Left or right | Buys |
| Number key 1 to 9 | Buys into that hotbar slot. What was there moves to another slot; with no room, nothing is bought |
| Shift-click | In a category: puts the item on your Quick Buy page. On that page: takes it off |

**Quick Buy.** Shift-click an item in any category, then click the place where it
goes. What was there is replaced, and an item that was on the page already moves.
A red pane marks an empty place. The page is saved with your profile.

An item you can pay for has a green name, the others a red one. Blocks fill stacks
you already have. A bought sword takes the place of the wooden one, which is gone.
Other swords stay yours, and the new one goes to a free slot.

Where two prices are given, they are for Solo and Doubles, then for 3s, 4s and
4v4.

| Item | Cost | `id` in `shop.toml` |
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

[Things that fly](#things-that-fly) tells how bows, fireballs, TNT, pearls and
bridge eggs behave.

## Gear

- You always have leather armor in your team's color. Bought armor changes the
  leggings and boots, and is kept for the match.
- Shears, pickaxe and axe are kept too. A death lowers each tool one tier, never
  below the first. A new match starts from nothing.
- Armor cannot be taken off. Every life starts with a wooden sword, and you get it
  back when you have no other sword. It, shears and tools cannot be dropped or put
  in chests.

## Team upgrades

Right-click any Team Upgrades keeper. Upgrades are always for your own team,
also from another team's keeper. They are bought with diamonds, count for
the whole team and last for the match.

| Upgrade | Cost, Solo and Doubles | Cost, teams | `id` in `shop.toml` |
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

| Trap | Does |
| --- | --- |
| It's a Trap! | Blindness and Slowness for 8 s |
| Counter-Offensive | Speed II and Jump Boost II for 15 s to teammates near the base |
| Alarm | Ends the intruder's invisibility |
| Miner Fatigue | Mining Fatigue for 10 s |

Magic milk keeps you from setting off traps for 30 seconds.

## Chests

Right-click the chests at a base.

- The **team chest** is shared by the team. Enemies can open it only once the
  team is eliminated.
- The **ender chest** holds your own items, whichever ender chest you open. Its
  contents are lost when you are eliminated or give up your place, and wait for
  you while you can still rejoin.
- Punch a chest, as the text over it says, to put in all your iron, gold, diamonds
  and emeralds at once, whatever you hold. What has no room stays with you. The chest
  sounds as if it closed when something was stored.

## Utility items

- **Golden apple, potions, milk:** hold right-click for 1.6 seconds. The apple
  gives Regeneration II for 5 s and Absorption for 2 minutes.
- **Water bucket:** right-click a block. The water flows as in Minecraft: up to 7
  blocks, over edges and towards the nearest one. It breaks a fall and shields blocks
  from explosions. It stays until a sponge or a block on its source ends it, and
  keeps out of protected places.
- **Sponge:** removes poured water within 3 blocks.
- **Pop-up tower:** right-click the ground. A narrow shaft of wool with a door facing
  you rises in about 3 seconds, with a ladder from the block you clicked to a wide roof
  with battlements. One at a time for each player. Protected and taken places are left
  out.
- **Bed bug:** a silverfish for 15 s, where your snowball lands. Up to 5.
- **Dream defender:** an iron golem for 4 minutes. Up to 3.
  Both chase the nearest enemy, show their time left and can be killed.
- **Player tracker:** right-click, pick a team, and the compass points at its
  nearest player.

## Moving and dropping items

- All window controls work on every release: shift-click, number keys, dragging,
  double-click, and the drop key. Shop items cannot be moved out, and your own
  items cannot be put in. The offhand key does nothing anywhere.
- Closing a window returns the item on the cursor and any in the crafting slots
  to your inventory. What does not fit is dropped.
- A dropped item flies where you look, keeps your speed, then falls, slides and
  stops at walls. Anyone can pick it up after two seconds. Equal stacks that
  lie together join into one. It disappears after five minutes, or in the void.
  A dropped shield returns to you.
- **Generators.** Items pop out, fall, and lie there for half a second before
  anyone can take them. Every base makes them, also without players or after its
  team is out. Teammates who stand together at a generator each get the full
  amount, not a part of it.

## What you see

- **Sidebar.** In the lobby: your level, wins, streak and the players online.
  While waiting: map, players and the countdown. In a match: the next event and
  its time, each team (`✔` bed stands, a number for players left without one,
  `✘` out, `YOU` for yours) and your kills, final kills and beds. With eight
  teams those three share one line. After a match: the winner and your numbers.
- **Tab list.** Only those in your world: the lobby, or your match. In a match
  names have their team's color and letter; in the lobby, level and title. Who is out for good is gray, here, above
  the head and in chat.
- **Above heads.** Team colors, and health under the name during a match.
  Invisible players' names are hidden from enemies. Players push each other as
  their own release does it; lobby guides and keepers never push.
- **Titles** for the countdown, your death and the seconds to respawn, a lost bed,
  traps, beds gone, sudden death and the result.
- **Effects.** Lightning and smoke where someone dies for good, a burst over a
  destroyed bed, fireworks over the winners. A host can change them in
  [`effects.toml`](customize.md#effectstoml).
- **Above the hotbar.** What you pick up, added up while you gather it; the
  health of whoever your arrow hit; and, with a compass in hand, how far the
  nearest enemy is.
- **Floating text** over generators (tier and countdown, with a turning block),
  beds, keepers and lobby guides (with the players of each mode), and three lobby
  boards: most wins, most final kills and highest level, next to your own numbers.
- **Guides and keepers** look like players with default skins, look at you when
  you are near and swing when clicked. A skin of their own would need Mojang's
  signature.
- **Players** wear the skin of their account. On a server without account checks
  the skin of the name is looked up; see `skins` in [hosting](hosting.md).

## Commands

| Command | Also | Does |
| --- | --- | --- |
| `/play <mode>` | | Joins a queue: `solo`, `doubles`, `3s`, `4s`, `4v4`, one of the [host's own](customize.md#modestoml), or Hypixel's names such as `bedwars_eight_one` |
| `/playbots <level> [count]` | | Starts a Solo match against bots: `noob`, `pro`, `youtuber` or `mixed`. One bot if you give no number |
| `/lobby` | `/l`, `/leave` | Leaves the queue or the match |
| `/hub` | | To the main lobby of a server with more modes, else like `/lobby` |
| `/rejoin` | `/rj` | Goes back to the match you left |
| `/party <player>` | `/p` | Invites a player to your party. See [parties](#parties) |
| `/friend <player>` | `/f` | Asks a player to be your friend. See [friends](#friends-and-messages) |
| `/msg <player> <message>` | `/w`, `/tell` | Writes to one player, wherever they are |
| `/reply <message>` | `/r` | Answers the last one you wrote with |
| `/shout <message>` | `/ac` | Talks to everyone in a team match |
| `/stats [player]` | | Shows the numbers of a player |
| `/title [name]` | | Lists your titles, or wears one. `none` takes it off |
| `/help` | | Lists the commands that you can use |

- Capitals do not matter. Tab completes commands, their words and the names of
  players, on every release.
- A command that does not exist, one that is only for ops, and one typed wrongly
  each say so in red. The last shows how to type it.
- Things are bought only at a keeper; there is no command for it.

## Parties

A party queues together and plays in one team as far as it fits. On a server with more modes
it stays together in all of them.

| Command | Who | Does |
| --- | --- | --- |
| `/p <player>` | Leader, moderators | Invites a player, who has 60 seconds to click **[ACCEPT]** or **[DENY]** |
| `/p accept [player]`, `/p deny [player]` | The invited | Answers the newest invite, or that of a player |
| `/p list`, `/pl` | All | Shows who is in it, with a green or red dot for online or not |
| `/p chat <message>`, `/pc <message>` | All | Talks to the party, wherever they are |
| `/p leave` | All | Leaves. The next in rank leads if that was the leader |
| `/p kick <player>` | Leader, moderators | Removes a player of a lower rank |
| `/p warp` | Leader | Brings everyone to the leader: to another mode, to their queue or to the lobby |
| `/p promote <player>` | Leader | Makes a member a moderator |
| `/p transfer <player>` | Leader | Makes a member the leader |
| `/p disband` | Leader | Ends the party |

- Only the leader joins a queue, and everyone comes along. Who still plays in a
  match stays there; who is out and only watches comes along.
- The party enters a match that has room for all of it, or a new one. A party
  with more players than the mode has places is told so. The most is 16.
- A party that is larger than a team is split into teams. In Solo its players
  fight each other. A match starts only when there are at least two teams.
- The place of a member who disconnects is kept for 5 minutes. A party ends when
  one player is left in it, and when the server stops.

## Friends and messages

- `/f <player>` asks someone who is online. They have 5 minutes to click
  **[ACCEPT]** or **[DENY]**, or to type `/f accept [player]` or
  `/f deny [player]`. Asking back accepts too. Who denies is not asked again
  until the 5 minutes are over, and the other one is not told.
- `/f list` or `/fl` shows who is online and what they play. `/f remove <player>`
  ends a friendship. A player has at most 200 friends.
- Friends are told when you join or leave the server, unless they are in the same
  place, where a line says so anyway.
- Friends are kept when the server restarts. Requests and parties are not.
- Party and private messages are not written to the server's log.

## Chat

- In the lobby and while waiting, chat reaches those in the same place.
- In a team match, chat goes to your team; `/shout <message>` reaches everyone,
  once every 30 seconds. In Solo it reaches everyone. The eliminated talk among
  themselves.
- Sending more than three messages at once, or the same line again within five
  seconds, is refused. Messages are cut at 100 characters and color codes are
  removed.
- Waiting for a match, chat says who joined or left, and in how many seconds the
  game starts. There is no welcome, no tips and no other help in chat.
- Deaths, destroyed beds, eliminated teams and generator upgrades are announced.
  A match ends with its three best killers.

## Sounds

The server plays the sounds that a client does not make by itself. A host can change
most of them in [`sounds.toml`](customize.md#soundstoml).

- Blocks that other players place and break, and hits on other players.
- Bows, thrown items, fireballs and lit TNT, poured water, a pop-up tower that rises,
  and chests that open and close.
- Picking up an item, buying, a refused purchase, a chest that stays shut and clicks
  in menus. A purchase
  is one note, without the click.
- The countdown, the start, a respawn, kills and final kills, your death, an
  arrow hit, a destroyed bed (worse for its owners), traps, a new level, the
  return to the lobby, a heartbeat at three hearts or less, and the result, with
  fireworks for the winners.

Your own blocks and footsteps come from your client. 1.8 is an exception: it
leaves the sounds of placing a block and picking up an item to the server, so
the 1.8 adapter adds them. 26.4 plays them only with the list of block sounds
that the server sends on joining. Footsteps of other players are not sent.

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
  bonus for the first win of a day. Leaving a match for good is a loss.
- A host can change all of these in [`rewards.toml`](customize.md#rewardstoml).
- Titles are unlocked by achievements; `/title` lists yours, `/title <name>`
  shows one before your name, `/title none` removes it.
- A match with only one team, or in which an op took free items, counts for
  nobody.
- Days change at midnight UTC.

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
| 1.9 and later | The shield in the offhand. It always stays there: the swap key does nothing |

On every release, blocking reduces melee damage by the 1.8 sword-blocking rules.

## Things that fly

| Item | Right click |
| --- | --- |
| Bow (needs arrows) | Hold to draw, let go to shoot. Power, Punch and Flame work |
| Fireball (fire charge) | Flies straight and explodes. Half a second between two |
| TNT | Place it: it is lit at once and explodes after 2.6 seconds |
| Ender pearl | Takes you where it lands, for some health, but never through a wall or ceiling |
| Bridge egg (egg) | Lays a bridge of your wool along its flight |
| Bed bug (snowball) | Pushes who it hits, and a silverfish hatches |

Explosions throw players and break only blocks that players placed; beds and
glass stay, and glass shields what is behind it. Your own explosion hurts you
little and teammates not at all, even if you have left since, so it can carry
you (a fireball or TNT jump). The fall after it does half damage.

## Dying

- With your bed standing you respawn after five seconds, and watch from above
  the map meanwhile.
- Your iron, gold, diamonds and emeralds go to whoever killed you. Without a
  killer they drop where you died, or are lost in the void. A hit within the
  last ten seconds counts, even if your own TNT or fireball finishes you.
- After your bed is gone a death is final. You can then fly over the match,
  unseen and unable to touch anything. Blocks stop you, players do not; only on 1.8
  a player can still push you a little.
- Your items then: a teleporter, a flying speed setting, play again, and back to the
  lobby. **Left-click with the teleporter** to go to the next living player, team by
  team; right-click to choose one from a menu with everyone's team, health and bed.
  You arrive behind the player, looking at them.
- If you leave (`/lobby` or a disconnection) while your bed stands, the
  match goes on and you have three minutes to come back with `/rejoin`, or by
  joining the server again. You then respawn as after a death. You keep your
  armor, tools (one tier less), ender chest and statistics.
- Leaving during a fight counts as being killed: whoever hit you in the last ten
  seconds gets the kill and your resources. Without a fight your resources drop
  where you stood.
- Your place is gone when the time is up, when your bed is broken or when you
  start another match. That counts as a loss, unless your team wins. A team whose
  players are all away that long is out. Leaving without a bed is final.

## Blocks and falls

Arena structures are permanent, and so are the water and lava of a map. Nothing
can be placed around a team's spawn, generators and keepers. How far is set by
[each map](maps.md#maptoml). Around a bed it is always open, so you can cover it.
It is always day, and it never rains.

Players can mine placed blocks and destroy either half of an enemy bed. A mined
block drops as an item; one that an explosion destroys is gone. Blocks take as
long as in Minecraft: the right tool, Efficiency and Haste are faster; water and
being in the air are slower.

Falling more than three blocks hurts, unless water, a ladder, a vine or a cobweb
stops you. As in vanilla the last step onto the ground does not count, so a jump
off two blocks is free. Falling into the void is lethal.

## Results

A respawn already earned before the bed breaks still completes. The scoreboard
shows each team's bed state and time remaining. The last surviving team wins. A
round ends in a draw if every team is eliminated or 50 minutes elapse with more
than one team alive. A match that began with only one team has nobody to beat: it
goes on until that team leaves, is eliminated or time is up. After results, everyone returns to the lobby to pick a
mode, and the match and its arena are removed.
