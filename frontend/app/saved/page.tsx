"use client";

import { AppShell } from "@/components/app-shell";
import { SavedWorkspaceView } from "@/app/saved/saved-workspace-view";
import { useSavedWorkspaceController } from "@/app/saved/use-saved-workspace-controller";

const SavedArticlesPage = () => {
  const controller = useSavedWorkspaceController();
  return (
    <AppShell>
      <SavedWorkspaceView controller={controller} />
    </AppShell>
  );
};

export default SavedArticlesPage;
