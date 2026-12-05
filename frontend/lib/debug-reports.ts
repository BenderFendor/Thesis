/**
 * Whether this page sends debug reports to `/debug/logs/frontend`. Development builds, and
 * builds made with NEXT_PUBLIC_ENABLE_AGENTIC_LOGGING=true, send them until the server refuses
 * one: the route exists only when the server runs with DEBUG=1, and the app's server never
 * serves it.
 */
const BUILD_SENDS_DEBUG_REPORTS =
  process.env.NEXT_PUBLIC_ENABLE_AGENTIC_LOGGING === "true" ||
  process.env.NODE_ENV === "development";

const reportState = { refused: false };

/**
 * Whether a debug report should be sent now.
 * @returns {boolean} True in a browser of a build that sends reports, until one is refused.
 */
const debugReportsWanted = (): boolean =>
  BUILD_SENDS_DEBUG_REPORTS && !reportState.refused && globalThis.window !== undefined;

/** Stop sending debug reports for the rest of this page's life. */
const stopDebugReports = (): void => {
  reportState.refused = true;
};

export { debugReportsWanted, stopDebugReports };
