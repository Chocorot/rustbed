# Roadmap

Plans, not features. What exists is in [Gameplay](gameplay.md).

## The idea

- **Ranked matches** against people only, as in shooters and MMORPGs.
- **Unranked matches that are never empty:** bots fill the free places, on servers
  that have a [program for them](feed.md).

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

## Prepare for it now

- Keep the rules out of the network code. The tests already play whole matches
  without a network, which is where the simulator starts.
- Count time in server ticks, never in real time.
- Take random numbers from one place that can be given a seed. Today some come
  from `rand::random`, such as the random favorite map.
