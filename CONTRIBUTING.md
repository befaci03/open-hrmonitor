# Contributing

Bug reports, device reports, ideas and code are all welcome.

**The most useful thing right now is to try it on a real device** and to
[report how it went](https://github.com/befaci03/open-hrmonitor/issues/new?template=device.yml). There are
far more watches out there than anyone owns.

## Code

1. Branch off `develop`. Pull requests go there as well, `main` only gets what is finished.
2. [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md) explains how everything fits together, how to run it and
   where to add things. You need no watch, there is a simulator.
3. Run `cargo fmt --all` and `ctest --preset desktop`. GitHub runs the same checks.

For something big, open an issue first, so that you do not build it for nothing.

## House rules

- Everything is in English: code, comments, texts and docs.
- The dashboard stays plain HTML, CSS and JavaScript, without a build step.
- A new dependency needs a reason. Not needing one is better.
- Texts say what happens and what to do, in words your viewers would understand.
- Nothing leaves the computer unless the owner asked for it.

## Bump to main scheme

`develop` is the unstable branch, `v1-main` is the beta branch and the latest `{major}.{minor}` version is the release branch

## Security

Please [report holes privately](SECURITY.md).
