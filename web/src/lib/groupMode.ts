// How the machines table is grouped: by status (the default) or by what the machine is. The
// pick is stored in localStorage when the browser allows it, like the theme in `lib/theme`;
// without storage it lasts the visit.
import { useState } from "preact/hooks";
import { GROUP_MODES, type GroupMode } from "@/lib/format";

export const GROUP_KEY = "lodestar.group";

/** What the table groups by when nothing is stored: the status sections it always had. */
export const DEFAULT_GROUP_MODE: GroupMode = "status";

function isMode(v: unknown): v is GroupMode {
  return GROUP_MODES.some((m) => m === v);
}

export function readGroupMode(
  storage: Pick<Storage, "getItem"> | undefined = safeStorage(),
): GroupMode {
  try {
    const v = storage?.getItem(GROUP_KEY);
    return isMode(v) ? v : DEFAULT_GROUP_MODE;
  } catch {
    return DEFAULT_GROUP_MODE;
  }
}

export function writeGroupMode(
  mode: GroupMode,
  storage: Pick<Storage, "setItem" | "removeItem"> | undefined = safeStorage(),
): void {
  try {
    if (mode === DEFAULT_GROUP_MODE) storage?.removeItem(GROUP_KEY);
    else storage?.setItem(GROUP_KEY, mode);
  } catch {
    // Blocked storage: the choice lasts until the page is reloaded.
  }
}

function safeStorage(): Storage | undefined {
  try {
    return typeof localStorage === "undefined" ? undefined : localStorage;
  } catch {
    return undefined;
  }
}

export type GroupModeState = { mode: GroupMode; setMode: (m: GroupMode) => void };

/**
 * The grouping the Machines section is in: the stored pick, and a setter that stores it. One
 * owner holds it (the dashboard) and hands it to both the toggle and the table, so the two
 * cannot drift apart.
 */
export function useGroupMode(): GroupModeState {
  const [mode, setModeState] = useState<GroupMode>(() => readGroupMode());
  const setMode = (m: GroupMode) => {
    writeGroupMode(m);
    setModeState(m);
  };
  return { mode, setMode };
}
