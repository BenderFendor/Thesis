/**
 * Whether this is the static build bundled into the desktop and Android apps (`next.config.mjs`
 * sets `SCOOP_APP_BUILD`). The apps' in-process server has no AI provider configured, so
 * research, inline definitions and article analysis would only fail there, and the review queue
 * is an admin tool for the web deployment.
 */
const APP_BUILD = process.env.SCOOP_APP_BUILD === "true";

export { APP_BUILD };
