import { describe, expect, it } from "@jest/globals";

import { shouldShowSummary } from "@/components/article-detail-modal-reader";

const FIRST_PARAGRAPH = "Tottenham entertain Arsenal in the famed North London derby with both needing to prove points.";

describe("reader summary", () => {
  it("is hidden when the article text opens with it", () => {
    const fullText = `${FIRST_PARAGRAPH}\n\nWho: Tottenham Hotspur vs Arsenal.`;
    expect(shouldShowSummary(FIRST_PARAGRAPH, undefined, fullText)).toBe(false);
  });

  it("is hidden when it is a cut-off copy of the opening", () => {
    const fullText = `${FIRST_PARAGRAPH} More text follows.`;
    expect(shouldShowSummary("Tottenham entertain Arsenal in the famed North…", undefined, fullText)).toBe(false);
  });

  it("is shown when it adds something the text does not open with", () => {
    const summary = "Heavy spending is needed to help Tesla reorient operations.";
    expect(shouldShowSummary(summary, undefined, "Tesla's spending has again fallen short.")).toBe(true);
  });

  it("is hidden when empty", () => {
    expect(shouldShowSummary("  ", "Body", "Body")).toBe(false);
  });
});
