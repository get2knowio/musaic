import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { getConfig, setLibraryDir } from "@/lib/api";
import { forgetEndedScan } from "@/lib/scanActivity";

const CONFIG_KEY = ["config"] as const;

let folderChosenAt = 0;

/** When the folder was last changed here: a list read before that is the
 *  old folder's (useScanStream seeds only from a newer one). */
export function folderLastChosenAt(): number {
  return folderChosenAt;
}

export function useLibraryConfig() {
  return useQuery({
    queryKey: CONFIG_KEY,
    queryFn: getConfig,
    // The folder setting changes only through the mutation below, which
    // writes the answer here; no event announces it.
    staleTime: Infinity,
  });
}

export function useSetLibraryDir() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: setLibraryDir,
    onSuccess: (data) => {
      // Before the new folder shows: the old one's scan end is not its own.
      forgetEndedScan();
      folderChosenAt = Date.now();
      // The Library loads the new folder's list on the change of
      // `library_dir`; the scan's events refresh it.
      qc.setQueryData(CONFIG_KEY, data);
    },
  });
}
