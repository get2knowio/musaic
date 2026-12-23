/**
 * The scan of the app opening (lib/scanSession.ts). Mounted once in App; it
 * looks at neither the route nor the open album.
 */
import { useEffect } from "react";
import { toast } from "sonner";

import { useLibraryConfig } from "@/hooks/useLibraryConfig";
import { runStartupScan } from "@/lib/scanSession";

export function useStartupScan(): void {
  const { data: config, refetch } = useLibraryConfig();
  useEffect(() => {
    if (!config) return;
    void runStartupScan(config).then((r) => {
      if (r?.outcome === "refused") {
        toast.error("Couldn't start the scan", { description: r.reason });
        // The folder may have gone: the Library then says so.
        void refetch();
      }
    });
  }, [config, refetch]);
}
