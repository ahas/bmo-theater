import { describe, expect, test } from "bun:test";
import { readFileSync, readdirSync, statSync } from "node:fs";
import { join } from "node:path";

import { LOCALES, PACKS, keysOf, word } from "./words";

// The bundle's words as a console finds them: every key the screens ask for, in every locale, under the bundle's
// namespace, and the words the service's share head and sidebar read.

const root = new URL("..", import.meta.url).pathname;

function files(folder: string): string[] {
  return readdirSync(folder).flatMap((name) => {
    const path = join(folder, name);

    return statSync(path).isDirectory() ? files(path) : [path];
  });
}

const sources = [...files(join(root, "app")), ...files(join(root, "shared")), ...files(join(root, "console"))].filter((path) => /\.(ts|vue|css)$/.test(path));

describe("the words", () => {
  test("every locale holds the same keys in the same order, all under the bundle's namespace", () => {
    for (const locale of LOCALES) expect([locale, keysOf(PACKS[locale])]).toEqual([locale, keysOf(PACKS.en)]);
    expect(keysOf(PACKS.en).every((key) => key.startsWith("theater."))).toBe(true);
  });

  test("every locale's word holds the marks the English one does", () => {
    const marks = (text: string | undefined) => [...(text ?? "").matchAll(/\{(\w+)\}/g)].map((match) => match[1]).sort();

    for (const locale of LOCALES) {
      for (const key of keysOf(PACKS.en)) expect([locale, key, marks(word(PACKS[locale], key))]).toEqual([locale, key, marks(word(PACKS.en, key))]);
    }
  });

  test("every key the screens ask for is held", () => {
    const asked = new Set(sources.flatMap((path) => [...readFileSync(path, "utf8").matchAll(/["'`](theater\.(?:label|action|aria|heading|status|message|error|question)\.[a-z0-9_.]+)["'`]/g)].map((match) => match[1]!)));

    expect(asked.size).toBeGreaterThan(100);

    for (const key of asked) expect([key, word(PACKS.ko, key)]).toEqual([key, expect.any(String)]);
  });

  test("the sidebar's name and the share head's locale and site name stand in every locale", () => {
    for (const locale of LOCALES) {
      for (const key of ["theater.title", "theater.share.locale", "theater.share.siteName"]) expect([locale, key, typeof word(PACKS[locale], key)]).toEqual([locale, key, "string"]);

      expect([locale, word(PACKS[locale], "theater.share.locale")]).toEqual([locale, expect.stringMatching(/^[a-z]{2}_[A-Z]{2}$/)]);
    }
  });

  test("no word carries a mark the translator would read as its own syntax", () => {
    for (const locale of LOCALES) {
      for (const key of keysOf(PACKS.en)) expect([locale, key, /[@|$]/.test(word(PACKS[locale], key)!)]).toEqual([locale, key, false]);
    }
  });
});
