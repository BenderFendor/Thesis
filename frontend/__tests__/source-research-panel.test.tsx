import { describe, expect, it } from "@jest/globals";
import { SourceResearchPanel } from "@/components/source-research-panel";
import { JsonResponse } from "@/test-utils/json-response";
import { renderWithQueryClient } from "@/test-utils/render-with-query-client";
import { screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";

interface FetchRestore {
  readonly previousFetch: typeof fetch;
  readonly restore: () => void;
}

const CACHE_MISS_STATUS = 404,
  SERVICE_UNAVAILABLE_STATUS = 503,
  installErrorResponse = (status: number): FetchRestore => {
    const previousFetch = globalThis.fetch;
    globalThis.fetch = () => Promise.resolve(new JsonResponse({}, status));
    return {
      previousFetch,
      restore: () => {
        globalThis.fetch = previousFetch;
      },
    };
  };

describe("sourceResearchPanel", () => {
  it("renders the cache-miss state through the real API boundary", async () => {
    expect.hasAssertions();
    const { previousFetch, restore: restoreFetch } = installErrorResponse(CACHE_MISS_STATUS);

    try {
      renderWithQueryClient(
        <SourceResearchPanel sourceName="Reuters" website="https://www.reuters.com" />,
      );

      await expect(
        screen.findByText(/Run research to fetch verified/u),
      ).resolves.toBeInTheDocument();
      expect(screen.getByRole("link", { name: /full wiki/iu })).toHaveAttribute(
        "href",
        "/wiki/source?name=Reuters",
      );
    } finally {
      restoreFetch();
    }

    expect(globalThis.fetch).toBe(previousFetch);
  });

  it("shows the real API error state when research is unavailable", async () => {
    expect.hasAssertions();
    const { previousFetch, restore: restoreFetch } = installErrorResponse(
        SERVICE_UNAVAILABLE_STATUS,
      ),
      user = userEvent.setup();

    try {
      renderWithQueryClient(<SourceResearchPanel sourceName="Reuters" />);
      await user.click(await screen.findByRole("button", { name: "Run" }));
      await expect(
        screen.findByText("Research failed. Retry.", {}, { timeout: 3000 }),
      ).resolves.toBeInTheDocument();
    } finally {
      restoreFetch();
    }

    expect(globalThis.fetch).toBe(previousFetch);
  });
});
