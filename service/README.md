# Online services

What dashboards load from this repository, from its `develop` branch, when their owner syncs.

## sources.jsonl

Tells which widget galleries are good or bad. The first line holds the trustworthy ones, the second line the
others. Each line is a JSON array, and a comment may follow after it.

| | |
| --- | --- |
| `url` | Address of the gallery. It counts for everything below it. |
| `trust_level` | `high` or `medium` on the first line, `low` or `none` on the second. `low` leads to a warning, and `none` blocks the gallery. |
| `confidence` | How sure we are, from 0 to 99. Nothing is ever certain. |
| `reason` | Optional. What the gallery is up to, in a sentence. The owner gets to read it. |

Galleries that are not listed can be added too, after a warning. The owner of a dashboard can also choose
[another list](../docs/DASHBOARD.md#online) in the same format.

## gallery

The widgets that come with the project. The official gallery is <https://gallery-hr.befaci.cyou>, which runs
[gallery-srv](../gallery-srv/README.md).

To add a widget here, make it with the dashboard, use **Save to a file**, put the file into
`gallery/widgets` and add `author`, `description` and `tags` to it. Then run `bun tools/gallery.ts`.
