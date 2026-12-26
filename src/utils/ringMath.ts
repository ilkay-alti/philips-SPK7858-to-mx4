export function polarToCartesian(cx: number, cy: number, radius: number, degFromTop: number) {
  const rad = ((degFromTop - 90) * Math.PI) / 180;
  return {
    x: cx + radius * Math.cos(rad),
    y: cy + radius * Math.sin(rad),
  };
}

export function describeAnnularSector(
  cx: number,
  cy: number,
  innerR: number,
  outerR: number,
  startDeg: number,
  endDeg: number,
): string {
  const outerStart = polarToCartesian(cx, cy, outerR, startDeg);
  const outerEnd = polarToCartesian(cx, cy, outerR, endDeg);
  const innerEnd = polarToCartesian(cx, cy, innerR, endDeg);
  const innerStart = polarToCartesian(cx, cy, innerR, startDeg);
  const largeArc = endDeg - startDeg > 180 ? 1 : 0;

  return [
    `M ${outerStart.x.toFixed(2)} ${outerStart.y.toFixed(2)}`,
    `A ${outerR} ${outerR} 0 ${largeArc} 1 ${outerEnd.x.toFixed(2)} ${outerEnd.y.toFixed(2)}`,
    `L ${innerEnd.x.toFixed(2)} ${innerEnd.y.toFixed(2)}`,
    `A ${innerR} ${innerR} 0 ${largeArc} 0 ${innerStart.x.toFixed(2)} ${innerStart.y.toFixed(2)}`,
    "Z",
  ].join(" ");
}

/** Matches Rust `core::gesture::resolve_ring_slice` clockwise from 12 o'clock. */
export function resolveRingSliceIndex(
  dx: number,
  dy: number,
  deadzonePx: number,
  sliceCount: number,
): number | null {
  if (sliceCount <= 0 || Math.hypot(dx, dy) < deadzonePx) {
    return null;
  }
  const tau = Math.PI * 2;
  const sectorAngle = tau / sliceCount;
  const rawAngle = Math.atan2(dx, -dy);
  const shifted = (((rawAngle + Math.PI / sliceCount) % tau) + tau) % tau;
  return Math.floor(shifted / sectorAngle) % sliceCount;
}
