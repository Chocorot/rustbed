# Roadmap

Plans, not features. What exists is in [Gameplay](gameplay.md), and the part of the
bots that is built is in [Bots](bots.md).

## The idea

- **Ranked matches** against people only, as in shooters and MMORPGs.
- **Unranked matches that are never empty:** bots fill the free places, and they
  learned to fight by playing. Rust makes it cheap to simulate many matches.

## Ranks

- A hidden rating for each player and mode, and a visible tier made from it, such
  as Bronze to Diamond.
- **Placement:** the first matches of a season move the rating a lot. No tier is
  shown until they are over.
- **Seasons:** at the end the tier is kept in the profile, and the rating moves
  part of the way back to the middle.
- **Finding a match:** first players of a similar rating, then a wider range the
  longer someone waits.
- **Parties:** limited in size, and rated as a little stronger than their average,
  as they play better together.
- **Leaving** a ranked match for good is a loss. Matches with bots, free items or
  one team never count.
- On a small server the queue is long. Tiers mean little with few players, so a
  host can turn ranked matches off.

What it can build on: `Profile` keeps the numbers, `Match::unranked` marks a match
that does not count, `stats::settle` runs once for each player and result, and
`Parties` knows who plays together.

## Bots

**A bot is a client.** It sends the same packets as a real one: move, look, swing,
place, click. So it follows the same rules, cannot cheat, and needs no second set
of game rules.

**Everything is learned:** walking, bridging, 1.8 fighting, buying and rushes.
Ordinary code only finds ways and clicks through the shop window.

- **Three levels from one training:** Noob, Pro and YouTuber. Each match deals a
  bot a card with what it knows and how good its hands are.
- **What a bot sees:** what is in front of it and not behind a block. It hears the
  kind and a rough direction of a sound, and Noobs hear nothing.
- **Difficulty:** reactions, aim and known techniques, not more damage or health.
- **Behavior:** rewards must not teach tricks such as hiding or running forever.
  Each trained version plays against older ones and against the scripted bots.
- **Built:** scripted bots of all three levels, and [Play with Bots](gameplay.md) at
  a guide in the lobby, the trainer with drills and whole 1v1 matches, and trained hands that
  play whole matches for the scripted head. A head that chooses the goals now
  beats the script as a YouTuber, and is its equal as a Pro ([how](training.md#the-head)). It
  learns 1v1 first; 4 and 8 players come next.

## Order

| Step, in this order | Difficulty | Claude's working time, roughly |
| --- | --- | --- |
| 1. Ranks: rating, tiers, seasons, ranked queue | Easy to medium | 1 to 2 hours |
| 2. The trainer, and drills for single skills | Hard | 2 to 4 hours, plus training |
| 3. Trained bots that play a whole Solo match | Very hard, may not work well | No honest estimate yet |

- The times are rough. They cover writing, builds and tests, not playtesting.
- The game with scripted bots ran about 25,000 bot ticks a second on a computer with
  4 cores and 8 threads, which is 12,500 decisions at 10 a second for each bot. That
  is before learning takes its share, so how long training takes is still open.
- Ranks do not need bots, so they can be built first and alone.

## Prepare for it now

- Keep the rules out of the network code. The tests already play whole matches
  without a network, which is where the simulator starts.
- Count time in server ticks, never in real time.
- Take random numbers from one place that can be given a seed. Today some come
  from `rand::random`, such as the random favorite map.
