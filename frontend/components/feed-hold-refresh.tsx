"use client";

import { useQueryClient } from "@tanstack/react-query";
import { RotateCw } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { CSSProperties } from "react";

import { cn } from "@/lib/utils";
import { HoldToRefreshGesture, IDLE_PULL } from "./feed-hold-refresh-gesture";
import type { PullPhase, PullState } from "./feed-hold-refresh-gesture";

type ContainerRef = Readonly<{ current: HTMLDivElement | null }>;

const NO_CLEANUP = (): void => {};
const RING_RADIUS = 18;
const RING_LENGTH = 2 * Math.PI * RING_RADIUS;
const HIDDEN_OFFSET_PX = -56;

const PHASE_LABELS = {
  holding: "Hold to refresh",
  idle: "",
  pulling: "Pull further",
  refreshing: "Refreshing",
} as const satisfies Record<PullPhase, string>;

/** The parts of a touch event the gesture reads. */
interface FeedTouchEvent {
  readonly preventDefault: () => void;
  readonly timeStamp: number;
  readonly touches: ArrayLike<Readonly<{ clientY: number }>>;
}

const touchY = (event: FeedTouchEvent): number => event.touches[0]?.clientY ?? 0;

/**
 * Route the container's touches to the gesture. The move listener is not passive, so a pull
 * can stop the page's own overscroll.
 * @param {HTMLDivElement | null} container The feed scroller.
 * @param {HoldToRefreshGesture} gesture The gesture.
 * @returns {() => void} Removes the listeners.
 */
const attachGesture = (container: HTMLDivElement | null, gesture: HoldToRefreshGesture): (() => void) => {
  if (container === null) {
    return NO_CLEANUP;
  }
  const handleStart = (event: FeedTouchEvent): void => {
    gesture.start(touchY(event), container.scrollTop);
  };
  const handleMove = (event: FeedTouchEvent): void => {
    if (gesture.move(touchY(event), event.timeStamp)) {
      event.preventDefault();
    }
  };
  const handleEnd = (): void => {
    gesture.end();
  };
  const listeners = [
    ["touchstart", handleStart, { passive: true }],
    ["touchmove", handleMove, { passive: false }],
    ["touchend", handleEnd, { passive: true }],
    ["touchcancel", handleEnd, { passive: true }],
  ] as const;
  for (const [type, listener, options] of listeners) {
    container.addEventListener(type, listener, options);
  }
  return () => {
    for (const [type, listener] of listeners) {
      container.removeEventListener(type, listener);
    }
  };
};

/**
 * Track the hold-to-refresh gesture on the feed scroller.
 * @param {ContainerRef} containerRef The feed scroller.
 * @param {() => Promise<void>} onRefresh Refreshes the feed.
 * @returns {PullState} The pull's current state.
 */
const useHoldToRefresh = (containerRef: ContainerRef, onRefresh: () => Promise<void>): PullState => {
  const [state, setState] = useState<PullState>(IDLE_PULL);
  const refreshRef = useRef(onRefresh);
  const gestureRef = useRef<HoldToRefreshGesture | null>(null);
  useEffect(() => {
    refreshRef.current = onRefresh;
  }, [onRefresh]);
  useEffect(() => {
    const gesture = new HoldToRefreshGesture(setState, () => refreshRef.current());
    gestureRef.current = gesture;
    return attachGesture(containerRef.current, gesture);
  }, [containerRef]);
  useEffect(() => {
    if (state.phase !== "holding") {
      return NO_CLEANUP;
    }
    const frame = { id: 0 };
    const loop = (now: number): void => {
      gestureRef.current?.tick(now);
      frame.id = globalThis.requestAnimationFrame(loop);
    };
    frame.id = globalThis.requestAnimationFrame(loop);
    return () => {
      globalThis.cancelAnimationFrame(frame.id);
    };
  }, [state.phase]);
  return state;
};

/**
 * Start the feed again: forget the kept order, go to the top and fetch the articles again.
 * @param {ContainerRef} containerRef The feed scroller.
 * @param {() => void} resetOrder Starts the order again from the latest ranking.
 * @returns {() => Promise<void>} The refresh.
 */
const useFeedRefresh = (containerRef: ContainerRef, resetOrder: () => void) => {
  const queryClient = useQueryClient();
  return useCallback(async (): Promise<void> => {
    resetOrder();
    containerRef.current?.scrollTo({ top: 0 });
    await queryClient.refetchQueries({ queryKey: ["news"] });
  }, [containerRef, queryClient, resetOrder]);
};

const PullRing = ({ state }: Readonly<{ state: PullState }>) => (
  <span className="relative flex h-12 w-12 items-center justify-center rounded-full bg-black/80 shadow-lg shadow-black/50 backdrop-blur-xl">
    <svg aria-hidden className="absolute inset-0 -rotate-90" viewBox="0 0 48 48">
      <circle className="stroke-white/15" cx="24" cy="24" fill="none" r={RING_RADIUS} strokeWidth="2.5" />
      <circle className="stroke-primary" cx="24" cy="24" fill="none" r={RING_RADIUS} strokeDasharray={RING_LENGTH} strokeDashoffset={RING_LENGTH * (1 - state.progress)} strokeLinecap="round" strokeWidth="2.5" />
    </svg>
    <RotateCw aria-hidden className={cn("h-5 w-5 text-foreground", state.phase === "refreshing" && "animate-spin")} strokeWidth={1.75} />
  </span>
);

/**
 * The refresh indicator: it follows the pull down from under the header, fills while the pull
 * is held and spins while the feed reloads.
 * @param {Readonly<{ containerRef: ContainerRef; resetOrder: () => void }>} props The feed
 *   scroller and its order reset.
 * @returns {React.JSX.Element} The indicator.
 */
const FeedHoldRefresh = ({ containerRef, resetOrder }: Readonly<{ containerRef: ContainerRef; resetOrder: () => void }>) => {
  const refresh = useFeedRefresh(containerRef, resetOrder);
  const state = useHoldToRefresh(containerRef, refresh);
  const style = useMemo<CSSProperties>(
    () => ({ opacity: Math.min(1, state.distance / 48), transform: `translate(-50%, ${HIDDEN_OFFSET_PX + state.distance}px)` }),
    [state.distance],
  );
  return (
    <div aria-live="polite" className="pointer-events-none absolute left-1/2 top-[calc(var(--safe-top)+4.25rem)] z-30 flex flex-col items-center gap-2 md:hidden" style={style}>
      <PullRing state={state} />
      <span className="font-mono text-[11px] uppercase tracking-widest text-white/80">{PHASE_LABELS[state.phase]}</span>
    </div>
  );
};

export { FeedHoldRefresh };
