# Rustbed

[![Tests](https://github.com/Chocorot/rustbed/actions/workflows/test.yml/badge.svg)](https://github.com/Chocorot/rustbed/actions/workflows/test.yml)
[![Release](https://img.shields.io/github/v/release/Chocorot/rustbed)](https://github.com/Chocorot/rustbed/releases/latest)
[![License: AGPL-3.0](https://img.shields.io/badge/license-AGPL--3.0-blue)](LICENSE)

Rustbed is a Rust Bed Wars server for Minecraft Java Edition. It runs five modes
with 1.8-style combat, many arenas, and Hypixel-style commands.

- **One file to host** on Windows, Linux or macOS. No Java, no plugins.
- **Every Java release from 1.8 to 26.4.1** joins the same server and matches.
- **Five modes:** Solo, Doubles, 3s, 4s and 4v4, on 23 included maps, or
  your own.
- **Your own maps:** normal Minecraft worlds with a few signs in them.
- **Your own rules:** damage, knockback and timings, a shop with your own
  items, prices, upgrades and traps, your own texts, sounds, titles and
  challenges, all in text files.

| Guide | Read it to |
| --- | --- |
| [Hosting](docs/hosting.md) | Run, configure, update and back up a server |
| [Gameplay](docs/gameplay.md) | Learn the economy, shop and rules |
| [Making it yours](docs/customize.md) | Change characters, texts and boards |
| [Maps](docs/maps.md) | Build your own maps |
| [Architecture](docs/architecture.md) | Change the code |
| [Load tests](docs/load-tests.md) | See how many players it holds, and why |
| [Bots](docs/bots.md) | See how the bots work and what each level can do |
| [Training](docs/training.md) | Train the bots |
| [Roadmap](docs/roadmap.md) | See what is planned: ranks and trained bots |

## Host a server

Download the file for your system from the
[latest release](https://github.com/Chocorot/rustbed/releases/latest), put it in an empty folder and run it. There
is nothing to install. It makes its config files, data and logs next to itself.
[Hosting](docs/hosting.md) covers the first start, settings, console commands,
updates, backups, services and Docker.

## Run from source

Install Git, stable Rust with Cargo, and Minecraft Java Edition. On macOS, install
Xcode or its command-line tools. If you installed Rustup with Homebrew on Apple
Silicon, put its binaries on your shell's path.

```sh
export PATH="/opt/homebrew/opt/rustup/bin:$PATH"
```

From the repository root, start a local two-player test server.

```sh
RUSTBED_DEV=1 cargo run --locked -- --dir run
```

`--dir run` keeps the config, data and logs in `run/`, which Git ignores.
Without it they go next to the built program, in `target/`.

Direct-connect to `127.0.0.1:25565` from any **Minecraft Java release from 1.8
to 26.4.1**. Both players must pick the same mode. Without `RUSTBED_DEV=1`,
each queue waits for a full roster.

`RUSTBED_ADDR` overrides the `address` of `config.toml`. `RUSTBED_DEV=1` works
only on a loopback address. `tools/release.sh` builds the downloads; see
[building releases](docs/hosting.md#build-the-downloads).

## Native multi-version play

All releases connect to the same address and share the same lobby, queues,
arenas, and 1.8-style combat rules. One Rust listener handles status, login, and
play; the startup line and the server list show the releases it accepts.

The game itself speaks 1.20.1. The listener reads each client's protocol number
and translates packets both ways:

| Client | Handled by |
| --- | --- |
| 1.20–1.20.1 | No translation; only menus and chests are followed, and a slot that an open window lacks goes to the player's own window (`src/net/versions/windows.rs`) |
| 1.8 | `src/net/legacy/`, also the best reference for legacy combat (use 1.8.9). It shares most packets with `versions` |
| Everything else | `src/net/versions/` |

In `src/net/versions`, packet, block, item, and entity numbers come from
[generated tables](src/net/versions/data/README.md), and the code branches where
a packet's layout changed. A packet or entity that neither adapter translates is
dropped, so add both when the game starts sending something new. A window is a
read-only menu unless its title is made with `net::chest_title`; the rules are
at the top of `src/net/clicks.rs`. Login differs too: releases 1.19 to 1.19.2 sign it,
and 26.4 replaced the older RSA encryption with a new key exchange
(`secure.rs`).

Signs, heads, banners and beds carry data that each release reads differently
(`block_entities.rs`). From 1.21, enchanted items show their enchantments as
lore with a glint: true enchantments need a registry that Rustbed does not send.
Those clients read the speed of an Efficiency tool from the `mining_efficiency`
attribute instead, which the adapter sends whenever the item in the hand changes.

A respawn packet gives every client a new player. Clients until 1.15 lose their
attributes with the old one, so the adapter repeats them.

By default the server listens on `127.0.0.1`, which only this computer can
reach, and lets players in by name without checking accounts. On any other
address it verifies Minecraft accounts with Mojang's session service. From
source, host others with `--release`: without it, encrypting the world for 26.4
clients is too slow and they join late.

## Add a Minecraft release

For releases newer than the ones above.

1. Set up the generator's inputs as described in
   [protocol data](src/net/versions/data/README.md#regenerate), and add the
   official reports for the new release.
2. Edit `tools/protocol_tables.py`:
   - If the release keeps an existing protocol number, add its name to that
     row of `VERSIONS`.
   - Otherwise add a row at the end of `VERSIONS`, with `None` as the
     minecraft-data name, and an entry in `REGISTRIES`. The latter names the
     PicoLimbo folder with the registries and tags. Reuse the previous one only
     if they did not change; if they did, you need a PicoLimbo revision that has
     the new ones.
   - If the bed's block entity number changed, add it to `BED_ENTITY`, and
     check the other numbers in `type_id` of
     `src/net/versions/block_entities.rs`.
3. Run the generator. In `tables.rs`, a new `-1` in the packet lists can mean
   that a packet was renamed; add the new name to `CLIENTBOUND` or
   `SERVERBOUND` and run it again.
4. Where a packet's layout changed, add a release constant to
   `src/net/versions/table.rs` and branch on it in `src/net/versions`.
5. Run the tests (see [Play](#play)), start a `RUSTBED_DEV=1` server, and play a
   full match on the new release with the real client. A script that only speaks
   the protocol does not replace it: it does not forget its position and items
   at a respawn, predict the result of a click or a placed block, draw anything,
   or play sounds, and bugs in all of these have passed one. For example, clients
   draw a chunk only when all eight chunks around it are loaded, and since 1.18
   they hide the players in it too. The packets were right, yet 1.8 players saw
   others whom newer clients did not.
6. Add its protocol number to `VERIFIED` in `src/net/versions/table.rs`, and
   update the release range in this file. A server without `RUSTBED_DEV=1` only
   accepts releases from the tables once they are in that list. `RUSTBED_DEV=1`
   accepts the others too, and only works on a loopback address.

## Maps

The first start writes 23 maps and a lobby into `maps/`. They are normal
Minecraft worlds: open them, change them, or copy your own in. See
[making maps](docs/maps.md).

## Play

Right-click a lobby guide to pick a map, or run one of these commands to join a
queue. `/p <player>` invites a friend to your
[party](docs/gameplay.md#parties), which plays together. To play Solo against bots, choose **Play with Bots** at the
guide, or run `/playbots noob`, `pro` or `youtuber`.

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

Run `cargo test --locked --bin rustbed` for the match and protocol tests. See [gameplay details](docs/gameplay.md) for the economy and rules.
[The architecture guide](docs/architecture.md) is for changing the code.

## License

Rustbed is licensed under the [GNU AGPL, version 3](LICENSE). If you change it
and let others play on your server, you must offer those players the source of
your version.

Fifteen of the included maps come from the
[Overcast Community](https://github.com/OvercastCommunity/CommunityMaps), and are
under [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/) instead.
The `CREDITS.txt` in each map's folder names the authors and what was changed;
see [the included maps](docs/maps.md#from-the-overcast-community).

The protocol tables use data from PicoLimbo
([MIT](src/net/versions/data/LICENSE-PicoLimbo)) and minecraft-data
([MIT](src/net/versions/data/LICENSE-minecraft-data)); see
[protocol data](src/net/versions/data/README.md).

Rustbed is not affiliated with Mojang, Microsoft or Hypixel.
