# Protocol data

`tools/protocol_tables.py` writes the `.nbt` and `.ids` files here and
`../tables.rs`. Do not edit those by hand.

| Source | Revision | License | Used for |
| --- | --- | --- | --- |
| [PicoLimbo](https://github.com/Quozul/PicoLimbo) | `b29acb3a1cbd258799da3cfe2608ab6b627fbc74` | [MIT](LICENSE-PicoLimbo) | Registries, tags, and block states |
| [minecraft-data](https://github.com/PrismarineJS/minecraft-data) | `0472b895985a7be903a86dfd8ce814c1edb8d8d2` | [MIT](LICENSE-minecraft-data) | Packet, item, and entity IDs up to 1.21.11, and the 1.19 chat registry |
| Reports of the official server jars | 26.1 to 26.4.1 | None copied, IDs only | Packet, block, item, and entity IDs |

`required_tags.txt` is kept by hand. It lists the tag names in the official
1.17.1 and 1.18.1 servers; clients of 1.16 to 1.18.1 disconnect when one is
missing. 1.16 and 1.16.1 also need `furnace_materials`, which the code adds.
Clients of 1.13 to 1.15.2 get the same tags, because their shears need the wool
tag.

`block_sound_sets.txt` is kept by hand too. Since 26.4 a client asks the server
which block sounds there are, and hears no block being placed, dug or walked on
without the list. It holds the names in `data/minecraft/block_sound_set` of the
official 26.4 and 26.4.1 servers. A name that a release lacks keeps its clients
out, so compare the folders when you add a release.

PicoLimbo describes a world from 0 to 255 in every release. The generator
corrects that to -64 to 319 from 1.18, or arenas appear 64 blocks too high.

Both community sources give 1.13.1 the block and item IDs of 1.13. The official
server uses those of 1.13.2, so the generator does too.

## Blocks and items

A `.ids` file holds one release's number for every block state, item, and block
of 1.20.1, compressed. Releases with the same numbers share a file. Blocks have
a list only from 1.13; before that, their number comes from the state's. Before
1.13, states and items are `id:data` pairs.

A release that lacks a block or item gets a stand-in, chosen by the rules and
the `BLOCK_HAND` and `ITEM_HAND` lists in the generator, so that no client is
sent a number it does not know. A few small decorations become air.

## Regenerate

You need Python 3, Git, and the Java version that each official server asks for.

1. Clone minecraft-data and PicoLimbo outside this repository, and check out the
   revisions above.
2. Make a reports directory with one folder for each official release above:
   `26.1`, `26.2`, `26.3`, `26.4`, and `26.4.1`. For each, download the official
   server jar, run this in an empty directory, and copy the contents of
   `generated/reports` into the release's folder:

   ```sh
   java -DbundlerMainClass=net.minecraft.data.Main -jar server.jar --reports
   ```

3. From the repository root, pass the three directories to the generator:

   ```sh
   python3 -I tools/protocol_tables.py ../minecraft-data ../PicoLimbo ../reports
   ```

With unchanged inputs, `git status` stays clean afterwards. If you move to a
newer revision of a source, update the table above and its license file.
