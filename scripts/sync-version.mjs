// Copies the version changesets wrote to package.json into Cargo.toml's
// [workspace.package], which the CLI and the app (through Tauri) use, and
// refreshes Cargo.lock to match.

import { execFileSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";

const { version } = JSON.parse(readFileSync("package.json", "utf8"));
const cargo = readFileSync("Cargo.toml", "utf8");
const pattern = /(\[workspace\.package\][^[]*?\nversion = ")[^"]*(")/;
if (!pattern.test(cargo)) {
  throw new Error("Cargo.toml has no version in [workspace.package]");
}
writeFileSync("Cargo.toml", cargo.replace(pattern, `$1${version}$2`));
execFileSync("cargo", ["update", "--workspace", "--quiet"], { stdio: "inherit" });
console.log(`Cargo.toml is at ${version}`);
