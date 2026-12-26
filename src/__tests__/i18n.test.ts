import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { TRANSLATIONS } from "../i18n.ts";

describe("i18n — TR and EN translation completeness", () => {
  it("has identical translation keys for EN and TR", () => {
    const enKeys = Object.keys(TRANSLATIONS.en).sort();
    const trKeys = Object.keys(TRANSLATIONS.tr).sort();
    assert.deepEqual(trKeys, enKeys);
    assert.ok(enKeys.length >= 60);
  });

  it("has non-empty string values and valid formatter outputs in both locales", () => {
    for (const locale of ["en", "tr"] as const) {
      const dict = TRANSLATIONS[locale];
      for (const [key, value] of Object.entries(dict)) {
        if (typeof value === "string") {
          assert.ok(value.trim().length > 0, `empty translation for ${locale}.${key}`);
        } else if (typeof value === "function") {
          const sample = (value as (n: number) => string)(40);
          assert.equal(typeof sample, "string");
          assert.ok(
            sample.includes("40"),
            `formatter ${locale}.${key} did not interpolate numeric parameter`,
          );
        }
      }
    }
  });

  it("localizes core UI labels distinctly between EN and TR", () => {
    assert.notEqual(TRANSLATIONS.en.btnPause, TRANSLATIONS.tr.btnPause);
    assert.notEqual(TRANSLATIONS.en.btnSaveApply, TRANSLATIONS.tr.btnSaveApply);
    assert.notEqual(TRANSLATIONS.en.ringCancel, TRANSLATIONS.tr.ringCancel);
    assert.notEqual(TRANSLATIONS.en.ringHoldCaption, TRANSLATIONS.tr.ringHoldCaption);
    assert.notEqual(TRANSLATIONS.en.hapticsSectionTitle, TRANSLATIONS.tr.hapticsSectionTitle);
  });
});
