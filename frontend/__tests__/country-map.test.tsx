import { afterEach, beforeEach, describe, expect, it, jest } from "@jest/globals";
import { fireEvent, screen } from "@testing-library/react";

import { CountryMap } from "@/components/country-map";
import { renderWithQueryClient } from "@/test-utils/render-with-query-client";

type SelectCountry = (countryCode: string | null, countryName?: string | null) => void;

const square = (west: number, south: number) => ({
  coordinates: [
    [
      [west, south],
      [west, south + 10],
      [west + 10, south + 10],
      [west + 10, south],
      [west, south],
    ],
  ],
  type: "Polygon",
});

const COUNTRIES = {
  features: [
    { geometry: square(0, 40), properties: { ISO_A2: "FR", NAME: "France" }, type: "Feature" },
    { geometry: square(15, 10), properties: { ISO_A2: "TD", NAME: "Chad" }, type: "Feature" },
    { geometry: square(100, 60), properties: { ISO_A2: "MN", NAME: "Mongolia" }, type: "Feature" },
    // No ISO code, as for N. Cyprus and Somaliland in the Natural Earth file.
    { geometry: square(33, 35), properties: { ISO_A2: "-99", NAME: "Nowhere" }, type: "Feature" },
  ],
  type: "FeatureCollection",
};

// France has local outlets, Chad only external mentions, Mongolia no coverage.
const METRICS = {
  articles_with_country: 5,
  articles_without_country: 0,
  country_count: 2,
  counts: { TD: 2 },
  source_counts: { FR: 3 },
  total_articles: 5,
};
const NO_ARTICLES: readonly [] = [];

const setupMap = (): void => {
  Object.defineProperty(globalThis, "fetch", {
    configurable: true,
    value: jest.fn(() => Promise.resolve({ json: () => Promise.resolve(COUNTRIES), ok: true })),
    writable: true,
  });
  globalThis.ResizeObserver = class ResizeObserver {
    observe() {}
    unobserve() {}
    disconnect() {}
  };
  jest
    .spyOn(HTMLElement.prototype, "getBoundingClientRect")
    .mockReturnValue(DOMRect.fromRect({ height: 400, width: 800 }));
};

// A country's tooltip `<title>` sits inside the path that takes the click.
const countryArea = async (name: Readonly<RegExp>): Promise<Element> => {
  const title = await screen.findByText(name);
  return title.closest("path") ?? title;
};

const renderMap = (onCountrySelect: SelectCountry, selectedCountry: string | null) =>
  renderWithQueryClient(
    <CountryMap
      articles={NO_ARTICLES}
      countryMetrics={METRICS}
      onCountrySelect={onCountrySelect}
      selectedCountry={selectedCountry}
    />,
  );

describe("countryMap", () => {
  beforeEach(setupMap);
  afterEach(() => {
    jest.restoreAllMocks();
  });

  it("draws every country and offers the covered ones by name", async () => {
    renderMap(jest.fn<SelectCountry>(), null);
    const picker = await screen.findByRole("combobox", { name: "Country" });

    await expect(countryArea(/^Mongolia:/u)).resolves.toHaveAttribute("d");
    expect([...picker.querySelectorAll("option")].map((option) => option.textContent)).toStrictEqual([
      "World",
      "Chad",
      "France",
    ]);
  });

  it("fits the whole world into the map when nothing is selected", async () => {
    const { container } = renderMap(jest.fn<SelectCountry>(), null);
    await countryArea(/^Mongolia:/u);
    const numbers = [...container.querySelectorAll("path")].flatMap((path) =>
      Array.from(String(path.getAttribute("d")).matchAll(/-?\d+(?:\.\d+)?/gu), Number),
    );

    expect(Math.min(...numbers)).toBeGreaterThanOrEqual(0);
    expect(Math.max(...numbers)).toBeLessThanOrEqual(800);
  });

  it("selects a country from the map or the picker", async () => {
    const onCountrySelect = jest.fn<SelectCountry>();
    renderMap(onCountrySelect, null);
    fireEvent.click(await countryArea(/^France: 3 local outlets/u));
    fireEvent.change(screen.getByRole("combobox", { name: "Country" }), {
      target: { value: "TD" },
    });

    expect(onCountrySelect.mock.calls).toStrictEqual([
      ["FR", "France"],
      ["TD", "Chad"],
    ]);
  });

  it("shows the world again when the selected country is chosen again", async () => {
    const onCountrySelect = jest.fn<SelectCountry>();
    renderMap(onCountrySelect, "FR");
    fireEvent.click(await countryArea(/^France:/u));
    fireEvent.change(screen.getByRole("combobox", { name: "Country" }), { target: { value: "" } });

    expect(onCountrySelect.mock.calls).toStrictEqual([
      [null, null],
      [null, null],
    ]);
  });
});
