import { afterEach, beforeEach, describe, expect, it, jest } from "@jest/globals";
import { z } from "zod";

import type { FavoriteSources } from "@/lib/api/endpoints-preferences";
import type { DeepReadonly } from "@/lib/deep-readonly";
import { clearFavoriteSyncState, saveFavorites, syncFavoritesOnce } from "@/lib/favorite-sources-sync";
import { JsonResponse } from "@/test-utils/json-response";

const originalFetch = globalThis.fetch;
const KEY = "favoriteSourceIds";
const SourceIdsSchema = z.array(z.string());
const UpdateSchema = z.object({ source_ids: SourceIdsSchema });

const storedIds = (): readonly string[] =>
  SourceIdsSchema.parse(JSON.parse(globalThis.localStorage.getItem(KEY) ?? "[]"));

/**
 * Answer every request with `body` and return a reader of the lists sent with PUT.
 * @param {DeepReadonly<FavoriteSources>} body The server's reply.
 * @returns {() => readonly (readonly string[])[]} The lists sent so far.
 */
const serverReplies = (body: DeepReadonly<FavoriteSources>) => {
  const fetchMock = jest
    .fn<typeof fetch>()
    .mockResolvedValue(new JsonResponse({ saved: body.saved, source_ids: [...body.source_ids] }));
  globalThis.fetch = fetchMock;
  return (): readonly (readonly string[])[] =>
    fetchMock.mock.calls
      .filter(([, init]) => init?.method === "PUT")
      .map(([, init]) => UpdateSchema.parse(JSON.parse(z.string().parse(init?.body))).source_ids);
};

describe("favourite source sync", () => {
  beforeEach(() => {
    globalThis.localStorage.clear();
    clearFavoriteSyncState();
  });

  afterEach(() => {
    globalThis.fetch = originalFetch;
  });

  it("replaces this device's list with the one saved in the database", async () => {
    globalThis.localStorage.setItem(KEY, JSON.stringify(["bbc"]));
    const sentLists = serverReplies({ saved: true, source_ids: ["al-jazeera", "propublica"] });

    await syncFavoritesOnce();

    expect(storedIds()).toStrictEqual(["al-jazeera", "propublica"]);
    expect(sentLists()).toStrictEqual([]);
  });

  it("moves a list kept only on this device into the database once", async () => {
    globalThis.localStorage.setItem(KEY, JSON.stringify(["truth-out", "whyy"]));
    const sentLists = serverReplies({ saved: false, source_ids: [] });

    await syncFavoritesOnce();
    await syncFavoritesOnce();

    expect(sentLists()).toStrictEqual([["truth-out", "whyy"]]);
    expect(storedIds()).toStrictEqual(["truth-out", "whyy"]);
  });

  it("saves a change on this device and in the database", () => {
    const sentLists = serverReplies({ saved: true, source_ids: ["bbc"] });

    saveFavorites(["bbc"]);

    expect(storedIds()).toStrictEqual(["bbc"]);
    expect(sentLists()).toStrictEqual([["bbc"]]);
  });
});
