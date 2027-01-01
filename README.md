# Rustbed

[![Tests](https://github.com/Chocorot/rustbed/actions/workflows/test.yml/badge.svg)](https://github.com/Chocorot/rustbed/actions/workflows/test.yml)
[![Release](https://img.shields.io/github/v/release/Chocorot/rustbed)](https://github.com/Chocorot/rustbed/releases/latest)
[![License: AGPL-3.0](https://img.shields.io/badge/license-AGPL--3.0-blue)](LICENSE)

Rustbed is a Bed Wars server for Minecraft Java Edition, written in Rust. Protect
your bed, break the others, and be the last team standing.

- **One file to host** on Windows, Linux or macOS. No Java, no plugins.
- **Every Java release from 1.8 to 26.4.1** plays together on the same server.
- **Five modes** with 1.8-style combat: Solo, Doubles, 3s, 4s and 4v4.
- **Alone or beside other modes:** it runs by itself, or as a mode of
  [Rustgate](https://github.com/Chocorot/rustgate), with a main lobby and more modes.
- **Yours to change:** 23 maps are included, and your own maps, shop, menus, texts and
  rules need no code.

## Start a server

1. Download the file for your system from the
   [latest release](https://github.com/Chocorot/rustbed/releases/latest), put it in an
   empty folder and run it. On Linux and macOS, `chmod +x` it first.
2. In Minecraft, join `127.0.0.1:25565`.
3. Type `op YourName` in the server's window to become an admin.

Only your own computer can join at first. To let friends in, set
`address = "0.0.0.0:25565"` in `config.toml` and start the server again.
[Hosting](docs/hosting.md) has the details, and helps if your system warns about the
file.

## Play

Right-click a character in the lobby, or type:

| Command | Does |
| --- | --- |
| `/play solo` | Joins a match. Also `doubles`, `3s`, `4s` and `4v4` |
| `/p <player>` | Invites a friend to your party, which plays together |
| `/rejoin` | Brings you back to the match you left |
| `/lobby` | Leaves |

A match starts when it is full. With fewer friends, lower the number in `config.toml`,
or type `start` in the server's window.

## Make it yours

The first start writes these files next to the program. Change one, then type `reload`
in the server's window. A mistake changes nothing: you are told the file and the line.

| File | Changes |
| --- | --- |
| [`config.toml`](docs/hosting.md#configtoml) | Address, player limit, admins, bots, players needed to start |
| [`gameplay.toml`](docs/hosting.md#gameplaytoml) | Damage, knockback, speeds, timings |
| [`modes.toml`](docs/customize.md#modestoml) | Teams and players of each mode |
| [`shop.toml`](docs/customize.md#shoptoml) | Items, prices, upgrades, traps |
| [`menus.toml`](docs/customize.md#menustoml) | What the menus show, and what a click does |
| [`texts.toml`](docs/customize.md#textstoml) | Server name, sidebar, titles, chat |
| [`sounds.toml`](docs/customize.md#soundstoml), [`effects.toml`](docs/customize.md#effectstoml) | Sounds, lightning, fireworks, particles |
| [`rewards.toml`](docs/customize.md#rewardstoml) | Experience, levels, daily challenges |
| [`maps/`](docs/maps.md) | The maps and the lobby: normal Minecraft worlds. Add your own |

For example, in `config.toml`:

```toml
address = "0.0.0.0:25565"     # let others join
motd = "My Bed Wars"          # the line in the server list
admins = ["YourName"]

[minimum_players]
solo = 2                      # start with two instead of eight
```

`address` and `modes.toml` need a restart instead of a `reload`.

## Learn more

- **Play and host:** [Gameplay](docs/gameplay.md), [Hosting](docs/hosting.md),
  [Making it yours](docs/customize.md), [Maps](docs/maps.md)
- **Change the code:** [Development](docs/development.md),
  [Architecture](docs/architecture.md), [contributing](CONTRIBUTING.md)
- **Write bots for it:** [the feed](docs/feed.md)
- **Behind it:** [Rustgate](https://github.com/Chocorot/rustgate), which lets every release in,
  [load tests](docs/load-tests.md), [roadmap](docs/roadmap.md)

## License

Rustbed is under the [GNU AGPL, version 3](LICENSE). If you change it and let others
play on your server, you must offer them the source of your version.

- Fifteen maps come from the
  [Overcast Community](https://github.com/OvercastCommunity/CommunityMaps), under
  [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/). `CREDITS.txt` in each
  map's folder names the authors and what was changed; see
  [the list](docs/maps.md#from-the-overcast-community).
- The crate in [`feed/`](feed) is under [MIT](feed/LICENSE-MIT) or
  [Apache-2.0](feed/LICENSE-APACHE), so a program that plays bots can have any license.
- Rustgate, which is inside the program, is under MIT or Apache-2.0.

Rustbed is not affiliated with Mojang, Microsoft or Hypixel.
