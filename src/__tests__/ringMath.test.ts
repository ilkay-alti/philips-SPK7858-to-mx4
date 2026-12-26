import { describe, it } from "node:test";
import assert from "node:assert/strict";
import {
  describeAnnularSector,
  polarToCartesian,
  resolveRingSliceIndex,
} from "../utils/ringMath.ts";

describe("ringMath — Actions Ring geometry & slice parity with Rust", () => {
  it("returns null inside deadzone or when sliceCount <= 0", () => {
    assert.equal(resolveRingSliceIndex(0, 0, 28, 4), null);
    assert.equal(resolveRingSliceIndex(19, -19, 28, 4), null); // hypot ~26.87 < 28
    assert.equal(resolveRingSliceIndex(0, -27.9, 28, 4), null);
    assert.equal(resolveRingSliceIndex(50, 0, 28, 0), null);
    assert.equal(resolveRingSliceIndex(50, 0, 28, -2), null);
  });

  it("maps 4-slice cardinal directions clockwise starting at 12 o'clock", () => {
    assert.equal(resolveRingSliceIndex(0, -28, 28, 4), 0); // Top
    assert.equal(resolveRingSliceIndex(50, 0, 28, 4), 1); // Right
    assert.equal(resolveRingSliceIndex(0, 50, 28, 4), 2); // Bottom
    assert.equal(resolveRingSliceIndex(-50, 0, 28, 4), 3); // Left
  });

  it("maps every sector center accurately for 4, 5, 6, 7, and 8 slices", () => {
    for (const count of [4, 5, 6, 7, 8]) {
      for (let idx = 0; idx < count; idx++) {
        const deg = idx * (360 / count);
        const rad = (deg * Math.PI) / 180;
        const dx = 80 * Math.sin(rad);
        const dy = -80 * Math.cos(rad);
        assert.equal(resolveRingSliceIndex(dx, dy, 28, count), idx, `count=${count} idx=${idx}`);
      }
    }
  });

  it("computes polarToCartesian at cardinal clock angles", () => {
    const top = polarToCartesian(180, 180, 100, 0);
    assert.ok(Math.abs(top.x - 180) < 1e-6);
    assert.ok(Math.abs(top.y - 80) < 1e-6);

    const right = polarToCartesian(180, 180, 100, 90);
    assert.ok(Math.abs(right.x - 280) < 1e-6);
    assert.ok(Math.abs(right.y - 180) < 1e-6);

    const bottom = polarToCartesian(180, 180, 100, 180);
    assert.ok(Math.abs(bottom.x - 180) < 1e-6);
    assert.ok(Math.abs(bottom.y - 280) < 1e-6);
  });

  it("builds valid closed SVG annular sector paths", () => {
    const path = describeAnnularSector(180, 180, 54, 156, -43.8, 43.8);
    assert.ok(path.startsWith("M "));
    assert.ok(path.includes("A 156 156 0 0 1"));
    assert.ok(path.includes("A 54 54 0 0 0"));
    assert.ok(path.endsWith("Z"));
  });
});
