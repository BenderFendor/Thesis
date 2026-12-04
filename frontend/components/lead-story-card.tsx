"use client";

import type { ReactElement } from "react";
import { useCallback, useState } from "react";
import { ClusterDetailModal } from "./cluster-detail-modal";
import type { LeadCoverage, LeadStory } from "./lead-story-model";
import { useLeadStory, useOutletOwner } from "./lead-story-queries";

// The page's lead: the top trending cluster, with how many outlets carry it, how their coverage
// splits by lean, and who owns the lead outlet. With nothing trending it renders nothing and the
// "Latest & Trending" feed leads the page.

const LEAN_ORDER = ["left", "center", "right", "unrated"] as const;
type Lean = (typeof LEAN_ORDER)[number];

const LEAN_CLASS = {
  center: "bg-bias-center",
  left: "bg-bias-left",
  right: "bg-bias-right",
  unrated: "bg-muted",
} as const satisfies Record<Lean, string>;

const coverageSegments = (coverage: LeadCoverage): Lean[] =>
  LEAN_ORDER.flatMap((lean) => Array.from({ length: coverage[lean] }, (): Lean => lean));

const coverageText = (coverage: LeadCoverage): string =>
  LEAN_ORDER.filter((lean) => coverage[lean] > 0)
    .map((lean) => `${coverage[lean]} ${lean}`)
    .join(" · ");

const CoverageBar = ({ coverage }: Readonly<{ coverage: LeadCoverage }>): ReactElement => (
  <div className="mt-4">
    <div className="flex h-2 gap-px overflow-hidden rounded-full" aria-hidden="true">
      {coverageSegments(coverage).map((lean, index) => (
        <span className={`flex-1 ${LEAN_CLASS[lean]}`} key={`${lean}-${String(index)}`} />
      ))}
    </div>
    <p className="mt-2 text-xs text-muted-foreground">Coverage by outlet lean: {coverageText(coverage)}</p>
  </div>
);

const ownerText = (outlet: string | null, owner: string | null): string | null => {
  if (outlet === null) {
    return null;
  }
  if (owner === null) {
    return `Lead outlet: ${outlet}`;
  }
  return `Lead outlet: ${outlet}, owned by ${owner}`;
};

const LeadOwner = ({ outlet }: Readonly<{ outlet: string | null }>): ReactElement | null => {
  const text = ownerText(outlet, useOutletOwner(outlet));
  if (text === null) {
    return null;
  }
  return <p className="mt-1 text-xs text-muted-foreground">{text}</p>;
};

const outletCount = (total: number): string => {
  if (total === 1) {
    return "1 outlet";
  }
  return `${String(total)} outlets`;
};

const LeadCardBody = ({ story }: Readonly<{ story: LeadStory }>): ReactElement => (
  <>
    <span className="font-mono text-xs uppercase tracking-widest text-primary">
      Lead story · {outletCount(story.coverage.total)}
    </span>
    <span className="mt-2 block font-serif text-2xl font-semibold leading-tight sm:text-4xl">{story.headline}</span>
    <CoverageBar coverage={story.coverage} />
    <LeadOwner outlet={story.leadSource} />
  </>
);

/**
 * The lead story card, opening the cluster when clicked.
 * @returns {ReactElement | null} The card, or nothing when no cluster is trending.
 */
const LeadStoryCard = (): ReactElement | null => {
  const story = useLeadStory();
  const [isOpen, setIsOpen] = useState(false);
  const handleOpen = useCallback(() => {
    setIsOpen(true);
  }, []);
  const handleClose = useCallback(() => {
    setIsOpen(false);
  }, []);
  if (story === null) {
    return null;
  }
  return (
    <section aria-label="Lead story" className="p-3 sm:p-6">
      <button className="block w-full rounded-2xl border border-white/10 p-4 text-left transition-colors hover:bg-white/[0.03] sm:p-6" onClick={handleOpen} type="button">
        <LeadCardBody story={story} />
      </button>
      <ClusterDetailModal cluster={story.cluster} isBreaking={false} isOpen={isOpen} onClose={handleClose} />
    </section>
  );
};

export { LeadStoryCard };
