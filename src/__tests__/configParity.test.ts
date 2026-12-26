import { describe, it } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import process from "node:process";

describe("project configuration & packaging invariants", () => {
  it("tauri.conf.json pre-creates hidden transparent frameless actions-ring window", () => {
    const confPath = path.resolve("src-tauri/tauri.conf.json");
    const conf = JSON.parse(fs.readFileSync(confPath, "utf8"));
    const ringWin = conf.app.windows.find((w: { label: string }) => w.label === "actions-ring");

    assert.ok(ringWin, "actions-ring window must be pre-configured");
    assert.equal(ringWin.url, "index.html#ring");
    assert.equal(ringWin.visible, false);
    assert.equal(ringWin.transparent, true);
    assert.equal(ringWin.decorations, false);
    assert.equal(ringWin.alwaysOnTop, true);
    assert.equal(ringWin.skipTaskbar, true);
    assert.equal(ringWin.focus, false);
  });

  it("every bundled icon referenced in tauri.conf.json exists on disk", () => {
    const confPath = path.resolve("src-tauri/tauri.conf.json");
    const conf = JSON.parse(fs.readFileSync(confPath, "utf8"));
    for (const relIcon of conf.bundle.icon as string[]) {
      const fullPath = path.resolve("src-tauri", relIcon);
      assert.ok(fs.existsSync(fullPath), `missing icon: ${fullPath}`);
      assert.ok(fs.statSync(fullPath).size > 0, `empty icon: ${fullPath}`);
    }
  });

  it("setup-linux-udev.sh exists and is executable on POSIX", () => {
    const scriptPath = path.resolve("scripts/setup-linux-udev.sh");
    const stat = fs.statSync(scriptPath);
    assert.ok(stat.isFile() && stat.size > 0, "setup-linux-udev.sh must be a non-empty file");
    if (process.platform !== "win32") {
      assert.ok((stat.mode & 0o111) !== 0, "setup-linux-udev.sh must be executable");
    }
  });
});
