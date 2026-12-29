/** The lock's own record of what happened, which it writes in words. */

export type Kind = "locked" | "unlocked" | "stopped" | "refused" | "other";

export interface Entry {
  kind: Kind;
  title: string;
  detail: string;
  at: number;
}

const REASONS: Record<string, string> = {
  "not proven": "it could not prove who it was",
  "not enrolled": "it isn't on the lock",
  "too late": "it came too late",
  resetting: "the lock was being reset",
  "home apps are turned off": "home apps are turned off",
  "already moving": "the lock was already turning",
  "no motor": "the motor wasn't ready",
};

/**
 * Read a line from `log.rs`, such as `65 s ago: Unlocked by Kitchen Mac`.
 * Anything else is shown as it is.
 */
export function readLine(line: string, now: number): Entry {
  const [, ago, event] = /^(\d+) s ago: (.*)$/s.exec(line) ?? [];
  if (ago === undefined || event === undefined) {
    return { kind: "other", title: line, detail: "", at: now };
  }
  const at = now - Number(ago) * 1000;

  const turned = /^(Locked|Unlocked) by (.*)$/s.exec(event);
  if (turned) {
    const [, title, who] = turned as unknown as [string, string, string];
    const kind = title === "Locked" ? "locked" : "unlocked";
    return { kind, title, detail: who === "hand" ? "By key or by hand" : `From ${who}`, at };
  }
  const stopped = /^Could not (lock|unlock), asked by (.*)$/s.exec(event);
  if (stopped) {
    const detail = `Tried to ${stopped[1]} from ${stopped[2]}`;
    return { kind: "stopped", title: "Stopped partway", detail, at };
  }
  // A name can hold a colon, and the reason can't.
  const refused = /^Refused to (lock|unlock) for (.*): ([^:]*)$/s.exec(event);
  if (refused) {
    const [, action, who, reason] = refused as unknown as [string, string, string, string];
    const detail = `${upper(who)} asked, but ${REASONS[reason] ?? reason}`;
    return { kind: "refused", title: `Refused to ${action}`, detail, at };
  }
  return { kind: "other", title: event, detail: "", at };
}

/** Read the lock's lines, newest first. */
export function readLines(lines: string[], now: number): Entry[] {
  return lines.map((line) => readLine(line, now)).reverse();
}

function upper(text: string): string {
  return text.charAt(0).toUpperCase() + text.slice(1);
}

/** Group entries by day, keeping their order. */
export function byDay(entries: Entry[], now: number): { day: string; entries: Entry[] }[] {
  const days: { day: string; entries: Entry[] }[] = [];
  for (const entry of entries) {
    const day = dayName(entry.at, now);
    if (days.at(-1)?.day !== day) days.push({ day, entries: [] });
    days.at(-1)!.entries.push(entry);
  }
  return days;
}

export function dayName(at: number, now: number): string {
  const midnight = (time: number) => new Date(time).setHours(0, 0, 0, 0);
  // Rounded, because a day can have 23 or 25 hours.
  const days = Math.round((midnight(now) - midnight(at)) / 86_400_000);
  if (days === 0) return "Today";
  if (days === 1) return "Yesterday";
  return new Date(at).toLocaleDateString(undefined, { month: "long", day: "numeric" });
}

export function timeOf(at: number): string {
  return (
    new Date(at)
      .toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" })
      // Keeps the time on one line.
      .replaceAll(/\s/g, "\u00a0")
  );
}

/** When something was, short enough for one line. */
export function when(at: number, now: number): string {
  const day = dayName(at, now);
  return day === "Today" ? timeOf(at) : `${day}, ${timeOf(at)}`;
}
