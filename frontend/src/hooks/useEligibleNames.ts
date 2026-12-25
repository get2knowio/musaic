import { useResearchReadiness } from "@/hooks/useResearchReadiness";

/** The assistants that may take research work, by name; null until read. Read
 * only while something waits to be named. */
export function useEligibleNames(enabled: boolean): string[] | null {
  const { data } = useResearchReadiness(enabled);
  return Array.isArray(data) ? data.filter((a) => a.eligible).map((a) => a.name) : null;
}
