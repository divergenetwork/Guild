// The guild as a constellation: each member a star, each call a comet from
// the caller to the specialist, and each response a comet back.

import { forwardRef, useEffect, useImperativeHandle, useRef } from "react";
import { forceCenter, forceCollide, forceLink, forceManyBody, forceSimulation, forceX, forceY } from "d3-force";
import type { Simulation, SimulationLinkDatum, SimulationNodeDatum } from "d3-force";
import type { Member } from "./api";

export type Tone = "request" | "response" | "error";

export interface ConstellationHandle {
  /** A comet from one member to another. */
  fire(from: string, to: string, tone: Tone): void;
}

interface Props {
  members: Member[];
  focus: string | null;
  onHover(key: string | null, at: { x: number; y: number } | null): void;
}

interface Star extends SimulationNodeDatum {
  key: string;
  member: Member;
  born: number;
  pulse: number;
  incoming: number;
}

interface Bond extends SimulationLinkDatum<Star> {
  id: string;
  heat: number;
  count: number;
}

interface Comet {
  from: Star;
  to: Star;
  tone: Tone;
  start: number;
  duration: number;
  bend: number;
  trail: { x: number; y: number }[];
}

interface Ripple {
  x: number;
  y: number;
  tone: Tone;
  start: number;
}

interface Mote {
  bond: Bond;
  t: number;
  speed: number;
}

const COLORS: Record<Tone, [number, number, number]> = {
  request: [120, 200, 255],
  response: [110, 240, 170],
  error: [255, 105, 120],
};

const rgba = ([r, g, b]: [number, number, number], a: number) => `rgba(${r},${g},${b},${a})`;

const STAR_RADIUS = 26;

/** A point on the quadratic curve from `a` to `b`, bent sideways by `bend`. */
function along(a: { x: number; y: number }, b: { x: number; y: number }, bend: number, t: number) {
  const mx = (a.x + b.x) / 2;
  const my = (a.y + b.y) / 2;
  const dx = b.x - a.x;
  const dy = b.y - a.y;
  const cx = mx - dy * bend;
  const cy = my + dx * bend;
  const u = 1 - t;
  return { x: u * u * a.x + 2 * u * t * cx + t * t * b.x, y: u * u * a.y + 2 * u * t * cy + t * t * b.y, cx, cy };
}

const ease = (t: number) => (t < 0.5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2);

function initials(label: string) {
  const words = label.replace(/[#_-]+/g, " ").trim().split(/\s+/);
  return (words.length > 1 ? words[0][0] + words[1][0] : label.slice(0, 2)).toUpperCase();
}

export const Constellation = forwardRef<ConstellationHandle, Props>(function Constellation({ members, focus, onHover }, handle) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const stars = useRef(new Map<string, Star>());
  const bonds = useRef(new Map<string, Bond>());
  const comets = useRef<Comet[]>([]);
  const ripples = useRef<Ripple[]>([]);
  const motes = useRef<Mote[]>([]);
  const simulation = useRef<Simulation<Star, Bond> | null>(null);
  const size = useRef({ width: 800, height: 600 });
  const hovered = useRef<string | null>(null);
  const focusRef = useRef<string | null>(focus);
  focusRef.current = focus;

  // The stars and the forces between them, kept across updates so that
  // nothing jumps when a member joins or leaves.
  useEffect(() => {
    const now = performance.now();
    const next = new Map<string, Star>();
    members.forEach((member, i) => {
      const held = stars.current.get(member.key);
      if (held) {
        held.member = member;
        next.set(member.key, held);
      } else {
        const angle = (i / Math.max(members.length, 1)) * Math.PI * 2;
        next.set(member.key, { key: member.key, member, born: now, pulse: 0, incoming: 0, x: Math.cos(angle) * 40, y: Math.sin(angle) * 40 });
      }
    });
    stars.current = next;
    for (const [id, bond] of bonds.current) {
      const source = bond.source as Star;
      const target = bond.target as Star;
      if (!next.has(source.key) || !next.has(target.key)) bonds.current.delete(id);
    }
    if (!simulation.current) {
      simulation.current = forceSimulation<Star, Bond>()
        .force("charge", forceManyBody<Star>().strength(-900))
        .force("collide", forceCollide<Star>(STAR_RADIUS * 2.6))
        .force("center", forceCenter(0, 0))
        .force("x", forceX<Star>(0).strength(0.04))
        .force("y", forceY<Star>(0).strength(0.06))
        .alphaDecay(0.02)
        .velocityDecay(0.35);
    }
    const sim = simulation.current;
    sim.nodes([...next.values()]);
    sim.force("link", forceLink<Star, Bond>([...bonds.current.values()]).id((star) => star.key).distance(220).strength((bond) => Math.min(0.6, 0.05 + bond.count * 0.03)));
    sim.alpha(0.6).restart();
  }, [members]);

  useImperativeHandle(handle, () => ({
    fire(from, to, tone) {
      const a = stars.current.get(from);
      const b = stars.current.get(to);
      if (!a || !b) return;
      if (a !== b) {
        const pair = [a.key, b.key].sort().join("|");
        let bond = bonds.current.get(pair);
        if (!bond) {
          bond = { id: pair, source: a, target: b, heat: 0, count: 0 };
          bonds.current.set(pair, bond);
          simulation.current?.force("link", forceLink<Star, Bond>([...bonds.current.values()]).id((star) => star.key).distance(220).strength((link) => Math.min(0.6, 0.05 + link.count * 0.03)));
          simulation.current?.alpha(0.3).restart();
        }
        bond.count += 1;
        bond.heat = Math.min(1, bond.heat + 0.6);
        for (let i = 0; i < 3; i++) motes.current.push({ bond, t: Math.random(), speed: 0.15 + Math.random() * 0.2 });
      }
      comets.current.push({ from: a, to: b, tone, start: performance.now(), duration: a === b ? 1100 : 900 + Math.random() * 300, bend: tone === "request" ? 0.22 : -0.22, trail: [] });
    },
  }));

  // The drawing, every frame.
  useEffect(() => {
    const element = canvas.current!;
    const context = element.getContext("2d")!;
    let frame = 0;
    const field = Array.from({ length: 220 }, () => ({ x: Math.random(), y: Math.random(), r: Math.random() * 1.2 + 0.2, phase: Math.random() * Math.PI * 2, speed: 0.4 + Math.random() * 1.2 }));

    const resize = () => {
      const box = element.getBoundingClientRect();
      const ratio = window.devicePixelRatio || 1;
      size.current = { width: box.width, height: box.height };
      element.width = Math.round(box.width * ratio);
      element.height = Math.round(box.height * ratio);
      context.setTransform(ratio, 0, 0, ratio, 0, 0);
    };
    const observer = new ResizeObserver(resize);
    observer.observe(element);
    resize();

    const scale = () => {
      const all = [...stars.current.values()];
      const extent = all.reduce((most, star) => Math.max(most, Math.abs(star.x ?? 0) + 90, Math.abs(star.y ?? 0) * 1.25 + 90), 260);
      return Math.min(1.3, Math.min(size.current.width, size.current.height) / (extent * 2.1));
    };

    const draw = (now: number) => {
      const { width, height } = size.current;
      const s = scale();
      const ox = width / 2;
      const oy = height / 2;
      const at = (p: { x?: number; y?: number }) => ({ x: ox + (p.x ?? 0) * s, y: oy + (p.y ?? 0) * s });

      // The night, and its stars.
      context.clearRect(0, 0, width, height);
      const sky = context.createRadialGradient(ox, oy * 0.9, 0, ox, oy, Math.max(width, height) * 0.75);
      sky.addColorStop(0, "#141332");
      sky.addColorStop(0.55, "#0a0a1d");
      sky.addColorStop(1, "#05050d");
      context.fillStyle = sky;
      context.fillRect(0, 0, width, height);
      for (const dot of field) {
        const twinkle = 0.35 + 0.35 * Math.sin(now / 1000 * dot.speed + dot.phase);
        context.fillStyle = `rgba(200,210,255,${twinkle * 0.55})`;
        context.beginPath();
        context.arc(dot.x * width, dot.y * height, dot.r, 0, Math.PI * 2);
        context.fill();
      }

      // The bonds: brighter and thicker the more two members call each other.
      context.lineCap = "round";
      for (const bond of bonds.current.values()) {
        bond.heat *= 0.995;
        const a = at(bond.source as Star);
        const b = at(bond.target as Star);
        const width = 0.6 + Math.log2(1 + bond.count) * 0.9;
        const gradient = context.createLinearGradient(a.x, a.y, b.x, b.y);
        gradient.addColorStop(0, `rgba(150,130,255,${0.12 + bond.heat * 0.45})`);
        gradient.addColorStop(0.5, `rgba(120,200,255,${0.18 + bond.heat * 0.55})`);
        gradient.addColorStop(1, `rgba(150,130,255,${0.12 + bond.heat * 0.45})`);
        context.strokeStyle = gradient;
        context.lineWidth = width;
        context.beginPath();
        context.moveTo(a.x, a.y);
        context.lineTo(b.x, b.y);
        context.stroke();
      }

      // Motes drifting along the warm bonds.
      motes.current = motes.current.filter((mote) => mote.bond.heat > 0.04 && bonds.current.has(mote.bond.id));
      for (const mote of motes.current) {
        mote.t = (mote.t + mote.speed / 60) % 1;
        const a = at(mote.bond.source as Star);
        const b = at(mote.bond.target as Star);
        const x = a.x + (b.x - a.x) * mote.t;
        const y = a.y + (b.y - a.y) * mote.t;
        context.fillStyle = `rgba(170,220,255,${0.7 * mote.bond.heat})`;
        context.beginPath();
        context.arc(x, y, 1.6, 0, Math.PI * 2);
        context.fill();
      }

      // The ripples where a comet landed.
      ripples.current = ripples.current.filter((ripple) => now - ripple.start < 1200);
      for (const ripple of ripples.current) {
        const t = (now - ripple.start) / 1200;
        const color = COLORS[ripple.tone];
        for (const ring of [0, 0.18]) {
          const k = Math.max(0, t - ring);
          context.strokeStyle = rgba(color, (1 - k) * 0.7);
          context.lineWidth = 2 * (1 - k);
          context.beginPath();
          context.arc(ripple.x, ripple.y, STAR_RADIUS * s + k * 70 * s, 0, Math.PI * 2);
          context.stroke();
        }
      }

      // The stars.
      const focused = focusRef.current;
      for (const star of stars.current.values()) {
        const p = at(star);
        const grown = Math.min(1, (now - star.born) / 700);
        const r = STAR_RADIUS * s * (0.6 + 0.4 * ease(grown));
        const has = star.member.tool !== null;
        const lit = hovered.current === star.key || focused === star.key;
        star.pulse *= 0.94;
        const glow = context.createRadialGradient(p.x, p.y, r * 0.4, p.x, p.y, r * (2.6 + star.pulse * 1.5));
        const tint: [number, number, number] = star.member.kind === "agent" ? [140, 110, 255] : [255, 180, 90];
        glow.addColorStop(0, rgba(tint, (has ? 0.5 : 0.25) + star.pulse * 0.4 + (lit ? 0.2 : 0)));
        glow.addColorStop(1, rgba(tint, 0));
        context.fillStyle = glow;
        context.beginPath();
        context.arc(p.x, p.y, r * (2.6 + star.pulse * 1.5), 0, Math.PI * 2);
        context.fill();

        const body = context.createRadialGradient(p.x - r * 0.35, p.y - r * 0.4, r * 0.1, p.x, p.y, r);
        if (star.member.kind === "agent") {
          body.addColorStop(0, has ? "#d6ccff" : "#8f88b8");
          body.addColorStop(1, has ? "#4f33d6" : "#2c2750");
        } else {
          body.addColorStop(0, "#ffe6b8");
          body.addColorStop(1, "#b8661a");
        }
        // An account's agent that is not connected is drawn faint.
        context.globalAlpha = (0.4 + 0.6 * grown) * (star.member.connected ? 1 : 0.35);
        context.fillStyle = body;
        context.beginPath();
        context.arc(p.x, p.y, r, 0, Math.PI * 2);
        context.fill();
        context.strokeStyle = lit ? "rgba(255,255,255,0.9)" : "rgba(255,255,255,0.25)";
        context.lineWidth = lit ? 2 : 1;
        context.stroke();

        context.fillStyle = "rgba(255,255,255,0.92)";
        context.font = `600 ${Math.max(10, r * 0.62)}px ui-sans-serif, system-ui, "Segoe UI", sans-serif`;
        context.textAlign = "center";
        context.textBaseline = "middle";
        context.fillText(initials(star.member.label), p.x, p.y + 1);

        context.font = `600 ${Math.max(11, 13 * s)}px ui-sans-serif, system-ui, "Segoe UI", sans-serif`;
        context.fillStyle = "rgba(235,238,255,0.95)";
        context.textBaseline = "top";
        context.fillText(star.member.label, p.x, p.y + r + 10);
        if (has) {
          const role = star.member.tool!.name;
          context.font = `500 ${Math.max(10, 11 * s)}px ui-monospace, "Cascadia Code", Consolas, monospace`;
          const w = context.measureText(role).width + 14;
          const y = p.y + r + 10 + Math.max(14, 17 * s);
          context.fillStyle = "rgba(120,200,255,0.12)";
          context.strokeStyle = "rgba(120,200,255,0.35)";
          context.beginPath();
          context.roundRect(p.x - w / 2, y, w, Math.max(16, 18 * s), 9);
          context.fill();
          context.stroke();
          context.fillStyle = "rgba(170,225,255,0.95)";
          context.fillText(role, p.x, y + 3);
        }
        context.globalAlpha = 1;
      }

      // The comets: a bright head with a fading tail.
      comets.current = comets.current.filter((comet) => {
        const t = Math.min(1, (now - comet.start) / comet.duration);
        const a = at(comet.from);
        const b = at(comet.to);
        let head: { x: number; y: number };
        if (comet.from === comet.to) {
          const angle = ease(t) * Math.PI * 2;
          const loop = STAR_RADIUS * s * 2.2;
          head = { x: a.x + Math.sin(angle) * loop, y: a.y - loop + Math.cos(angle) * loop };
        } else {
          head = along(a, b, comet.bend, ease(t));
        }
        comet.trail.push(head);
        if (comet.trail.length > 26) comet.trail.shift();
        const color = COLORS[comet.tone];
        comet.trail.forEach((point, i) => {
          const k = i / comet.trail.length;
          context.fillStyle = rgba(color, k * 0.55);
          context.beginPath();
          context.arc(point.x, point.y, 1 + k * 3.2, 0, Math.PI * 2);
          context.fill();
        });
        const halo = context.createRadialGradient(head.x, head.y, 0, head.x, head.y, 16);
        halo.addColorStop(0, rgba(color, 0.95));
        halo.addColorStop(1, rgba(color, 0));
        context.fillStyle = halo;
        context.beginPath();
        context.arc(head.x, head.y, 16, 0, Math.PI * 2);
        context.fill();
        context.fillStyle = "#ffffff";
        context.beginPath();
        context.arc(head.x, head.y, 2.6, 0, Math.PI * 2);
        context.fill();
        if (t >= 1) {
          comet.to.pulse = 1;
          ripples.current.push({ x: b.x, y: b.y, tone: comet.tone, start: now });
          return false;
        }
        return true;
      });

      frame = requestAnimationFrame(draw);
    };
    frame = requestAnimationFrame(draw);

    const pointer = (event: PointerEvent) => {
      const box = element.getBoundingClientRect();
      const s = scale();
      const x = event.clientX - box.left;
      const y = event.clientY - box.top;
      let found: Star | null = null;
      for (const star of stars.current.values()) {
        const px = box.width / 2 + (star.x ?? 0) * s;
        const py = box.height / 2 + (star.y ?? 0) * s;
        if (Math.hypot(px - x, py - y) < STAR_RADIUS * s * 1.4) found = star;
      }
      hovered.current = found?.key ?? null;
      element.style.cursor = found ? "pointer" : "default";
      onHover(found?.key ?? null, found ? { x: box.width / 2 + (found.x ?? 0) * s, y: box.height / 2 + (found.y ?? 0) * s } : null);
    };
    const leave = () => {
      hovered.current = null;
      onHover(null, null);
    };
    element.addEventListener("pointermove", pointer);
    element.addEventListener("pointerleave", leave);
    return () => {
      cancelAnimationFrame(frame);
      observer.disconnect();
      element.removeEventListener("pointermove", pointer);
      element.removeEventListener("pointerleave", leave);
    };
  }, [onHover]);

  return <canvas ref={canvas} className="constellation" />;
});
