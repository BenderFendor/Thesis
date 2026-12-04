import { afterEach, describe, expect, it, jest } from "@jest/globals";
import { fetchNoveltyScore } from "@/lib/api";
import type { paths } from "@/lib/generated/openapi";

type NoveltyOperation = paths["/api/similarity/novelty-score"]["post"];
type NoveltyQuery = NoveltyOperation["parameters"]["query"];
type NoveltyBody = NonNullable<NoveltyOperation["requestBody"]>["content"]["application/json"];

interface FetchReply {
  readonly json: () => Promise<Record<string, number>>;
  readonly ok: boolean;
  readonly status: number;
}
type FetchBoundary = (input: string, init?: RequestInit) => Promise<FetchReply>;

// Typed by the generated OpenAPI contract: a backend contract change fails compilation here.
const EXPECTED_QUERY: NoveltyQuery = { article_id: 7 };
const EXPECTED_BODY: NoveltyBody = [3, 4];

const NOVELTY_REPLY: FetchReply = {
  json: () =>
    Promise.resolve({
      article_id: 7,
      avg_similarity_to_history: 0.2,
      history_size: 2,
      max_similarity_to_history: 0.3,
      novelty_score: 0.7,
    }),
  ok: true,
  status: 200,
};

const originalFetch = Object.getOwnPropertyDescriptor(globalThis, "fetch");

const captureNoveltyRequest = async (): Promise<Parameters<FetchBoundary>> => {
  const fetchMock = jest.fn<FetchBoundary>().mockResolvedValue(NOVELTY_REPLY);
  Object.defineProperty(globalThis, "fetch", { configurable: true, value: fetchMock, writable: true });
  await fetchNoveltyScore(EXPECTED_QUERY.article_id, EXPECTED_BODY);
  const [call] = fetchMock.mock.calls;
  if (call === undefined) {
    throw new Error("fetchNoveltyScore made no request");
  }
  return call;
};

describe("novelty score request", () => {
  afterEach(() => {
    if (originalFetch !== undefined) {
      Object.defineProperty(globalThis, "fetch", originalFetch);
    }
  });

  it("sends the article id as a query parameter", async () => {
    const [input] = await captureNoveltyRequest();
    const url = new URL(input, "http://localhost");
    expect(url.searchParams.get("article_id")).toBe(String(EXPECTED_QUERY.article_id));
  });

  it("sends the reading history as a bare JSON array body", async () => {
    const [, init] = await captureNoveltyRequest();
    expect(init?.body).toBe(JSON.stringify(EXPECTED_BODY));
  });
});
