import type { Episode, Playlist, Title } from "../../shared/types";

// What the screens' test answers the relay from: one show of three episodes and one playlist in the reader's own
// realm, none with a poster or a watched position.

const MINUTE = 60_000;
const NOW = Date.UTC(2026, 10, 16, 12);

export const TITLE: Title = {
  id: 1,
  realm: "mine",
  name: "Long Show",
  kind: "show",
  description: "",
  labels: {},
  libraryId: 1,
  episodeCount: 3,
  hasPoster: false,
  posterWidth: null,
  posterHeight: null,
  creator: "viewer",
  createdAt: NOW,
  changedAt: NOW,
  addedAt: NOW
};

export const EPISODES: Episode[] = [1, 2, 3].map((number) => ({
  id: 1000 + number,
  titleId: TITLE.id,
  realm: "mine",
  kind: "episode",
  season: 1,
  number,
  name: `Chapter ${number}`,
  label: "",
  fileName: `Chapter ${number}.mp4`,
  mediaType: "video/mp4",
  byteCount: 9_000_000,
  durationMs: MINUTE,
  width: 1280,
  height: 720,
  videoCodec: "h264",
  audioCodec: "aac",
  available: true,
  hasPoster: false,
  posterWidth: null,
  posterHeight: null,
  subtitleCount: 0,
  burnedFrom: null,
  position: null,
  granted: false,
  creator: "viewer",
  createdAt: NOW,
  changedAt: NOW
}));

export const PLAYLIST: Playlist = { id: 1, realm: "mine", name: "Weekend", episodeIds: [EPISODES[0]!.id], durationMs: MINUTE, creator: "viewer", createdAt: NOW, changedAt: NOW };
