import { describe, expect, it } from "@jest/globals";
import {
  organizationWikiHref,
  personWikiHref,
  reporterWikiHref,
  sourceByIdHref,
  sourceDebugHref,
  sourceWikiHref,
} from "@/lib/routes";

describe("entity page links", () => {
  it("put wiki entities in an encoded query parameter", () => {
    expect(sourceWikiHref("Daily Beacon & Co")).toBe("/wiki/source?name=Daily+Beacon+%26+Co");
    expect(organizationWikiHref("ent_org")).toBe("/wiki/organization?id=ent_org");
    expect(personWikiHref("ent/1")).toBe("/wiki/person?id=ent%2F1");
    expect(reporterWikiHref(17)).toBe("/wiki/reporter?id=17");
  });

  it("put sources in an encoded query parameter", () => {
    expect(sourceDebugHref("BBC News")).toBe("/sources/debug?source=BBC+News");
    expect(sourceByIdHref("bbc")).toBe("/source?id=bbc");
  });

  it("round-trip through URL parsing", () => {
    const name = "Le Monde?#%";
    expect(new URL(sourceWikiHref(name), "http://localhost").searchParams.get("name")).toBe(name);
  });
});
