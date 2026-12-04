import type {
  FactCheckResult,
  FactCheckStatus,
  FactCheckStatusFilter,
} from "../lib/article-detail-modal-data";

const STATUS_FILTERS: FactCheckStatusFilter[] = [
  "all",
  "verified",
  "partially-verified",
  "unverified",
  "false",
];

const VERIFICATION_LABEL_MAP = {
  false: "false",
  "partially-verified": "partially verified",
  unverified: "unverified",
  verified: "verified",
} satisfies Record<FactCheckStatus, string>;

const VERIFICATION_STYLE_MAP = {
  false: "bg-status-error/15 text-status-error border border-status-error/40",
  "partially-verified": "bg-status-warn/15 text-status-warn border border-status-warn/40",
  unverified: "bg-muted/20 text-muted-foreground border border-border/40",
  verified: "bg-primary/15 text-primary border border-primary/40",
} satisfies Record<FactCheckStatus, string>;

const getConfidenceColor = (confidence: FactCheckResult["confidence"]) => {
  switch (confidence) {
    case "high": {
      return "bg-primary/15 text-primary border border-primary/40";
    }
    case "medium": {
      return "bg-status-warn/15 text-status-warn border border-status-warn/40";
    }
    case "low": {
      return "bg-status-error/15 text-status-error border border-status-error/40";
    }
    default: {
      return "bg-muted/20 text-muted-foreground border border-border/40";
    }
  }
};

export { STATUS_FILTERS, VERIFICATION_LABEL_MAP, VERIFICATION_STYLE_MAP, getConfidenceColor };
