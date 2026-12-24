import { currentLang } from "./i18n";

/** When DeepSeek charges double, in UTC, from Monday to Friday. `cost.rs` has the same hours. */
const BUSY = [[1, 4], [6, 10]] as const;

export const busy = (at = new Date()) =>
  at.getUTCDay() % 6 !== 0 && BUSY.some(([from, to]) => at.getUTCHours() >= from && at.getUTCHours() < to);

export const clock = (at: Date, zone?: string) =>
  at.toLocaleTimeString(currentLang() === "en" ? undefined : "zh-CN", { hour: "numeric", minute: "2-digit", timeZone: zone });

/** The busy hours in the time of this computer. */
export function busyHours(zone?: string) {
  const at = (hour: number) => { const d = new Date(); d.setUTCHours(hour, 0, 0, 0); return clock(d, zone); };
  return { a: at(BUSY[0][0]), b: at(BUSY[0][1]), c: at(BUSY[1][0]), d: at(BUSY[1][1]) };
}
