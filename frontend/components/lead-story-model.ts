import type { NewsSource } from "@/lib/api";
import type { DeepReadonly } from "@/lib/deep-readonly";
import type { ReadonlyTrendingCluster } from "./trending-feed-helpers";

// The lead story is the top trending cluster. Its coverage bar counts distinct outlets by the
// catalog's left, center and right rating; an outlet missing from the catalog is unrated.

type Lean = "center" | "left" | "right" | "unrated";

interface LeadCoverage {
  readonly center: number;
  readonly left: number;
  readonly right: number;
  readonly unrated: number;
  readonly total: number;
}

interface LeadStory {
  readonly cluster: ReadonlyTrendingCluster;
  readonly coverage: LeadCoverage;
  readonly headline: string;
  readonly leadSource: string | null;
}

const leanOf = (name: string, catalog: ReadonlyMap<string, DeepReadonly<NewsSource>>): Lean =>
  catalog.get(name)?.bias ?? "unrated";

/**
 * Count the cluster's distinct outlets by lean.
 * @param {ReadonlyTrendingCluster} cluster A trending cluster.
 * @param {readonly DeepReadonly<NewsSource>[]} sources The source catalog.
 * @returns {LeadCoverage} Outlet counts per lean and in total.
 */
const leadCoverage = (
  cluster: ReadonlyTrendingCluster,
  sources: readonly DeepReadonly<NewsSource>[],
): LeadCoverage => {
  const catalog = new Map(sources.map((source) => [source.name, source]));
  const outlets = new Set((cluster.articles ?? []).map((article) => article.source));
  const counts = { center: 0, left: 0, right: 0, unrated: 0 };
  for (const outlet of outlets) {
    counts[leanOf(outlet, catalog)] += 1;
  }
  return { ...counts, total: outlets.size };
};

/**
 * The lead story: the first trending cluster, headlined by its representative article, whose
 * title matches what readers will open (cluster labels can drift from their articles).
 * @param {readonly ReadonlyTrendingCluster[]} clusters Trending clusters, best first.
 * @param {readonly DeepReadonly<NewsSource>[]} sources The source catalog.
 * @returns {LeadStory | null} The lead story, or null when nothing is trending.
 */
const leadStory = (
  clusters: readonly ReadonlyTrendingCluster[],
  sources: readonly DeepReadonly<NewsSource>[],
): LeadStory | null => {
  const [cluster] = clusters;
  if (cluster === undefined) {
    return null;
  }
  const representative = cluster.representative_article;
  return {
    cluster,
    coverage: leadCoverage(cluster, sources),
    headline: representative?.title ?? cluster.label ?? "Top story",
    leadSource: representative?.source ?? null,
  };
};

export { leadCoverage, leadStory };
export type { LeadCoverage, LeadStory };
