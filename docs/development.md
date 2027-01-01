# Development

Run Rustbed from its source, and test a change. What the code looks like is in
[Architecture](architecture.md).

## Run from source

Install Git, stable Rust with Cargo, and Minecraft Java Edition. On macOS, install
Xcode or its command-line tools. If you installed Rustup with Homebrew on Apple
Silicon, put its binaries on your shell's path.

```sh
export PATH="/opt/homebrew/opt/rustup/bin:$PATH"
```

Until Rustgate is published, its repo must be in a folder `rustgate` beside this one.

From the repository root, start a local two-player test server.

```sh
RUSTBED_DEV=1 cargo run --locked -- --dir run
```

`--dir run` keeps the config, data and logs in `run/`, which Git ignores.
Without it they go next to the built program, in `target/`.

Direct-connect to `127.0.0.1:25565` from any Minecraft Java release from 1.8 to
26.4.1. Both players must pick the same mode.

| Variable | Does |
| --- | --- |
| `RUSTBED_DEV=1` | Two players start any match; without it, each queue waits for a full roster. Accepts [releases that are not verified yet](https://github.com/Chocorot/rustgate/blob/master/docs/releases.md#add-a-minecraft-release). Works only on a loopback address |
| `RUSTBED_ADDR` | Overrides the `address` of `config.toml` |

To let others join a server from source, add `--release`: without it, encrypting the
world for 26.4 clients is too slow and they join late.

## Tests

```sh
cargo test --locked --workspace
```

This runs the tests of matches, and of whole servers with clients of each release. Add a part of a name to run some of them, such
as `game::spectate`. [Tests](architecture.md#tests) says how to write one.

To try it as a mode, build it and put the program into `extensions/` of a
[Rustgate](https://github.com/Chocorot/rustgate) server. To change Rustgate and Rustbed together, see `[dependencies]` in
`Cargo.toml`.

`tools/release.sh` builds the downloads; see
[building releases](hosting.md#build-the-downloads).
