# Hosting a Rustbed server

One program file. Nothing to install: no Rust, no Java, no libraries.

## Download

Get the file for your system from the
[latest release](https://github.com/Chocorot/rustbed/releases/latest).

| System | File |
| --- | --- |
| Windows, 64-bit | `rustbed-windows-x64.exe` |
| Linux, Intel or AMD | `rustbed-linux-x64` |
| Linux, ARM 64-bit (such as a Raspberry Pi with a 64-bit system) | `rustbed-linux-arm64` |
| macOS, Apple or Intel chip | `rustbed-macos` |

- `SHA256SUMS` lists the checksum of each file.
- Check yours with `shasum -a 256 <file>` (macOS), `sha256sum <file>` (Linux) or
  `certutil -hashfile <file> SHA256` (Windows).

## Alone or with other modes

Rustbed is a whole server by itself. It is also a mode of
[Rustgate](https://github.com/Chocorot/rustgate), which can run more modes behind a main lobby.

| | Alone | As a mode |
| --- | --- | --- |
| Start | This program | `rustgate`, with this program in its folder `extensions/` |
| Files | Next to the program | `extensions/rustbed/` |
| Address, player limit, admins, bans | `config.toml` and `data/` | `rustgate.toml` and `data/` of Rustgate |
| `/hub` | Like `/lobby` | The main lobby |

Everything below is for a server alone. As a mode, the same files and commands work, except what
the table says. To move a server over, copy its files to `extensions/rustbed/`, and `friends.json`,
`bans.json` and `ops.json` from `data/` to `data/` of Rustgate.

To let players go from the main lobby right into a match and back to it, set
`return_to = "hub"` in `config.toml`, and `data = "solo"` in a `[[guide]]` of the main lobby. `data`
takes what `/play` does.

### Bots

Bots are played by another program, which is not part of Rustbed. With such a program in
`extensions/`, also of a Rustbed alone, there is a guide to them in the lobby, and `/playbots` and
`/watchbots` work. Without one they are hidden. [The feed](feed.md) says how to write one.

## First start

1. Make an empty folder that you own and put the file in it.
2. Run it.
   - Windows: double-click it.
   - Linux: `chmod +x rustbed-linux-x64`, then `./rustbed-linux-x64`.
   - macOS: `chmod +x rustbed-macos`, then `./rustbed-macos` or double-click it.
3. It makes its files next to itself. Type `stop`, edit `config.toml`, start it
   again.

A downloaded file is not marked as a program on Linux and macOS, hence the
`chmod +x`.

### "Unknown publisher" warnings

The files are not signed, which would need paid certificates. Only run a file
from a source you trust.

- Windows: on "Windows protected your PC", choose **More info**, then **Run
  anyway**. Or right-click the file, **Properties**, tick **Unblock**.
- Windows may also ask to allow network access. Allow it, or nobody can join.
- macOS: try to open it once, then **System Settings > Privacy & Security >
  Open Anyway**. Or in Terminal: `xattr -d com.apple.quarantine rustbed-macos`.

### Options

| Option | Does |
| --- | --- |
| `--dir <folder>` | Keep config, maps, data and logs in that folder instead |
| `--help` | List the options |
| `--version` | Show the version and the Minecraft releases |

## Folders

| Path | Holds |
| --- | --- |
| `config.toml` | Server settings |
| `gameplay.toml` | Match rules: damage, knockback, timings |
| `shop.toml` | What is sold and for how much, upgrades, traps. See [Making it yours](customize.md#shoptoml) |
| `modes.toml` | Game modes: teams, players, prices. Needs a restart. See [Making it yours](customize.md#modestoml) |
| `texts.toml` | What players read: the name on F3, sidebar, titles, chat. See [Making it yours](customize.md#textstoml) |
| `menus.toml` | What the menus show and what a click does. See [Making it yours](customize.md#menustoml) |
| `sounds.toml` | What players hear. See [Making it yours](customize.md#soundstoml) |
| `effects.toml` | What players see of a final kill, a destroyed bed, a win. See [Making it yours](customize.md#effectstoml) |
| `rewards.toml` | Experience, levels, titles, daily challenges. See [Making it yours](customize.md#rewardstoml) |
| `maps/` | The included maps and your own. See [Maps](maps.md) |
| `extensions/` | Optional: other programs, such as one for [bots](#bots), and their files |
| `data/players/` | Player profiles |
| `data/matches/` | Records of matches |
| `data/friends.json` | Friends |
| `data/bans.json` | Bans |
| `data/ops.json` | Admins added with `op` |
| `logs/` | `latest.log` and up to 10 older ones, dated in UTC |

One server per folder: a second one refuses to start (the file `.lock` marks the
folder in use).

- Missing files and folders are made again at the next start. A `texts.toml` or
  `sounds.toml` that is still exactly as an older version wrote it takes the new
  defaults; the console says so. One that you changed is left alone.
- Your edits are never overwritten.
- A damaged data file is renamed to `....damaged-<number>` and a new one is
  started. The log says so.

## Settings

A line left out takes its default. A wrong value stops the start (or a `reload`)
with the file, the line and what is wrong.

### `config.toml`

| Setting | Default | Meaning |
| --- | --- | --- |
| `address` | `"127.0.0.1:25565"` | Where to listen. See below. Needs a restart |
| `motd` | `"Rustbed \| Island Bed Wars"` | Text in the server list |
| `max_players` | `128` | Most players at once, 1 to 1000. See [How many players](#how-many-players) |
| `skins` | `true` | Without account checks, ask Mojang for the skin of a player's name. Sends the name to Mojang; joining waits 3 seconds at most |
| `countdown_seconds` | `10` | From enough players to the start |
| `lobby` | `"lobby"` | The map in `maps/` where players arrive. `/setlobby` changes it |
| `maps` | `[]` | Names of the maps to use. Empty: all |
| `return_to` | `""` | Where players go after a match. Empty: the lobby. `"hub"`: the main lobby of Rustgate |
| `admins` | `[]` | Player names that may run admin commands |
| `[minimum_players]` | empty | Players needed to start, by the `id` of the mode such as `solo`, at least 2, in at least two teams. A mode left out waits for a full roster |
| `[bots]` `enabled` | `true` | Whether players can start matches against [bots](#bots) |
| `[bots]` `most` | `28` | Most bots at once on the whole server, 1 to 200. Each costs time in every tick |
| `[bots]` `countdown_seconds` | `5` | Until a match against bots starts |
| `[bots]` `watch_countdown_seconds` | `0` | The same for a match of bots only, `watchbots` |

**Who can join**

| `address` | Who | Accounts |
| --- | --- | --- |
| `127.0.0.1:25565` (default) | Only this computer | Not checked: any name |
| `0.0.0.0:25565` | Your network and, with port forwarding, the internet | Checked with Mojang |

- To host others, use `0.0.0.0:25565`. The server then needs internet access to
  check accounts.
- `RUSTBED_ADDR` (environment variable) overrides `address`.
- `RUSTBED_DEV=1` lets two players start any match. It works only on a loopback
  address, for testing.

### `gameplay.toml`

- Each section has comments in the file. Times are in ticks (20 a second),
  speeds in blocks per second.
- `[combat]` health, damage, reach, knockback; `[generators]` how often
  resources appear, the most that pile up and how long a new item waits, for
  maps that do not say it in their own [`map.toml`](maps.md#maptoml);
  `[rounds]` respawn and result times; `[[timeline.events]]` the second of a
  match at which generators improve, beds go, dragons come and it ends.
- `[bases]` where traps and the Heal Pool work; `[dragons]` and `[creatures]` how
  strong and how fast they are; `[items]` magic milk, water, golden apples and what a
  punch stores in a chest.
- `[chat]` longest message, how many at once, time between shouts; `[social]` how big
  a party is, how many friends, how long invites last; `[spectating]` how far behind
  and above a player a spectator arrives.
- `[healing]` how fast health comes back; `[projectiles]` thrown items, arrows,
  fireballs, TNT and explosions; `[speeds]` flying and attack speed.
- After a `reload` these rules count at once, also in matches that are being played.
  Prices do not: a match keeps the shop it started with.
- **Older versions** had `[prices]` and `[upgrades]` here. Prices that you changed
  move to `shop.toml` at the first start; delete these sections after it.

## Player data

Everything stays on this computer; the server sends none of it anywhere. It asks
Mojang only for accounts and skins, by name.

| File | Holds |
| --- | --- |
| `data/players/<uuid>.json` | One player: last name, games, wins, losses, streaks, kills, deaths, final kills and deaths, beds, assists, damage, resources, time played, the same per mode, experience, title, daily challenges, quick buy slots, favorite maps, matches per map, the last choice of bots |
| `data/matches/<year>-<month>.jsonl` | One line per finished match: time, map, mode, length, players (ID, name, team, kills, final kills, deaths, beds), winner, how it ended, purchases by item, beds and eliminations, most players online, average tick time |
| `data/friends.json` | Names and IDs of players who have friends, and who those are |
| `data/bans.json`, `data/ops.json` | Names of banned players and of admins |
| `logs/` | Who joined and left, commands and chat, without party and private messages |

- Profiles are saved when a match ends, when a player leaves and at `stop`. A
  match cut off by `stop` counts for nobody.
- A profile that cannot be read, or comes from a newer version, is never written
  over.
- `report [days]` sums up the matches of the last days (30 if not given):
  number, average length, popular maps, modes and items, most players, win rate
  by team color.
- `forget <player>` (the player must be offline) deletes their profile,
  takes them out of every friend list and replaces their name and ID in the match
  files. Ban and admin lists and logs are not changed: edit or delete those
  yourself. Backups keep their copies.

## How many players

Measured in December 2026 on a Mac with an M5 and 10 cores, with simulated players
who walk and swing but do not fight, build or shop. There were no bots.

| Players | Processor cores | Memory | Upload |
| --- | --- | --- | --- |
| 100 in the lobby | 0.5 | 250 MB | 17 Mbit/s |
| 300 in the lobby | 1.0 | 510 MB | 100 Mbit/s |
| 600 in the lobby | 1.9 | 970 MB | 275 Mbit/s |
| 128 in Solo matches | 0.4 | 270 MB | 7 Mbit/s |
| 512 in Solo matches | 1 | 600 to 850 MB | 25 Mbit/s |

- These are from before Rustbed became a mode of Rustgate. Since then count with twice the
  processor cores, and with up to 300 MB more memory if it runs behind a loader with a main lobby.
  300 in the lobby and 512 in Solo still ran at full speed.
- All of these ran at full speed. Real matches cost more, so leave room.
  [Load tests](load-tests.md) has all numbers, up to 995 players.
- The upload of your line is the first limit, and a full lobby needs the most:
  everyone there is shown everyone else. With more than 30 players in the lobby,
  their moves are therefore sent less often. Matches are not changed.

## Port forwarding and firewall

- Friends on your network connect to your computer's local address.
- Over the internet: forward TCP port 25565 on your router to this computer, and
  allow it in the computer's firewall. Friends use your public address.

## Console commands

Type them in the server's window. Admins can type them in chat with `/`.

| Command | Does |
| --- | --- |
| `help` | List the commands |
| `list` | Who is online |
| `matches` | The matches, with their numbers and who is in them |
| `say <message>` | Tell everyone |
| `report [days]` | What was played lately |
| `forget <player>` | Delete a player's data |
| `kick <player> [reason]` | Disconnect a player |
| `ban <player> [reason]` | Disconnect and keep out. Works for players who are away |
| `unban <player>` | Lift a ban |
| `smite <player>` | Lightning: five hearts, whatever the armor (`smite_damage` in `gameplay.toml`) |
| `kill <player>` | The player dies at once, and respawns if their bed stands |
| `banlist` | List the bans |
| `spectate [player]` | In chat only: watch a running match unseen, that of the player, your own or the largest. Also `spec` |
| `watchbots <level> [count]` | In chat only: a match of bots only, which you watch. It starts at once. Levels as in `/playbots`, 2 to 8 bots, 8 if you give no number |
| `start` | Start every waiting match now (in chat: your own). One player is enough |
| `start <mode or number>` | Start a mode (`solo`, `4v4`) or one match (`12`). Also `forcestart` |
| `reload` | Read all these files, the maps, the bans and the admins again |
| `map list`, `map check <name>`, `map reload` | The maps. See [Maps](maps.md) |
| `npc`, `text`, `board`, `setspawn` | What stands in the lobby or a map. See [in game](customize.md#in-game) |
| `setlobby <map>` | Use another map as the lobby, at once |
| `stop` | Disconnect everyone, save and exit |
| `restart` | Like `stop`, then start again with the same options |
| `op <player>`, `deop <player>` | Make a player an op (an admin), or no longer one |

- The first op comes from the console (`op YourName`) or from `admins` in
  `config.toml`. Ops can make others ops. Names in `config.toml` can only be
  removed there.
- `stop`, Ctrl-C, a system shutdown and closing the window all stop cleanly.
- `/items` (in chat only) opens a menu with every Bed Wars item and the four
  resources, free, while you are alive in a match. That match then counts for
  nobody's statistics.
- `/spectate` in your own match gives up your place in it for good: you cannot
  `/rejoin`. From another match, your place is kept as after `/lobby`. Against bots
  the match goes on, also with one bot left. `/lobby` ends the watching. A match
  of bots closes when nobody watches it, and counts for no statistics.
- `smite` and `kill` work on players who are alive in a running match. The death
  is nobody's kill.
- `restart` starts the program file that is there now, so replace the file first
  and `restart` finishes an update. On Windows, rename the old file; it cannot be
  overwritten while it runs. A `stop` or Ctrl-C during a restart stops for good.
- A second Ctrl-C quits at once, without waiting for saves.
- With no console (a service, Docker without `-i`) the server runs normally.
- To run it in the background from a shell, give it no input:
  `./rustbed-linux-x64 < /dev/null &`.

## Update

1. `stop` the server.
2. Replace the program file with the new one (`chmod +x` again).
3. Start it. Your files stay. New settings take their defaults until you add
   them.

## Back up

- Copy `config.toml`, `gameplay.toml`, `maps/` and `data/`.
- Files are replaced whole, so a copy taken while the server runs has no half
  files.

## Linux service (systemd)

Put the program in `/opt/rustbed/` and make a user for it:
`sudo useradd --system rustbed`. Save this as
`/etc/systemd/system/rustbed.service`.

```ini
[Unit]
Description=Rustbed Bed Wars server
After=network-online.target
Wants=network-online.target

[Service]
User=rustbed
ExecStart=/opt/rustbed/rustbed-linux-x64 --dir /var/lib/rustbed
StateDirectory=rustbed
Restart=on-failure

[Install]
WantedBy=multi-user.target
```

- Start: `sudo systemctl enable --now rustbed`.
- Settings are in `/var/lib/rustbed/`; restart after changing `address`.
- Logs: `journalctl -u rustbed`, or `/var/lib/rustbed/logs/`.
- A service has no console: add yourself to `admins` and use `/reload` and
  friends in chat.

## Docker

The Linux files are static, so an empty image is enough. Put the file next to
this `Dockerfile` (use the `arm64` file on an ARM machine).

```dockerfile
FROM scratch
COPY rustbed-linux-x64 /rustbed
ENV RUSTBED_ADDR=0.0.0.0:25565
EXPOSE 25565
ENTRYPOINT ["/rustbed", "--dir", "/data"]
```

```sh
chmod +x rustbed-linux-x64
docker build -t rustbed .
docker run -d -i --name rustbed -p 25565:25565 -v rustbed-data:/data rustbed
```

- `docker stop rustbed` stops cleanly.
- `docker attach rustbed` opens the console; leave with Ctrl-P Ctrl-Q.
- `RUSTBED_ADDR` must be `0.0.0.0` in a container, so accounts are checked. The
  program carries its own certificates for that.

## Build the downloads

On a Mac, from the repository root.

```sh
brew install zig
cargo install --locked cargo-zigbuild
rustup target add x86_64-unknown-linux-musl aarch64-unknown-linux-musl \
  x86_64-pc-windows-gnu x86_64-apple-darwin aarch64-apple-darwin
tools/release.sh
```

The files and `SHA256SUMS` are written to `dist/`.

To publish them, set the new version in `Cargo.toml` and `Cargo.lock`, commit,
and wait for the tests on GitHub to pass. Build the downloads from that commit,
then tag it:

```sh
git tag v0.1.0
git push origin v0.1.0
gh release create v0.1.0 --verify-tag --generate-notes dist/* LICENSE
```

## If it does not start

| Message | Do |
| --- | --- |
| Port ... is in use | Stop the other server, or change the port in `address` |
| ... already running with the folder | Stop the other server |
| Cannot write to the folder | Move the program to a folder you own, or use `--dir` |
| `config.toml line N: ...` | Correct that line, or delete it |
| This computer has no address ... | Use `0.0.0.0` in `address` |

On Windows, the window stays open after such an error until you press Enter.
