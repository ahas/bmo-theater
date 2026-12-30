# The theater tool

The theater keeps videos as titles (`show`, `film`, `clip`) made of episodes. A work is one episode; its title is
the shelf it is on, and playlists may also hold it. Titles and playlists are in a realm: `mine` (the owner's) or
`organization`. Every entry acts for the account the turn acts as, which the receiver answers, and reaches what
that account may read and change. Ids are integers. Each answer has a text summary and the same data
as JSON.

## Entries

| Entry | Arguments | Answer |
|---|---|---|
| `theater_titles` | `realm` (default: both), `kind`, `query` (part of the name, any case) | `{items, more}`, each title `id`, `name`, `kind`, `realm`, `episodeCount`, `description`, `libraryId` |
| `theater_show` | `titleId`, or `episodeId` | a title with `episodes` (each `id`, `season`, `number`, `name`, `label`, `durationMs`, `position`, `available`); or an episode with `subtitles` (each `id`, `language`, `label`, `format`, `cueCount`) |
| `theater_file` | `path` (required), `titleId` or `title`, `realm` (default: `mine`), `name` (default: the file name), `label`, `share` (default: false) | the episode; with `share`, also `share` (its `url`, else `token`) |
| `theater_work_rename` | `episodeId`, `name` (both required), `label` | the episode |
| `theater_work_move` | `episodeId` (required), exactly one of `titleId` or `playlistId` | the episode (moved under the title) or the playlist |
| `theater_work_delete` | `episodeId` (required) | `{id}` |
| `theater_playlist_remove` | `playlistId`, `episodeId` (both required), `at` (default: the first place holding it) | the playlist |
| `theater_subtitle_add` | `episodeId`, `path` (both required), `language` (a tag like `en`; default: `und`), `label` | the subtitle |
| `theater_playlist_make` | `name` (required), `realm` (default: `mine`), `episodeIds` (default: none) | the playlist |
| `theater_playlist_add` | `playlistId`, `episodeIds` (both required), `at` (place from 0; default: the end) | the playlist |
| `theater_progress` | `playlistId`, or `titleId` | `items` (each `episodeId`, `durationMs`, `seconds`, `done`), `doneCount`, `next`, `nextSeconds` |
| `theater_burn` | `episodeId`, `subtitleId` (both required) | the burn: `id`, `episodeId`, `subtitleId`, `state` (`running`), `startedAt` |

A playlist is `id`, `realm`, `name`, `episodeIds` (in order), `durationMs`.

Notes:
- `theater_file`: `path` is an absolute file on this host; it is copied in. Name the title by `titleId`, or by
  `title`, its exact name in the realm; a new name makes a new `clip` title. With `"share": true`, send a room the
  link, not the file.
- A filed video or subtitle is read from a folder that is yours: your home, your own work folder, or a room you
  stand in. The receiver answers which folders those are for the turn the call runs in; no hand of the tool's own
  reaches beyond them. Name a file anywhere else and the call is refused `path-outside`, which names the folders
  that are yours and says nothing about the file itself; `ground-unknown` means the receiver answered no account or no folder of yours — the call ran
  outside a turn, or no unit could answer — so nothing was asked.
- `theater_work_rename` changes the name in place; nothing is filed again.
- `theater_work_move` deletes nothing: the file, subtitles, positions and playlists stay. Only filed and burned
  works move under another title; to remove a work use `theater_work_delete`.
- `theater_subtitle_add` takes `srt`, `ass`, `smi` or `vtt`.
- `theater_burn`: take `subtitleId` from the `subtitles` that `theater_show` with the same `episodeId` lists. The
  answer comes at once; the burned video is filed later as a `clip` under the same title, labelled `burned: ...`.

## Examples

```
bmo use bmo/theater_titles --json '{"query": "<part of a name>"}'
bmo use bmo/theater_show --json '{"titleId": <titleId>}'
bmo use bmo/theater_progress --json '{"titleId": <titleId>}'
bmo use bmo/theater_file --json '{"path": "/absolute/path/video.mp4", "title": "<title name>", "share": true}'
bmo use bmo/theater_work_rename --json '{"episodeId": <episodeId>, "name": "<name>", "label": "rev.2"}'
bmo use bmo/theater_show --json '{"episodeId": <episodeId>}'
bmo use bmo/theater_burn --json '{"episodeId": <episodeId>, "subtitleId": <subtitleId from that show>}'
```

## Refusals

An answer with `isError: true` is a refusal; its text says why, a service refusal ending with its code in
parentheses.

| Refusal | What to do |
|---|---|
| `<name> is required`, `titleId or ... names ...`, `exactly one of titleId or playlistId` | Pass the arguments the text names. |
| `No work ... stands at place ...` / `Playlist ... does not hold work ...` | Show the playlist's `episodeIds` and pass the right `at` or `episodeId`. |
| `not-a-file` | Pass an absolute path of a file that exists on this host. |
| `path-outside: the path is not one of the caller's own. It may stand in: ...` | The file stands outside the folders that are yours; file it from one of those named, or have its owner file it. |
| `ground-unknown: ...` | No unit answered whom the call acts for or which folders are yours; run the call inside a turn, with the receiver named in its environment or under the data root. |
| `not-a-video` | The file is no video; check the file. |
| `unknown-format` / `no-cues` | Use an `srt`, `ass`, `smi` or `vtt` file with cues. |
| `unknown-subtitle` | Take `subtitleId` from `theater_show` with that `episodeId`. |
| `unknown-episode` / `unknown-title` / `not-found` | Find the right id with `theater_titles` and `theater_show`. |
| `not-in-realm` | Keep the episode, title and playlist in one realm. |
| `conflict` | A library's work cannot be moved or deleted; tell the owner. |
| `forbidden` | The account the turn acts as may not change it; tell the owner. |
| `access-unchecked` | The account service could not be asked, so nothing was allowed; try again later or tell the owner. |
| address or token is set nowhere / could not be reached | The theater is down or not deployed; tell the owner and stop. |
