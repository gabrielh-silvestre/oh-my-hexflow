import fs from "node:fs";
import path from "node:path";
import { afterAll } from "vitest";
import { copyProfile, cachedProfiles, removeProfile, type Profile, type ProfileName } from "../../fixtures/builder.ts";

// Every call takes its own copy of the seeded profile: tests edit files, lock and delete what they are given.
export function useProfile(name: ProfileName, prefix = "omhl-panel-test-"): () => Profile {
  const copies: Profile[] = [];
  afterAll(() => {
    for (const copy of copies) removeProfile(copy);
    copies.length = 0;
  });
  return () => {
    const copy = copyProfile(cachedProfiles()[name], prefix);
    copies.push(copy);
    return copy;
  };
}

export function makeUnmarkedDir(profile: Profile, name = "unmarked"): string {
  const dir = path.join(profile.root, name);
  fs.mkdirSync(dir, { recursive: true });
  return dir;
}
