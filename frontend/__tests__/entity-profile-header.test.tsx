import { afterEach, beforeEach, describe, expect, it, jest } from "@jest/globals";
import { screen, waitFor } from "@testing-library/react";

import { EntityProfileHeader, SourceProfileHeader } from "@/features/wiki/ui/entity-profile-header";
import { renderWithQueryClient } from "@/test-utils/render-with-query-client";

interface MissingProfileBody {
  readonly detail: string;
}

interface FetchResponseFixture {
  readonly json: () => Promise<typeof PROFILE | MissingProfileBody>;
  readonly ok: boolean;
  readonly status: number;
}

type FetchBoundary = (input: string, init?: RequestInit) => Promise<FetchResponseFixture>;

const PROFILE = {
  description: "Australian-born American media proprietor",
  entity_id: "ent_f1f9e7e84fa6db9b",
  facts: [{ label: "Born", values: ["1931-03-11"] }],
  fetched_at: "2026-10-21T00:00:00Z",
  image: {
    artist: "Jane Doe",
    license: "CC BY-SA 4.0",
    page_url: "https://commons.wikimedia.org/wiki/File:Murdoch.jpg",
    thumb_url: "https://upload.wikimedia.org/murdoch-320.jpg",
  },
  official_website: null,
  qid: "Q53944",
  wikidata_url: "https://www.wikidata.org/wiki/Q53944",
  wikipedia_extract: "Keith Rupert Murdoch is a media proprietor.",
  wikipedia_url: "https://en.wikipedia.org/wiki/Rupert_Murdoch",
} as const;

const fetchMock = jest.fn<FetchBoundary>();
const originalFetchDescriptor = Object.getOwnPropertyDescriptor(globalThis, "fetch");

const routeFetch: FetchBoundary = (input) => {
  if (new URL(input).pathname.startsWith("/api/wiki/profiles/entities/")) {
    return Promise.resolve({ json: () => Promise.resolve(PROFILE), ok: true, status: 200 });
  }
  return Promise.resolve({
    json: () => Promise.resolve({ detail: "no profile has been read for CNN" }),
    ok: false,
    status: 404,
  });
};

describe("entity profile header", () => {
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

  it("shows the Commons photo, the facts and the Wikipedia intro", async () => {
    renderWithQueryClient(<EntityProfileHeader entityId="person:ent_f1f9e7e84fa6db9b" name="Rupert Murdoch" />);

    await expect(screen.findByRole("img", { name: "Photo of Rupert Murdoch" })).resolves.toBeInTheDocument();
    expect(screen.getByText("1931-03-11")).toBeInTheDocument();
    expect(screen.getByText(PROFILE.wikipedia_extract)).toBeInTheDocument();
    const [request] = fetchMock.mock.calls.map(([input]) => new URL(input).pathname);
    expect(request).toBe("/api/wiki/profiles/entities/person%3Aent_f1f9e7e84fa6db9b");
  });

  it("credits the photo on Commons and links into the Atlas graph", async () => {
    renderWithQueryClient(<EntityProfileHeader entityId="person:ent_f1f9e7e84fa6db9b" name="Rupert Murdoch" />);

    await expect(
      screen.findByRole("link", { name: "Jane Doe, CC BY-SA 4.0 via Wikimedia Commons" }),
    ).resolves.toHaveAttribute("href", PROFILE.image.page_url);
    expect(screen.getByRole("link", { name: "View in graph" })).toHaveAttribute(
      "href",
      "/wiki/ownership?selected=person%3Aent_f1f9e7e84fa6db9b",
    );
  });

  it("renders nothing, not an error, when no profile has been read", async () => {
    const { container } = renderWithQueryClient(<SourceProfileHeader sourceName="CNN" />);

    await waitFor(() => {
      expect(fetchMock).toHaveBeenCalledTimes(1);
    });
    await waitFor(() => {
      expect(container).toBeEmptyDOMElement();
    });
    expect(fetchMock).toHaveBeenCalledTimes(1);
  });
});
