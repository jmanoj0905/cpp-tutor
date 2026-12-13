import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import { basename, join, relative, resolve } from "node:path";
import { gunzipSync } from "node:zlib";
import type { ExecPoint } from "../src/types/trace";

function jsonFiles(dir: string): string[] {
  return readdirSync(dir).flatMap((entry) => {
    const path = join(dir, entry);
    return statSync(path).isDirectory() ? jsonFiles(path) : entry.endsWith(".json") ? [path] : [];
  });
}

function fixtureSources(fixturesDir: string): [string, string][] {
  return jsonFiles(fixturesDir).map((path) => {
    const rel = relative(fixturesDir, path).replace(/\.json$/, "").split("/");
    const name = rel.pop() as string;
    return [(rel.length ? rel.join("_") : "root") + "__" + name, path];
  });
}

function exportSources(fixturesDir: string, extrasDir?: string): [string, string][] {
  const sources = fixtureSources(fixturesDir);
  if (extrasDir) for (const path of jsonFiles(resolve(extrasDir))) {
    sources.push(["extras__" + basename(path, ".json"), path]);
  }
  return sources;
}

function override(key: string, overridesDir?: string): unknown | undefined {
  if (!overridesDir) return undefined;
  for (const [file, gz] of [[key + ".json", false], [key + ".json.gz", true]] as const) {
    const path = join(resolve(overridesDir), file);
    if (!existsSync(path)) continue;
    const raw = readFileSync(path);
    return JSON.parse((gz ? gunzipSync(raw) : raw).toString("utf8"));
  }
  return undefined;
}

/** Both gate modes must see the same trace, including GCC 13 overrides. */
export function* exportTraces() {
  const sources = exportSources(resolve("tests/fixtures"), process.env.EXTRAS_DIR);
  for (const [key, path] of sources) {
    const data = (override(key, process.env.OVERRIDES_DIR) ?? JSON.parse(readFileSync(path, "utf8"))) as {
      code?: string; trace?: ExecPoint[]; status?: string;
    };
    if (data.status === "compile_error" && !data.trace) continue;
    if (typeof data.code !== "string" || !Array.isArray(data.trace)) {
      throw new Error(`Invalid trace for ${key} in ${path}`);
    }
    yield { key, code: data.code, trace: data.trace };
  }
}
