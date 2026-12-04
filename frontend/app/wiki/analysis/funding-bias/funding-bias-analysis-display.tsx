import type { ReactElement, ReactNode } from "react";
import type {
  FundingBiasAnalysisResponse,
  FundingBiasStatistic,
} from "@/features/intelligence-atlas/lib/atlas-schema";
import { Panel } from "@/features/wiki/ui/wiki-primitives";
import type { DeepReadonly } from "@/lib/deep-readonly";
import { formatArticleDate } from "@/lib/date-formatters";

type FundingBiasAnalysisViewData = FundingBiasAnalysisResponse;

type FundingBiasMergeView = NonNullable<FundingBiasAnalysisViewData["merges"]>[number];

interface AnalysisProvenancePanelProps {
  readonly adequate: boolean | null | undefined;
  readonly excludedWithoutOwnershipCategory: number | null | undefined;
  readonly inputTiers: FundingBiasAnalysisViewData["input_tiers"];
  readonly merges: FundingBiasAnalysisViewData["merges"];
}

interface FundingBiasMethodologyView {
  readonly locked_at: string;
  readonly preregistration_id: string;
  readonly specification: FundingBiasSpecificationView;
}

interface FundingBiasSpecificationView {
  readonly limitations: readonly string[];
  readonly measure?: string | undefined;
  readonly population?: string | undefined;
}

interface FundingBiasStatisticView extends Readonly<Pick<FundingBiasStatistic, "n">> {
  readonly chi_square?: number | null | undefined;
  readonly cols: readonly string[];
  readonly cramers_v?: number | null | undefined;
  readonly interpretation?: string | null | undefined;
  readonly note?: string | null | undefined;
  readonly rows: readonly string[];
  readonly table: readonly (readonly number[])[];
}

interface SecondaryAnalysisPanelProps {
  readonly analysis: NonNullable<FundingBiasAnalysisViewData["secondary"]> | null | undefined;
}

interface MethodologyContentProps {
  readonly algorithmVersion: string | null | undefined;
  readonly methodology: FundingBiasMethodologyView;
  readonly specification: FundingBiasSpecificationView;
}

interface MethodologyMetadataProps {
  readonly algorithmVersion: string | null | undefined;
  readonly methodology: FundingBiasMethodologyView;
}

interface MethodologyPanelProps {
  readonly algorithmVersion: string | null | undefined;
  readonly methodology: FundingBiasMethodologyView | undefined;
}

interface ContingencyTableRowProps {
  readonly columns: readonly string[];
  readonly counts: readonly number[];
  readonly row: string;
}

interface ContingencyTableProps {
  readonly statistic: FundingBiasStatisticView;
}

interface ContingencyTablePanelProps {
  readonly populationSize: number;
  readonly statistic: FundingBiasStatisticView | undefined;
}

const DECIMAL_PLACES = 3;
const EMPTY_COUNT = 0;
const EMPTY_COUNTS: readonly number[] = [];
const EMPTY_LIST_SIZE = 0;

const getLimitations = (
  methodology: Readonly<FundingBiasMethodologyView> | undefined,
): readonly string[] | undefined => {
  if (methodology === undefined) {
    return undefined;
  }
  const limitations = [...new Set(methodology.specification.limitations)];
  if (limitations.length === EMPTY_LIST_SIZE) {
    return undefined;
  }
  return limitations;
};

const formatStatistic = (value: number | null | undefined, fallback: string): string => {
  const numericValue = value ?? Number.NaN;
  if (Number.isNaN(numericValue)) {
    return fallback;
  }
  return numericValue.toFixed(DECIMAL_PLACES);
};

const AdequacyStatus = (props: Readonly<{ value: boolean | null | undefined }>): ReactNode => {
  let status = "Not reported";
  if (props.value === true) {
    status = "Adequate";
  } else if (props.value === false) {
    status = "Not adequate";
  } else if (props.value === null) {
    status = "Not calculated in this trace";
  }
  return <span>{status}</span>;
};

const MergeRecordItem = (props: DeepReadonly<{ merge: FundingBiasMergeView }>) => (
  <li className="rounded-lg border border-white/5 bg-black/20 p-3 text-sm">
    <span className="font-mono text-xs uppercase tracking-widest text-muted-foreground">
      {props.merge.axis}
    </span>
    <p className="mt-1">{props.merge.from.join(", ")} → {props.merge.into}</p>
  </li>
);

const CategoryMergeSummary = (
  props: DeepReadonly<{ merges: readonly FundingBiasMergeView[] | null | undefined }>,
): ReactNode => {
  if (props.merges === undefined || props.merges === null) {
    return <p className="mt-2 text-sm text-muted-foreground">Category merges were not recorded.</p>;
  }
  if (props.merges.length === 0) {
    return <p className="mt-2 text-sm text-muted-foreground">No category merges were recorded.</p>;
  }
  return (
    <ul className="mt-2 space-y-2">
      {props.merges.map((merge) => <MergeRecordItem key={`${merge.axis}-${merge.from.join("-")}-${merge.into}`} merge={merge} />)}
    </ul>
  );
};

const InputTierItem = (props: Readonly<{ count: number; tier: string }>) => (
  <li className="rounded-full border border-white/10 px-3 py-1 text-xs">
    {props.tier}: {props.count}
  </li>
);

const InputTierSummary = (
  props: DeepReadonly<{ inputTiers: FundingBiasAnalysisViewData["input_tiers"] | null }>,
): ReactNode => {
  if (props.inputTiers === undefined || props.inputTiers === null) {
    return <p className="mt-2 text-sm text-muted-foreground">Input-tier counts were not recorded.</p>;
  }
  const entries = Object.entries(props.inputTiers);
  if (entries.length === 0) {
    return <p className="mt-2 text-sm text-muted-foreground">No input-tier counts were recorded.</p>;
  }
  return (
    <ul className="mt-2 flex flex-wrap gap-2">
      {entries.map(([tier, count]) => <InputTierItem key={tier} count={count} tier={tier} />)}
    </ul>
  );
};

const AdequacyField = (props: Readonly<{ adequate: boolean | null | undefined }>) => (
  <div>
    <div className="font-mono text-xs uppercase tracking-widest text-muted-foreground">Adequacy</div>
    <p className="mt-1 text-sm"><AdequacyStatus value={props.adequate} /></p>
  </div>
);

const ExcludedOutletField = (props: Readonly<{ count: number | null | undefined }>) => {
  if (props.count === undefined) {
    return null;
  }
  return (
    <div>
      <div className="font-mono text-xs uppercase tracking-widest text-muted-foreground">
        Excluded without ownership category
      </div>
      <p className="mt-1 text-sm">{props.count ?? "Not recorded"}</p>
    </div>
  );
};

const AnalysisProvenanceQuality = (
  props: Readonly<Pick<AnalysisProvenancePanelProps, "adequate" | "excludedWithoutOwnershipCategory">>,
) => (
  <div className="grid gap-3 sm:grid-cols-2">
    <AdequacyField adequate={props.adequate} />
    <ExcludedOutletField count={props.excludedWithoutOwnershipCategory} />
  </div>
);

const CategoryMergeField = (props: DeepReadonly<{ merges: AnalysisProvenancePanelProps["merges"] }>) => (
  <div>
    <div className="font-mono text-xs uppercase tracking-widest text-muted-foreground">Category merges</div>
    <CategoryMergeSummary merges={props.merges} />
  </div>
);

const InputTiersField = (props: DeepReadonly<{ inputTiers: AnalysisProvenancePanelProps["inputTiers"] }>) => (
  <div>
    <div className="font-mono text-xs uppercase tracking-widest text-muted-foreground">
      Input evidence tiers
    </div>
    <InputTierSummary inputTiers={props.inputTiers} />
  </div>
);

const AnalysisProvenanceRows = (props: DeepReadonly<AnalysisProvenancePanelProps>): ReactElement => (
  <div className="space-y-4 rounded-xl border border-white/5 bg-black/20 p-4">
    <AnalysisProvenanceQuality
      adequate={props.adequate}
      excludedWithoutOwnershipCategory={props.excludedWithoutOwnershipCategory}
    />
    <CategoryMergeField merges={props.merges} />
    <InputTiersField inputTiers={props.inputTiers} />
  </div>
);

const AnalysisProvenancePanel = (props: DeepReadonly<AnalysisProvenancePanelProps>): ReactElement => (
  <Panel title="Adequacy & Evidence Tiers" eyebrow="Trace-level sample quality and category handling">
    <AnalysisProvenanceRows
      adequate={props.adequate}
      excludedWithoutOwnershipCategory={props.excludedWithoutOwnershipCategory}
      inputTiers={props.inputTiers}
      merges={props.merges}
    />
  </Panel>
);

const AssociationStats = (props: Readonly<{ statistic: FundingBiasStatisticView }>) => (
  <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
    <StatTile label="n" value={String(props.statistic.n)} />
    <StatTile label="Chi-square" value={formatStatistic(props.statistic.chi_square, "—")} />
    <StatTile label="Cramer's V" value={formatStatistic(props.statistic.cramers_v, "—")} />
    <StatTile label="Interpretation" value={props.statistic.interpretation ?? "not computable"} />
  </div>
);

const StatisticNote = (props: Readonly<{ note: string | null | undefined }>): ReactNode => {
  const resolvedNote = props.note ?? "";
  if (resolvedNote === "") {
    return null;
  }
  return <p className="mt-3 text-xs text-muted-foreground">{resolvedNote}</p>;
};

const AssociationContent = (props: Readonly<{ statistic: FundingBiasStatisticView }>) => (
  <>
    <AssociationStats statistic={props.statistic} />
    <StatisticNote note={props.statistic.note} />
  </>
);

const AssociationPanel = (props: Readonly<{ statistic: FundingBiasStatisticView | undefined }>): ReactNode => {
  if (props.statistic === undefined) {
    return null;
  }
  return (
    <Panel title="Association Statistic" eyebrow="Cramer's V">
      <AssociationContent statistic={props.statistic} />
    </Panel>
  );
};

const ContingencyTableRow = (props: ContingencyTableRowProps) => (
  <tr className="border-t border-white/5">
    <th scope="row" className="p-2 text-left font-serif">{props.row}</th>
    {props.columns.map((column, columnIndex) => (
      <td key={column} className="p-2 text-right font-mono text-xs">
        {props.counts[columnIndex] ?? EMPTY_COUNT}
      </td>
    ))}
  </tr>
);

const ContingencyTableBody = (props: ContingencyTableProps) => (
  <tbody>
    {props.statistic.rows.map((row, rowIndex) => (
      <ContingencyTableRow
        key={row}
        columns={props.statistic.cols}
        counts={props.statistic.table[rowIndex] ?? EMPTY_COUNTS}
        row={row}
      />
    ))}
  </tbody>
);

const ContingencyTableHeaderRow = (props: Readonly<{ columns: readonly string[] }>) => (
  <tr>
    <th
      scope="col"
      className="p-2 text-left font-mono text-xs uppercase tracking-widest text-muted-foreground"
    >
      Funding \ Bias
    </th>
    {props.columns.map((column) => (
      <th
        key={column}
        scope="col"
        className="p-2 text-right font-mono text-xs uppercase tracking-widest text-muted-foreground"
      >
        {column}
      </th>
    ))}
  </tr>
);

const ContingencyTableHead = (props: Readonly<{ columns: readonly string[] }>) => (
  <thead>
    <ContingencyTableHeaderRow columns={props.columns} />
  </thead>
);

const ContingencyTable = (props: ContingencyTableProps) => (
  <div className="overflow-x-auto rounded-2xl border border-white/5 bg-black/20 p-5">
    <table className="w-full border-collapse text-sm">
      <caption className="sr-only">Recorded outlet counts by funding and bias category</caption>
      <ContingencyTableHead columns={props.statistic.cols} />
      <ContingencyTableBody statistic={props.statistic} />
    </table>
  </div>
);

const ContingencyTablePanel = (props: ContingencyTablePanelProps): ReactNode => {
  if (props.statistic === undefined) {
    return null;
  }
  return (
    <Panel title="Contingency Table" eyebrow={`${props.populationSize} outlets in the population`}>
      <ContingencyTable statistic={props.statistic} />
    </Panel>
  );
};

const LimitationItem = (props: Readonly<{ limitation: string }>) => (
  <li className="flex gap-2">
    <span className="text-muted-foreground">-</span>
    <span>{props.limitation}</span>
  </li>
);

const LimitationsList = (props: Readonly<{ limitations: readonly string[] }>) => (
  <ul className="space-y-2 rounded-2xl border border-white/5 bg-black/20 p-5 text-sm leading-relaxed text-foreground/90">
    {props.limitations.map((limitation) => <LimitationItem key={limitation} limitation={limitation} />)}
  </ul>
);

const LimitationsPanel = (props: Readonly<{ methodology: FundingBiasMethodologyView | undefined }>): ReactNode => {
  const limitations = getLimitations(props.methodology);
  if (limitations === undefined) {
    return null;
  }
  return (
    <Panel title="Limitations" eyebrow="Preregistered before the data was seen">
      <LimitationsList limitations={limitations} />
    </Panel>
  );
};

const MethodologyField = (props: Readonly<{ label: string; value: string | undefined }>) => {
  const value = props.value ?? "Not specified";
  return (
    <div>
      <div className="font-mono text-xs uppercase tracking-widest text-muted-foreground">
        {props.label}
      </div>
      <p className="mt-1 text-foreground/90">{value}</p>
    </div>
  );
};

const AlgorithmVersion = (props: Readonly<{ value: string | null | undefined }>): ReactNode => {
  const version = props.value ?? "";
  if (version === "") {
    return null;
  }
  return <span>Algorithm {version}</span>;
};

const MethodologyMetadata = (props: MethodologyMetadataProps) => (
  <div className="flex flex-wrap items-center gap-3 pt-1 font-mono text-xs uppercase tracking-widest text-muted-foreground">
    <span>Locked {formatArticleDate(props.methodology.locked_at)}</span>
    <span>Preregistration {props.methodology.preregistration_id}</span>
    <AlgorithmVersion value={props.algorithmVersion} />
  </div>
);

const MethodologyContent = (props: MethodologyContentProps) => (
  <div className="space-y-3 rounded-2xl border border-white/5 bg-black/20 p-5 text-sm leading-relaxed">
    <MethodologyField label="Population" value={props.specification.population} />
    <MethodologyField label="Measure" value={props.specification.measure} />
    <MethodologyMetadata algorithmVersion={props.algorithmVersion} methodology={props.methodology} />
  </div>
);

const MethodologyPanel = (props: MethodologyPanelProps): ReactNode => {
  if (props.methodology === undefined) {
    return null;
  }
  return (
    <Panel title="Methodology" eyebrow="Locked before computation">
      <MethodologyContent
        specification={props.methodology.specification}
        methodology={props.methodology}
        algorithmVersion={props.algorithmVersion}
      />
    </Panel>
  );
};

const StatTile = (props: Readonly<{ label: string; value: string }>) => (
  <div className="rounded-2xl border border-white/5 bg-black/20 p-4">
    <div className="font-mono text-xs uppercase tracking-widest text-muted-foreground">
      {props.label}
    </div>
    <div className="mt-2 font-serif text-xl">{props.value}</div>
  </div>
);

const SecondaryAnalysisContent = (props: DeepReadonly<{ analysis: NonNullable<SecondaryAnalysisPanelProps["analysis"]> }>) => (
  <div className="space-y-4">
    <SecondaryAnalysisStats analysis={props.analysis} />
    <CategoryMergeField merges={props.analysis.merges} />
    <InputTiersField inputTiers={props.analysis.input_tiers} />
    <ContingencyTable statistic={props.analysis} />
  </div>
);

const SecondaryAnalysisStats = (props: DeepReadonly<{ analysis: NonNullable<SecondaryAnalysisPanelProps["analysis"]> }>) => (
  <div className="rounded-xl border border-white/5 bg-black/20 p-4">
    <div className="font-mono text-xs uppercase tracking-widest text-muted-foreground">Adequacy</div>
    <p className="mt-1 text-sm"><AdequacyStatus value={props.analysis.adequate} /></p>
    <AssociationStats statistic={props.analysis} />
    <StatisticNote note={props.analysis.note} />
  </div>
);


const SecondaryAnalysisPanel = (props: DeepReadonly<SecondaryAnalysisPanelProps>): ReactNode => {
  const analysis = props.analysis;
  if (analysis === undefined || analysis === null) {
    return null;
  }
  return (
    <Panel title="Secondary Analysis" eyebrow={`Axis: ${analysis.axis}`}>
      <SecondaryAnalysisContent analysis={analysis} />
    </Panel>
  );
};

const CorrelationCaption = () => (
  <p className="rounded-xl border border-white/5 bg-black/10 px-4 py-3 text-xs leading-relaxed text-muted-foreground">
    Correlation shown, not proven causation — values are attributed to their sources.
  </p>
);

const AvailableAnalysis = (props: DeepReadonly<{ data: FundingBiasAnalysisViewData }>) => (
  <>
    <MethodologyPanel
      methodology={props.data.methodology ?? undefined}
      algorithmVersion={props.data.algorithm_version}
    />
    <AnalysisProvenancePanel
      adequate={props.data.adequate}
      excludedWithoutOwnershipCategory={props.data.excluded_without_ownership_category}
      inputTiers={props.data.input_tiers}
      merges={props.data.merges}
    />
    <ContingencyTablePanel
      populationSize={props.data.population_size}
      statistic={props.data.statistic ?? undefined}
    />
    <AssociationPanel statistic={props.data.statistic ?? undefined} />
    <SecondaryAnalysisPanel analysis={props.data.secondary} />
    <LimitationsPanel methodology={props.data.methodology ?? undefined} />
    <CorrelationCaption />
  </>
);

const UnavailableAnalysis = () => (
  <div className="rounded-2xl border border-white/5 bg-black/20 p-8 text-center">
    <p className="text-sm text-muted-foreground">
      No funding-analysis result is currently available in the stored Rust trace.
    </p>
  </div>
);

export { AvailableAnalysis, UnavailableAnalysis };
export type { FundingBiasAnalysisViewData };
