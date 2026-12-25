# Open HR Monitor

A self-hosted heart rate server in Rust with a web dashboard, stream widgets, watch and phone apps, and an
OpenDeck plugin.

## Someone wants to use it

To install, connect a watch or fix a setup, follow
[.agents/skills/setup-hrmonitor/SKILL.md](.agents/skills/setup-hrmonitor/SKILL.md). It guides the person step
by step. Do not change the code for that.

## Someone wants to change it

- [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md) explains how it fits together, how to run it and where to add
  things. [CONTRIBUTING.md](CONTRIBUTING.md) has the house rules.
- Run it with `--data-dir` set to a temporary folder. The default folder holds the history of a real person.
- Before you call it done: `cargo fmt --all`, `cargo clippy --workspace --all-targets` without warnings and
  `cargo test --workspace`. For the Android apps, also `./gradlew test` in `android`.
- `web` has no build step and no packages. Keep it that way.
- If a button, option or step changes, change the docs and the setup skill too.
- Never commit links with tokens, databases, keystores or passwords.
