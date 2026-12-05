import { describe, expect, it, jest } from "@jest/globals";

import {
  ARM_DISTANCE,
  HOLD_MS,
  HoldToRefreshGesture,
  PULL_RESISTANCE,
} from "@/components/feed-hold-refresh-gesture";
import type { PullState } from "@/components/feed-hold-refresh-gesture";

const ARMING_TRAVEL = ARM_DISTANCE / PULL_RESISTANCE;
const TOP = 100;

const setup = () => {
  const states: PullState[] = [];
  const refresh = jest.fn<() => Promise<void>>().mockResolvedValue();
  const gesture = new HoldToRefreshGesture((state) => {
    states.push(state);
  }, refresh);
  const last = (): PullState | undefined => states.at(-1);
  return { gesture, last, refresh };
};

describe("hold to refresh", () => {
  it("arms after a full pull and does not refresh before the hold time ends", () => {
    const { gesture, last, refresh } = setup();
    gesture.start(TOP, 0);
    expect(gesture.move(TOP + ARMING_TRAVEL, 0)).toBe(true);
    expect(last()?.phase).toBe("holding");
    gesture.tick(HOLD_MS - 1);
    expect(refresh).not.toHaveBeenCalled();
    expect(last()?.progress).toBeCloseTo(1, 2);
  });

  it("refreshes once the pull is held for the whole hold time, then springs back", async () => {
    const { gesture, last, refresh } = setup();
    gesture.start(TOP, 0);
    gesture.move(TOP + ARMING_TRAVEL, 0);
    gesture.tick(HOLD_MS);
    expect(refresh).toHaveBeenCalledTimes(1);
    expect(last()?.phase).toBe("refreshing");
    await Promise.resolve();
    await Promise.resolve();
    expect(last()?.phase).toBe("idle");
  });

  it("does nothing for a short pull or an early release", () => {
    const { gesture, last, refresh } = setup();
    gesture.start(TOP, 0);
    gesture.move(TOP + ARMING_TRAVEL - 1, 0);
    expect(last()?.phase).toBe("pulling");
    gesture.tick(HOLD_MS);
    gesture.move(TOP + ARMING_TRAVEL, 0);
    gesture.end();
    gesture.tick(HOLD_MS);
    expect(last()?.phase).toBe("idle");
    expect(refresh).not.toHaveBeenCalled();
  });

  it("ignores a pull that starts below the first story", () => {
    const { gesture, refresh } = setup();
    gesture.start(TOP, 400);
    expect(gesture.move(TOP + ARMING_TRAVEL, 0)).toBe(false);
    gesture.tick(HOLD_MS);
    expect(refresh).not.toHaveBeenCalled();
  });

  it("lets an upward swipe scroll the feed", () => {
    const { gesture, last } = setup();
    gesture.start(TOP, 0);
    expect(gesture.move(TOP - 40, 0)).toBe(false);
    expect(last()?.phase).toBe("idle");
  });
});
