import { num, tx } from "../i18n";
/** "174 MB", with a space that never breaks. */
export const size = (bytes: number) => (bytes >= 1e9 ? tx("{n}\u00a0GB", { n: num(bytes / 1e9, 1) }) : tx("{n}\u00a0MB", { n: num(Math.max(1, Math.round(bytes / 1e6))) }));
