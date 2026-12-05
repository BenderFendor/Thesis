"use client";

import { geoNaturalEarth1, geoPath } from "d3-geo";
import type { GeoProjection } from "d3-geo";
import { useCallback, useMemo, useRef, useState } from "react";
import { getCountryIso } from "@/lib/globe-country";
import type { CountryFeature } from "@/lib/globe-country";
import { useGlobeCounts, useGlobeCountryData } from "./interactive-globe-hooks";
import { useGlobeResize } from "./interactive-globe-lifecycle";
import { ZERO_COUNT, computeCapColor, computeStrokeColor, polygonHeat } from "./interactive-globe-visuals";
import type { PolygonHeat } from "./interactive-globe-visuals";
import type { ReadonlyInteractiveGlobeProps } from "./interactive-globe-types";

/** Land under the coverage colours, which are translucent so the globe texture shows through. */
const LAND_COLOR = "rgba(148, 163, 184, 0.16)";
/** Margin around the world, in pixels. */
const WORLD_MARGIN = 12;
/** A selected country is fitted into the middle half of the map, so its neighbours stay visible. */
const FOCUS_INSET = 0.25;

type CountryMapProps = Pick<
  ReadonlyInteractiveGlobeProps,
  "articles" | "countryMetrics" | "onCountrySelect" | "selectedCountry"
>;

interface MapCountry {
  readonly feature: CountryFeature;
  readonly heat: PolygonHeat;
  readonly iso: string;
  readonly name: string;
  readonly path: string;
}

type ValueChangeEvent = Readonly<{ currentTarget: Readonly<{ value: string }> }>;

interface Dimensions {
  readonly height: number;
  readonly width: number;
}

const fitProjection = (
  dimensions: Dimensions,
  countries: readonly CountryFeature[],
  focus: CountryFeature | null,
): GeoProjection => {
  const { height, width } = dimensions;
  if (focus !== null) {
    return geoNaturalEarth1().fitExtent(
      [
        [width * FOCUS_INSET, height * FOCUS_INSET],
        [width * (1 - FOCUS_INSET), height * (1 - FOCUS_INSET)],
      ],
      focus,
    );
  }
  return geoNaturalEarth1().fitExtent(
    [
      [WORLD_MARGIN, WORLD_MARGIN],
      [width - WORLD_MARGIN, height - WORLD_MARGIN],
    ],
    { features: countries, type: "FeatureCollection" },
  );
};

const useMapCountries = (props: Readonly<CountryMapProps>, dimensions: Dimensions) => {
  const { visibleCountries } = useGlobeCountryData();
  const { displayCounts, maxCount, maxMentionCount, mentionCounts } = useGlobeCounts(
    props.articles,
    props.countryMetrics,
    visibleCountries,
  );
  const { selectedCountry } = props;
  // Compare only with a selection: features without an ISO code (N. Cyprus, Somaliland) give
  // null, which would otherwise match "nothing selected".
  const focus = useMemo(() => {
    if (selectedCountry === null) {
      return null;
    }
    return visibleCountries.find((feature) => getCountryIso(feature) === selectedCountry) ?? null;
  }, [selectedCountry, visibleCountries]);
  const countries = useMemo((): MapCountry[] => {
    if (dimensions.width <= ZERO_COUNT || dimensions.height <= ZERO_COUNT) {
      return [];
    }
    const draw = geoPath(fitProjection(dimensions, visibleCountries, focus));
    return visibleCountries.flatMap((feature) => {
      const iso = getCountryIso(feature);
      const path = draw(feature);
      if (iso === null || path === null) {
        return [];
      }
      const heat = polygonHeat(feature, displayCounts, mentionCounts, maxCount, maxMentionCount);
      return [{ feature, heat, iso, name: feature.properties.NAME ?? iso, path }];
    });
  }, [dimensions, displayCounts, focus, maxCount, maxMentionCount, mentionCounts, visibleCountries]);
  return { countries, limits: { maxCount, maxMentionCount } };
};

interface CountryAreaProps {
  readonly color: string;
  readonly country: MapCountry;
  readonly onHover: (feature: CountryFeature | null) => void;
  readonly onSelect: (iso: string, name: string) => void;
  readonly stroke: string;
}

const CountryArea = (props: Readonly<CountryAreaProps>) => {
  const { country, onHover, onSelect } = props;
  const select = useCallback(() => {
    onSelect(country.iso, country.name);
  }, [country.iso, country.name, onSelect]);
  const handleEnter = useCallback(() => {
    onHover(country.feature);
  }, [country.feature, onHover]);
  const handleLeave = useCallback(() => {
    onHover(null);
  }, [onHover]);
  return (
    <g>
      <path d={country.path} fill={LAND_COLOR} />
      <path
        className="cursor-pointer"
        d={country.path}
        fill={props.color}
        onClick={select}
        onMouseEnter={handleEnter}
        onMouseLeave={handleLeave}
        stroke={props.stroke}
        strokeWidth={0.6}
      >
        <title>{`${country.name}: ${country.heat.sourceCount} local outlets, ${country.heat.mentionCount} external mentions`}</title>
      </path>
    </g>
  );
};

interface CountryPickerProps {
  readonly countries: readonly MapCountry[];
  readonly onSelect: (iso: string, name: string) => void;
  readonly selectedCountry: string | null;
}

/**
 * Picks a country by name: the map's keyboard path, and easier than tapping a small country.
 * @param {CountryPickerProps} props The map's countries, the selection and its setter.
 * @returns {ReactElement} A labelled select of the countries with coverage.
 */
const CountryPicker = (props: Readonly<CountryPickerProps>) => {
  const { countries, onSelect } = props;
  const covered = useMemo(
    () =>
      countries
        .filter((country) => country.heat.sourceCount > ZERO_COUNT || country.heat.mentionCount > ZERO_COUNT)
        .toSorted((left, right) => left.name.localeCompare(right.name)),
    [countries],
  );
  const handleChange = useCallback(
    ({ currentTarget: { value } }: ValueChangeEvent) => {
      const choice = covered.find((country) => country.iso === value);
      onSelect(choice?.iso ?? "", choice?.name ?? "");
    },
    [covered, onSelect],
  );
  return (
    <label className="absolute right-3 top-36 z-20 lg:left-1/2 lg:right-auto lg:top-20 lg:-translate-x-1/2">
      <span className="sr-only">Country</span>
      <select
        className="rounded-full border border-white/10 bg-black/60 px-3 py-1.5 font-mono text-xs uppercase tracking-widest text-foreground backdrop-blur-xl"
        onChange={handleChange}
        value={props.selectedCountry ?? ""}
      >
        <option value="">World</option>
        {covered.map((country) => (
          <option key={`${country.iso}:${country.name}`} value={country.iso}>
            {country.name}
          </option>
        ))}
      </select>
    </label>
  );
};

/**
 * A flat world map of the coverage the globe shows: the same counts, colours and country
 * selection. A selected country is fitted into view; selecting it again shows the whole world.
 * It needs no WebGL, so it suits phones and machines where the globe is slow.
 * @param {CountryMapProps} props The globe's articles, coverage metrics and country selection.
 * @returns {ReactElement} The map and its country picker.
 */
const CountryMap = (props: Readonly<CountryMapProps>) => {
  const containerRef = useRef<HTMLDivElement>(null);
  const [dimensions, setDimensions] = useState<Dimensions>({ height: 0, width: 0 });
  useGlobeResize(containerRef, setDimensions);
  const [hovered, setHovered] = useState<CountryFeature | null>(null);
  const { countries, limits } = useMapCountries(props, dimensions);
  const { onCountrySelect, selectedCountry } = props;
  const handleSelect = useCallback(
    (iso: string, name: string) => {
      if (iso === "" || iso === selectedCountry) {
        onCountrySelect(null, null);
        return;
      }
      onCountrySelect(iso, name);
    },
    [onCountrySelect, selectedCountry],
  );
  return (
    <div ref={containerRef} className="relative h-full w-full">
      <svg
        aria-label="World map of news coverage by country"
        className="block h-full w-full"
        height={dimensions.height}
        width={dimensions.width}
      >
        {countries.map((country) => (
          <CountryArea
            color={computeCapColor(country.feature, country.heat, limits, hovered, selectedCountry)}
            country={country}
            key={`${country.iso}:${country.name}`}
            onHover={setHovered}
            onSelect={handleSelect}
            stroke={computeStrokeColor(country.feature, country.heat, hovered, selectedCountry)}
          />
        ))}
      </svg>
      <CountryPicker countries={countries} onSelect={handleSelect} selectedCountry={selectedCountry} />
    </div>
  );
};

export { CountryMap };
