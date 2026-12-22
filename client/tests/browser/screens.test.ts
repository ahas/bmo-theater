import { afterAll, beforeAll, describe, expect, test } from "bun:test";
import { existsSync, mkdirSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { chromium } from "playwright-core";

import { EPISODES, PLAYLIST, TITLE } from "./fixtures";
import { PACKS, word } from "../words";

import type { Browser, BrowserContext, Page, Route } from "playwright-core";
import type { Server } from "bun";

// What only a browser shows of the theater's screens (`docs/design.md`, 「The console」): the library reading its
// realm again for whoever opens it, and a position that did not land being told. The screens are stood up in a Nuxt
// host of their own (`host/`), generated once and served from its files; the test answers the relay itself, and the
// one video is drawn with ffmpeg into the host's public folder under the client's packages. Skipped where the browser
// build or ffmpeg is not on the machine.

// The host's generation included, which a slower machine takes minutes over.
const HOOK_MS = 600_000;
const TEST_MS = 120_000;
const CLIENT = new URL("../../", import.meta.url).pathname;
const HOST = join(CLIENT, "tests/browser/host");
// What the test draws for the host, under the client's packages where the host's build stands.
const CACHE = join(CLIENT, "node_modules/.cache/theater-host");
const MEDIA = join(CACHE, "public/media");
const GENERATED = join(CACHE, ".output/public");
const VIDEO_SECONDS = 10;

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

function drawVideo(): void {
  mkdirSync(MEDIA, { recursive: true });

  const ran = Bun.spawnSync(["ffmpeg", "-nostdin", "-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=320x180:rate=2", "-f", "lavfi", "-i", "anullsrc=r=22050:cl=mono", "-t", String(VIDEO_SECONDS), "-c:v", "libx264", "-preset", "ultrafast", "-c:a", "aac", "-b:a", "16k", "-shortest", "-movflags", "+faststart", join(MEDIA, "video.mp4")]);

  if (ran.exitCode !== 0) throw new Error(`ffmpeg failed: ${ran.stderr.toString()}`);
}

// A file the host's generation wrote, and the app's shell for any other path, which its router then reads.
async function served(request: Request): Promise<Response> {
  const file = Bun.file(join(GENERATED, decodeURIComponent(new URL(request.url).pathname)));

  return new Response((await file.exists()) ? file : Bun.file(join(GENERATED, "200.html")));
}

beforeAll(async () => {
  if (!ready) return;

  drawVideo();
  writeFileSync(join(CACHE, "common.json"), "{}");

  // Generated after the video and the words, which it carries into what it writes.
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

// The relay answered with what the two tests' screens read. Every call made is kept in `calls` as
// `METHOD path?query`, so a test can tell a screen reading again from one drawing what an earlier opening held.
async function answerRelay(context: BrowserContext, calls: string[]): Promise<void> {
  const json = (route: Route, body: unknown, status = 200) => route.fulfill({ status, contentType: "application/json", body: JSON.stringify(body) });
  const page = <T>(items: T[]) => ({ items, more: false });
  const items = EPISODES.map((one) => ({ episodeId: one.id, durationMs: one.durationMs, seconds: 0, done: false }));
  const first = EPISODES[0]!.id;
  const progress = { items, doneCount: 0, next: first, nextSeconds: 0, upNext: first, upNextSeconds: 0 };

  await context.route("**/relay/theater/**", async (route) => {
    const url = new URL(route.request().url());
    const path = url.pathname.slice("/relay/theater".length);
    const mine = url.searchParams.get("realm") !== "organization";
    const episode = EPISODES.find((one) => path === `/episodes/${one.id}`);

    calls.push(`${route.request().method()} ${path}${url.search}`);

    if (path === "/events") return route.fulfill({ status: 200, contentType: "text/event-stream", body: ": open\n\n" });
    if (path === "/titles") return json(route, page(mine ? [TITLE] : []));
    if (path === "/playlists") return json(route, page(mine ? [PLAYLIST] : []));
    if (path === "/watching" || path === "/next-up") return json(route, page([]));
    if (path === `/titles/${TITLE.id}`) return json(route, TITLE);
    if (path === `/titles/${TITLE.id}/episodes`) return json(route, page(EPISODES));
    if (path === `/titles/${TITLE.id}/progress`) return json(route, progress);
    if (episode) return json(route, episode);
    if (path === `/episodes/${first}/subtitles`) return json(route, page([]));
    if (path === `/episodes/${first}/stream`) return route.fulfill({ status: 302, headers: { location: "/media/video.mp4" } });

    return json(route, { code: "no-route", error: "No route." }, 404);
  });
}

async function open(calls: string[] = []): Promise<{ context: BrowserContext; page: Page }> {
  const context = await browser.newContext({ viewport: { width: 1280, height: 800 }, colorScheme: "light" });

  await answerRelay(context, calls);

  return { context, page: await context.newPage() };
}

describe.skipIf(!ready)("the theater's screens", () => {
  // The library's rows belong to the reader standing there, so a screen opened again reads them again.
  test(
    "the library reads its realm again every time it is opened, not only the first",
    async () => {
      const calls: string[] = [];
      const { context, page } = await open(calls);
      // The library's own read of the realm's playlists: a row in full reads the titles, not these.
      const playlistReads = () => calls.filter((one) => one.startsWith("GET /playlists?")).length;
      const playlistsRead = () => page.waitForResponse((response) => response.url().includes("/relay/theater/playlists?"));

      try {
        const firstRead = playlistsRead();

        await page.goto(`${origin}/theater`);
        await firstRead;
        expect(playlistReads()).toBe(1);

        // Leaving the screen for a row in full and coming back draws it from a reading made now: the console
        // hands the same page to another reader without drawing it again, so what an earlier opening held
        // may not stand here (`docs/design.md`, 「The console」).
        await page.locator("[data-card-row] a[href*='/theater/browse']").first().click();
        await page.waitForURL("**/theater/browse**");

        const secondRead = playlistsRead();

        await page.locator("a[href='/theater']").first().click();
        await secondRead;
        expect(playlistReads()).toBe(2);
      } finally {
        await context.close();
      }
    },
    TEST_MS
  );

  test(
    "tells a position that did not land in the layer's one notice",
    async () => {
      let refused = 0;
      const { context, page } = await open();

      try {
        // Registered after the relay's answers, so it is asked first: a position set is refused.
        await context.route("**/relay/theater/episodes/*/position", (route) => {
          refused += 1;

          return route.fulfill({ status: 500, contentType: "application/json", body: JSON.stringify({ code: "unavailable", error: "down" }) });
        });
        await page.goto(`${origin}/theater/watch/${EPISODES[0]!.id}`);
        await page.waitForFunction(() => (document.querySelector<HTMLVideoElement>("[data-player]")?.readyState ?? 0) >= 1, undefined, { timeout: 60_000 });
        // The player tells where it stands as it pauses, so nothing waits for its next saving turn.
        await page.evaluate(async () => {
          const video = document.querySelector<HTMLVideoElement>("[data-player]")!;

          video.muted = true;
          video.currentTime = 3;
          await video.play();
          video.pause();
        });

        const notice = page.locator("[role=status]").filter({ hasText: word(PACKS.ko, "theater.error.change_failed")! });

        await notice.first().waitFor({ timeout: 30_000 });
        expect(refused).toBeGreaterThan(0);
        expect(await notice.count()).toBe(1);
      } finally {
        await context.close();
      }
    },
    TEST_MS
  );
});
