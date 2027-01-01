# Contributing

Bug reports and pull requests are welcome.

- **A bug:** say which release of Minecraft you play, what you did, and what `logs/latest.log`
  says. If it happens on some releases only, or has to do with joining, parties, friends or bans,
  it belongs to [Rustgate](https://github.com/Chocorot/rustgate).
- **Before a pull request** run `cargo fmt`, `cargo clippy --workspace --all-targets` and
  `cargo test --workspace`. If you change what a doc describes, change the doc too.
  [Architecture](docs/architecture.md) is the place to start.
- **Another game mode** is a program of its own. See
  [Your first mode](https://github.com/Chocorot/rustgate/blob/master/docs/first-mode.md).

## License of what you contribute

Rustbed is under the [AGPL, version 3](LICENSE). Its author also has a program that plays bots. It
uses the code of Rustbed, and its source is not public. For that, one more permission is needed from
everyone who contributes:

> I wrote this contribution, or may pass it on. It is under the license of Rustbed. I also allow
> the owner of the repository to use it, and to pass it on, in programs under other licenses.

Please put this sentence into your first pull request. What you contribute to `feed/` is under MIT
and Apache-2.0, without other terms.
