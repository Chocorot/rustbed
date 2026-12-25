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

Direct-connect from **Minecraft Java 1.20.1** to `127.0.0.1:25565`. Both players
must pick the same mode. Without `SKYFORGE_DEV=1`, each queue waits for a full
roster. Valence uses offline login on loopback and Minecraft account
authentication on other bind addresses.

## Cross-version play

Use a [ViaProxy 3.5.1 release jar](https://github.com/ViaVersion/ViaProxy/releases/tag/v3.5.1)
and Java 17 or newer. Run Skyforge on a private loopback port.

```sh
SKYFORGE_ADDR=127.0.0.1:25566 cargo run --locked
```

In a separate terminal at the repo root, place the jar and supplied configuration
in a local directory, then launch the proxy. The first command assumes you
downloaded the release to your Downloads folder.

```sh
mkdir -p .local/viaproxy
cp ~/Downloads/ViaProxy-3.5.1.jar config/viaproxy.yml .local/viaproxy/
cd .local/viaproxy
java -jar ViaProxy-3.5.1.jar config viaproxy.yml
```

Join `127.0.0.1:25565` from the Minecraft client. The proxy targets release
clients from Java 1.8 through 26.4.1. Native connections to the Rust server use
1.20.1. Use 1.8.9 as the reference client for 1.8 combat.

Protocol-client login checks covered the 1.8 through 26.1 release families,
including 1.12.2 and 1.16.5's protocol. Mixed Solo rounds were checked with
1.8.9 and 26.1, and with 1.8.9 and the 26.4.1 wire protocol through a test relay.

To host for friends, change only the proxy's `frontend.bind-address` to the
address you want players to reach. Keep `frontend.online-mode: true` and the Rust
backend on loopback. For a private two-player smoke test, enable
`SKYFORGE_DEV=1` on Skyforge and keep the proxy on loopback too.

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

Run `cargo test --locked game::tests` for the match and packet integration
tests. See [gameplay details](docs/gameplay.md) for the economy and rules.
