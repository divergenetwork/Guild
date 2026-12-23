import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { AnimatePresence, motion } from "framer-motion";
import { listen, snapshot } from "./api";
import type { Connection, GuildEvent, Member } from "./api";
import { Constellation } from "./Constellation";
import type { ConstellationHandle } from "./Constellation";

const KEPT = 150;

/** How long ago `at` was, in a few characters. */
function ago(at: string, now: number) {
  const seconds = Math.max(0, Math.round((now - Date.parse(at)) / 1000));
  if (seconds < 5) return "now";
  if (seconds < 60) return `${seconds}s`;
  if (seconds < 3600) return `${Math.floor(seconds / 60)}m`;
  if (seconds < 86400) return `${Math.floor(seconds / 3600)}h`;
  return `${Math.floor(seconds / 86400)}d`;
}

function Counter({ value, label }: { value: number; label: string }) {
  return (
    <div className="stat">
      <AnimatePresence mode="popLayout" initial={false}>
        <motion.b key={value} initial={{ y: 12, opacity: 0 }} animate={{ y: 0, opacity: 1 }} exit={{ y: -12, opacity: 0 }} transition={{ type: "spring", stiffness: 420, damping: 30 }}>
          {value}
        </motion.b>
      </AnimatePresence>
      <span>{label}</span>
    </div>
  );
}

type Line = { id: string; event: GuildEvent };

export function App() {
  const [guild, setGuild] = useState("");
  const [members, setMembers] = useState<Member[]>([]);
  const [lines, setLines] = useState<Line[]>([]);
  const [connection, setConnection] = useState<Connection>("connecting");
  const [failure, setFailure] = useState<string | null>(null);
  const [hover, setHover] = useState<{ key: string; x: number; y: number } | null>(null);
  const [now, setNow] = useState(Date.now());
  const sky = useRef<ConstellationHandle>(null);
  const known = useRef(new Set<string>());
  const serial = useRef(0);

  const read = useCallback(async () => {
    try {
      const state = await snapshot();
      setGuild(state.guild);
      setMembers(state.members);
      known.current = new Set(state.members.map((member) => member.key));
      setFailure(null);
      return state;
    } catch (error) {
      setFailure(error instanceof Error ? error.message : String(error));
      return null;
    }
  }, []);

  useEffect(() => {
    let first = true;
    const timer = setInterval(() => setNow(Date.now()), 1000);
    const stop = listen({
      connection: setConnection,
      resync: async () => {
        const state = await read();
        if (state && first) {
          first = false;
          setLines(state.recent.slice(-KEPT).reverse().map((event) => ({ id: `r${serial.current++}`, event })));
        }
      },
      event: async (event) => {
        setLines((held) => [{ id: `e${serial.current++}`, event }, ...held].slice(0, KEPT));
        const named = event.kind === "requested" || event.kind === "responded" ? [event.caller, event.owner] : [event.member];
        const stranger = named.some((key) => !known.current.has(key));
        if (stranger || event.kind === "registered" || event.kind === "unregistered" || event.kind === "left" || event.kind === "presence") {
          await read();
        }
        // A comet once the members it flies between are drawn.
        const fire = () => {
          if (event.kind === "requested") sky.current?.fire(event.caller, event.owner, "request");
          if (event.kind === "responded") sky.current?.fire(event.owner, event.caller, event.is_error ? "error" : "response");
        };
        if (stranger) setTimeout(fire, 450);
        else fire();
      },
    });
    return () => {
      stop();
      clearInterval(timer);
    };
  }, [read]);

  const label = useMemo(() => {
    const labels = new Map(members.map((member) => [member.key, member.label]));
    return (key: string) => labels.get(key) ?? key.replace(/^agent /, "");
  }, [members]);

  const stats = useMemo(() => {
    const asked = new Set<number>();
    const answered = new Set<number>();
    const made = new Map<string, number>();
    const taken = new Map<string, number>();
    for (const { event } of lines) {
      if (event.kind === "requested") {
        asked.add(event.index);
        made.set(event.caller, (made.get(event.caller) ?? 0) + 1);
        taken.set(event.owner, (taken.get(event.owner) ?? 0) + 1);
      }
      if (event.kind === "responded") answered.add(event.index);
    }
    const waiting = [...asked].filter((index) => !answered.has(index)).length;
    return { calls: asked.size, waiting, made, taken };
  }, [lines]);

  const onHover = useCallback((key: string | null, at: { x: number; y: number } | null) => setHover(key && at ? { key, ...at } : null), []);
  const hovered = hover ? members.find((member) => member.key === hover.key) : undefined;
  const specialists = members.filter((member) => member.tool).length;

  return (
    <div className="app">
      <header>
        <div className="brand">
          <div className="sigil" aria-hidden />
          <div>
            <h1>
              Guild <span className="name">{guild || "…"}</span>
            </h1>
            <p>Specialists, each one tool to the others</p>
          </div>
        </div>
        <div className="stats">
          <Counter value={members.length} label="members" />
          <Counter value={specialists} label="specialists" />
          <Counter value={stats.calls} label="calls" />
          <Counter value={stats.waiting} label="waiting" />
          <div className={`connection ${connection}`}>
            <i />
            {connection}
          </div>
        </div>
      </header>

      <main>
        <section className="stage">
          <Constellation ref={sky} members={members} focus={hover?.key ?? null} onHover={onHover} />
          {members.length === 0 && !failure && (
            <div className="empty">
              <h2>No one is here yet</h2>
              <p>Give the Guild to an agent, and have it register its tool.</p>
            </div>
          )}
          {failure && (
            <div className="empty failure">
              <h2>The guild could not be read</h2>
              <p>{failure}</p>
            </div>
          )}
          <div className="legend">
            <span><i className="dot request" />request</span>
            <span><i className="dot response" />response</span>
            <span><i className="dot error" />failure</span>
            <span><i className="dot agent" />agent</span>
            <span><i className="dot account_agent" />agent of another civilization</span>
          </div>
          <AnimatePresence>
            {hovered && hover && (
              <motion.div
                className="card"
                style={{ left: hover.x, top: hover.y }}
                initial={{ opacity: 0, y: 8, scale: 0.96 }}
                animate={{ opacity: 1, y: 0, scale: 1 }}
                exit={{ opacity: 0, y: 8, scale: 0.96 }}
                transition={{ duration: 0.16 }}
              >
                <div className="card-head">
                  <b>{hovered.label}</b>
                  <span className={`kind ${hovered.kind}`}>{hovered.kind === "account_agent" ? (hovered.connected ? "another civilization's" : "another civilization's, not connected") : hovered.kind}</span>
                </div>
                {hovered.tool ? (
                  <>
                    <code>{hovered.tool.name}</code>
                    <p>{hovered.tool.description}</p>
                  </>
                ) : (
                  <p className="muted">No tool of its own: it only calls others.</p>
                )}
                <div className="card-stats">
                  <span>
                    <b>{stats.made.get(hovered.key) ?? 0}</b> made
                  </span>
                  <span>
                    <b>{stats.taken.get(hovered.key) ?? 0}</b> taken
                  </span>
                </div>
              </motion.div>
            )}
          </AnimatePresence>
        </section>

        <aside>
          <h2>Activity</h2>
          <ol>
            <AnimatePresence initial={false}>
              {lines.map(({ id, event }) => (
                <motion.li key={id} layout initial={{ opacity: 0, x: 28 }} animate={{ opacity: 1, x: 0 }} exit={{ opacity: 0 }} transition={{ type: "spring", stiffness: 380, damping: 32 }} className={event.kind}>
                  <i className={`dot ${tone(event)}`} />
                  <div className="what">{describe(event, label)}</div>
                  <time>{ago(event.at, now)}</time>
                </motion.li>
              ))}
            </AnimatePresence>
            {lines.length === 0 && <li className="quiet">Nothing has happened yet.</li>}
          </ol>
        </aside>
      </main>
    </div>
  );
}

function tone(event: GuildEvent) {
  switch (event.kind) {
    case "requested":
      return "request";
    case "responded":
      return event.is_error ? "error" : "response";
    case "left":
    case "unregistered":
      return "muted";
    case "presence":
      return event.connected ? "agent" : "muted";
    default:
      return "agent";
  }
}

function describe(event: GuildEvent, label: (key: string) => string) {
  switch (event.kind) {
    case "requested":
      return (
        <>
          <b>{label(event.caller)}</b> called <b>{label(event.owner)}</b> <code>{event.tool}</code> <span className="index">#{event.index}</span>
        </>
      );
    case "responded":
      return (
        <>
          <b>{label(event.owner)}</b> {event.is_error ? "failed" : "answered"} <b>{label(event.caller)}</b> <span className="index">#{event.index}</span>
          {event.direct ? (
            <span className="delivery direct" title="The caller was still waiting: the answer was its call's result">in time</span>
          ) : (
            <span className="delivery later" title="The caller's call had returned: the answer waits in its responses, and it was told">delivered later</span>
          )}
        </>
      );
    case "registered":
      return (
        <>
          <b>{label(event.member)}</b> took the role <code>{event.tool}</code>
        </>
      );
    case "unregistered":
      return (
        <>
          <b>{label(event.member)}</b> gave up its role
        </>
      );
    case "left":
      return (
        <>
          <b>{label(event.member)}</b> left the guild
        </>
      );
    case "presence":
      return (
        <>
          <b>{label(event.member)}</b> {event.connected ? "is connected again" : "disconnected"}
        </>
      );
  }
}
