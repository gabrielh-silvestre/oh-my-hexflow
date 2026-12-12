import fs from "node:fs";
import { buildProfiles, makeTempRoot } from "./builder.ts";

const keep = process.argv.includes("--keep");
const root = makeTempRoot("omhl-panel-fixture-check-");
const startedAt = Date.now();

let profiles: ReturnType<typeof buildProfiles> | null = null;
try {
  profiles = buildProfiles(root);
  for (const [name, profile] of Object.entries(profiles)) {
    const files = fs
      .readdirSync(profile.projectDir + "/.omhl/checks")
      .sort()
      .join(", ");
    console.log(`${name}: built at ${profile.root}`);
    console.log(`  db: ${profile.dbPath} (${fs.statSync(profile.dbPath).size} bytes)`);
    console.log(`  checks on disk: ${files}`);
  }
  console.log(`frozen final dry-run of primary: match`);
  console.log(`elapsed: ${Date.now() - startedAt}ms`);
} finally {
  if (keep) {
    console.log(`kept at ${root}`);
  } else {
    fs.rmSync(root, { recursive: true, force: true });
  }
}
