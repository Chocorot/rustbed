# Skyforge

Skyforge is a Rust Bed Wars server for Minecraft Java Edition. It runs five modes
with 1.8-style combat, original arenas, and Hypixel-style queue commands.

## Run locally

Install Git, stable Rust with Cargo, and Minecraft Java Edition. On macOS, install
Xcode or its command-line tools. If you installed Rustup with Homebrew on Apple
Silicon, put its binaries on your shell's path.

```sh
export PATH="/opt/homebrew/opt/rustup/bin:$PATH"
```

From the repository root, start a local two-player test server.

```sh
SKYFORGE_DEV=1 cargo run --locked
```

Direct-connect to `127.0.0.1:25565` from **Minecraft Java 1.8.x, 1.12.2,
1.16.4–1.16.5, 1.18.2–1.19, 1.20–1.20.2, 1.21.11, or 26.4.1**. Both players must pick the same mode. Without `SKYFORGE_DEV=1`,
each queue waits for a full roster.

## Native multi-version play

Skyforge's Rust listener accepts all of these releases on the same address.
The startup line and the server list show the current set. With
`SKYFORGE_DEV=1` it also lets in the releases between 1.9 and 26.4.1 that have
not passed a full test match yet.
Players on these releases share the same lobby, queues, arenas, and 1.8-style combat rules. The server runs
from the Rust executable and uses one listener for status, login, and play.

Use 1.8.9 as the reference client for legacy combat. On the server side,
the 1.8 adapter translates the packets Skyforge uses for Bed Wars, including
terrain, entities, commands, inventories, and scoreboards. The adapter in
`src/net/versions` does the same for every release from 1.9 on. Packet, block,
item, and entity numbers come from tables made by `tools/protocol_tables.py`,
and the code branches where a packet's layout changed.

To host for friends, run `SKYFORGE_ADDR=0.0.0.0:25565 cargo run --locked`
with `SKYFORGE_DEV` unset. Skyforge verifies Minecraft accounts with Mojang's
session service when bound to a non-loopback address. On loopback it uses
offline login for local testing.

## Play

Right-click a lobby guide or run one of these commands to join a queue.

| Mode | Teams × players | Command |
| --- | ---: | --- |
| Solo | 8 × 1 | `/play bedwars_eight_one` |
| Doubles | 8 × 2 | `/play bedwars_eight_two` |
| 3s | 4 × 3 | `/play bedwars_four_three` |
| 4s | 4 × 4 | `/play bedwars_four_four` |
| 4v4 | 2 × 4 | `/play bedwars_two_four` |

- Collect iron and gold at your base. Right-click a shopkeeper to buy supplies
  or upgrades. `/shop` and `/buy wool` work near your item shop.
- Bridge to side islands for diamonds and to mid for emeralds. Defend your
  bed, destroy enemy beds, and be the last surviving team.
- Use `/lobby` to leave a queue or forfeit your current match.

Run `cargo test --locked --bin skyforge` for the match and protocol tests. See [gameplay details](docs/gameplay.md) for the economy and rules.
