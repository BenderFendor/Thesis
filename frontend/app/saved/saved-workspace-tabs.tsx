import type { ReactElement } from "react";
import { TabsContent } from "@/components/ui/tabs";
import { HighlightsView } from "@/components/highlights-view";
import { ArticlesSection, ShelvesPanel } from "@/app/saved/saved-workspace-article-view";
import { QueuePanel, QueueSection } from "@/app/saved/saved-workspace-queue-view";
import type { ControllerProps } from "@/app/saved/saved-workspace-types";

// Phones reach the queue through its tab, so their rail holds only the shelves, after the list.
const ArticlesRail = (props: Readonly<ControllerProps>): ReactElement => (
  <aside className="space-y-5 max-lg:mt-10 lg:sticky lg:top-20 lg:self-start">
    <div className="max-lg:hidden">
      <QueuePanel controller={props.controller} />
    </div>
    <ShelvesPanel controller={props.controller} />
  </aside>
);

// The articles with, on wide screens, a rail holding the queue and the research shelves.
const ArticlesTab = (props: Readonly<ControllerProps>): ReactElement => (
  <div className="lg:grid lg:grid-cols-[minmax(0,1fr)_20rem] lg:gap-12">
    <ArticlesSection controller={props.controller} />
    <ArticlesRail controller={props.controller} />
  </div>
);

const SectionContents = (props: Readonly<ControllerProps>): ReactElement => (
  <>
    <TabsContent value="articles" className="mt-0">
      <ArticlesTab controller={props.controller} />
    </TabsContent>
    <TabsContent value="queue" className="mt-0 max-w-3xl">
      <QueueSection controller={props.controller} />
    </TabsContent>
    <TabsContent value="highlights" className="mt-0">
      <HighlightsView />
    </TabsContent>
  </>
);

export { SectionContents };
