declare module "node:test" {
  export function describe(name: string, fn: () => void): void;
  export function it(name: string, fn: () => void | Promise<void>): void;
}

declare module "node:assert/strict" {
  const assert: {
    ok(value: unknown, message?: string): asserts value;
    equal<T>(actual: T, expected: T, message?: string): void;
    notEqual<T>(actual: T, expected: T, message?: string): void;
    deepEqual<T>(actual: T, expected: T, message?: string): void;
  };
  export default assert;
}

declare module "node:fs" {
  export interface Stats {
    size: number;
    mode: number;
    isFile(): boolean;
  }
  const fs: {
    existsSync(path: string): boolean;
    readFileSync(path: string, encoding: "utf8"): string;
    statSync(path: string): Stats;
  };
  export default fs;
}

declare module "node:path" {
  const path: {
    resolve(...paths: string[]): string;
  };
  export default path;
}

declare module "node:process" {
  const proc: {
    platform: string;
  };
  export default proc;
}
