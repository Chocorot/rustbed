# Minecraft releases

Rustbed accepts **Minecraft Java 1.8 to 26.4.1**. This is how one server serves them
all, and how to add the next one.

## How releases play together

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
[generated tables](../src/net/versions/data/README.md), and the code branches where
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

For a release newer than 26.4.1.

1. Set up the generator's inputs as described in
   [protocol data](../src/net/versions/data/README.md#regenerate), and add the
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
5. Run the [tests](development.md#tests), start a `RUSTBED_DEV=1` server, and play a
   full match on the new release with the real client. A script that only speaks
   the protocol does not replace it: it does not forget its position and items
   at a respawn, predict the result of a click or a placed block, draw anything,
   or play sounds, and bugs in all of these have passed one. For example, clients
   draw a chunk only when all eight chunks around it are loaded, and since 1.18
   they hide the players in it too. The packets were right, yet 1.8 players saw
   others whom newer clients did not.
6. Add its protocol number to `VERIFIED` in `src/net/versions/table.rs`, and
   update the release range in the [README](../README.md), here and in
   [Development](development.md). A server without `RUSTBED_DEV=1` only
   accepts releases from the tables once they are in that list. `RUSTBED_DEV=1`
   accepts the others too, and only works on a loopback address.
