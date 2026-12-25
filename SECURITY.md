# Security

## Report a hole

Please do not open an issue. Use
[**Report a vulnerability**](https://github.com/befaci03/open-hrmonitor/security/advisories/new) in the
**Security** tab of the repository. Only the maintainer sees it.

Helpful to know: the version or commit, how to do it, and what an attacker gets out of it. This is a
hobby project, so answers may take a few days.

Fixes go into the latest version only.

## What counts

- Reading the heart rate, history or settings without the password or a widget link
- Getting more out of a widget link or trigger link than it is meant to give
- A widget with code that reaches the account
- Acting as a device without its token
- Anything that lets a website or a device on the network take over the server

## What does not

- Whoever has a widget link can read the current heart rate. That is its purpose.
- Widgets with code can send the heart rate elsewhere. The dashboard says so.
- The owner can make the server call any address with [automations](docs/AUTOMATIONS.md), also on the
  local network.
- Whoever can read the files of the owner can read the database, because it is not encrypted.
- HTTP on the local network can be listened to. [docs/SERVER.md](docs/SERVER.md) explains how to use HTTPS.
