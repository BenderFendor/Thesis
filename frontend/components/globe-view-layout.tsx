"use client";

import { ArticleDetailModal } from "./article-detail-modal";
import { CountryMap } from "./country-map";
import { CollapsedPanel } from "./globe-view-collapsed-panel";
import { FloatingHeader, IntensityPanel } from "./globe-view-shared";
import { GlobeViewExpandedDashboard } from "./globe-view-expanded-dashboard";
import { InteractiveGlobe } from "./interactive-globe";
import { WorldSurfaceSwitch, useWorldSurface } from "./world-surface";
import type { GlobeArticleModalProps, GlobeViewLayoutProps } from "./globe-view-layout-props";
import type { CollapsedPanelProps } from "./globe-view-collapsed-panel";
import type { FloatingHeaderProps, IntensityPanelProps } from "./globe-view-shared";
import type { GlobeViewExpandedDashboardProps } from "./globe-view-expanded-dashboard";

type GlobeFloatingHeaderAdapterProps = Readonly<{
  readonly header: FloatingHeaderProps;
}>;

const GlobeFloatingHeader = ({ header }: GlobeFloatingHeaderAdapterProps) => {
  const { onResetFocus: handleResetFocus } = header;
  return (
    <FloatingHeader
      articleCount={header.articleCount}
      focusLabel={header.focusLabel}
      globalArticleCount={header.globalArticleCount}
      isFocusExpanded={header.isFocusExpanded}
      localLensData={header.localLensData}
      onResetFocus={handleResetFocus}
      selectedCountry={header.selectedCountry}
    />
  );
};

type GlobeIntensityPanelAdapterProps = Readonly<{
  readonly panel: IntensityPanelProps;
}>;

const GlobeIntensityPanel = ({ panel }: GlobeIntensityPanelAdapterProps) => {
  const { onLightingChange: handleLightingChange } = panel;
  return (
    <IntensityPanel
      heatLabel={panel.heatLabel}
      isFocusExpanded={panel.isFocusExpanded}
      lightingMode={panel.lightingMode}
      onLightingChange={handleLightingChange}
    />
  );
};

type GlobeCollapsedPanelAdapterProps = Readonly<{
  readonly panel: CollapsedPanelProps;
}>;

const GlobeCollapsedPanel = ({ panel }: GlobeCollapsedPanelAdapterProps) => (
  <CollapsedPanel panel={panel} />
);

type GlobeExpandedDashboardAdapterProps = Readonly<{
  readonly dashboard: GlobeViewExpandedDashboardProps;
}>;

const GlobeExpandedDashboard = ({ dashboard }: GlobeExpandedDashboardAdapterProps) => {
  const { onClose: handleClose } = dashboard;
  return (
    <GlobeViewExpandedDashboard
      briefingTab={dashboard.briefingTab}
      isFocusExpanded={dashboard.isFocusExpanded}
      leftSidebar={dashboard.leftSidebar}
      onClose={handleClose}
      rightSidebar={dashboard.rightSidebar}
      sidebarTab={dashboard.sidebarTab}
      sourcesTab={dashboard.sourcesTab}
      topNav={dashboard.topNav}
    />
  );
};

type GlobeArticleModalAdapterProps = Readonly<{
  readonly modal: GlobeArticleModalProps;
}>;

const GlobeArticleModal = ({ modal }: GlobeArticleModalAdapterProps) => {
  const { onClose: handleClose } = modal;
  return <ArticleDetailModal article={modal.article} isOpen={modal.isOpen} onClose={handleClose} />;
};

type WorldSurfaceViewProps = Readonly<
  Pick<
    GlobeViewLayoutProps,
    "articles" | "countryMetrics" | "lightingMode" | "onCountrySelect" | "selectedCountry"
  > & { readonly surface: ReturnType<typeof useWorldSurface>[0] }
>;

/**
 * Only the chosen surface is mounted, so the map never holds a WebGL context.
 * @param {WorldSurfaceViewProps} props The coverage, selection and lighting both surfaces draw, and the chosen surface.
 * @returns {ReactElement} The globe or the map.
 */
const WorldSurfaceView = (props: WorldSurfaceViewProps) => {
  const { onCountrySelect: handleCountrySelect } = props;
  if (props.surface === "map") {
    return (
      <CountryMap
        articles={props.articles}
        countryMetrics={props.countryMetrics}
        onCountrySelect={handleCountrySelect}
        selectedCountry={props.selectedCountry}
      />
    );
  }
  return (
    <InteractiveGlobe
      articles={props.articles}
      countryMetrics={props.countryMetrics}
      globeStyle={props.surface}
      onCountrySelect={handleCountrySelect}
      selectedCountry={props.selectedCountry}
      lightingMode={props.lightingMode}
    />
  );
};

const GlobeViewLayout = (props: GlobeViewLayoutProps) => {
  const [surface, setSurface] = useWorldSurface();
  return (
    <div className="relative h-full w-full overflow-hidden bg-[var(--news-bg-primary)]">
      {/* Below lg the world centres between the view switch and the stories sheet (28vh). */}
      <div className="absolute inset-0 z-0 max-lg:bottom-[28vh] max-lg:top-32">
        <WorldSurfaceView
          articles={props.articles}
          countryMetrics={props.countryMetrics}
          lightingMode={props.lightingMode}
          onCountrySelect={props.onCountrySelect}
          selectedCountry={props.selectedCountry}
          surface={surface}
        />
        <div className="pointer-events-none absolute inset-0 bg-black/20" />
      </div>
      <WorldSurfaceSwitch onChange={setSurface} surface={surface} />
      <GlobeFloatingHeader header={props.floatingHeader} />
      <GlobeIntensityPanel panel={props.intensityPanel} />
      <GlobeCollapsedPanel panel={props.collapsedPanel} />
      <GlobeExpandedDashboard dashboard={props.expandedDashboard} />
      <GlobeArticleModal modal={props.articleModal} />
    </div>
  );
};

export { GlobeViewLayout };
