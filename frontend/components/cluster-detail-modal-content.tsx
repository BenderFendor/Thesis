"use client";

import { useBackToClose } from "@/hooks/use-back-to-close";
import { ClusterDetailView } from "./cluster-detail-modal-view";
import { useClusterDetailModel } from "./cluster-detail-modal-model";
import type { ClusterDetailModalContentProps } from "./cluster-detail-modal-types";

const ClusterDetailModalContent = (props: ClusterDetailModalContentProps) => {
  const model = useClusterDetailModel(props);
  // Mounted only while open; the phone's Back gesture closes it.
  useBackToClose(true, props.onClose);
  return <ClusterDetailView model={model} />;
};

export { ClusterDetailModalContent };
