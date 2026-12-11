import { readFile, writeFile } from "node:fs/promises";
import { join } from "node:path";

// Inspect each module's public names before webR loads it. Imports count
// only when the module also exports them.
export async function checkPackageExports(library, packages, reportPath) {
  if (packages.length < 2) return;

  const owners = new Map();
  const counts = {};
  for (const pkg of packages) {
    const path = join(library, pkg, "libs", pkg + ".so");
    const module = await WebAssembly.compile(await readFile(path));
    const entries = WebAssembly.Module.exports(module);
    counts[pkg] = entries.length;
    for (const { name, kind } of entries) {
      if (!owners.has(name)) owners.set(name, []);
      owners.get(name).push({ package: pkg, kind });
    }
  }

  const shared = [...owners.entries()]
    .filter(([, definitions]) => definitions.length > 1)
    .sort(([a], [b]) => a.localeCompare(b, "en"));
  if (reportPath) {
    const report = { exportCounts: counts, sharedExports: Object.fromEntries(shared) };
    await writeFile(reportPath, JSON.stringify(report, null, 2) + "\n");
  }
  console.log(`[tier3] ${shared.length} shared exports across packages ${JSON.stringify(counts)}`);
  const registrations = [...owners.keys()].filter((name) => /^_?__mx_altrep_reg_builtin_/.test(name));
  if (registrations.length) {
    throw new Error("Exported built-in ALTREP registrations:\n" + registrations.sort().join("\n"));
  }
  // The C stub references an empty Rust function to extract the package's
  // archive member. Neither linker anchor carries package runtime state.
  const anchors = new Set(["miniextendr_anchor", "miniextendr_force_link"]);
  const collisions = shared.filter(([name]) => {
    const symbol = name.replace(/^_/, "");
    return /^(C_|mx_|miniextendr_)/.test(symbol) && !anchors.has(symbol);
  });
  if (collisions.length) {
    const details = collisions.map(([name, definitions]) =>
      `${name}: ${definitions.map((entry) => entry.package).join(", ")}`
    );
    throw new Error("Duplicate package routine or runtime exports:\n" + details.join("\n"));
  }
}
