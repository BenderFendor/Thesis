import type { ReactElement } from "react";
import { Panel } from "@/features/wiki/ui/wiki-primitives";
import type { AtlasOwnershipCategory, AtlasRevenueMix } from "./lib/atlas-schema";
import type { DeepReadonly } from "@/lib/deep-readonly";
import { formatAmount, formatPercent, optionalText } from "./evidence-panel-helpers";

type RevenueStream = AtlasRevenueMix["streams"][number];

const CHIP_CLASS =
  "rounded-full border border-white/10 px-2 py-1 font-mono text-xs uppercase tracking-widest text-muted-foreground";
const NOTE_CLASS = "rounded-xl border border-white/5 bg-black/20 p-4 text-sm text-muted-foreground";

const getCategorySourceLabel = (source: AtlasOwnershipCategory["source"]): string => {
  if (source === "catalog") {
    return "catalog";
  }
  return "derived";
};

const CategoryHeading = (props: DeepReadonly<{ category: AtlasOwnershipCategory }>): ReactElement => (
  <div className="flex flex-wrap items-center justify-between gap-3">
    <div className="font-serif text-lg">{props.category.category}</div>
    <span className={CHIP_CLASS}>{getCategorySourceLabel(props.category.source)}</span>
  </div>
);

const CategoryDetails = (props: DeepReadonly<{ category: AtlasOwnershipCategory }>): ReactElement => (
  <div className="rounded-xl border border-white/5 bg-black/20 p-4">
    <CategoryHeading category={props.category} />
    {props.category.tier !== null && props.category.tier !== undefined && (
      <p className="mt-2 font-mono text-xs uppercase tracking-widest text-muted-foreground">
        Evidence tier: {props.category.tier}
      </p>
    )}
    {optionalText(props.category.owner_label) && (
      <p className="mt-3 text-sm text-muted-foreground">Recorded owner: {props.category.owner_label}</p>
    )}
  </div>
);

const OwnershipCategoryPanel = (
  props: DeepReadonly<{ category: AtlasOwnershipCategory | null }>,
): ReactElement => {
  if (props.category === null) {
    return (
      <Panel title="Ownership Category" eyebrow="Category and provenance from the evidence record">
        <p className={NOTE_CLASS}>No supported ownership category is recorded.</p>
      </Panel>
    );
  }
  return (
    <Panel title="Ownership Category" eyebrow="Category and provenance from the evidence record">
      <CategoryDetails category={props.category} />
    </Panel>
  );
};

const RevenueStreamHeading = (
  props: DeepReadonly<{ currency: AtlasRevenueMix["currency"]; stream: RevenueStream }>,
): ReactElement => (
  <div>
    <div className="font-serif">{props.stream.stream}</div>
    <p className="mt-1 text-sm text-muted-foreground">
      {formatAmount(props.stream.amount, props.currency ?? null)} · {formatPercent(props.stream.share_pct)}
    </p>
  </div>
);

const RevenueStreamRow = (
  props: DeepReadonly<{ currency: AtlasRevenueMix["currency"]; stream: RevenueStream }>,
): ReactElement => (
  <li className="rounded-xl border border-white/5 bg-black/20 p-4">
    <div className="flex flex-wrap items-start justify-between gap-3">
      <RevenueStreamHeading currency={props.currency} stream={props.stream} />
      <span className={CHIP_CLASS}>{props.stream.tier}</span>
    </div>
    {optionalText(props.stream.evidence_class) && (
      <p className="mt-2 font-mono text-xs uppercase tracking-widest text-muted-foreground">
        Evidence class: {props.stream.evidence_class}
      </p>
    )}
  </li>
);

const REVENUE_BAR_COLORS = [
  "fill-sky-500",
  "fill-emerald-500",
  "fill-amber-500",
  "fill-violet-500",
  "fill-rose-500",
] as const;

const clampPercent = (value: number): number => Math.min(100, Math.max(0, value));

const describeUnknownShare = (unknownShare: number | null): string => {
  if (unknownShare === null) {
    return "Unknown share not reported";
  }
  return `Unknown share: ${formatPercent(unknownShare)}`;
};

const describeRevenueMix = (mix: DeepReadonly<AtlasRevenueMix>): string =>
  [
    ...mix.streams.map((stream) => `${stream.stream}: ${formatPercent(stream.share_pct)}, ${stream.tier} tier`),
    describeUnknownShare(mix.unknown_share_pct ?? null),
  ].join(". ");

interface SegmentLayout {
  readonly endX: number;
  readonly rects: readonly ReactElement[];
}

const buildSegmentRects = (
  streams: DeepReadonly<RevenueStream[]>,
): SegmentLayout => {
  let segmentX = 0;
  const rects: ReactElement[] = [];
  for (const [index, stream] of streams.entries()) {
    const width = clampPercent(stream.share_pct);
    rects.push(
      <rect
        className={REVENUE_BAR_COLORS[index % REVENUE_BAR_COLORS.length]}
        height="100"
        key={stream.claim_id ?? `${stream.stream}-${index}`}
        width={width}
        x={segmentX}
        y="0"
      />,
    );
    segmentX += width;
  }
  return { endX: segmentX, rects };
};

const UnknownShareRect = (props: Readonly<{ share: number | null; start: number }>): ReactElement | null => {
  if (props.share === null) {
    return null;
  }
  return <rect className="fill-slate-500" height="100" width={clampPercent(props.share)} x={props.start} y="0" />;
};

const RevenueBar = (props: Readonly<{ mix: DeepReadonly<AtlasRevenueMix> }>): ReactElement => {
  const unknownShare = props.mix.unknown_share_pct ?? null;
  if (props.mix.streams.length === 0 && unknownShare === null) {
    return <p className="text-sm text-muted-foreground">Revenue shares are not reported; no segmented bar is available.</p>;
  }
  const { endX, rects } = buildSegmentRects(props.mix.streams);
  return (
    <div className="h-5 overflow-hidden rounded-full border border-white/10 bg-black/40">
      <svg aria-hidden="true" className="block h-full w-full" preserveAspectRatio="none" viewBox="0 0 100 100">
        {rects}
        <UnknownShareRect share={unknownShare} start={endX} />
      </svg>
    </div>
  );
};

const RevenueMixStack = (props: Readonly<{ mix: DeepReadonly<AtlasRevenueMix> }>): ReactElement => (
  <figure className="m-0 space-y-2">
    <RevenueBar mix={props.mix} />
    <figcaption className="sr-only">{describeRevenueMix(props.mix)}</figcaption>
    <p className="text-xs text-muted-foreground">Widths use recorded shares; missing or unknown shares are not estimated.</p>
  </figure>
);

const RevenueMixMetadata = (props: Readonly<{ mix: DeepReadonly<AtlasRevenueMix> }>): ReactElement => (
  <div className="flex flex-wrap gap-x-4 gap-y-1 font-mono text-xs uppercase tracking-widest text-muted-foreground">
    {optionalText(props.mix.period) && <span>Period: {props.mix.period}</span>}
    {props.mix.total_revenue !== null && props.mix.total_revenue !== undefined && (
      <span>Total: {formatAmount(props.mix.total_revenue, props.mix.currency ?? null)}</span>
    )}
  </div>
);

const RevenueStreams = (props: Readonly<{ mix: DeepReadonly<AtlasRevenueMix> }>): ReactElement => {
  if (props.mix.streams.length === 0) {
    return (
      <p className={NOTE_CLASS}>No named revenue streams are recorded.</p>
    );
  }

  return (
    <ul className="space-y-2">
      {props.mix.streams.map((stream) => (
        <RevenueStreamRow key={stream.claim_id ?? stream.stream} currency={props.mix.currency} stream={stream} />
      ))}
    </ul>
  );
};

const UnknownRevenueShare = (props: Readonly<{ share: number | null | undefined }>): ReactElement => {
  if (props.share === null || props.share === undefined) {
    return <p className="text-xs text-muted-foreground">Unknown revenue share is not reported separately.</p>;
  }

  return (
    <div className="flex items-center justify-between gap-3 rounded-xl border border-dashed border-white/15 bg-black/20 p-4 text-sm">
      <span className="font-serif">Unknown revenue share</span>
      <span className="font-mono text-muted-foreground">{formatPercent(props.share)} · unknown tier</span>
    </div>
  );
};

const RevenueMixPanel = (props: Readonly<{ mix: DeepReadonly<AtlasRevenueMix> | null }>): ReactElement => {
  if (props.mix === null) {
    return (
      <Panel title="Revenue Mix" eyebrow="Recorded revenue streams and evidence tiers">
        <p className={NOTE_CLASS}>Revenue mix is not reported in the available evidence.</p>
      </Panel>
    );
  }

  return (
    <Panel title="Revenue Mix" eyebrow="Recorded revenue streams and evidence tiers">
      <div className="space-y-3">
        <RevenueMixMetadata mix={props.mix} />
        <RevenueMixStack mix={props.mix} />
        <RevenueStreams mix={props.mix} />
        <UnknownRevenueShare share={props.mix.unknown_share_pct} />
      </div>
    </Panel>
  );
};

export { OwnershipCategoryPanel, RevenueMixPanel };
