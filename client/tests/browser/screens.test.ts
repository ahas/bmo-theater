import { afterAll, beforeAll, describe, expect, test } from "bun:test";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { chromium } from "playwright-core";

import { POSTERS, made, ordered, progressOf } from "./fixtures";
import { PACKS, word } from "../words";

import type { Browser, BrowserContext, Locator, Page, Route } from "playwright-core";
import type { Server } from "bun";
import type { PosterName } from "./fixtures";

// The theater's screens (`docs/design.md`, 「The console」) stood up in a Nuxt host of their own (`host/`) and driven by
// a real Chromium at a desktop's width and a phone's, in the light and the dark mode, over a realm shaped like the
// libraries the theater serves (`fixtures.ts`): the library's rows, a row in full, a show's page on a season, on its
// specials and on its extras, a clip's page, the player offering the next episode, the organization's empty realm,
// and a playlist; and the selects of a row's order, a show's seasons, the playlist an episode goes into and the
// title a video is filed under, opened.
// The host is generated once before the tests and served from its files, so no page waits on a development server
// compiling it, and a file is answered by the range the player asks for, so the video seeks near its end.
// The test answers the relay itself; the posters and the one video every episode streams are drawn
// with ffmpeg into the host's public folder under the client's packages. Where `THEATER_SHOTS` names a folder, each state is kept there as
// `<width>-<scheme>-<state>.png`; where `THEATER_COMMON_WORDS` names a JSON file of the layer's `common` words, the
// host shows them, and their keys otherwise. Skipped where the browser build or ffmpeg is not on the machine.

// The host's generation included, which a slower machine takes minutes over.
const HOOK_MS = 600_000;
const TEST_MS = 120_000;
const CLIENT = new URL("../../", import.meta.url).pathname;
const HOST = join(CLIENT, "tests/browser/host");
// What the test draws for the host, under the client's packages where the host's build stands.
const CACHE = join(CLIENT, "node_modules/.cache/theater-host");
const MEDIA = join(CACHE, "public/media");
const GENERATED = join(CACHE, ".output/public");
// The video every episode streams: long enough that the player offers the next one before its end.
const VIDEO_SECONDS = 601;

const WIDTHS = [
  { name: "1280", width: 1280, height: 800, touch: false },
  { name: "360", width: 360, height: 780, touch: true }
] as const;
const SCHEMES = ["light", "dark"] as const;

function browserReady(): boolean {
  try {
    return existsSync(chromium.executablePath()) && Bun.which("ffmpeg") !== null;
  } catch {
    return false;
  }
}

const ready = browserReady();

let server: Server | null = null;
let origin = "";
let browser: Browser;
const shots = process.env.THEATER_SHOTS ?? mkdtempSync(join(tmpdir(), "theater-shots-"));

function ffmpeg(args: string[]): void {
  const ran = Bun.spawnSync(["ffmpeg", "-nostdin", "-v", "error", "-y", ...args]);

  if (ran.exitCode !== 0) throw new Error(`ffmpeg failed: ${ran.stderr.toString()}`);
}

// The posters at their own sizes, each a picture of its own, and the one video.
function drawMedia(): void {
  mkdirSync(MEDIA, { recursive: true });

  const sources: Record<PosterName, string> = { wide: "testsrc2", bars: "smptehdbars", square: "mandelbrot" };

  for (const [name, poster] of Object.entries(POSTERS)) {
    const path = join(MEDIA, poster.file);

    if (!existsSync(path)) ffmpeg(["-f", "lavfi", "-i", `${sources[name as PosterName]}=size=${poster.width}x${poster.height}`, "-frames:v", "1", path]);
  }

  const video = join(MEDIA, "video.mp4");

  if (!existsSync(video))
    ffmpeg(["-f", "lavfi", "-i", "testsrc2=size=320x180:rate=2", "-f", "lavfi", "-i", "anullsrc=r=22050:cl=mono", "-t", String(VIDEO_SECONDS), "-c:v", "libx264", "-preset", "ultrafast", "-c:a", "aac", "-b:a", "16k", "-shortest", "-movflags", "+faststart", video]);
}

// A file the host's generation wrote, and the app's shell for any other path, which its router then reads.
async function served(request: Request): Promise<Response> {
  const file = Bun.file(join(GENERATED, decodeURIComponent(new URL(request.url).pathname)));

  return new Response((await file.exists()) ? file : Bun.file(join(GENERATED, "200.html")));
}

beforeAll(async () => {
  if (!ready) return;

  drawMedia();
  mkdirSync(shots, { recursive: true });

  const words = process.env.THEATER_COMMON_WORDS;

  writeFileSync(join(CACHE, "common.json"), words ? readFileSync(words, "utf8") : "{}");

  // Generated after the media and the words, which it carries into what it writes.
  const generated = Bun.spawnSync(["bun", "--bun", "x", "nuxi", "generate", HOST], { cwd: CLIENT, env: { ...process.env, NUXT_TELEMETRY_DISABLED: "1" } });

  if (generated.exitCode !== 0) throw new Error(`the host's generation failed: ${generated.stderr.toString()}`);

  // Nuxt links its generated files into the host's folder as dist; the link alone goes, so nothing stands beside
  // the sources.
  rmSync(join(HOST, "dist"), { force: true });

  server = Bun.serve({ hostname: "127.0.0.1", port: 0, fetch: served });
  origin = server.url.origin;
  browser = await chromium.launch();
}, HOOK_MS);

afterAll(async () => {
  await browser?.close();
  await server?.stop(true);
}, HOOK_MS);

// The relay answered from the realm: every read the screens make, a position set, an episode set aside.
// Where `calls` is handed in, every call made is kept there as `METHOD path?query`, so a test can tell a
// screen reading again from one drawing what an earlier opening held.
async function answerRelay(context: BrowserContext, calls?: string[]): Promise<void> {
  const realm = made();

  const json = (route: Route, body: unknown, status = 200) => route.fulfill({ status, contentType: "application/json", body: JSON.stringify(body) });
  const page = <T>(items: T[]) => ({ items, more: false });
  const lastWatched = (titleId: number) => Math.max(0, ...realm.episodes.filter((one) => one.titleId === titleId && realm.positions.has(one.id)).map((one) => realm.positions.get(one.id)!.updatedAt));
  const withPosition = (one: (typeof realm.episodes)[number]) => ({ ...one, position: realm.positions.get(one.id) ?? null });

  // A pattern rather than a predicate, so the browser holds back the relay's calls alone; a predicate would hold
  // back every module the development host serves and pass each through this process.
  await context.route(
    "**/relay/theater/**",
    async (route) => {
      const url = new URL(route.request().url());
      const path = url.pathname.slice("/relay/theater".length);
      const method = route.request().method();

      calls?.push(`${method} ${path}${url.search}`);
      const asked = url.searchParams.get("realm") === "organization" ? "organization" : "mine";
      const parts = path.split("/").filter(Boolean);
      const id = Number(parts[1]);

      if (path === "/events") return route.fulfill({ status: 200, contentType: "text/event-stream", body: ": open\n\n" });
      if (path === "/titles") return json(route, page(ordered(realm.titles, asked, url.searchParams.get("order") ?? "id", (title) => lastWatched(title.id))));
      if (path === "/playlists") return json(route, page(realm.playlists.filter((one) => one.realm === asked)));
      if (path === "/watching")
        return json(
          route,
          page(
            realm.episodes
              .filter((one) => one.realm === asked && realm.positions.get(one.id)?.seconds && !realm.positions.get(one.id)!.done && !realm.positions.get(one.id)!.setAside)
              .sort((a, b) => realm.positions.get(b.id)!.updatedAt - realm.positions.get(a.id)!.updatedAt)
              .map(withPosition)
          )
        );
      if (path === "/next-up") {
        const shows = realm.titles.filter((one) => one.realm === asked && one.kind === "show");
        const offered = shows.flatMap((show) => {
          const progress = progressOf(show.kind, realm.episodes.filter((one) => one.titleId === show.id), realm.positions);
          const upNext = realm.episodes.find((one) => one.id === progress.upNext);

          return upNext && !realm.positions.has(upNext.id) ? [withPosition(upNext)] : [];
        });

        return json(route, page(offered));
      }
      if (parts[0] === "watching" && method === "DELETE") {
        const held = realm.positions.get(id);

        if (held) realm.positions.set(id, { ...held, setAside: true });

        return route.fulfill({ status: 204 });
      }
      if (parts[0] === "titles" && parts.length === 2) return json(route, realm.titles.find((one) => one.id === id));
      if (parts[0] === "titles" && parts[2] === "episodes") return json(route, page(realm.episodes.filter((one) => one.titleId === id).map(withPosition)));
      if (parts[0] === "titles" && parts[2] === "progress") {
        const title = realm.titles.find((one) => one.id === id)!;

        return json(route, progressOf(title.kind, realm.episodes.filter((one) => one.titleId === id), realm.positions));
      }
      if (parts[2] === "poster") return route.fulfill({ status: 302, headers: { location: `/media/${POSTERS[realm.posters.get(`${parts[0] === "titles" ? "title" : "episode"}:${id}`)!].file}` } });
      if (parts[0] === "episodes" && parts[2] === "stream") return route.fulfill({ status: 302, headers: { location: "/media/video.mp4" } });
      if (parts[0] === "episodes" && parts[2] === "subtitles") return json(route, page([]));
      if (parts[0] === "episodes" && parts[2] === "position" && method === "PUT") {
        const body = route.request().postDataJSON() as { seconds: number };

        return json(route, { episodeId: id, seconds: body.seconds, done: false, updatedAt: Date.now(), setAside: false });
      }
      if (parts[0] === "episodes" && parts.length === 2) return json(route, withPosition(realm.episodes.find((one) => one.id === id)!));
      if (parts[0] === "playlists" && parts.length === 2) return json(route, realm.playlists.find((one) => one.id === id));
      if (parts[0] === "playlists" && parts[2] === "progress") {
        const playlist = realm.playlists.find((one) => one.id === id)!;

        return json(route, progressOf("clip", playlist.episodeIds.map((episodeId) => realm.episodes.find((one) => one.id === episodeId)!), realm.positions));
      }

      return json(route, { code: "no-route", error: "No route." }, 404);
    }
  );
}

async function open(width: (typeof WIDTHS)[number], scheme: (typeof SCHEMES)[number], calls?: string[]): Promise<{ context: BrowserContext; page: Page }> {
  const context = await browser.newContext({ viewport: { width: width.width, height: width.height }, hasTouch: width.touch, isMobile: width.touch, deviceScaleFactor: 1, colorScheme: scheme });

  await context.addCookies([{ name: "nuxt-color-mode", value: scheme, url: origin }]);
  await answerRelay(context, calls);

  return { context, page: await context.newPage() };
}

// A screen once what shows its reads have landed stands and the pictures in view have loaded or failed.
async function settled(page: Page, path: string, landed: string): Promise<void> {
  await page.goto(`${origin}${path}`, { waitUntil: "load" });
  await page.locator(landed).first().waitFor({ timeout: 60_000 });

  // The pictures in view, since one scrolled past the screen's edge loads only once it comes near.
  await page.waitForFunction(
    () =>
      [...document.images].every((image) => {
        const box = image.getBoundingClientRect();

        return image.complete || box.bottom < 0 || box.top > innerHeight || box.right < 0 || box.left > innerWidth || box.width === 0;
      }),
    undefined,
    { timeout: 60_000, polling: 250 }
  );
  // The movements that end, since a skeleton's shimmer runs until its picture lands.
  await page.evaluate(() => Promise.all(document.getAnimations().filter((one) => one.effect?.getComputedTiming().endTime !== Infinity).map((one) => one.finished.catch(() => undefined))));
}

async function shoot(page: Page, width: (typeof WIDTHS)[number], scheme: string, state: string): Promise<void> {
  await page.screenshot({ path: join(shots, `${width.name}-${scheme}-${state}.png`) });
}

async function noSidewaysScroll(page: Page): Promise<void> {
  expect(await page.evaluate(() => document.scrollingElement!.scrollWidth <= document.scrollingElement!.clientWidth)).toBe(true);
}

const headings = (page: Page) => page.locator("[data-card-row] h2").allTextContents();

describe.skipIf(!ready)("the theater's screens", () => {
  for (const width of WIDTHS) {
    for (const scheme of SCHEMES) {
      test(
        `stand at ${width.name} in the ${scheme} mode`,
        async () => {
          const { context, page } = await open(width, scheme);

          try {
            // The library: the rows in their order, continue watching first, each standing only with something in it.
            await settled(page, "/theater", "[data-card-row]");
            expect((await headings(page)).length).toBe(7);
            expect(await page.locator("[data-card-row]").first().locator("[data-artwork]").count()).toBe(2);
            // The four by three poster stands whole over a ground of itself in its row; the clip with none stands as its mark and name.
            expect(await page.locator("[data-artwork][data-shape='landscape'] [data-artwork-ground]").count()).toBeGreaterThan(0);
            expect(await page.locator("[data-artwork-placeholder]", { hasText: "Studio notes" }).count()).toBeGreaterThan(0);
            await noSidewaysScroll(page);
            await shoot(page, width, scheme, "home");

            // A row in full, the order in the address.
            await settled(page, "/theater/browse?order=name", "ul li [data-artwork]");
            expect(await page.locator("ul li [data-artwork]").count()).toBe(10);
            await noSidewaysScroll(page);
            await shoot(page, width, scheme, "all");

            // The long show, on the season of its up next; its specials last among the seasons; its extras apart.
            await settled(page, "/theater/titles/1", "section ul li");
            expect(await page.locator("[data-title-play]").textContent()).toContain("S01E06");
            expect(await page.locator("section[aria-label] ul li").count()).toBe(45 + 9);
            await noSidewaysScroll(page);
            await shoot(page, width, scheme, "series");

            await settled(page, "/theater/titles/1?season=specials", "section ul li");
            expect(await page.locator("section ul").first().locator("li").count()).toBe(11);
            await shoot(page, width, scheme, "specials");
            await page.locator("section").last().evaluate((extras) => extras.scrollIntoView({ block: "start" }));
            expect(await page.locator("section").last().locator("ul li").count()).toBe(9);
            await shoot(page, width, scheme, "extras");

            // A clip of one episode lists no episodes.
            await settled(page, "/theater/titles/4", "[data-title-play]");
            expect(await page.locator("section ul li").count()).toBe(0);
            await noSidewaysScroll(page);
            await shoot(page, width, scheme, "clip");

            // The player near the end of an episode of the long show offers the next one.
            const episodeId = made().episodes.find((one) => one.titleId === 1 && one.season === 1 && one.number === 6)!.id;

            await page.goto(`${origin}/theater/watch/${episodeId}`, { waitUntil: "load" });
            await page.waitForFunction(() => {
              const video = document.querySelector<HTMLVideoElement>("[data-player]");

              return video !== null && video.readyState >= 1;
            }, undefined, { timeout: 60_000 });
            await page.evaluate(async (seconds) => {
              const video = document.querySelector<HTMLVideoElement>("[data-player]")!;

              video.muted = true;
              video.currentTime = seconds;
              await video.play();
            }, VIDEO_SECONDS - 20);
            await page.locator("[data-video-next]").waitFor({ timeout: 30_000 });
            await page.evaluate(() => document.querySelector<HTMLVideoElement>("[data-player]")!.pause());
            await page.evaluate(() => Promise.all(document.getAnimations().filter((one) => one.effect?.getComputedTiming().endTime !== Infinity).map((one) => one.finished.catch(() => undefined))));
            // The count-down's last turn lands a moment after the pause.
            await page.waitForTimeout(1000);
            await noSidewaysScroll(page);
            await shoot(page, width, scheme, "player-next");

            // The organization's realm, which holds nothing.
            await settled(page, "/theater?realm=organization", "main p, [data-slot='body'] p");
            expect(await page.locator("[data-card-row]").count()).toBe(0);
            await shoot(page, width, scheme, "empty");

            // A playlist.
            await settled(page, "/theater/playlists/1", "ul li");
            expect(await page.locator("ul li").count()).toBe(3);
            await noSidewaysScroll(page);
            await shoot(page, width, scheme, "playlist");
          } finally {
            await context.close();
          }
        },
        TEST_MS
      );
    }
  }
});

// The player's screen (`docs/design.md`, 「The console」, the player's screen and the play modes): on a desktop the
// player beside the list in its own column, scrolling on its own; theater mode by its control in the player's bar and
// by t, the player across the whole width and the list under it; the mode kept from one episode to the next and in
// the browser; and full screen kept as the next episode plays, left by going back and by Escape. On a phone the
// player across the top and the list under it across the whole width, with no theater control, in either mode kept.

interface Box {
  x: number;
  y: number;
  width: number;
  height: number;
}

async function boxOf(page: Page, selector: string): Promise<Box> {
  const found = await page.locator(selector).first().boundingBox();

  if (found === null) throw new Error(`${selector} is not on the screen`);

  return found;
}

async function layoutOf(page: Page): Promise<string | null> {
  return page.getAttribute("[data-watch-layout]", "data-watch-layout");
}

async function watching(page: Page, path: string): Promise<void> {
  await page.goto(`${origin}${path}`, { waitUntil: "load" });
  await page.waitForFunction(() => (document.querySelector<HTMLVideoElement>("[data-player]")?.readyState ?? 0) >= 1, undefined, { timeout: 60_000 });
  await page.locator("[data-watch-section] [aria-current='true']").first().waitFor({ timeout: 60_000 });
}

const inFullscreen = (page: Page) => page.waitForFunction(() => document.fullscreenElement?.matches("[data-video-player]") === true, undefined, { timeout: 10_000 });
const outOfFullscreen = (page: Page) => page.waitForFunction(() => document.fullscreenElement === null, undefined, { timeout: 10_000 });

// The list column moved by its splitter's own keys: End gives the player its most room and the list its least,
// Home the other way.
async function listAt(page: Page, key: "Home" | "End"): Promise<void> {
  const before = (await boxOf(page, "[data-watch-list]")).width;

  await page.locator("[data-watch-layout] [role=separator]").first().focus();
  await page.keyboard.press(key);
  await page.waitForFunction(
    (width) => Math.round(document.querySelector("[data-watch-list]")!.getBoundingClientRect().width) !== Math.round(width),
    before,
    { timeout: 10_000 }
  );
}

interface RowFacts {
  name: string;
  // The name's box as it stands, its words' own height and width, and one line's height.
  width: number;
  height: number;
  wordsWidth: number;
  wordsHeight: number;
  line: number;
  // Whether the length stands at the row's end, and whether the line under the name names it.
  lengthAtEnd: boolean;
  lengthUnder: boolean;
}

// Every episode row of a part of the screen, read as values: the name's box against its words, and where the length stands.
async function rowsOf(page: Page, scope: string): Promise<RowFacts[]> {
  return page.$$eval(`${scope} [data-watch-section] li, ${scope} [data-watch-next] li`, (rows) =>
    rows.map((row) => {
      const name = row.querySelector<HTMLElement>("[data-episode-name]")!;
      const box = name.getBoundingClientRect();
      const length = row.querySelector<HTMLElement>("[data-episode-length]")!;
      const under = row.querySelector<HTMLElement>("[data-episode-line]");
      const clock = length.textContent!.trim();

      return {
        name: name.textContent!.trim(),
        width: box.width,
        height: box.height,
        wordsWidth: name.scrollWidth,
        wordsHeight: name.scrollHeight,
        line: parseFloat(getComputedStyle(name).lineHeight),
        lengthAtEnd: getComputedStyle(length).display !== "none",
        lengthUnder: under !== null && under.offsetParent !== null && under.innerText.includes(clock)
      };
    })
  );
}

// A row keeps its name whole where two lines hold it, and cuts it only past a second line; its length stands in
// exactly one place.
function wrapsBeforeCut(rows: RowFacts[]): void {
  expect(rows.length).toBeGreaterThan(0);

  for (const row of rows) {
    expect(row.wordsWidth).toBeLessThanOrEqual(Math.ceil(row.width));
    if (row.wordsHeight > Math.ceil(row.height)) expect(row.height).toBeGreaterThanOrEqual(2 * row.line - 1);
    else expect(row.height).toBeLessThanOrEqual(2 * row.line + 1);
    expect(row.lengthAtEnd !== row.lengthUnder).toBe(true);
  }
}

// The player element the screen stands now, marked so the same element is known again after a move.
async function markPlayer(page: Page): Promise<void> {
  await page.$eval("[data-video-player]", (element) => element.setAttribute("data-marked", ""));
}

describe.skipIf(!ready)("the player's screen", () => {
  const long = (number: number) => made().episodes.find((one) => one.titleId === 1 && one.season === 1 && one.number === number)!.id;
  const modeControl = "[data-video-control='play-mode']";
  const theaterWords = word(PACKS.ko, "theater.action.theater_mode")!;
  const normalWords = word(PACKS.ko, "theater.action.normal_mode")!;

  test(
    "stands the list in its own column beside the player at 1280, and goes to theater mode and full screen and back",
    async () => {
      const { context, page } = await open(WIDTHS[0], "light");

      try {
        // Normal, where the viewer never chose: the player at the top of its column, the list beside it.
        await watching(page, `/theater/watch/${long(6)}`);
        expect(await layoutOf(page)).toBe("normal");

        const main = await boxOf(page, "[data-watch-main]");
        const stage = await boxOf(page, "[data-player-stage]");
        const column = await boxOf(page, "[data-watch-list]");
        const room = await boxOf(page, "[data-watch-layout]");

        expect(Math.round(column.x)).toBeGreaterThanOrEqual(Math.round(main.x + main.width));
        expect(Math.round(column.x + column.width)).toBe(Math.round(room.x + room.width));
        expect(column.width / room.width).toBeGreaterThan(0.3);
        expect(column.width / room.width).toBeLessThan(0.38);
        expect(Math.abs(stage.width - main.width)).toBeLessThanOrEqual(1);
        expect(Math.abs(stage.height - Math.min((main.width * 9) / 16, (main.height * 5) / 6))).toBeLessThanOrEqual(1);
        expect(await page.locator("[data-watch-list] [data-watch-next]").count()).toBe(1);
        expect(await page.locator("[data-watch-list] [data-watch-section] li").count()).toBe(45);
        expect(await page.locator("[data-watch-list] [aria-current='true']").count()).toBe(1);

        // The list scrolls on its own: the column moves, the player and what it is stay.
        const scrolled = await page.$eval("[data-watch-list]", (element) => {
          element.scrollTop = 400;

          return { list: element.scrollTop, rest: document.querySelector("[data-watch-rest]")!.scrollTop, main: document.querySelector("[data-watch-main]")!.scrollTop };
        });

        expect(scrolled).toEqual({ list: 400, rest: 0, main: 0 });
        expect((await boxOf(page, "[data-player-stage]")).y).toBe(stage.y);
        expect(await page.getAttribute(modeControl, "aria-label")).toBe(theaterWords);
        await noSidewaysScroll(page);
        await shoot(page, WIDTHS[0], "light", "watch-normal");

        // Theater mode by t: the player across the whole width, the list under what it is, the control naming normal.
        await page.locator("body").focus();
        await page.keyboard.press("t");
        await page.waitForFunction(() => document.querySelector("[data-watch-layout]")?.getAttribute("data-watch-layout") === "theater");
        await page.$eval("[data-watch-list]", () => undefined).then(
          () => {
            throw new Error("the list column still stands in theater mode");
          },
          () => undefined
        );

        const wideStage = await boxOf(page, "[data-player-stage]");
        const wideRoom = await boxOf(page, "[data-watch-layout]");

        expect(Math.abs(wideStage.width - wideRoom.width)).toBeLessThanOrEqual(1);
        expect(Math.abs(wideStage.height - Math.min((wideRoom.width * 9) / 16, (wideRoom.height * 5) / 6))).toBeLessThanOrEqual(1);
        expect(await page.locator("[data-watch-rest] [data-watch-section] li").count()).toBe(45);
        expect((await boxOf(page, "[data-watch-rest] [data-watch-section]")).y).toBeGreaterThan(wideStage.y + wideStage.height);
        expect(await page.getAttribute(modeControl, "aria-label")).toBe(normalWords);
        expect(await page.evaluate(() => localStorage.getItem("bmo-theater-play-mode"))).toBe("theater");
        await noSidewaysScroll(page);
        await shoot(page, WIDTHS[0], "light", "watch-theater");

        // The mode goes on to the next episode, the screen and its player standing still, and comes back with the page.
        await markPlayer(page);
        await page.locator("[data-watch-next] li").first().click();
        await page.waitForURL(`**/theater/watch/${long(7)}`);
        await page.waitForFunction((src) => document.querySelector("[data-player]")?.getAttribute("src")?.endsWith(src) === true, `/episodes/${long(7)}/stream`);
        expect(await layoutOf(page)).toBe("theater");
        expect(await page.locator("[data-video-player][data-marked]").count()).toBe(1);

        await watching(page, `/theater/watch/${long(7)}`);
        expect(await layoutOf(page)).toBe("theater");

        // Full screen by f, kept as the next episode plays, and left by going back with the page staying where it is.
        await page.keyboard.press("f");
        await inFullscreen(page);
        await markPlayer(page);
        await page.locator(`[data-video-controls] button[aria-label^='${word(PACKS.ko, "theater.action.next_named")!.split("{")[0]}']`).click();
        await page.waitForURL(`**/theater/watch/${long(8)}?play=1`);
        await page.waitForFunction((src) => document.querySelector("[data-player]")?.getAttribute("src")?.endsWith(src) === true, `/episodes/${long(8)}/stream`);
        expect(await page.evaluate(() => document.fullscreenElement?.matches("[data-video-player][data-marked]") === true)).toBe(true);
        await page.evaluate(() => document.querySelector<HTMLVideoElement>("[data-player]")!.pause());
        await shoot(page, WIDTHS[0], "light", "watch-fullscreen");

        const address = page.url();

        await page.evaluate(() => history.back());
        await outOfFullscreen(page);
        expect(page.url()).toBe(address);

        // And by Escape.
        await page.keyboard.press("f");
        await inFullscreen(page);
        await page.keyboard.press("Escape");
        await outOfFullscreen(page);
        expect(page.url()).toBe(address);

        // Back to normal by the control itself.
        await page.click(modeControl);
        await page.waitForFunction(() => document.querySelector("[data-watch-layout]")?.getAttribute("data-watch-layout") === "normal");
        expect(await page.locator("[data-watch-list] [aria-current='true']").count()).toBe(1);
        expect(await page.evaluate(() => localStorage.getItem("bmo-theater-play-mode"))).toBe("normal");

        // A name the column cuts short, past its two lines, reads whole in its tooltip, on a screen still wide but with
        // the list at its narrowest.
        await page.setViewportSize({ width: 1000, height: 800 });
        const third = made().episodes.find((one) => one.titleId === 1 && one.season === 3 && one.number === 4)!;
        const named = made().episodes.find((one) => one.titleId === 1 && one.season === 3 && one.number === 5)!;

        await watching(page, `/theater/watch/${third.id}`);
        await listAt(page, "End");

        const cut = page.locator("[data-watch-list] [data-watch-section] li").filter({ hasText: named.name }).locator("[data-episode-name]");

        expect(await page.$eval("[data-watch-list]", (element) => element.scrollWidth <= element.clientWidth)).toBe(true);
        expect(await cut.evaluate((element) => element.scrollHeight > element.clientHeight)).toBe(true);
        // The pointer lands on the card's link, which lies over the name.
        const over = (await cut.boundingBox())!;

        await page.mouse.move(over.x + over.width / 2, over.y + over.height / 2);
        await page.locator("[role=tooltip]", { hasText: named.name }).first().waitFor({ timeout: 10_000 });
      } finally {
        await context.close();
      }
    },
    TEST_MS
  );

  test(
    "lays each episode row by its own width: the name wraps to a second line before it is cut, at every list width and at 360",
    async () => {
      const { context, page } = await open(WIDTHS[0], "light");
      const third = made().episodes.find((one) => one.titleId === 1 && one.season === 3 && one.number === 4)!;
      const chapters = (rows: RowFacts[]) => rows.filter((row) => row.name.startsWith("Chapter "));
      const longNames = (rows: RowFacts[]) => rows.filter((row) => row.name.startsWith("Long.Show."));

      try {
        // A season holding two names longer than a line, beside the player in the normal mode.
        await watching(page, `/theater/watch/${third.id}`);
        expect(await layoutOf(page)).toBe("normal");

        for (const [key, least, most] of [[null, 0.3, 0.38], ["End", 0.24, 0.26], ["Home", 0.49, 0.51]] as const) {
          if (key !== null) await listAt(page, key);

          const room = await boxOf(page, "[data-watch-layout]");
          const column = await boxOf(page, "[data-watch-list]");
          const rows = await rowsOf(page, "[data-watch-list]");

          expect(column.width / room.width).toBeGreaterThan(least);
          expect(column.width / room.width).toBeLessThan(most);
          wrapsBeforeCut(rows);
          // A short name stands whole on one line, and a long one takes a second line rather than being cut on the first.
          for (const row of chapters(rows)) {
            expect(row.wordsHeight).toBeLessThanOrEqual(Math.ceil(row.height));
            expect(row.height).toBeLessThan(1.5 * row.line);
          }
          expect(longNames(rows).length).toBeGreaterThanOrEqual(2);
          if (key !== "Home") for (const row of longNames(rows)) expect(row.height).toBeGreaterThanOrEqual(2 * row.line - 1);
          // The narrowest list puts the length under the name; the widest keeps it at the row's end.
          if (key === "End") expect(rows.every((row) => row.lengthUnder)).toBe(true);
          if (key === "Home") expect(rows.every((row) => row.lengthAtEnd)).toBe(true);
          await noSidewaysScroll(page);
        }
        await shoot(page, WIDTHS[0], "light", "watch-rows-widest");
        await context.close();

        // A phone: the rows under the player, each name whole where two lines hold it, the length under it.
        const phone = await open(WIDTHS[1], "light");

        try {
          await watching(phone.page, `/theater/watch/${third.id}`);
          expect(await layoutOf(phone.page)).toBe("narrow");

          const rows = await rowsOf(phone.page, "[data-watch-rest]");

          wrapsBeforeCut(rows);
          for (const row of chapters(rows)) expect(row.wordsHeight).toBeLessThanOrEqual(Math.ceil(row.height));
          expect(rows.every((row) => row.lengthUnder)).toBe(true);
          await shoot(phone.page, WIDTHS[1], "light", "watch-rows");
        } finally {
          await phone.context.close();
        }
      } finally {
        await context.close().catch(() => undefined);
      }
    },
    TEST_MS
  );

  test(
    "stands the player across the top and the list under it at 360, in either mode kept, and goes to full screen and back",
    async () => {
      const { context, page } = await open(WIDTHS[1], "light");

      try {
        for (const kept of ["normal", "theater"] as const) {
          await page.addInitScript((value) => localStorage.setItem("bmo-theater-play-mode", value), kept);
          await watching(page, `/theater/watch/${long(6)}`);
          expect(await layoutOf(page)).toBe("narrow");
          expect(await page.locator("[data-watch-list]").count()).toBe(0);
          expect(await page.locator(modeControl).count()).toBe(0);

          const stage = await boxOf(page, "[data-player-stage]");
          const room = await boxOf(page, "[data-watch-layout]");
          const section = await boxOf(page, "[data-watch-rest] [data-watch-section]");

          expect(Math.abs(stage.width - room.width)).toBeLessThanOrEqual(1);
          expect(stage.y).toBe(room.y);
          expect(Math.abs(section.width - room.width)).toBeLessThanOrEqual(1);
          expect(await page.locator("[data-watch-rest] [data-watch-section] li").count()).toBe(45);

          // What stands under the player scrolls under it, the player staying at the top.
          await page.$eval("[data-watch-rest]", (element) => {
            element.scrollTop = 600;
          });
          expect((await boxOf(page, "[data-player-stage]")).y).toBe(stage.y);
          await page.$eval("[data-watch-rest]", (element) => {
            element.scrollTop = 0;
          });
          await noSidewaysScroll(page);
          await shoot(page, WIDTHS[1], "light", `watch-narrow-${kept}`);
        }

        // Full screen by its button, left by going back with the page staying where it is.
        const address = page.url();

        await page.locator("[data-video-fullscreen]").tap();
        await inFullscreen(page);
        await shoot(page, WIDTHS[1], "light", "watch-fullscreen");
        await page.evaluate(() => history.back());
        await outOfFullscreen(page);
        expect(page.url()).toBe(address);
      } finally {
        await context.close();
      }
    },
    TEST_MS
  );

  // The library's rows belong to the reader standing there, so a screen opened again reads them again.
  test(
    "the library reads its realm again every time it is opened, not only the first",
    async () => {
      const calls: string[] = [];
      const { context, page } = await open(WIDTHS[0], "light", calls);
      // The library's own read of the realm's playlists: a row in full reads the titles, not these.
      const playlistReads = () => calls.filter((one) => one.startsWith("GET /playlists?")).length;

      try {
        await settled(page, "/theater", "[data-card-row]");
        expect(playlistReads()).toBe(1);

        // Leaving the screen for a row in full and coming back draws it from a reading made now: the console
        // hands the same page to another reader without drawing it again, so what an earlier opening held
        // may not stand here (`docs/design.md`, 「The console」).
        await page.locator("[data-card-row] a[href*='/theater/browse']").first().click();
        await page.locator("[data-artwork]").first().waitFor({ timeout: 60_000 });
        await page.locator("a[href='/theater']").first().click();
        await page.locator("[data-card-row]").first().waitFor({ timeout: 60_000 });

        expect(playlistReads()).toBe(2);
      } finally {
        await context.close();
      }
    },
    TEST_MS
  );

  test(
    "tells a position that did not land in the layer's one notice, centred at the top of a phone's screen",
    async () => {
      let refused = 0;
      const { context, page } = await open(WIDTHS[1], "light");

      try {
        // Registered after the realm's answers, so it is asked first: a position set is refused, every other call passes on.
        await context.route("**/relay/theater/episodes/*/position", (route) => {
          if (route.request().method() !== "PUT") return route.fallback();

          refused += 1;

          return route.fulfill({ status: 500, contentType: "application/json", body: JSON.stringify({ code: "unavailable", error: "down" }) });
        });
        await watching(page, `/theater/watch/${long(6)}`);
        await page.evaluate(async (seconds) => {
          const video = document.querySelector<HTMLVideoElement>("[data-player]")!;

          video.muted = true;
          video.currentTime = seconds;
          await video.play();
        }, 120);

        const notice = page.locator("[role=status]").filter({ hasText: word(PACKS.ko, "theater.error.change_failed")! });

        await notice.first().waitFor({ timeout: 30_000 });
        expect(refused).toBeGreaterThan(0);

        const box = (await notice.first().boundingBox())!;
        const view = page.viewportSize()!;

        // Centred, inside the gutter the content stands in, and held to the top of the screen.
        expect(Math.abs(box.x + box.width / 2 - view.width / 2)).toBeLessThanOrEqual(2);
        expect(box.x).toBeGreaterThanOrEqual(8);
        expect(box.x + box.width).toBeLessThanOrEqual(view.width - 8);
        expect(box.y).toBeLessThan(view.height / 4);
        expect(await page.locator("[role=status]").filter({ hasText: word(PACKS.ko, "theater.error.change_failed")! }).count()).toBe(1);
        await noSidewaysScroll(page);
      } finally {
        await context.close();
      }
    },
    TEST_MS
  );
});

describe.skipIf(!ready)("the player's screen when a read is refused", () => {
  for (const [what, pattern] of [
    ["subtitles", "**/relay/theater/episodes/*/subtitles"],
    ["episodes", "**/relay/theater/titles/*/episodes"]
  ] as const) {
    test(
      `says the ${what} could not be read on the stage, whole inside a phone's screen`,
      async () => {
        const { context, page } = await open(WIDTHS[1], "light");

        try {
          await context.route(pattern, (route) => route.fulfill({ status: 500, contentType: "application/json", body: JSON.stringify({ code: "unavailable", error: "down" }) }));
          await page.goto(`${origin}/theater/watch/${made().episodes.find((one) => one.titleId === 1 && one.season === 1 && one.number === 6)!.id}`, { waitUntil: "load" });

          const failed = page.locator("[data-player-stage] [role=alert]", { hasText: word(PACKS.ko, "theater.error.read_failed")! });

          await failed.waitFor({ timeout: 60_000 });

          const box = (await failed.boundingBox())!;
          const view = page.viewportSize()!;

          expect(box.x).toBeGreaterThanOrEqual(0);
          expect(box.x + box.width).toBeLessThanOrEqual(view.width);
          expect(Number.parseFloat(await failed.evaluate((element) => getComputedStyle(element).fontSize))).toBeGreaterThanOrEqual(14);
          await noSidewaysScroll(page);
        } finally {
          await context.close();
        }
      },
      TEST_MS
    );
  }
});


// A select's opened list, and the search field the layer stands at its top once it holds more than seven choices.
const LIST = "[data-slot=focusScope]";
const CHOICE = `${LIST} [role=option]`;
const FIELD = `${LIST} input`;

// A control the screen names by its words, pressed as the width's own pointer does: a finger on the phone, a
// mouse on the desktop.
async function press(page: Page, width: (typeof WIDTHS)[number], selector: string, key: string): Promise<void> {
  const named = page.locator(`${selector}[aria-label="${word(PACKS.ko, key)!}"]`).first();

  await (width.touch ? named.tap() : named.click());
}

// The select the screen names by its words.
function control(page: Page, key: string): Locator {
  return page.locator(`[data-slot=base][aria-label="${word(PACKS.ko, key)!}"]`).first();
}

// How far the open list's leading edge and width stand from those of the select that opened it, in pixels.
async function edges(page: Page, key: string): Promise<{ left: number; width: number }> {
  const list = (await page.locator(`[data-slot=content]:has(> ${LIST})`).boundingBox())!;
  const opener = (await control(page, key).boundingBox())!;

  return { left: Math.round(list.x - opener.x), width: Math.round(list.width - opener.width) };
}

// The select the screen names by its words opened: as many choices as the screen hands it, and the search field
// standing only past seven of them.
async function opened(page: Page, width: (typeof WIDTHS)[number], key: string, choices: number): Promise<void> {
  await press(page, width, "[data-slot=base]", key);
  await page.locator(CHOICE).first().waitFor({ timeout: 10_000 });
  expect([key, await page.locator(CHOICE).count()]).toEqual([key, choices]);
  expect([key, await page.locator(FIELD).count()]).toEqual([key, choices > 7 ? 1 : 0]);
  // Opened all the way, so a picture of it is not taken mid-fade; what animates without end is not awaited.
  await page.evaluate(() => Promise.all(document.getAnimations().filter((one) => Number.isFinite(Number(one.effect?.getComputedTiming().endTime))).map((one) => one.finished.catch(() => undefined))));
}

async function closed(page: Page): Promise<void> {
  await page.keyboard.press("Escape");
  await page.locator(LIST).waitFor({ state: "detached", timeout: 10_000 });
}

describe.skipIf(!ready)("the theater's selects", () => {
  for (const width of WIDTHS) {
    test(
      `offer their search by the layer's rule at ${width.name}`,
      async () => {
        const { context, page } = await open(width, "light");
        const titles = made().titles.filter((one) => one.realm === "mine").length;

        try {
          // A row's three orders.
          await settled(page, "/theater/browse", "ul li [data-artwork]");
          await opened(page, width, "theater.label.order", 3);
          await shoot(page, width, "light", "select-order");
          await closed(page);

          // The long show's six seasons and its specials: seven, the most a list holds with no search.
          await settled(page, "/theater/titles/1", "section ul li");
          await opened(page, width, "theater.label.season", 7);
          await shoot(page, width, "light", "select-season");
          await closed(page);

          // The playlist an episode goes into, its dialog made as it opens: a new one and each of the realm's.
          await press(page, width, "button", "theater.action.add_to_playlist");
          await opened(page, width, "theater.label.playlist", made().playlists.filter((one) => one.realm === "mine").length + 1);
          await shoot(page, width, "light", "select-playlist");
          await closed(page);

          // The title a video is filed under: a new one and each of the realm's.
          await settled(page, "/theater", "[data-card-row]");
          await press(page, width, "button", "theater.action.upload_video");
          await opened(page, width, "theater.label.title", titles + 1);
          await shoot(page, width, "light", "select-title");
          // Its list as wide as its control and on its control's leading edge, at either width.
          expect(await edges(page, "theater.label.title")).toEqual({ left: 0, width: 0 });
          // A title chosen, and words matching none of the list leave its name on the control.
          const title = page.locator(CHOICE).nth(1);
          const chosen = (await title.innerText()).trim();
          await (width.touch ? title.tap() : title.click());
          await page.locator(LIST).waitFor({ state: "detached", timeout: 10_000 });
          await press(page, width, "[data-slot=base]", "theater.label.title");
          await page.locator(FIELD).fill("zzzq");
          await page.locator(CHOICE).first().waitFor({ state: "detached", timeout: 10_000 });
          expect((await control(page, "theater.label.title").innerText()).trim()).toBe(chosen);
          await closed(page);
        } finally {
          await context.close();
        }
      },
      TEST_MS
    );
  }
});
