/**
 * Set by the desktop and Android apps (`app/`) before any page script runs: the address of the
 * server they started on a port chosen at launch. Absent in the web build. `unknown` because
 * the page parses it (`lib/api/client.ts`).
 */
declare var thesisApiUrl: unknown;
