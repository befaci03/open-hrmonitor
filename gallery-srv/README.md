# Gallery server

Your own gallery of widgets for [Open HR Monitor](../README.md), on
[Cloudflare Workers](https://workers.cloudflare.com). People add its address in the dashboard under
**Settings, Online**. If you allow it, they can send in widgets, which show up once you approved them.

You do not need this for a gallery that only you fill. Any place that hosts files will do, see
[Without a server](#without-a-server).

## Put it online

You need [Bun](https://bun.sh), Node.js 22 or newer for Cloudflare's tool, and a Cloudflare account. The free
plan is enough.

```sh
cd gallery-srv
bun install
bunx wrangler login
bunx wrangler d1 create gallery      # prints an ID. Answer "no" when it offers to add it for you
```

Copy `wrangler.jsonc` to `wrangler.local.jsonc`. That one is yours: Git ignores it, and `bun run deploy` prefers it.
Put the ID in there as `database_id`, in place of the zeros. Wrangler would add a second database next to it
instead, which the gallery does not use. Then:

```sh
bun run deploy                       # prints the address of your gallery
```

Then set these in `wrangler.local.jsonc` and deploy again:

| | |
| --- | --- |
| `GALLERY_NAME`, `GALLERY_DESCRIPTION` | What people see |
| `SUBMISSIONS` | `on` lets everyone create an account and send in widgets |

For an address of your own, on a domain that Cloudflare manages for you, deploy once with
`bun run deploy --domain gallery.example.com`. Cloudflare sets up DNS and the certificate.

After an update of this project, carry over what changed in `wrangler.jsonc`.

## Look at what people send in

Think of a long random token, such as the output of `openssl rand -hex 32`, and store it as a secret:

```sh
bunx wrangler secret put ADMIN_TOKEN
```

Open `/admin` on your gallery and enter it. That starts a session of 12 hours, so the token is not kept in the
browser. **Sign out everywhere** ends all of them, and so does another `ADMIN_TOKEN`.

| | |
| --- | --- |
| **Waiting** | **Look inside** shows what a widget contains, as text. Then approve it, or turn it down with a reason that its maker can read |
| **In the gallery** | **Take it down** works like turning it down |
| **People** | Block somebody to lock them out and hide their widgets, or delete the account with everything in it |

> [!WARNING]
> Widgets with code see the heart rate of everyone who adds them and can send it elsewhere. Read all of it
> before you approve one, and do not approve what you do not understand. The page points out what looks like it
> talks to the internet, but that can be hidden.

## Accounts

With `SUBMISSIONS` set to `on`, people create an account under `/account` to send in widgets, either as a file or
from their dashboard. The dashboard shows a code, its owner enters it on `/account`, and from then on the dashboard
can send in widgets in their name. It cannot do anything else with the account.

- There are no email addresses. A forgotten password takes the recovery code from when the account was created.
- The password never leaves the browser. It is turned into a key there (PBKDF2, 600,000 rounds), and the database
  only holds a salted hash of that key. Recovery codes and sessions are only stored as hashes too.
- At most 100 widgets wait for you at a time, 10 per account, each up to 1.5 MB. An account can send in three per
  minute and have 100 in total.

## Try it on your computer

```sh
bun run dev                          # http://localhost:8787, which the dashboard accepts without HTTPS
bun test
bun run check
```

For the admin page and accounts, create a file `.dev.vars` with `ADMIN_TOKEN=test` and `SUBMISSIONS=on`.

The pages are in `public`. They share their looks and the drawing code with the dashboard: `build.ts` copies what
they need from `web/assets` to `public/assets` whenever Wrangler starts. After a change to the styles of widgets in
Rust, `UPDATE_LOOKS=1 cargo test -p hrm-protocol` updates the examples that `public/js/look.js` is tested against.

## Without a server

A gallery is just files at an address:

- `gallery.json`, the list
- `widgets/{id}.json` for each widget, made with **Save to a file**

```json
{
  "format": "open-hrmonitor-gallery",
  "name": "My widgets",
  "description": "",
  "submissions": false,
  "accounts": false,
  "widgets": [
    { "id": "boss-bar", "name": "Boss bar", "author": "", "description": "", "tags": ["game"], "code": false }
  ]
}
```

IDs hold letters, digits, dashes and underscores. `code` says whether a widget runs code of its own.
[service/gallery](../service/gallery) is one of these.
