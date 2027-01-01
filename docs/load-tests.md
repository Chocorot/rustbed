# Load tests

How many players the server holds, and what was learned by pushing it to its
limit. [Hosting](hosting.md#how-many-players) has the short answer for a host. Add
a section for each new test, with the commit that was measured.

## 1 January 2027, behind a loader

Rustbed became a mode of Rustgate, which now stands between it and the players. "Before" is
`e3683df`, the last commit with its own network, "alone" a Rustbed of `1e83bc5` started by hand,
and "behind Rustgate" the three programs `rustgate`, `lobby` and `rustbed` together. Before and
after ran at the same time, next to each other, but for the players who went on to the lobby of
Rustbed.

| Players | | Ticks/s | Cores | Memory | Mbit/s |
| --- | --- | --- | --- | --- | --- |
| 300 in the lobby | before | 18.4, 18.4 | 0.5, 0.5 | 277 MB | 101 |
| | alone | 18.5 | 1.0 | 311 MB | 101 |
| | behind Rustgate, in the main lobby | 18.5 | 1.0 | 343 MB | 101 |
| | behind Rustgate, in the lobby of Rustbed | 18.0 | 1.1 | 542 MB | 99 |
| 512 in Solo | before | 18.9, 18.9 | 0.5, 0.5 | 874 MB | 14 |
| | alone | 18.6 | 0.9 | 916 MB | 14 |
| | behind Rustgate | 18.6 | 0.9 | 1166 MB | 14 |

- It stays at full speed, for about twice the processor time: every packet goes through one more
  connection, and only the loader compresses it.
- A Rustbed alone needs about as much memory as before. Behind Rustgate the loader and the main
  lobby come on top. The main lobby keeps what it used for those who went on.
- **The first try needed twice the memory.** Each player kept a buffer as large as their first
  chunks, which is a megabyte now that modes do not compress. `heap <pid>` showed 200 blocks of
  1024 KB for 200 players. The SDK lets go of it since (`Burst` in `sdk/src/players.rs`).
- Memory is the footprint that macOS gives (`footprint -p <pid>`), measured in a second run. What
  `ps` says was off by half at times, as macOS compresses memory that rests.
- The players spoke only 1.20.1, so these numbers are lower than those below.
- The Mac ran all of it in the background, which means on its slow cores. With only a few players
  it then also makes short pauses longer, and both builds fell to about 9 ticks a second. That
  says nothing about the server: measure with many players, or from a terminal in front.

## 27 December 2026, Asterfall as the lobby

The new lobby is about 350 blocks wide with its empty edge, the old one was a single
island. "Old lobby" is `eafaaa8`, "Asterfall" the commit that brought it. Measured as
below, one run each.

| Players | Ticks/s old lobby | Asterfall | Cores old lobby | Asterfall | Memory old lobby | Asterfall | Mbit/s old lobby | Asterfall |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 0 | | | | | 77 MB | 106 MB | | |
| 100 | 19.2 | 19.0 | 0.3 | 0.5 | 105 MB | 246 MB | 12 | 17 |
| 300 | 18.8 | 18.8 | 0.6 | 1.1 | 192 MB | 512 MB | 88 | 100 |
| 600 | 19.0 | 18.7 | 1.2 | 1.9 | 389 MB | 969 MB | 249 | 273 |

It stays at full speed, for more than twice the memory. More than 600 was not tried.

## 27 December 2026

**Result:** nearly 1000 players at full speed, in the lobby or in Solo matches. The
first run lagged above 400 in the lobby; `e8a3a28` fixed that.

### Lobby

Everyone stands in one place and walks, which is the worst case. "Before" is
`7d30c63`, "after" is `e8a3a28`.

| Players | Ticks/s before | after | Cores before | after | Memory before | after | Mbit/s before | after |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 100 | 18.9 | 19.0 | 0.3 | 0.3 | 106 MB | 104 MB | 32 | 12 |
| 200 | 18.9 | 19.0 | 0.7 | 0.5 | 110 MB | 143 MB | 132 | 38 |
| 300 | 19.0 | 18.9 | 1.3 | 0.6 | 175 MB | 192 MB | 304 | 87 |
| 400 | 18.2 | 19.0 | 2.5 | 0.7 | 248 MB | 254 MB | 497 | 109 |
| 600 | 7.2 | 19.1 | 2.6 | 1.0 | 422 MB | 390 MB | 492 | 248 |
| 800 | 4.0 | 19.1 | 2.6 | 1.6 | 622 MB | 556 MB | 497 | 449 |
| 995 | 2.4 | 18.7 | 2.7 | 3.2 | 1065 MB | 895 MB | 506 | 695 |

- 19 ticks a second is full speed on this Mac, also with 8 players.
- Before, the upload stopped at about 500 Mbit/s only because the ticks were late.

### Solo matches

Eight players in each. Both builds ran twice, by turns, with the same steps.

| Players | Ticks/s before | after | Cores before | after | Memory before | after | Mbit/s |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 512 | 18.9, 19.0 | 19.3, 18.6 | 0.8, 0.8 | 1.4, 1.2 | 665, 616 MB | 598, 837 MB | 25 |
| 800 | 18.1, 16.4 | -, 19.3 | 1.7, 1.3 | 1.4, 1.0 | 1035, 997 MB | 850, 1173 MB | 40 |
| 992 | -, 17.4 | -, 19.1 | 1.8, 1.6 | 1.5, 1.2 | 1079, 1286 MB | 1190, 1143 MB | 48 |

- "-": the client that measures the ticks was dropped, once on each build. It sends
  100 packets a second, and most likely filled its queue of 128
  (`net::PACKET_QUEUE`) while about a hundred matches opened at once. No simulated
  player was dropped.
- Runs differ by 10% or more, as other programs used the Mac too.

### What was slow

1. **The tab list.** For each viewer, each tick, `tab::entries` looked up every
   listed player in the list of the whole world: the cube of the crowd, over 200
   million comparisons a tick at 600 players. The list of a world is now worked out
   once and has a version. This is what lifted the limit.
2. **Moves.** Everyone in a world is told of each move in it. In a lobby with more
   than 30 players they are now heard each 3 to 6 ticks (`net/pace.rs`). This is
   what cut the upload; alone it did not help the ticks.

The first idea, that moves were the whole problem, was wrong. A profile
(`sample <pid>` on a build with symbols) showed the tab list at once.

### How it was measured

- A Mac with an M5, 10 cores and 32 GB, which also ran the simulated players.
- Release build, `max_players = 1000`, `skins = false`, no bots, a new data folder.
- The players spoke 1.8, 1.19.4 and 1.20.1, a third each. They walked in circles at
  walking speed, sent a move 20 times a second and swung now and then.
- Ticks: a client sent a block action every 10 ms. The server confirms those once a
  tick, so the confirmations count the ticks.
- Cores and memory from `ps`; Mbit/s is what the players received, without the
  overhead of TCP. Each step was measured for 6 to 8 seconds.
- With 60 simulated players, the real clients 26.4.1 and 1.8.9 saw all of them, and
  on 26.4.1 they moved in even steps.

### Not measured

- Fights, building, shopping, explosions and bots. Real matches cost more.
- Many clients newer than 1.20.1, which need more translation.
- How moves look above 150 players in a real client.
- Another computer, a real network, and runs of hours.

The programs that simulated the players were temporary and are not in the repository.
