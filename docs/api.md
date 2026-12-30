# The boundary API

Every route bmo-theater answers, the events it publishes, the console face it serves, the tool entries it
places, the commands it runs and its settings. The wire format is the platform's (bmo-chat
`docs/conventions.md`): camelCase keys, times in epoch milliseconds, ids as signed 64-bit integers, a
failure a non-2xx status with `code` (kebab-case) and `error` (an English sentence), a list `{items, more}`.
`docs/openapi.json` is generated from the service's own types by `bmo-theater openapi`, and a test fails
where the committed document differs.

## Callers

The service listens on the loopback at the address its settings name (`[server] listen`, by convention
`127.0.0.1:13128`). Every route but the console face's own (「Console」) takes `Authorization: Bearer <token or
key>`, one of three:

- **The service token** (`[server] token`), any program's; the tool sends the tool host's key first and this
  token where that is refused. It names the account it acts for
  with the `Owner-Key` header, as the console does, and reaches nothing more than that account does; a member
  route called with no `Owner-Key` is refused 422 `no-account`. It files a video or a subtitle by path, only a
  file inside that account's own ground (「Libraries」).
- **The console credential** (`[console] token`), or the console's own key, with the `Owner-Key` the console sets on every call it
  relays, the signed-in account's key. A console call with no `Owner-Key` (or one longer than 200 characters)
  is 403 `forbidden`, but for the share reads, which take the credential alone (「Share links」). Where a face
  is served, its guard (「Console」) also asks the console's `Owner-Role` to be `member` or above, which every
  signed-in reader carries; the theater's own routes read no role, and a role is never grounds for anything.

- **A unit's own key**, any other bearer, which the account service answers for (`POST /callers/check`) on the
  relations the unit declares (`relations.toml`). The route's class is judged before the route: the share reads need
  `viewer` on `theater/link:*` and name no person; `/health` needs `viewer` on `theater/health:root`; the three
  `/links` reads need `viewer` on `theater/link-read:root`, asked of the key alone, the reader named in `Owner-Key`;
  every other route needs `viewer` for a `GET`
  or `HEAD` and `editor` for anything else on `theater/screen:*`. All but the share reads and the health name the
  account in `Owner-Key`. For all of these but `/links`, the check is asked twice, both holding: the unit's own line
  on the object, and, for the person, that the unit acts for them (`act_for` on `theater/user:<id>`) and they hold
  it. A path is filed by a key only where both hold `editor` on `theater/filing:path`, asked the same way. A key the
  account service does not know, one holding less, and a call naming no account id where one is needed are 403
  `forbidden`; a check it does not answer is 502 `access-unchecked`. The console's key, the one holding `editor` on
  `theater/console:root`, is taken by the console face as its credential is. What the account reaches is judged as
  for any caller. The unit's lines are declared to the account service (`PUT /relations/designed`) under its own
  key, the data root's `env/identity/theater.token`, each time it starts, asked again while the account service does
  not answer.

A missing token is 401 `unauthorized`; an empty token in the settings lets no caller in by it.
**A share token is never a bearer.** It is carried in the path of the share reads, which the console relays
for a reader with no sign-in.

## Realms

A realm is `mine` or `organization`. A route that makes a member takes `realm` in its body; a list takes it
in its query and, where none is given, answers both realms. In `mine` the member belongs to the calling
account; in `organization` to the organization, the account that made it (`creator`) owning it.

**Who reads and changes a member is the account service's answer alone** (「Calls the theater makes」). Each
library, title, playlist, subtitle and share link is an object there, `theater/<kind>:<id>` (a link's id the
token's bytes in lowercase hex); an episode stands as its title. As a member is made its owner is written:
the account in `mine`, the creator in `organization`, with the creator's company written as a `viewer` of an
`organization` member. A read asks `viewer` and a change `editor`, which the account service grants by its own
rules (an owner, an editor, a unit's relation for its people, the heads above an owner); the theater keeps no
rule of its own and no account is above them. A member the caller does not read is 404 `not-found`, as if it
did not stand; one it reads but does not change is 403 `forbidden`. Where the account service does not answer,
the call is refused 502 `access-unchecked` and nothing is allowed. A list holds only the rows the account
service names the caller a viewer of. Members made before this rule have their owners written as the service
starts (docs/design.md, 「Who reads and changes」).

## Lists

A list is ordered by id, oldest first, unless its route says otherwise, at most `limit` items (200 where none
is given, 1000 at most), from the item after the id `after` names in the list's own order (for a list newest
first, the older ones). `more` says whether anything stands past the last item.

## Health

| Method | Path | Does |
|---|---|---|
| GET | `/health` | `ready`, `reason` (null when ready), `version` |

The service is ready once it has reached its database and brought it to the schema it carries, and its file
root can be written. It answers not ready, naming why, where the file root cannot be written.

## Libraries

| Method | Path | Does |
|---|---|---|
| GET | `/libraries?realm=` | The libraries the caller reads — `{items, more}` |
| POST | `/libraries` | `path`, `realm`, `name?` — 201, the library, its first scan started |
| GET | `/libraries/{libraryId}` | One library |
| PATCH | `/libraries/{libraryId}` | `name` — 200 |
| DELETE | `/libraries/{libraryId}` | Removes it and every title, episode, subtitle, position and share link indexed from it; its folder's files stay — 204 |
| POST | `/libraries/{libraryId}/scans` | Starts a scan — 201, the scan; 200, the scan already running |
| GET | `/libraries/{libraryId}/scans` | Its scans, newest first — `{items, more}` |

A library is `id`, `realm`, `name`, `path`, `creator`, `createdAt`, `scannedAt` (the end of its last finished
scan, or null), `scanning` (whether a scan runs), `titleCount`, `episodeCount`. `path` is an absolute folder
the service can read, outside its file root; anything else is 422 `not-a-folder`. A realm already holding a
library at the same path is 409 `conflict`. `name` is the library's own title's name (docs/design.md,
「Libraries and scans」); where none is given, the show name most of its own folder's files share, else the
folder's name. Any account registers one, in either realm, of a folder inside its own ground, as the receiver
answers it (「Calls the theater makes」): its home, the work folder of every agent it owns and the folders of the
rooms it stands in; a folder outside it is 403 `forbidden`, naming the folders of that ground. Changing, scanning and deleting a library is its editors'; a scan reads the folder only
while it still stands inside its owner's ground. A library's titles are owned as the library is.

A scan is `id`, `libraryId`, `state` (`running`, `finished` or `failed`), `foundCount` (video files found),
`addedCount` (episodes added), `changedCount` (episodes read again), `missingCount` (episodes whose file is
gone), `error` (why it failed, or null), `startedAt`, `endedAt` (null while it runs). A scan is told by
`scan.running` as it starts and `scan.finished` or `scan.failed` as it ends; every title and episode it adds
or changes by its own events.

## Titles

| Method | Path | Does |
|---|---|---|
| GET | `/titles?realm=&kind=&libraryId=&q=&order=` | The titles the caller reads; `q` matches a part of the name, in any letter case; in the order `order` names — `{items, more}` |
| POST | `/titles` | `realm`, `name`, `kind?` (`clip` where none), `description?`, `labels?` — 201 |
| GET | `/titles/{titleId}` | One title |
| PATCH | `/titles/{titleId}` | `name`, `kind`, `description`, `labels` — 200 |
| DELETE | `/titles/{titleId}` | A library's title is retired, its files left; any other is removed with its filed files — 204 |
| GET | `/titles/{titleId}/poster` | The poster of its first episode that has one, `image/jpeg`; 404 `not-found` where none has |
| GET | `/titles/{titleId}/episodes` | Its episodes in order (season, then episode, then name; numberless last) — `{items, more}`, `more` false |
| POST | `/titles/{titleId}/episodes` | Files a video as a `clip` episode — 201 |
| GET | `/titles/{titleId}/progress` | The viewer's progress through its episodes (「Positions and progress」) |

A title is `id`, `realm`, `name`, `kind` (`show`, `film` or `clip`), `description` (may be empty), `labels`
(an object of strings), `libraryId` (null for a title made by hand), `episodeCount`, `hasPoster`, `creator`,
`createdAt`, `changedAt`, `addedAt` (the latest of its own `createdAt` and every episode's under it), and
`posterWidth` and `posterHeight` (the pixel size of the poster `GET /titles/{titleId}/poster` answers, each
null where it has none or its size is not read yet). A blank name or one of more than one line is 400
`bad-request`. A retired title is not found by any route.

The list's `order` is one of:

- `id`, where none is given: by id, oldest first, as every list.
- `added`: by `addedAt`, the latest first, a tie by id, the newest first.
- `name`: by name with its letter case folded, in the order of its characters' code points, so names in one
  script stand together; a tie by id, oldest first.
- `watched`: by the moment the caller last set a position in one of its episodes, the latest first; a title
  the caller never watched follows, by `addedAt`, the latest first.

`after` names the id of the title the page goes on after, in that order. Any other `order` is 400
`bad-request`. A call naming no account is 422 `no-account`.

**Filing a video** takes one of two bodies:

- `multipart/form-data`: the part `file`, the video's bytes under its file name, and the optional text parts
  `name`, `label`, `season` and `number`. The bytes are written into the file root as they arrive; no ceiling
  is set on their size.
- JSON `{path, name?, label?, season?, number?}`: `path` an absolute file the service can read on its own
  host, which it copies into the file root. The service token, or a unit's key holding `theater/filing:path`
  (「Callers」), files by path, for the account its `Owner-Key` names, and only a file inside that account's own
  ground, as the receiver answers it; a path beyond it, or a console call, is refused 403 `forbidden`.

The episode takes the file's name, its media type by its extension and its size, is read with ffprobe and
given a poster frame. `name` defaults to the file's name without its extension. A file whose extension is
not a video's (docs/design.md, 「Libraries and scans」), or that ffprobe finds no video stream in, is 422
`not-a-video`, and nothing is kept of it.

## Episodes

| Method | Path | Does |
|---|---|---|
| GET | `/episodes/{episodeId}` | One episode |
| PATCH | `/episodes/{episodeId}` | `name`, `label`, `season`, `number`, `titleId` — 200 |
| DELETE | `/episodes/{episodeId}` | Removes a `clip` episode and its file — 204; a library's episode is 409 `conflict` |
| GET | `/episodes/{episodeId}/stream` | The file (「Streams」) |
| GET | `/episodes/{episodeId}/poster` | Its poster frame, `image/jpeg`; 404 `not-found` where it has none |

An episode is `id`, `titleId`, `realm`, `kind` (`episode` or `clip`), `season`, `number` (each null where it
has none), `name`, `label` (may be empty), `fileName`, `mediaType`, `byteCount`, `durationMs`, `width`,
`height`, `videoCodec`, `audioCodec` (each null where ffprobe gave none), `available` (whether its file is on
disk), `hasPoster`, `subtitleCount`, `burnedFrom` (for a burned clip, `{episodeId, subtitleId}`; null
otherwise), `position` (the caller's position in it, as 「Positions and progress」 answers one, or null where
the caller has none or names no account), `granted` (true where the caller reads it by a grant alone, false
otherwise), `posterWidth` and `posterHeight` (its poster frame's pixel size, each null where it has none or its
size is not read yet), `creator`, `createdAt`, `changedAt`. An episode's changes are made by the editors of its
title, and filing one under a title is theirs too.

`titleId` moves a `clip` episode under another title of its realm and answers it under the new title. The
caller changes both the episode's title and the title it joins, so a caller without the right is 403
`forbidden`; a title it does not read is 422 `unknown-title`, and a title of the other realm is 422
`not-in-realm`. A library's episode is 409 `conflict`, since the title follows its file. A move keeps the
episode, its file, its subtitles, its burns, its positions and every playlist it stands in, and deletes
nothing.

## Streams

`GET /episodes/{episodeId}/stream` and the share read `GET /shares/{token}/episodes/{episodeId}/stream` answer
the episode's file as it stands, nothing transcoded:

- `Content-Type` the media type by the file's extension; `Accept-Ranges: bytes`; `ETag` a strong tag made of
  the file's size and modification time; `Cache-Control: private, no-cache`.
- With no `Range`, 200 and the whole file. With `Range: bytes=<first>-<last>`, `bytes=<first>-` or
  `bytes=-<suffix>`, 206 and that stretch, with `Content-Range`. A range starting past the end is 416, with
  `Content-Range: bytes */<size>`. A header naming several ranges is answered with the first. A `Range` whose
  `If-Range` names another tag is answered 200 whole.
- `If-None-Match` naming the current tag is 304.
- `HEAD` answers the same headers with no body.
- A file no longer on disk is 404 `not-found`, and its episode is marked unavailable.

## Subtitles

| Method | Path | Does |
|---|---|---|
| GET | `/episodes/{episodeId}/subtitles` | The episode's subtitles, oldest first — `{items, more}`, `more` false |
| POST | `/episodes/{episodeId}/subtitles` | Adds one — 201 |
| GET | `/subtitles/{subtitleId}` | One subtitle |
| GET | `/subtitles/{subtitleId}.vtt` | Its WebVTT, `text/vtt; charset=utf-8` |
| GET | `/subtitles/{subtitleId}/original` | The file as it was given, under its name |
| DELETE | `/subtitles/{subtitleId}` | Removes it and its files — 204 |

A subtitle is `id`, `episodeId`, `language` (a language tag, `und` where none is given), `label` (may be
empty), `format` (`srt`, `ass`, `smi` or `vtt`), `fileName`, `cueCount`, `creator`, `createdAt`.

Adding one takes `multipart/form-data` (the part `file`, the subtitle under its file name, and the optional
text parts `language`, `label` and `format`) or JSON `{path, language?, label?, format?}`, `path` a file the
service can read on its own host inside the acting account's own ground (the service token, or a unit's key
holding `theater/filing:path`; beyond it
403 `forbidden`). `format` defaults to the file's extension. A
format outside the four is 422 `unknown-format`; a file that converts to no cue is 422 `no-cues`. Every account
that reads the episode adds subtitles to it, owning what it adds; deleting one is its editors' and the title's.

How each format converts is docs/design.md, 「Playing」. The cues are written in WebVTT's own text form: each
cue's start and end, then its lines; an SRT's and a WebVTT's markup is kept where WebVTT knows it (`b`, `i`,
`u`) and dropped elsewhere; a SAMI's and an ASS's lines are plain text.

## Burns

| Method | Path | Does |
|---|---|---|
| POST | `/episodes/{episodeId}/burns` | `subtitleId` — 201, the burn, running |
| GET | `/episodes/{episodeId}/burns` | The episode's burns, newest first — `{items, more}` |
| GET | `/burns/{burnId}` | One burn |

A burn is `id`, `episodeId`, `subtitleId`, `state` (`running`, `finished` or `failed`), `clipId` (the episode
it filed, once finished), `error` (why it failed, or null), `creator`, `startedAt`, `endedAt`. A subtitle of
another episode is 422 `unknown-subtitle`. The title's editors burn it, since the burn files a clip under it. The burn runs in the
background with no clock bound (「Calls the theater makes」); once ffmpeg ends well the output is filed under
the same title as a `clip` episode named as the source episode, its label `burned: <the subtitle's label or
language>`, its `burnedFrom` naming both. It is told by `burn.running`, then `burn.finished` with the clip's
`episode.created`, or `burn.failed`. A burn running when the service stops is failed as the service starts
again.

## Playlists

| Method | Path | Does |
|---|---|---|
| GET | `/playlists?realm=` | The playlists the caller reads — `{items, more}` |
| POST | `/playlists` | `realm`, `name`, `episodeIds?` — 201 |
| GET | `/playlists/{playlistId}` | One playlist |
| PATCH | `/playlists/{playlistId}` | `name`; `episodeIds`, the whole order in place of the one standing — 200 |
| DELETE | `/playlists/{playlistId}` | 204 |
| POST | `/playlists/{playlistId}/items` | `episodeIds`, `at?` (the place the first goes, from 0; the end where none) — 201, the playlist |
| GET | `/playlists/{playlistId}/progress` | The viewer's progress (「Positions and progress」) |

A playlist is `id`, `realm`, `name`, `episodeIds` (in order), `durationMs` (the sum of its episodes'),
`creator`, `createdAt`, `changedAt`. An episode the caller does not read is 422 `unknown-episode`; one the
playlist's readers would not all read (a `mine` episode in an `organization` playlist, or another account's)
is 422 `not-in-realm`. An episode deleted leaves every playlist it stood in.

## Positions and progress

| Method | Path | Does |
|---|---|---|
| GET | `/episodes/{episodeId}/position` | The caller's position in it; 404 `not-found` where it has none |
| PUT | `/episodes/{episodeId}/position` | `seconds`, `done?` — 200, the position |

A position is `episodeId`, `seconds` (a number, 0 or more), `done`, `updatedAt` and `setAside` (whether the
viewer set it aside from continue watching). A PUT sets `seconds` and takes `setAside` back to false; `done`
becomes true once `seconds` reaches nine tenths of the episode's duration, or where the body says `done`, and
stays true until a body says `done: false`. A position is the calling account's own; a call naming no
account is 422 `no-account`. Every account that reads the episode keeps one.

A progress, of a playlist or of a title, is `items`, each `episodeId`, `durationMs`, `seconds` (0 where the
viewer has no position), `done`; `doneCount`; `next`, the episode to watch next as docs/design.md
「Playing」 states, or null where every one is done or there is none; and `nextSeconds`, the seconds to start
`next` from (0 for an episode done or never played); `upNext`, the episode to go on with as docs/design.md
「Playing」 states, or null where there is none, and `upNextSeconds`, the seconds to start it from, read the same
way (a playlist's are its `next` and `nextSeconds`). A playlist naming one episode twice answers it twice.

## Continue watching and next up

| Method | Path | Does |
|---|---|---|
| GET | `/watching?realm=` | The caller's continue watching (docs/design.md, 「Playing」): the episodes it has started and not finished nor set aside, each as `GET /episodes/{episodeId}` answers it with its `position`, the one whose position was set last first — `{items, more}` |
| DELETE | `/watching/{episodeId}` | Sets the caller's position in the episode aside — 204; its position stays, and it leaves the list until the position is set again |
| GET | `/next-up?realm=` | The caller's next up (docs/design.md, 「Playing」): for each show of the realm the caller set a position in within the last thirty days, its `upNext` where that episode is not started, as `GET /episodes/{episodeId}` answers it, the show last played first — `{items, more}` |

Both lists read the realm as the titles list does, answer only episodes of titles the caller reads (an episode
watched by a grant alone stands in neither), and take `after` as the id of the episode the page goes on after in
their own order. A call naming no account is 422 `no-account`. Setting aside an episode the caller has no
position in is 404 `not-found`; it publishes `position.changed` with the position as it now stands.

## Share links

| Method | Path | Does |
|---|---|---|
| GET | `/shares?episodeId=&playlistId=` | The live links of the members the caller reads — `{items, more}` |
| POST | `/shares` | `episodeId` or `playlistId`, `expiresAt?` — 201, the link; 200, the live link already standing |
| GET | `/shares/{token}` | The link |
| DELETE | `/shares/{token}` | Ends it — 204 |

A link is `token` (32 letters and digits), `episodeId` or `playlistId` (the other null), `url` (the share
address the settings name, a `/` and the token; null where none is named), `creator`, `createdAt`,
`expiresAt` (null for a link with no end). Every account that reads the member makes a link to it, owning the
link; ending one is the link's editors' and the member's. Naming both members or neither is 400 `bad-request`; an
`expiresAt` not in the future is 400 `bad-request`.

The **share reads** open, to whoever holds a live token, what it opens and nothing else. They take either
token or a unit's key holding `theater/link:*`, with no `Owner-Key`, since the console relays them for a reader
with no sign-in, and are answered the same whoever asks. A link opens only while its relation stands: the
theater writes `(link:<sha256 of the token>, viewer, theater/link:<sha256>)` in the account service as the link
is made, ending where the link ends, writes it at the first opening of a link made before it did, and removes it
as the link is ended; a link whose relation was taken away there is 404 `not-found`, and a relation the account
service does not take or answer is 502 `access-unchecked`.

| Method | Path | Does |
|---|---|---|
| GET | `/shares/{token}` | The link |
| GET | `/shares/{token}/head` | `language?` — the share head (bmo-ui's `docs/console-bundles.md`, 「Share pages」) |
| GET | `/shares/{token}/playlist` | A playlist link's playlist; 404 `not-found` for an episode link |
| GET | `/shares/{token}/episodes` | The episodes it opens, in the playlist's order — `{items, more}`, `more` false |
| GET | `/shares/{token}/episodes/{episodeId}/stream` | The episode's stream (「Streams」) |
| GET | `/shares/{token}/episodes/{episodeId}/poster` | The episode's poster |
| GET | `/shares/{token}/episodes/{episodeId}/subtitles` | The episode's subtitles — `{items, more}`, `more` false |
| GET | `/shares/{token}/subtitles/{subtitleId}.vtt` | A subtitle of an episode it opens, as WebVTT |

An episode or a subtitle the link does not open is 404 `not-found`, as is a token that names no link. A link
whose `expiresAt` has passed is 410 `gone`, and is removed by the first read that finds it so. An episode in a
share read carries no `position`.

The share head is `title` (the episode's name led by its title's, or the playlist's name), `url` (the link's),
`type` (`video.episode` for a show's episode, `video.movie` for any other episode, `video.other` for a
playlist), `image` (the poster's share read, where the episode or the playlist's first episode has a poster),
`description` (the title's description where it has one), `locale` and `siteName`, the bundle's words
`theater.share.locale` and `theater.share.siteName` in the asked language, looked up by the tag as asked,
then by its primary subtag, `zh` answered by `zh-CN` (English where it holds none of it; `en_US` and
`Theater` where no face is served). A link has no public address where the settings name no share address,
so its head is then 404 `not-found` and a console writes no head for it.

## Grants

| Method | Path | Does |
|---|---|---|
| GET | `/episodes/{episodeId}/grants` | Who the episode is granted to, oldest first — `{items, more}`, `more` false |
| POST | `/episodes/{episodeId}/grants` | `users`, `permission?` — 200, every grant of the episode as the GET answers them |
| PUT | `/episodes/{episodeId}/grants/{user}` | `permission` — 200, the grant |
| DELETE | `/episodes/{episodeId}/grants/{user}` | Ends it — 204 |

A grant is `user` (the account's id, as the console's `Owner-Key` carries it), `permission` (`read` or
`edit`), `grantor` (the account that granted it) and `grantedAt`. It is written in the account service as the
account's `viewer` (`read`) or `editor` (`edit`) relation on the episode's own object, `theater/episode:<id>`,
and that relation alone is what it opens. The rule is docs/design.md, 「Grants」.

- **Who calls:** the title's editors (「Realms」); any other reader is 403 `forbidden`, and a caller who does
  not read the episode is 404 `not-found`, a grant giving no reach to these routes.
- **Granting:** `users` is one or more account ids; none, an empty one or one that is no account's id is 400
  `bad-request`. `permission` is `read` where none is given. An account already granted takes the
  permission given; the account the episode belongs to in `mine` is passed over.
- **Changing and ending:** an account the episode is not granted to is 404 `not-found`.
- **What it opens:** to a call whose `Owner-Key` is the grant's account, `GET /episodes/{episodeId}`,
  its `stream` and `poster`, `GET` and `PUT` of its `position`, `GET /episodes/{episodeId}/subtitles`, and
  `GET /subtitles/{subtitleId}`, its `.vtt` and its `original` for a subtitle of the episode, each answered as
  it is to the owner. Every other route answers that account as it answers anyone outside the realm.
- **Events:** a grant publishes none; the share dialog reads the grants afresh each time it opens.

## Events the theater publishes

`GET /events` is a server-sent stream in the platform's shape (`after` or `Last-Event-ID`, `kinds`; the same
events as a page to `Accept: application/json`, with `after` and `limit` from 1 to 500, 50 where none is
given). Each event's `data` is the member as its GET answers it (an episode with no `position`), or `{id}`
for a `deleted` one (`{token}` for a link):

| Kind | When |
|---|---|
| `library.created`, `library.changed`, `library.deleted` | a library registered, renamed, removed |
| `scan.running`, `scan.finished`, `scan.failed` | a scan started and ended |
| `title.created`, `title.changed`, `title.deleted` | a title made, changed, deleted or retired |
| `episode.created`, `episode.changed`, `episode.deleted` | an episode filed or indexed, changed (a scan finding it gone or back among them), deleted |
| `subtitle.created`, `subtitle.deleted` | a subtitle added, removed |
| `playlist.created`, `playlist.changed`, `playlist.deleted` | a playlist made, changed (its items among it), deleted |
| `position.changed` | the viewer's position set, or set aside |
| `burn.running`, `burn.finished`, `burn.failed` | a burn started and ended |
| `share.created`, `share.deleted` | a link made, ended |

A move publishes `episode.changed` with the work under its new title, and `title.changed` for the title it
left and the one it joined.

A reader is given the events of the members the account service names it a viewer of, and its own positions;
a reader naming no account is 422 `no-account`. The service keeps the events since it started, at most the
last 1000, numbered upward from its start's moment in milliseconds times 1000; a resume from before them is
410 `gone`. A comment line keeps the stream open every fifteen seconds.

## Linked titles

The theater attaches as bmo-app-sdk's `docs/attach.md` states: it offers the one kind `title` and answers the
three reads under `/links`, each taking the service token or a unit's key and the reader's account in
`Owner-Key`, and each judged as that reader's own console call would be: the titles the account service names
the reader a viewer of, and nothing else. A console call is refused 403. A title's reference is its id as text.

| Method | Path | Does |
|---|---|---|
| GET | `/links/find?kind=&q=&limit=` | The reader's titles whose names hold `q`, in any letter case, the newest made first — `items`, each `ref`, `title` and `summary`; at most 50, 20 where no limit is given |
| POST | `/links/resolve` | For `refs`, each `ref` with `state`: `ok` with `title`, `icon`, `summary`, `changedAt` and `path`, the title's page; or `refused` where the reader reads no title of that id, so another's is not told |
| GET | `/links/read?ref=` | 422 `no-text` for a title the reader reads, which holds videos and no text; 404 `not-found` for one they do not |

## Console

The theater brings a console screen by bmo-ui's console plugin contract (bmo-ui `docs/console-bundles.md`),
which states the manifest, how the module, the stylesheet and the words are addressed and guarded, and the
share pages. It serves that face through bmo-chat's `bmo-console-face` (bmo-chat `docs/console-face.md`),
which answers the manifest, the bundle's files and their guard, and lays the screens' guard over the theater's
own routes; this section names only what the theater hands it.

- **The declaration**, the manifest fields the theater decides: `name` `theater`, `title` `theater.title`,
  `icon` `i-material-symbols-theaters-outline`, `screenPath` `/theater`, `serviceName` `theater`, `apiPrefix`
  `/`, `role` `member`, `ownerKey` true, `events` true, `websocket` false, `shareReads` every share read of
  「Share links」 written as its pattern (the WebVTT read as `/shares/{token}/subtitles/{subtitleFile}`), and
  `shareHead` `/shares/{token}/head`.
- **The bundle's built folder** (`[console] folder`), as `bun run bundle` writes it with bmo-ui's bundle
  build: the module `bundle.js`, the stylesheet `bundle.css`, the words `words.json` and the layer the bundle
  was built on.
- **The console credential** (`[console] token`).
- **The screens' routes:** every route but the health, under the screens' guard.

Where the settings name no console credential, or the folder does not make a face the crate accepts, the
service says why as it starts and serves no face: its manifest and its files are answered 404 `no-route`, the
console leaves the theater out, and the theater's other routes are answered as ever.

The words are one tree to a locale, `en`, `ko`, `ja` and `zh-CN`, each holding the same keys; they carry,
beside the screens' own, `theater.title` (the sidebar's name) and `theater.share.locale` and
`theater.share.siteName` for the share head.

## The tool

Placed on the tool host by the deployment (`bmo-pocket put --service theater --placed --allow room.tools
tools/theater/.placed`), namespace `bmo`, capability `room.tools`, each entry's input and output schema in
`docs/openapi.json` under `x-tools`:

| Entry | Calls | Does |
|---|---|---|
| `theater_titles` | `GET /titles` | Finds titles by realm, kind and a part of the name |
| `theater_show` | `GET /titles/{titleId}` and its episodes, or `GET /episodes/{episodeId}` and its subtitles | A title with its episodes, or an episode with its subtitles |
| `theater_file` | `POST /titles` where the title is new, `POST /titles/{titleId}/episodes` by path, `POST /shares` where asked | Files a local video under a title, made as a `clip` title where the name is new; with `share`, answers a link |
| `theater_work_rename` | `PATCH /episodes/{episodeId}` | Renames a work, without uploading it again |
| `theater_work_move` | `PATCH /episodes/{episodeId}` with `titleId`, or `POST /playlists/{playlistId}/items` | Moves a work to another title or into a playlist; nothing is deleted |
| `theater_work_delete` | `DELETE /episodes/{episodeId}` | Deletes a filed or burned work and its file; a library's work is 409 `conflict` |
| `theater_playlist_remove` | `GET /playlists/{playlistId}` and `PATCH /playlists/{playlistId}` | Takes a work out of a playlist, leaving the work and the playlist standing |
| `theater_subtitle_add` | `POST /episodes/{episodeId}/subtitles` by path | Adds a local subtitle file to an episode |
| `theater_playlist_make` | `POST /playlists` | Makes a playlist |
| `theater_playlist_add` | `POST /playlists/{playlistId}/items` | Adds episodes to a playlist |
| `theater_progress` | `GET /playlists/{playlistId}/progress` or `GET /titles/{titleId}/progress` | How far the owner has come, and what is next |
| `theater_burn` | `POST /episodes/{episodeId}/burns` | Burns a subtitle into an episode, answered at once; the clip is filed when the burn ends |

A work is one episode, the video the theater keeps; its title is the shelf it stands on. A move changes
where it stands or which playlists hold it, never whether it stands: deleting a work is its own entry, and
the service's realm rule decides who may change or delete it.

The tool reaches the service at the address of `env/theater.env` under the data root (`THEATER_ADDRESS`,
`THEATER_TOKEN`; the same names in the call's environment come first), which the deployment writes before the flip
with `bmo-theater tool-env` from the settings. It calls the service and the receiver under the tool host's key
(`env/identity/agency.token`), and makes a call refused with 401 or 403 once more under the service token or the
receiver's; where no key stands the token alone is sent.

- **Every call acts for the account the receiver answers for the turn**, sent as its `Owner-Key`, so it
  reaches what that account reaches and nothing more (「Realms」). The receiver is asked once a call, for the
  turn's supervisor, at `GET /acting-account?supervisor=`; it answers the `account` and the `folders` that are
  that account's own (bmo-receiver's `docs/room-files.md`, 「Tools that take a path」). A call that names no
  supervisor, finds no receiver, or is answered no account is refused `ground-unknown`, and nothing is asked of
  the service.
- **A path a filing names is opened beneath those folders** by the base library's one opening, so nothing
  outward is followed and a link laid inside a folder leads nowhere out, and what the entry hands the service
  is the place that opened file stands at. A path beyond them is refused `path-outside: the path is not one of
  the caller's own` followed by the folders that are, which says nothing of whether the file stands; an answer holding no folder refuses a
  filing `ground-unknown`. No hand of the tool's own reaches further.
- **The receiver is read from the call's own record first**, then the environment the host handed, then
  `env/receiver.env` under the data root (`RECEIVER_ADDRESS`, `RECEIVER_TOKEN`) — the order the data root itself
  is read in.

## Calls the theater makes

The theater calls two other units, each on the road bmo-app-transport gives a unit standing on this machine
and with no clock bound; a call either does not answer is refused 502 `access-unchecked`. Each call goes under the
theater's own key first (`env/identity/theater.token`): in `Caller-Key` beside the token at the account service,
as the bearer at the receiver. A call refused with 401 or 403 is made once more under the token alone, which the
journal says once for each address; where no key stands the token alone is sent. The declaration of its relations
(「Callers」) is made under the key alone.

- **The account service** (bmo-web), its address and token `WEB_ADDRESS` and `WEB_TOKEN` of the process's
  environment, else of the data root's `env/web.env`, the start stopping with the missing name where either stands
  in neither: `POST /relations/check` and `/relations/checks` to judge a call, `POST /callers/check` to judge a
  unit's key, `PUT` and `DELETE /relations` to write and take back an owner, a grant or a share link's relation,
  `PUT /relations/designed` to declare its own, `PUT /attachments` to state at each start what it offers to be
  linked (bmo-app-sdk's `docs/attach.md`), and `GET /users/{id}/unit` for the company an account stands in.
- **The receiver** (bmo-receiver), its address and token `[receiver] address` and `token`, else `RECEIVER_ADDRESS`
  and `RECEIVER_TOKEN` of the data root's `env/receiver.env`, read at the start, which stops with the missing name
  where either stands in neither: `GET /accounts/{account}/ground`, the folders that are an account's own, which a
  library's folder and a file filed by path must stand inside. A refusal names the first five of them that stand
  and counts the rest; a scan refused to another than the library's owner names none.
  An env file that stands and does not read stops the start naming the file; one that does not stand names nothing.
  An answer of a success whose body is no JSON is refused 502 `access-unchecked` like one that does not answer.

It runs two commands, each named by the settings (`[media] ffprobe` and
`[media] ffmpeg`), each waited on however long it takes:

| What | Command |
|---|---|
| what a file holds | `ffprobe -v error -print_format json -show_format -show_streams <file>` |
| a poster frame | `ffmpeg -nostdin -v error -ss <a tenth of the duration> -i <file> -frames:v 1 -vf scale=640:-2 -q:v 3 -y <poster>.jpg` |
| a poster's size | `ffprobe -v error -print_format json -show_streams <poster>.jpg`, its first stream's width and height |
| a burn | `ffmpeg -nostdin -v error -i <file> -vf subtitles=<subtitle> -c:v libx264 -preset veryfast -crf 20 -c:a copy -movflags +faststart -y output.mp4`, run in the burn's work folder, the subtitle the ASS original or the WebVTT written there in UTF-8 |

A poster that fails leaves the episode without one; a probe that fails leaves its fields null for a library's
file and refuses a filed one (`not-a-video`).

## Codes

Beside the common codes of bmo-chat's `docs/conventions.md` (`bad-request`, `unauthorized`, `forbidden`,
`no-route`, `not-found`, `conflict`, `gone`, `failed`), the theater answers `access-unchecked`, 502, where a
standing the account service or a ground the receiver answers could not be read, so nothing is allowed; and
these, each answered 422:

| Code | When |
|---|---|
| `no-account` | a member route, a list or a position on a call that names no account |
| `no-text` | a linked read of a title, which holds videos and no text |
| `not-a-folder` | a library's path that is not an absolute folder the service reads, or one inside its file root |
| `not-a-video` | a filed file whose extension is no video's or in which ffprobe finds no video |
| `not-a-file` | a path given to file or to add that is not an absolute file the service reads |
| `unknown-format` | a subtitle format outside `srt`, `ass`, `smi` and `vtt` |
| `no-cues` | a subtitle that converts to no cue |
| `unknown-subtitle` | a burn naming a subtitle that is not the episode's |
| `unknown-episode` | a playlist naming an episode the caller does not read |
| `unknown-title` | a move naming a title the caller does not read |
| `not-in-realm` | a playlist naming an episode its readers would not all read, or a move naming a title of the other realm |

## Commands

- `bmo-theater serve` brings the database to its schema, fails the scans and burns a stop cut short, and
  answers the routes until it is told to stop; behind them it reads the size of every poster kept before its
  size was read, with ffprobe, one at a time, and writes the owner of every member whose relations are not yet
  written (docs/design.md, 「Who reads and changes」).
- `bmo-theater migrate` brings the database the settings name to the schema the binary carries, and ends.
- `bmo-theater health` ends 0 where the service its settings name answers ready.
- `bmo-theater openapi` prints the OpenAPI document, which `docs/openapi.json` holds.
- `bmo-theater tool-env` writes the data root's `env/theater.env`, where the tool finds the service.
- `bmo-theater console-reach` prints how a console reaches the service, one JSON object of `address` (the
  service's base address), `consoleToken` and `token`, for a deployment's console probe (bmo-testbed
  `docs/declaration.md`, `[deploy.console]`).

## Settings

The settings are read at start in layers, each overriding the one before: the defaults built into the binary
(the repository's `settings.toml`); then `settings.toml` and `settings.local.toml` in the settings folder,
the one `BMO_THEATER_SETTINGS` names, else the folder above the one holding the binary (a deployment's root,
where `settings.local.toml` links to the data root's `env/theater.toml`); then `BMO_THEATER_<TABLE>__<KEY>` in
the environment.

| Table | Key | What it is |
|---|---|---|
| `server` | `listen` | where the service answers, `host:port` |
| `server` | `token` | the service token; an empty one lets no caller in by it |
| `server` | `data_root` | the data root under which `tool-env` writes `env/theater.env`; where empty, `~/.local/share/bmo/data`, and no home stops the start |
| `console` | `token` | the console credential; empty, the console reaches nothing |
| `console` | `folder` | the console bundle's built folder (`client/dist` where none is set; a relative one read from where the process starts) |
| `database` | `url` | the PostgreSQL database the theater's tables stand in |
| `files` | `root` | the file root (docs/design.md, 「The file root」); made where it does not stand |
| `media` | `ffmpeg`, `ffprobe` | the commands run (「Calls the theater makes」) |
| `share` | `address` | the address a link's `url` stands under, the console's share screen; empty, a link has no `url` and no share head |
| `receiver` | `address`, `token` | the receiver's address and token, asked for an account's own ground; empty, read from the data root's `env/receiver.env` |
