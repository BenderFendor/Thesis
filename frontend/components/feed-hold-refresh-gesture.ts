/** Indicator travel per pixel of finger travel: the pull feels heavy, like a rubber band. */
const PULL_RESISTANCE = 0.5;
/** Indicator travel that arms the refresh: about 190 px of finger travel, most of a thumb. */
const ARM_DISTANCE = 96;
const MAX_DISTANCE = 128;
/** How long the reader holds the armed pull before the feed refreshes. */
const HOLD_MS = 3000;
/** Upward travel that ends the pull: the reader is scrolling down the feed. */
const SCROLL_AWAY_PX = 8;

type PullPhase = "idle" | "pulling" | "holding" | "refreshing";

interface PullState {
  readonly distance: number;
  readonly phase: PullPhase;
  /** Share of the hold completed, 0 to 1. */
  readonly progress: number;
}

const IDLE_PULL: PullState = { distance: 0, phase: "idle", progress: 0 };

/**
 * The feed's deliberate refresh: pull down from the first story past the arming distance, then
 * keep holding for three seconds. Releasing early, pulling back or scrolling away cancels it,
 * so a swipe can never refresh the feed by accident.
 */
class HoldToRefreshGesture {
  readonly #report: (state: PullState) => void;
  readonly #refresh: () => Promise<void>;
  #startY: number | null = null;
  #armedAt: number | null = null;
  #state: PullState = IDLE_PULL;

  constructor(report: (state: PullState) => void, refresh: () => Promise<void>) {
    this.#report = report;
    this.#refresh = refresh;
  }

  /**
   * A finger went down. Only a touch on the feed's first screen can start a pull.
   * @param {number} touchY The touch's vertical position.
   * @param {number} scrollTop The feed's scroll offset.
   */
  start(touchY: number, scrollTop: number): void {
    if (this.#state.phase === "refreshing" || scrollTop > 0) {
      this.#startY = null;
      return;
    }
    this.#startY = touchY;
  }

  /**
   * The finger moved.
   * @param {number} touchY The touch's vertical position.
   * @param {number} now The event time in milliseconds.
   * @returns {boolean} Whether the move belongs to the pull, so the page must not scroll.
   */
  move(touchY: number, now: number): boolean {
    if (this.#startY === null || this.#state.phase === "refreshing") {
      return false;
    }
    const travel = touchY - this.#startY;
    if (travel < -SCROLL_AWAY_PX) {
      this.cancel();
      return false;
    }
    return this.#pull(travel, now);
  }

  #pull(travel: number, now: number): boolean {
    const distance = Math.min(MAX_DISTANCE, Math.max(0, travel * PULL_RESISTANCE));
    if (distance < ARM_DISTANCE) {
      this.#armedAt = null;
      this.#set({ distance, phase: "pulling", progress: 0 });
      return travel > 0;
    }
    this.#armedAt ??= now;
    this.#set({ distance, phase: "holding", progress: this.#state.progress });
    return true;
  }

  /**
   * An animation frame while the pull is held: fill the ring, and refresh once it is full.
   * @param {number} now The frame time in milliseconds.
   */
  tick(now: number): void {
    if (this.#armedAt === null || this.#state.phase !== "holding") {
      return;
    }
    const progress = Math.min(1, (now - this.#armedAt) / HOLD_MS);
    if (progress < 1) {
      this.#set({ ...this.#state, progress });
      return;
    }
    this.#startY = null;
    this.#armedAt = null;
    void this.#runRefresh();
  }

  /** The finger lifted: an unfinished pull springs back. */
  end(): void {
    if (this.#state.phase !== "refreshing") {
      this.cancel();
    }
  }

  cancel(): void {
    this.#startY = null;
    this.#armedAt = null;
    this.#set(IDLE_PULL);
  }

  async #runRefresh(): Promise<void> {
    this.#set({ distance: ARM_DISTANCE, phase: "refreshing", progress: 1 });
    try {
      await this.#refresh();
    } finally {
      this.#set(IDLE_PULL);
    }
  }

  #set(state: PullState): void {
    this.#state = state;
    this.#report(state);
  }
}

export type { PullPhase, PullState };
export { ARM_DISTANCE, HOLD_MS, HoldToRefreshGesture, IDLE_PULL, PULL_RESISTANCE };
