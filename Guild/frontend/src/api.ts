// What the Guild's API answers: the guild now, and what happens in it.

export type Kind = "agent" | "account_agent";

export interface Tool {
  name: string;
  description: string;
}

export interface Member {
  key: string;
  kind: Kind;
  label: string;
  /** Whether its tool is the guild's now: an account's agent's only while it is connected. */
  connected: boolean;
  tool: Tool | null;
}

interface At {
  at: string;
}

export type GuildEvent =
  | (At & { kind: "registered"; member: string; tool: string; description: string })
  | (At & { kind: "unregistered"; member: string })
  | (At & { kind: "requested"; index: number; caller: string; owner: string; tool: string })
  | (At & { kind: "responded"; index: number; caller: string; owner: string; tool: string; is_error: boolean; direct: boolean })
  | (At & { kind: "left"; member: string })
  | (At & { kind: "presence"; member: string; connected: boolean });

export interface Snapshot {
  guild: string;
  members: Member[];
  recent: GuildEvent[];
}

/** The guild now: its members, their tools, and what just happened. */
export async function snapshot(): Promise<Snapshot> {
  const answer = await fetch("state", { cache: "no-store" });
  if (!answer.ok) {
    const said = await answer.json().catch(() => ({}));
    throw new Error(said.error ?? `the guild answered ${answer.status}`);
  }
  return answer.json();
}

export type Connection = "connecting" | "live" | "reconnecting";

/**
 * Every event as it happens. `resync` is called where the page may have
 * missed some: it reads the state again. The browser reconnects by itself.
 */
export function listen(on: {
  event: (event: GuildEvent) => void;
  resync: () => void;
  connection: (connection: Connection) => void;
}): () => void {
  const source = new EventSource("events");
  const kinds: GuildEvent["kind"][] = ["registered", "unregistered", "requested", "responded", "left"];
  for (const kind of kinds) {
    source.addEventListener(kind, (message) => on.event(JSON.parse((message as MessageEvent).data)));
  }
  source.addEventListener("hello", () => {
    on.connection("live");
    on.resync();
  });
  source.addEventListener("resync", () => on.resync());
  // Development builds only: a new build of the page reloads it. A release
  // build leaves this out.
  if (import.meta.env.MODE === "development") {
    source.addEventListener("reload", () => window.location.reload());
  }
  source.onerror = () => on.connection("reconnecting");
  return () => source.close();
}
