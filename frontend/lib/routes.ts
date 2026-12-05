/**
 * Links to the pages that show one entity. Each page takes its entity from a query
 * parameter, so the frontend builds as a static export for the desktop and Android
 * apps (`docs/plans/android/00-plan.md`, phase 5). The backend writes the same paths
 * in `profile_path` fields (`thesis-api/src/profile_path.rs`).
 */

/**
 * A page path with one query parameter.
 * @param {string} path The page path.
 * @param {string} name The parameter name.
 * @param {string | number} value The parameter value, encoded.
 * @returns {string} The path and query.
 */
const withParameter = (path: string, name: string, value: string | number): string =>
  `${path}?${new URLSearchParams({ [name]: String(value) }).toString()}`;

/**
 * The wiki page of a news source.
 * @param {string} sourceName The source's catalog name.
 * @returns {string} The page path with its query.
 */
const sourceWikiHref = (sourceName: string): string =>
  withParameter("/wiki/source", "name", sourceName);

/**
 * The wiki page of an evidence organization.
 * @param {string} entityId The organization's evidence entity id.
 * @returns {string} The page path with its query.
 */
const organizationWikiHref = (entityId: string): string =>
  withParameter("/wiki/organization", "id", entityId);

/**
 * The wiki page of an evidence person.
 * @param {string} entityId The person's evidence entity id.
 * @returns {string} The page path with its query.
 */
const personWikiHref = (entityId: string): string =>
  withParameter("/wiki/person", "id", entityId);

/**
 * The wiki page of a reporter.
 * @param {number | string} reporterId The reporter (alias) id.
 * @returns {string} The page path with its query.
 */
const reporterWikiHref = (reporterId: number | string): string =>
  withParameter("/wiki/reporter", "id", reporterId);

/**
 * The parser debug page of one source.
 * @param {string} sourceName The source's catalog name.
 * @returns {string} The page path with its query.
 */
const sourceDebugHref = (sourceName: string): string =>
  withParameter("/sources/debug", "source", sourceName);

/**
 * The page that resolves a catalog source id, then opens that source's wiki page.
 * @param {string} sourceId The catalog source id.
 * @returns {string} The page path with its query.
 */
const sourceByIdHref = (sourceId: string): string => withParameter("/source", "id", sourceId);

export {
  organizationWikiHref,
  personWikiHref,
  reporterWikiHref,
  sourceByIdHref,
  sourceDebugHref,
  sourceWikiHref,
};
