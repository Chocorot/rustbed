# Protocol data

`tools/protocol_tables.py` writes the `.nbt` files here and `../tables.rs`.
Do not edit those by hand.

| Source | Revision | License | Used for |
| --- | --- | --- | --- |
| [PicoLimbo](https://github.com/Quozul/PicoLimbo) | `b29acb3a1cbd258799da3cfe2608ab6b627fbc74` | [MIT](LICENSE-PicoLimbo) | Registries, tags, and block states |
| [minecraft-data](https://github.com/PrismarineJS/minecraft-data) | `0472b895985a7be903a86dfd8ce814c1edb8d8d2` | MIT | Packet, item, and entity IDs up to 1.21.11, and the 1.19 chat registry |
| Reports of the official server jars | 26.1 to 26.4.1 | None copied, IDs only | Packet, block, item, and entity IDs |

The official reports come from
`java -DbundlerMainClass=net.minecraft.data.Main -jar server.jar --reports`.
`required_tags.txt` lists the tag names in the official 1.17.1 and 1.18.1
servers. Clients of those releases disconnect when one is missing. 1.16 clients
do the same and need no other names, except `furnace_materials` in 1.16 and
1.16.1. 1.13 to 1.16.5 also get these tags, because their shears need the wool
tag.

PicoLimbo describes a world from 0 to 255 in every release. The generator
corrects that to -64 to 319 from 1.18, or arenas appear 64 blocks too high.
