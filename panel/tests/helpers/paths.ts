import { fileURLToPath } from "node:url";
import path from "node:path";

export const PANEL_DIR = fileURLToPath(new URL("../..", import.meta.url));
export const REPORTS_DIR = path.join(PANEL_DIR, "reports");
