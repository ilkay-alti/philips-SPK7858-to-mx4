import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { Language, RingEventPayload, RingItem } from "../types/config";
import { TRANSLATIONS } from "../i18n";
import { describeAnnularSector, polarToCartesian, resolveRingSliceIndex } from "../utils/ringMath";
import { RingSvgIcon } from "./Icons";

export { resolveRingSliceIndex };

const VIEW_SIZE = 360;
const CX = VIEW_SIZE / 2;
const CY = VIEW_SIZE / 2;
const OUTER_R = 156;
const INNER_R = 54;
const LABEL_R = 107;
const SLICE_GAP_DEG = 2.4;

interface ActionsRingSvgProps {
  items: RingItem[];
  activeIndex: number | null;
  pointerVec: { dx: number; dy: number };
  deadzonePx: number;
  cancelLabel?: string;
  size?: number;
  interactive?: boolean;
  onPointerHover?: (index: number | null, dx: number, dy: number) => void;
  onCenterClick?: () => void;
}

export function ActionsRingSvg({
  items,
  activeIndex,
  pointerVec,
  deadzonePx,
  cancelLabel = "Cancel",
  size = VIEW_SIZE,
  interactive = false,
  onPointerHover,
  onCenterClick,
}: ActionsRingSvgProps) {
  const count = items.length;
  const sectorDeg = count > 0 ? 360 / count : 90;
  const activeItem = activeIndex !== null ? (items[activeIndex] ?? null) : null;

  // Clamp directional reticle inside center deadzone hub.
  const vecDist = Math.hypot(pointerVec.dx, pointerVec.dy);
  const reticleMax = 36;
  const scale = vecDist > reticleMax ? reticleMax / vecDist : 1;
  const reticleX = CX + pointerVec.dx * scale;
  const reticleY = CY + pointerVec.dy * scale;

  function handleMouseMove(e: React.MouseEvent<SVGSVGElement>) {
    if (!interactive || !onPointerHover) return;
    const rect = e.currentTarget.getBoundingClientRect();
    const scaleFactor = VIEW_SIZE / rect.width;
    const dx = (e.clientX - rect.left - rect.width / 2) * scaleFactor;
    const dy = (e.clientY - rect.top - rect.height / 2) * scaleFactor;
    const idx = resolveRingSliceIndex(dx, dy, deadzonePx, count);
    onPointerHover(idx, dx, dy);
  }

  function handleMouseLeave() {
    if (!interactive || !onPointerHover) return;
    onPointerHover(null, 0, 0);
  }

  return (
    <svg
      width={size}
      height={size}
      viewBox={`0 0 ${VIEW_SIZE} ${VIEW_SIZE}`}
      onMouseMove={handleMouseMove}
      onMouseLeave={handleMouseLeave}
      className="select-none overflow-visible drop-shadow-[0_14px_34px_rgba(0,0,0,0.65)]"
    >
      <defs>
        <radialGradient id="ringBaseGrad" cx="50%" cy="50%" r="50%">
          <stop offset="0%" stopColor="#181c24" stopOpacity="0.95" />
          <stop offset="100%" stopColor="#0b0e14" stopOpacity="0.90" />
        </radialGradient>
        <linearGradient id="activeSliceGrad" x1="0%" y1="0%" x2="100%" y2="100%">
          <stop offset="0%" stopColor="#38bdf8" stopOpacity="0.38" />
          <stop offset="100%" stopColor="#0284c7" stopOpacity="0.58" />
        </linearGradient>
      </defs>

      {/* Subtle outer halo */}
      <circle
        cx={CX}
        cy={CY}
        r={OUTER_R + 5}
        fill="none"
        stroke="rgba(255,255,255,0.08)"
        strokeWidth="1"
      />

      {/* Radial slices (4 to 8) */}
      {items.map((item, idx) => {
        const centerDeg = idx * sectorDeg;
        const startDeg = centerDeg - sectorDeg / 2 + SLICE_GAP_DEG / 2;
        const endDeg = centerDeg + sectorDeg / 2 - SLICE_GAP_DEG / 2;
        const isActive = idx === activeIndex;
        const outerR = isActive ? OUTER_R + 4 : OUTER_R;
        const path = describeAnnularSector(CX, CY, INNER_R, outerR, startDeg, endDeg);
        const labelPos = polarToCartesian(CX, CY, LABEL_R, centerDeg);

        return (
          <g key={`${item.label}-${idx}`} className="transition-all duration-75">
            <path
              d={path}
              fill={isActive ? "url(#activeSliceGrad)" : "url(#ringBaseGrad)"}
              stroke={isActive ? "#38bdf8" : "rgba(255,255,255,0.12)"}
              strokeWidth={isActive ? 2 : 1.1}
            />
            <RingSvgIcon
              name={item.icon}
              x={labelPos.x}
              y={labelPos.y - 9}
              size={count >= 7 ? 16 : 19}
              color={isActive ? "#e0f2fe" : "#cbd5e1"}
            />
            <text
              x={labelPos.x}
              y={labelPos.y + 13}
              textAnchor="middle"
              dominantBaseline="middle"
              fill={isActive ? "#ffffff" : "#cbd5e1"}
              fontSize={count >= 7 ? 10 : 11}
              fontWeight={isActive ? 600 : 500}
              fontFamily="system-ui, -apple-system, sans-serif"
            >
              {item.label.length > 12 ? `${item.label.slice(0, 11)}…` : item.label}
            </text>
          </g>
        );
      })}

      {/* Center deadzone hub */}
      <g onClick={onCenterClick} className={onCenterClick ? "cursor-pointer" : undefined}>
        <circle
          cx={CX}
          cy={CY}
          r={INNER_R - 5}
          fill="#090c12"
          fillOpacity="0.94"
          stroke={activeItem ? "#38bdf8" : "rgba(255,255,255,0.16)"}
          strokeWidth={activeItem ? 1.8 : 1.2}
        />

        {/* Visual deadzone indicator ring */}
        <circle
          cx={CX}
          cy={CY}
          r={Math.min(deadzonePx, INNER_R - 10)}
          fill="none"
          stroke="rgba(255,255,255,0.08)"
          strokeDasharray="3 3"
          strokeWidth="1"
        />

        {/* Live vector reticle dot */}
        {vecDist > 2 && (
          <circle cx={reticleX} cy={reticleY} r={3.5} fill={activeItem ? "#38bdf8" : "#94a3b8"} />
        )}

        <text
          x={CX}
          y={activeItem ? CY - 6 : CY}
          textAnchor="middle"
          dominantBaseline="middle"
          fill={activeItem ? "#f8fafc" : "#94a3b8"}
          fontSize="11"
          fontWeight="600"
          fontFamily="system-ui, -apple-system, sans-serif"
        >
          {activeItem ? activeItem.label : cancelLabel}
        </text>

        {activeItem && (
          <text
            x={CX}
            y={CY + 10}
            textAnchor="middle"
            dominantBaseline="middle"
            fill="#38bdf8"
            fontSize="9"
            fontFamily="ui-monospace, SFMono-Regular, monospace"
          >
            {activeItem.action.length > 14
              ? `${activeItem.action.slice(0, 13)}…`
              : activeItem.action}
          </text>
        )}
      </g>
    </svg>
  );
}

type OverlayMode =
  | { kind: "hidden" }
  | {
      kind: "hold_progress";
      key: number;
      totalMs: number;
      elapsedMs: number;
      language: Language;
    }
  | {
      kind: "ring";
      showId: number;
      preview: boolean;
      pointerDriven: boolean;
      fullscreenAnchor: boolean;
      language: Language;
      items: RingItem[];
      deadzonePx: number;
    }
  | {
      kind: "osd";
      key: number;
      icon: string;
      title: string;
      subtitle: string | null;
    };

function HoldProgressIndicator({
  totalMs,
  elapsedMs,
  language,
}: {
  totalMs: number;
  elapsedMs: number;
  language: Language;
}) {
  const radius = 44;
  const circumference = 2 * Math.PI * radius;
  const ratio = Math.min(0.95, Math.max(0, elapsedMs / Math.max(1, totalMs)));
  const startOffset = circumference * (1 - ratio);
  const remainingMs = Math.max(50, totalMs - elapsedMs);

  return (
    <div className="flex h-full w-full items-center justify-center bg-transparent select-none">
      <svg
        width={132}
        height={132}
        viewBox="0 0 132 132"
        className="drop-shadow-[0_10px_26px_rgba(0,0,0,0.65)]"
      >
        <circle
          cx={66}
          cy={66}
          r={52}
          fill="#090c12"
          fillOpacity="0.90"
          stroke="rgba(255,255,255,0.12)"
          strokeWidth="1.2"
        />
        <circle
          cx={66}
          cy={66}
          r={radius}
          fill="none"
          stroke="rgba(148,163,184,0.22)"
          strokeWidth="4.5"
        />
        <circle
          cx={66}
          cy={66}
          r={radius}
          fill="none"
          stroke="#38bdf8"
          strokeWidth="4.5"
          strokeLinecap="round"
          strokeDasharray={circumference.toFixed(2)}
          transform="rotate(-90 66 66)"
          className="hold-progress-arc"
          style={
            {
              "--hold-start-offset": startOffset.toFixed(2),
              animationDuration: `${remainingMs}ms`,
            } as React.CSSProperties
          }
        />
        <text
          x={66}
          y={62}
          textAnchor="middle"
          dominantBaseline="middle"
          fill="#f8fafc"
          fontSize="11"
          fontWeight="600"
          fontFamily="system-ui, -apple-system, sans-serif"
        >
          Actions Ring
        </text>
        <text
          x={66}
          y={77}
          textAnchor="middle"
          dominantBaseline="middle"
          fill="#38bdf8"
          fontSize="9.5"
          fontFamily="system-ui, -apple-system, sans-serif"
        >
          {TRANSLATIONS[language].ringHoldCaption}
        </text>
      </svg>
    </div>
  );
}

function OsdPill({
  icon,
  title,
  subtitle,
}: {
  icon: string;
  title: string;
  subtitle: string | null;
}) {
  return (
    <div className="flex h-full w-full items-center justify-center bg-transparent select-none">
      <div className="osd-pill-enter flex items-center gap-2.5 rounded-full border border-sky-400/35 bg-zinc-950/92 px-4 py-2 shadow-[0_12px_32px_rgba(0,0,0,0.65)]">
        <svg width={18} height={18} viewBox="0 0 24 24" className="shrink-0">
          <RingSvgIcon name={icon} x={12} y={12} size={18} color="#38bdf8" />
        </svg>
        <div className="flex flex-col leading-tight">
          <span className="text-xs font-semibold text-zinc-100">{title}</span>
          {subtitle && <span className="font-mono text-[10px] text-sky-400">{subtitle}</span>}
        </div>
      </div>
    </div>
  );
}

function clampOverlayAnchor(x: number, y: number): { x: number; y: number } {
  const margin = VIEW_SIZE / 2 + 6;
  const w = window.innerWidth || VIEW_SIZE;
  const h = window.innerHeight || VIEW_SIZE;
  const cx = w > margin * 2 ? Math.min(w - margin, Math.max(margin, x)) : w / 2;
  const cy = h > margin * 2 ? Math.min(h - margin, Math.max(margin, y)) : h / 2;
  return { x: cx, y: cy };
}

export function ActionsRingOverlay() {
  const [mode, setMode] = useState<OverlayMode>({ kind: "hidden" });
  const [activeIndex, setActiveIndex] = useState<number | null>(null);
  const [pointerVec, setPointerVec] = useState({ dx: 0, dy: 0 });
  const [anchor, setAnchor] = useState<{ x: number; y: number } | null>(null);
  const modeRef = useRef<OverlayMode>({ kind: "hidden" });
  const anchorRef = useRef<{ x: number; y: number } | null>(null);
  const pointerDrivenRef = useRef(false);
  const lastSyncedSliceRef = useRef<number | null | undefined>(undefined);

  useEffect(() => {
    modeRef.current = mode;
  }, [mode]);

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    let seq = 0;

    listen<RingEventPayload>("ring://command", (event) => {
      const payload = event.payload;
      if (payload.type === "hold_progress") {
        seq += 1;
        pointerDrivenRef.current = false;
        anchorRef.current = null;
        setAnchor(null);
        setActiveIndex(null);
        setPointerVec({ dx: 0, dy: 0 });
        const next: OverlayMode = {
          kind: "hold_progress",
          key: seq,
          totalMs: payload.total_ms,
          elapsedMs: payload.elapsed_ms,
          language: payload.language,
        };
        modeRef.current = next;
        setMode(next);
      } else if (payload.type === "show") {
        seq += 1;
        const pointerDriven = Boolean(payload.pointer_driven || payload.preview);
        const fullscreenAnchor = Boolean(payload.fullscreen_anchor && !payload.preview);
        pointerDrivenRef.current = pointerDriven;
        lastSyncedSliceRef.current = undefined;
        anchorRef.current = null;
        setAnchor(null);
        setActiveIndex(null);
        setPointerVec({ dx: 0, dy: 0 });
        const next: OverlayMode = {
          kind: "ring",
          showId: seq,
          preview: payload.preview,
          pointerDriven,
          fullscreenAnchor,
          language: payload.language,
          items: payload.items,
          deadzonePx: payload.deadzone_px,
        };
        modeRef.current = next;
        setMode(next);
      } else if (payload.type === "highlight") {
        // When OS native pointer drives hover, ignore unscaled raw evdev deltas so visual highlight stays 1:1.
        if (!pointerDrivenRef.current) {
          setActiveIndex(payload.index);
          setPointerVec({ dx: payload.dx, dy: payload.dy });
        }
      } else if (payload.type === "osd") {
        seq += 1;
        pointerDrivenRef.current = false;
        anchorRef.current = null;
        setAnchor(null);
        const next: OverlayMode = {
          kind: "osd",
          key: seq,
          icon: payload.icon,
          title: payload.title,
          subtitle: payload.subtitle,
        };
        modeRef.current = next;
        setMode(next);
      } else if (payload.type === "hide") {
        pointerDrivenRef.current = false;
        anchorRef.current = null;
        lastSyncedSliceRef.current = undefined;
        setAnchor(null);
        const next: OverlayMode = { kind: "hidden" };
        modeRef.current = next;
        setMode(next);
        setActiveIndex(null);
        setPointerVec({ dx: 0, dy: 0 });
      }
    })
      .then((fn) => {
        unlisten = fn;
      })
      .catch(() => {
        // Browser preview outside Tauri.
      });

    return () => {
      unlisten?.();
    };
  }, []);

  // Persistent window-level pointer listeners so Wayland's initial enter/motion event on map
  // is never missed during React mount or hidden -> ring state transitions.
  useEffect(() => {
    function syncHover(currentMode: OverlayMode, idx: number | null) {
      if (currentMode.kind !== "ring" || currentMode.preview || !currentMode.pointerDriven) return;
      if (lastSyncedSliceRef.current === idx) return;
      lastSyncedSliceRef.current = idx;
      void invoke("set_ring_hover_slice", { index: idx });
    }

    function handlePointerCoords(clientX: number, clientY: number) {
      const currentMode = modeRef.current;
      if (currentMode.kind !== "ring") return;

      let currentAnchor = anchorRef.current;
      if (currentMode.fullscreenAnchor) {
        // Ignore pre-maximize 360x360 coordinates before GTK finishes expanding to full monitor.
        if (window.innerWidth <= VIEW_SIZE + 40 && window.innerHeight <= VIEW_SIZE + 40) {
          return;
        }
        if (!currentAnchor) {
          currentAnchor = clampOverlayAnchor(clientX, clientY);
          anchorRef.current = currentAnchor;
          setAnchor(currentAnchor);
          setActiveIndex(null);
          setPointerVec({ dx: 0, dy: 0 });
          syncHover(currentMode, null);
          return;
        }
      } else {
        currentAnchor = {
          x: (window.innerWidth || VIEW_SIZE) / 2,
          y: (window.innerHeight || VIEW_SIZE) / 2,
        };
      }

      if (!currentMode.pointerDriven) return;
      const dx = clientX - currentAnchor.x;
      const dy = clientY - currentAnchor.y;
      const idx = resolveRingSliceIndex(dx, dy, currentMode.deadzonePx, currentMode.items.length);
      setActiveIndex(idx);
      setPointerVec({ dx, dy });
      syncHover(currentMode, idx);
    }

    const onPointer = (e: PointerEvent) => handlePointerCoords(e.clientX, e.clientY);
    const onMouse = (e: MouseEvent) => handlePointerCoords(e.clientX, e.clientY);

    window.addEventListener("pointermove", onPointer, { passive: true });
    window.addEventListener("mousemove", onMouse, { passive: true });
    document.documentElement.addEventListener("pointerenter", onPointer, { passive: true });
    document.documentElement.addEventListener("mouseenter", onMouse, { passive: true });

    return () => {
      window.removeEventListener("pointermove", onPointer);
      window.removeEventListener("mousemove", onMouse);
      document.documentElement.removeEventListener("pointerenter", onPointer);
      document.documentElement.removeEventListener("mouseenter", onMouse);
    };
  }, []);

  // Fallback to viewport center ONLY if Wayland doesn't deliver a pointer event (e.g. cursor on another monitor).
  const ringShowId = mode.kind === "ring" && mode.fullscreenAnchor ? mode.showId : null;
  useEffect(() => {
    if (ringShowId === null) return;
    const timer = window.setTimeout(() => {
      if (!anchorRef.current) {
        const fallback = {
          x: (window.innerWidth || VIEW_SIZE) / 2,
          y: (window.innerHeight || VIEW_SIZE) / 2,
        };
        anchorRef.current = fallback;
        setAnchor(fallback);
      }
    }, 350);
    return () => window.clearTimeout(timer);
  }, [ringShowId]);

  const isPreview = mode.kind === "ring" && mode.preview;

  useEffect(() => {
    if (!isPreview) return;
    function onKeyDown(e: KeyboardEvent) {
      if (e.key === "Escape") {
        void invoke("preview_actions_ring", { open: false });
      }
    }
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [isPreview]);

  if (mode.kind === "hidden") {
    return <div className="h-full w-full bg-transparent" />;
  }

  if (mode.kind === "hold_progress") {
    return (
      <HoldProgressIndicator
        key={mode.key}
        totalMs={mode.totalMs}
        elapsedMs={mode.elapsedMs}
        language={mode.language}
      />
    );
  }

  if (mode.kind === "osd") {
    return <OsdPill key={mode.key} icon={mode.icon} title={mode.title} subtitle={mode.subtitle} />;
  }

  if (mode.items.length === 0) {
    return <div className="h-full w-full bg-transparent" />;
  }

  if (mode.fullscreenAnchor) {
    return (
      <div className="fixed inset-0 bg-transparent">
        {anchor && (
          <div
            style={{
              position: "fixed",
              left: `${anchor.x - VIEW_SIZE / 2}px`,
              top: `${anchor.y - VIEW_SIZE / 2}px`,
              width: `${VIEW_SIZE}px`,
              height: `${VIEW_SIZE}px`,
            }}
          >
            <ActionsRingSvg
              items={mode.items}
              activeIndex={activeIndex}
              pointerVec={pointerVec}
              deadzonePx={mode.deadzonePx}
              cancelLabel={TRANSLATIONS[mode.language].ringCancel}
              interactive={false}
            />
          </div>
        )}
      </div>
    );
  }

  return (
    <div className="flex h-full w-full items-center justify-center bg-transparent">
      <ActionsRingSvg
        items={mode.items}
        activeIndex={activeIndex}
        pointerVec={pointerVec}
        deadzonePx={mode.deadzonePx}
        cancelLabel={TRANSLATIONS[mode.language].ringCancel}
        interactive={mode.preview}
        onPointerHover={(idx, dx, dy) => {
          setActiveIndex(idx);
          setPointerVec({ dx, dy });
          if (!mode.preview && mode.pointerDriven && lastSyncedSliceRef.current !== idx) {
            lastSyncedSliceRef.current = idx;
            void invoke("set_ring_hover_slice", { index: idx });
          }
        }}
        onCenterClick={
          mode.preview
            ? () => {
                void invoke("preview_actions_ring", { open: false });
              }
            : undefined
        }
      />
    </div>
  );
}
