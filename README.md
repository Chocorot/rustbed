# Skyforge

Skyforge is a small Rust minigame server for Minecraft Java Edition **1.20.1**. Two teams bridge between floating islands, defend their beds, and try to eliminate the other team.

## Run locally

Install stable Rust and Git. From this directory, run:

```sh
cargo run --locked
```

Use Minecraft Java Edition 1.20.1 and direct-connect to `127.0.0.1:25565`. The default bind address is loopback and is intended for local development. To host for friends, set `SKYFORGE_ADDR=0.0.0.0:25565`. A non-loopback bind enables Minecraft account authentication, which requires access to Minecraft session services.

## Play

- Once 2–8 players are in the lobby, the match starts after 10 seconds. Teams are assigned automatically.
- Stand on your base's gold block to earn coins. Type `!shop` for prices. Type `!buy wool` or `!buy sword` while standing near that block.
- Bridge with your team's wool, break the enemy bed, and defeat the enemy players. Until a team's bed is destroyed, its players respawn at base.
- The next match starts automatically after a round ends and the arena resets.

Run `cargo test --locked` to check the match rules and Minecraft protocol integration. See [gameplay details](docs/gameplay.md) for the arena, shop, and prototype scope.
