declare module "d3-geo" {
  interface GeoCentroidInput {
    readonly geometry?: Readonly<{ readonly coordinates?: unknown }> | null;
    readonly properties?: Readonly<{
      readonly ADM0_A3?: string;
      readonly ISO_A2?: string;
      readonly NAME?: string;
    }>;
    readonly type?: string;
  }

  /** Return the spherical centroid as [longitude, latitude] in degrees. */
  function geoCentroid(input: GeoCentroidInput): [number, number];

  interface GeoFeatureCollectionInput {
    readonly features: readonly GeoCentroidInput[];
    readonly type: "FeatureCollection";
  }

  type GeoExtent = readonly [readonly [number, number], readonly [number, number]];

  interface GeoProjection {
    /** Scale and translate so `object` fills `extent` ([[x0, y0], [x1, y1]] in pixels). */
    readonly fitExtent: (
      extent: GeoExtent,
      object: GeoCentroidInput | GeoFeatureCollectionInput,
    ) => GeoProjection;
  }

  /** The Natural Earth pseudo-cylindrical projection. */
  function geoNaturalEarth1(): GeoProjection;

  /** SVG path data for a feature drawn through `projection`; null when it has no geometry. */
  function geoPath(projection: GeoProjection): (object: GeoCentroidInput) => string | null;

  export { geoCentroid, geoNaturalEarth1, geoPath };
  export type { GeoProjection };
}
