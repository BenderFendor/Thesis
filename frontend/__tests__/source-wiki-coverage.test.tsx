import { afterEach, beforeEach, describe, expect, it, jest } from "@jest/globals";
import { screen } from "@testing-library/react";

import { SourceWikiCoverage } from "@/app/wiki/source/[sourceName]/source-wiki-coverage";
import { renderWithQueryClient } from "@/test-utils/render-with-query-client";

interface FetchResponseFixture {
  readonly json: () => Promise<FixtureBody>;
  readonly ok: boolean;
  readonly status: number;
}

type FetchBoundary = (input: string, init?: RequestInit) => Promise<FetchResponseFixture>;

const CATALOG = [{ id: "cnn", name: "CNN", url: "https://www.cnn.com" }] as const;

const INDEX = {
  articles: [
    {
      category: "general",
      id: 1,
      published_at: "2026-10-21T00:00:00.000Z",
      source: "CNN",
      source_id: "cnn",
      summary: "Summary",
      title: "Stored CNN story",
      url: "https://www.cnn.com/a",
    },
  ],
  total: 1,
} as const;

type FixtureBody = typeof CATALOG | typeof INDEX;

const fetchMock = jest.fn<FetchBoundary>();
const originalFetchDescriptor = Object.getOwnPropertyDescriptor(globalThis, "fetch");

const respond = (body: FixtureBody): FetchResponseFixture => ({
  json: () => Promise.resolve(body),
  ok: true,
  status: 200,
});

const routeFetch: FetchBoundary = (input) => {
  if (new URL(input).pathname === "/news/sources") {
    return Promise.resolve(respond(CATALOG));
  }
  return Promise.resolve(respond(INDEX));
};

const indexRequest = (): URL | undefined =>
  fetchMock.mock.calls
    .map(([input]) => new URL(input))
    .find((url) => url.pathname === "/news/index");

describe("source profile coverage", () => {
  beforeEach(() => {
    fetchMock.mockImplementation(routeFetch);
    Object.defineProperty(globalThis, "fetch", { configurable: true, value: fetchMock, writable: true });
  });

  afterEach(() => {
    fetchMock.mockReset();
    if (originalFetchDescriptor !== undefined) {
      Object.defineProperty(globalThis, "fetch", originalFetchDescriptor);
    }
  });

  it("queries stored articles by catalog name, which the backend filters on", async () => {
    renderWithQueryClient(<SourceWikiCoverage sourceName="CNN" />);

    await expect(screen.findByText("Stored CNN story")).resolves.toBeInTheDocument();
    expect(indexRequest()?.searchParams.get("sources")).toBe("CNN");
    await expect(screen.findByRole("link", { name: "Visit site" })).resolves.toHaveAttribute(
      "href",
      "https://www.cnn.com",
    );
  });
});
