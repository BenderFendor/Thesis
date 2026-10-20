"use client";

import {
  DEFAULT_NEWS_RESEARCH_PAGE_SERVICES,
  useResearchPageController,
} from "./hooks/use-research-controller";
import type { NewsResearchPageServices } from "./hooks/use-research-controller";
import type { GlobalNavigationServices } from "@/components/global-navigation";

import { ResearchPageView } from "./components/research-page";
import { Suspense } from "react";

const NewsResearchPageContent = ({
  navigationServices,
  services,
}: {
  readonly navigationServices?: GlobalNavigationServices;
  readonly services: NewsResearchPageServices;
}) => {
  const controller = useResearchPageController(services);
  return (
    <ResearchPageView
      articleModal={controller.articleModal}
      navigationServices={navigationServices}
      sidebar={controller.sidebar}
      workspace={controller.workspace}
    />
  );
};

const NewsResearchPage = ({
  navigationServices,
  services = DEFAULT_NEWS_RESEARCH_PAGE_SERVICES,
}: {
  readonly navigationServices?: GlobalNavigationServices;
  readonly services?: NewsResearchPageServices;
} = {}) => (
  <Suspense fallback={null}>
    <NewsResearchPageContent navigationServices={navigationServices} services={services} />
  </Suspense>
);
export type { NewsResearchPageServices } from "./hooks/use-research-controller";
export default NewsResearchPage;
