export type ThemeMode = "dark" | "light";

export interface FontManifestEntry {
  family: string;
  weight: number;
  subsets: readonly ["latin", "latin-ext"];
}

export const fontManifest: readonly FontManifestEntry[] = [
  { family: "Inter", weight: 400, subsets: ["latin", "latin-ext"] },
  { family: "Inter", weight: 500, subsets: ["latin", "latin-ext"] },
  { family: "Inter", weight: 600, subsets: ["latin", "latin-ext"] },
  { family: "Space Grotesk", weight: 600, subsets: ["latin", "latin-ext"] },
  { family: "JetBrains Mono", weight: 400, subsets: ["latin", "latin-ext"] },
  { family: "JetBrains Mono", weight: 500, subsets: ["latin", "latin-ext"] },
  { family: "JetBrains Mono", weight: 600, subsets: ["latin", "latin-ext"] },
];

export function toggleTheme(): ThemeMode {
  const current = document.documentElement.getAttribute("data-theme");
  const next: ThemeMode = current === "light" ? "dark" : "light";
  document.documentElement.setAttribute("data-theme", next);
  // Keep theme toggle interactive in memory when storage is blocked.
  try {
    window.localStorage.setItem("omhl.panel.theme", next);
  } catch {
    // Ignore storage write failures.
  }
  return next;
}
