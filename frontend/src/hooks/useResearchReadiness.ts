import { useQuery } from "@tanstack/react-query";

import { getResearchReadiness } from "@/lib/api";

export const RESEARCH_READINESS_QUERY_KEY = ["agent", "research-readiness"] as const;

/** Who may take research work, and what each other assistant lacks. */
export function useResearchReadiness(enabled = true) {
  return useQuery({
    queryKey: RESEARCH_READINESS_QUERY_KEY,
    queryFn: getResearchReadiness,
    enabled,
    staleTime: Infinity, // AgentStateChanged (pairings, hosts) keeps it fresh
  });
}
