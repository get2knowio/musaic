/** A fake of the automation routes: records every request and answers by path. */
import { vi } from "vitest";

export interface Sent {
  method: string;
  url: string;
  body: unknown;
}

export type Answer = unknown | ((s: Sent) => unknown);

/** `"METHOD url"` or url → answer; a `Response` is sent as is. Else `{}` for
 *  settings-like reads is not guessed: 404. */
export function serveAutomation(answers: Record<string, Answer>) {
  const sent: Sent[] = [];
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string, init?: RequestInit) => {
      const s = { method: init?.method ?? "GET", url: String(url), body: init?.body ? JSON.parse(String(init.body)) : null };
      sent.push(s);
      const key = `${s.method} ${s.url}`;
      const answer = key in answers ? answers[key] : s.method === "GET" ? answers[s.url] : undefined;
      if (answer === undefined) return Response.json({ detail: "not found" }, { status: 404 });
      const value = typeof answer === "function" ? (answer as (s: Sent) => unknown)(s) : answer;
      return value instanceof Response ? value : Response.json(value);
    }),
  );
  return { sent, writes: () => sent.filter((s) => s.method !== "GET").map((s) => `${s.method} ${s.url}`) };
}
