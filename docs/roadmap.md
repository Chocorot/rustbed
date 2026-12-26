# Roadmap

Plans, not features: nothing on this page is built yet. What exists is in
[Gameplay](gameplay.md).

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

**Recommended mix.** Ordinary code shops, bridges and plans; only the fighting is
trained. This gives playable bots early and keeps the learning part small.

- **What a bot sees:** its own state, the players and items near it, a small grid
  of blocks around it, beds and the time. Never what a real player could not know.
- **Difficulty:** slower reactions and less exact aim, not more damage or health.
- **Behavior:** rewards must not teach tricks such as hiding or running forever.
  Each trained version plays against older ones and against the scripted bots.
- Bots are marked in the tab list, so nobody mistakes them for people.

## Order

| Step, in this order | Difficulty | Claude's working time, roughly |
| --- | --- | --- |
| 1. Ranks: rating, tiers, seasons, ranked queue | Easy to medium | 1 to 2 hours |
| 2. Fast simulator: matches without network, fixed random seed, compact view for bots | Medium to hard | 2 to 4 hours |
| 3. Scripted bots that play a whole match | Medium to hard | 3 to 6 hours |
| 4. Trained fighting | Hard | 2 to 4 hours of building, plus training |
| 5. Trained bots that play a whole match alone | Very hard, may not work well | No honest estimate yet |

- The times are rough. They cover writing, builds and tests, not playtesting.
- How long training takes is unknown until step 2 shows how many matches a second
  the simulator runs. Measure that before promising step 4.
- Ranks do not need bots, so they can be built first and alone.

## Prepare for it now

- Keep the rules out of the network code. The tests already play whole matches
  without a network, which is where the simulator starts.
- Count time in server ticks, never in real time.
- Take random numbers from one place that can be given a seed. Today some come
  from `rand::random`, such as the random favorite map.
