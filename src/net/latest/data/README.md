# Minecraft Java 26.4.1 protocol data

`registries.nbt` and `tags.nbt` are the network registry reports from
[PicoLimbo](https://github.com/Quozul/PicoLimbo/tree/b29acb3a1cbd258799da3cfe2608ab6b627fbc74/data_generator/data/V26_4_1),
under the [MIT license](https://github.com/Quozul/PicoLimbo/blob/b29acb3a1cbd258799da3cfe2608ab6b627fbc74/LICENSE).
The packet and game data IDs in the adapter come from the `packets.json`,
`blocks.json`, and `registries.json` reports at the same revision.

The IDs were compared with the reports of the official 26.4.1 server jar
(`java -DbundlerMainClass=net.minecraft.data.Main -jar server.jar --reports`),
and a full match was decoded with the packet classes from that jar. Changes that
are easy to miss: teleport confirmations carry a position, light masks are byte
arrays, arm swings have their own packet, and player metadata fields moved.
