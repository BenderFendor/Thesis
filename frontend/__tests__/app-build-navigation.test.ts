import { afterEach, describe, expect, it, jest } from "@jest/globals";
import type { WIKI_NAVIGATION } from "@/components/navigation/navigation-config";

type WikiNavigation = typeof WIKI_NAVIGATION;

/**
 * The wiki navigation labels of a build made with SCOOP_APP_BUILD as given.
 * @param {string} appBuild SCOOP_APP_BUILD for the build.
 * @returns {Promise<readonly string[]>} Its wiki navigation labels.
 */
const wikiLabelsFor = async (appBuild: string): Promise<readonly string[]> => {
  process.env.SCOOP_APP_BUILD = appBuild;
  const loaded = new Map<"items", WikiNavigation>();
  await jest.isolateModulesAsync(async () => {
    const navigation = await import("@/components/navigation/navigation-config");
    loaded.set("items", navigation.WIKI_NAVIGATION);
  });
  return (loaded.get("items") ?? []).map((item) => item.label);
};

describe("app build navigation", () => {
  afterEach(() => {
    delete process.env.SCOOP_APP_BUILD;
  });

  it("leaves out research and the review queue in the apps", async () => {
    expect.hasAssertions();
    await expect(wikiLabelsFor("true")).resolves.toStrictEqual([
      "Byline Directory",
      "Intelligence Atlas",
    ]);
  });

  it("keeps them on the web", async () => {
    expect.hasAssertions();
    const labels = await wikiLabelsFor("false");
    expect(labels).toContain("Research");
    expect(labels).toContain("Review Queue");
  });
});
