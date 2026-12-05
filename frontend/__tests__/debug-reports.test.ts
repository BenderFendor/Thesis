/* @jest-environment node */

import { afterEach, beforeAll, describe, expect, it, jest } from "@jest/globals";
import type { sendFrontendDebugReport } from "@/lib/api/debug-endpoints";
import type { FrontendDebugReportPayload } from "@/lib/api/types";

type Sender = typeof sendFrontendDebugReport;

const originalFetch = globalThis.fetch;
const REPORT: FrontendDebugReportPayload = {
  errors: [],
  recent_events: [],
  session_id: "session",
  slow_operations: [],
  summary: {
    componentStats: {},
    errorCount: 0,
    sessionId: "session",
    slowOperationsCount: 0,
    startTime: "2026-12-05T00:00:00.000Z",
    streamMetrics: [],
    totalEvents: 0,
  },
};

/**
 * Load the sender afresh with the logging flag set as given.
 * @param {string} [flag] NEXT_PUBLIC_ENABLE_AGENTIC_LOGGING, or nothing to leave it unset.
 * @returns {Promise<Sender>} The debug report sender of that build.
 */
const loadSender = async (flag?: string): Promise<Sender> => {
  if (flag === undefined) {
    delete process.env.NEXT_PUBLIC_ENABLE_AGENTIC_LOGGING;
  } else {
    process.env.NEXT_PUBLIC_ENABLE_AGENTIC_LOGGING = flag;
  }
  const loaded = new Map<"send", Sender>();
  await jest.isolateModulesAsync(async () => {
    const endpoints = await import("@/lib/api/debug-endpoints");
    loaded.set("send", endpoints.sendFrontendDebugReport);
  });
  const send = loaded.get("send");
  if (send === undefined) {
    throw new Error("debug endpoints did not load");
  }
  return send;
};

describe("frontend debug reports", () => {
  beforeAll(() => {
    // Reports are sent only from a browser page.
    Object.defineProperty(globalThis, "window", { configurable: true, value: globalThis });
  });

  afterEach(() => {
    globalThis.fetch = originalFetch;
    delete process.env.NEXT_PUBLIC_ENABLE_AGENTIC_LOGGING;
  });

  it("are not sent by a production build without the logging flag", async () => {
    expect.hasAssertions();
    const fetchMock = jest.fn<typeof fetch>();
    globalThis.fetch = fetchMock;
    const send = await loadSender();
    await send(REPORT);
    expect(fetchMock).not.toHaveBeenCalled();
  });

  it("stop after the server refuses one", async () => {
    expect.hasAssertions();
    const fetchMock = jest
      .fn<typeof fetch>()
      .mockResolvedValue(Response.json({ detail: "Not Found" }, { status: 404 }));
    globalThis.fetch = fetchMock;
    const send = await loadSender("true");
    await send(REPORT);
    await send(REPORT);
    expect(fetchMock).toHaveBeenCalledTimes(1);
  });
});
