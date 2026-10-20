const formatAmount = (amount: number, currency: string | null): string => {
  const formatted = String(amount);
  if (currency === null) {
    return formatted;
  }
  return `${formatted} ${currency}`;
};

const formatPercent = (value: number): string => `${value.toLocaleString()}%`;

const formatSignalKind = (kind: string): string =>
  kind
    .split("_")
    .map((part) => `${part.slice(0, 1).toUpperCase()}${part.slice(1)}`)
    .join(" ");

const optionalText = (value: string | null | undefined): value is string =>
  value !== null && value !== undefined && value.trim() !== "";

export { formatAmount, formatPercent, formatSignalKind, optionalText };
