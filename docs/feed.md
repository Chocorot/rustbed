# The feed: bots for Rustbed

Rustbed brings bots into matches, but it does not know how to play. Another program does: it
hears what happens in each tick, and answers with what its bots do. This is how to write one.

All types are in [`feed/src/lib.rs`](../feed/src/lib.rs), a small crate under MIT or Apache-2.0.
Your program can have any license.

## What a bot is

A bot is a client without a screen. It sends the packets of a real one: move, look, swing,
place, click. So it follows the same rules as people, and cannot do more than they can.

| Rustbed | Your program |
| --- | --- |
| Brings bots when somebody asks for them, names them, and lets them go | Plays them |
| Answers keep alives | Answers teleports, and moves |
| Checks everything that they do | Decides what each level, `noob`, `pro` and `youtuber`, can do |

## Connect

The program is an extension of [Rustgate](https://github.com/Chocorot/rustgate) without players.
It also works with a Rustbed that runs alone.

[`feed/examples/statues.rs`](../feed/examples/statues.rs) is a whole one in 90 lines. Its bots
stand where they are put. Begin with a copy of it as `src/main.rs`. It needs these, and
[Rust](https://rustup.rs) 1.89 or newer:

```toml
[dependencies]
rustbed-feed = { git = "https://github.com/Chocorot/rustbed", tag = "v0.2.0" }
rustgate-sdk = { git = "https://github.com/Chocorot/rustgate", tag = "v0.1.0" }
```

Then write `think`, which is called for each bot in each tick:

```rust
fn main() -> ExitCode {
    Extension::new("statues", "Statues").needs("rustbed").help(play)
}

// In `play`, for each tick:
Heard::Said(ToBots::Frame(frame)) => {
    let bots = frame.bots.iter().map(think).collect();
    rustbed.tell(&FromBots::Answer(Answer { tick: frame.tick, bots }));
}
```

In another language, read [the link](https://github.com/Chocorot/rustgate/blob/master/docs/link.md):
connect to the service `rustbed.bots/1`, send your first line, and then read and write lines
of JSON.

- **One program plays all bots.** A second one is turned away.
- The `1` in the name of the service grows when older programs would no longer work.

## What you hear

Each line is a JSON object with one field, which says what it is:

```json
{"frame":{"tick":12,"bots":[],"rounds":[]}}
```

| Field | When |
| --- | --- |
| `rules` | First, and after a `reload`. The same names as in `gameplay.toml`, with all values |
| `map`, `shop` | Before the first frame of a match that uses them. Keep them: they come once |
| `frame` | At the end of each tick, 20 times a second |

A frame has `tick`, the tick that is **about to come**, the `bots`, and the `rounds` that they
are in.

- **Some things come only when they change:** `bag` (the inventory), `blocks`, and `piles` (items
  on the ground) every 4 ticks. Keep the last ones.
- **The first frame of a bot** has `joins` with its name and level. The first one of a match has
  `begins` with its map and shop, and in `blocks` all that are not as on the map.
- **A bot or a match that is missing** is gone for good.
- **`told`** is what the server said to this bot alone: pushes, sounds, a window that opened.
- **You see everything,** also enemies behind walls and who is invisible. Fair bots leave out
  what a person could not know. `yaw`, `pitch` and the blocks are there to work it out.
- Blocks, items and entities are the numbers of 1.20.1. The place of a team in `bases` of the map is
  its number.

## What you answer

One `answer` for each frame with the same `tick`:

```json
{"answer":{"tick":12,"bots":[{"id":1,"ping":100,"packets":[{"id":20,"body":"0aff"}]}]}}
```

For each bot, by its `id` in the frame:

- **`packets`**: what its client sends in this tick, in order. The id and the rest of packets
  of 1.20.1 (protocol 763) in the play state, in hex without the length. In Rust, encode them
  with `valence_protocol`.
- **`ping`**: in milliseconds. A hit allows for it, as for that of a person.

What a real client does, and the server expects:

1. **Accept each `teleport`** with *Confirm Teleportation* and its `id`, then *Set Player Position
   and Rotation* with the place. Until then nothing else counts.
2. Move at most once a tick, and say where you look **before** you hit or place.
3. Work out falling, pushes and walls yourself. The server only checks. `push` sets the speed,
   and `blast` adds to it.
4. In a window, send `window_state` and the number from `opened` with each click.

## Time

You have about **40 ms** from a frame to the next tick.

- **Rustbed never waits.** A late answer counts one tick later, and the log says so if it happens
  often.
- Send the answer first, and think about the next one after that.
- A program that says nothing for 10 seconds while it has bots is turned away. Its bots leave.

## Try it

1. `cargo build -p rustbed-feed --example statues`
2. Put `target/debug/examples/statues` into `extensions/` next to Rustbed.
3. Start Rustbed. The log says that `statues` plays the bots.
4. Join, and type `/playbots noob`. An admin can also watch: `/watchbots pro 2`.
