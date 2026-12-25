/** Requests nobody is listening for, said once for them all, with the
 * instructions to copy (spec 017). */
import { Link } from "react-router-dom";

import CopyInstructions from "@/components/CopyInstructions";
import { useEligibleNames } from "@/hooks/useEligibleNames";
import { counted } from "@/lib/researchWords";
import { waitingWords } from "@/lib/workWords";

export default function WaitingNotice({
  count,
  className = "",
  said = false,
}: {
  count: number;
  className?: string;
  /** What shows the requests already says they wait: only what to do is left. */
  said?: boolean;
}) {
  const names = useEligibleNames(count > 0);
  if (count === 0) return null;
  return (
    <div className={`space-y-1.5 ${className}`}>
      {!said && (
        <p className="text-warn break-words">
          {counted(count, "research request")}:{" "}
          {names?.length === 0 ? "no assistant may take this work" : waitingWords(names)}.
        </p>
      )}
      {names?.length === 0 && (
        <p>
          <Link to="/settings#agents" className="text-accent hover:underline">
            Connect an assistant
          </Link>
        </p>
      )}
      <CopyInstructions />
    </div>
  );
}
