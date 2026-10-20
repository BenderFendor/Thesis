import type { ReactElement } from "react";
import { Panel } from "@/features/wiki/ui/wiki-primitives";
import type { AtlasOwnershipCategory, AtlasRevenueMix } from "./lib/atlas-schema";
import type { DeepReadonly } from "@/lib/deep-readonly";
import { formatAmount, formatPercent, optionalText } from "./evidence-panel-helpers";

const OwnershipCategoryPanel = (
  props: Readonly<{ category: AtlasOwnershipCategory | null }>,
): ReactElement => {
  if (props.category === null) {
    return (
      <Panel title="Ownership Category" eyebrow="Category and provenance from the evidence record">
        <p className="rounded-xl border border-white/5 bg-black/20 p-4 text-sm text-muted-foreground">
          No supported ownership category is recorded.
        </p>
      </Panel>
    );
  }

  return (
    <Panel title="Ownership Category" eyebrow="Category and provenance from the evidence record">
      <div className="rounded-xl border border-white/5 bg-black/20 p-4">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="font-serif text-lg">{props.category.category}</div>
          <span className="rounded-full border border-white/10 px-2 py-1 font-mono text-[10px] uppercase tracking-widest text-muted-foreground">
            {props.category.source === "catalog" ? "catalog" : "derived"}
          </span>
        </div>
        {props.category.tier !== null && props.category.tier !== undefined && (
          <p className="mt-2 font-mono text-[10px] uppercase tracking-widest text-muted-foreground">
            Evidence tier: {props.category.tier}
          </p>
        )}
        {optionalText(props.category.owner_label) && (
          <p className="mt-3 text-sm text-muted-foreground">
            Recorded owner: {props.category.owner_label}
          </p>
        )}
      </div>
    </Panel>
  );
};

const RevenueStreamRow = (
  props: Readonly<{
    currency: AtlasRevenueMix["currency"];
    stream: AtlasRevenueMix["streams"][number];
  }>,
): ReactElement => (
  <li className="rounded-xl border border-white/5 bg-black/20 p-4">
    <div className="flex flex-wrap items-start justify-between gap-3">
      <div>
        <div className="font-serif">{props.stream.stream}</div>
        <p className="mt-1 text-sm text-muted-foreground">
          {formatAmount(props.stream.amount, props.currency ?? null)} · {formatPercent(props.stream.share_pct)}
        </p>
      </div>
      <span className="rounded-full border border-white/10 px-2 py-1 font-mono text-[10px] uppercase tracking-widest text-muted-foreground">
        {props.stream.tier}
      </span>
    </div>
    {optionalText(props.stream.evidence_class) && (
      <p className="mt-2 font-mono text-[10px] uppercase tracking-widest text-muted-foreground">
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

const RevenueMixStack = (props: Readonly<{ mix: DeepReadonly<AtlasRevenueMix> }>): ReactElement => {
  const unknownShare = props.mix.unknown_share_pct ?? null;
  const segments = props.mix.streams;
  const ariaParts = segments.map((stream) => `${stream.stream}: ${formatPercent(stream.share_pct)}, ${stream.tier} tier`);
  ariaParts.push(unknownShare === null ? "Unknown share not reported" : `Unknown share: ${formatPercent(unknownShare)}`);
  let segmentX = 0;
  const segmentRects: ReactElement[] = [];
  for (const [index, stream] of segments.entries()) {
    const width = clampPercent(stream.share_pct);
    segmentRects.push(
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

  return (
    <figure className="m-0 space-y-2">
      {segments.length > 0 || unknownShare !== null ? (
        <div className="h-5 overflow-hidden rounded-full border border-white/10 bg-black/40">
          <svg aria-hidden="true" className="block h-full w-full" preserveAspectRatio="none" viewBox="0 0 100 100">
            {segmentRects}
            {unknownShare !== null && (
              <rect
                className="fill-slate-500"
                height="100"
                width={clampPercent(unknownShare)}
                x={segmentX}
                y="0"
              />
            )}
          </svg>
        </div>
      ) : (
        <p className="text-sm text-muted-foreground">Revenue shares are not reported; no segmented bar is available.</p>
      )}
      <figcaption className="sr-only">{ariaParts.join(". ")}</figcaption>
      <p className="text-xs text-muted-foreground">Widths use recorded shares; missing or unknown shares are not estimated.</p>
    </figure>
  );
};

const RevenueMixMetadata = (props: Readonly<{ mix: DeepReadonly<AtlasRevenueMix> }>): ReactElement => (
  <div className="flex flex-wrap gap-x-4 gap-y-1 font-mono text-[10px] uppercase tracking-widest text-muted-foreground">
    {optionalText(props.mix.period) && <span>Period: {props.mix.period}</span>}
    {props.mix.total_revenue !== null && props.mix.total_revenue !== undefined && (
      <span>Total: {formatAmount(props.mix.total_revenue, props.mix.currency ?? null)}</span>
    )}
  </div>
);

const RevenueStreams = (props: Readonly<{ mix: DeepReadonly<AtlasRevenueMix> }>): ReactElement => {
  if (props.mix.streams.length === 0) {
    return (
      <p className="rounded-xl border border-white/5 bg-black/20 p-4 text-sm text-muted-foreground">
        No named revenue streams are recorded.
      </p>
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
        <p className="rounded-xl border border-white/5 bg-black/20 p-4 text-sm text-muted-foreground">
          Revenue mix is not reported in the available evidence.
        </p>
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
