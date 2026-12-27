// The model downloads, in words: how far one is, and why it stopped.
import { fromRust, percent, tx } from "../i18n";

export interface Download {
  downloading: boolean;
  progress: number;
  lost?: boolean;
  error: string | null;
}

export const songSource = tx("{model} by {maker}", { model: "Spleeter", maker: "Deezer" });

/** What a download that stopped says. */
export function whyStopped(d: Download): string {
  if (!d.lost) return tx("Download failed: {error}", { error: fromRust(d.error) });
  return tx("The download stopped at {done}. Check your internet, then try again. It continues from there.", { done: percent(d.progress) });
}

/** How far a running download is. */
export const howFar = (d: Download): string => (d.lost ? tx("Connection lost. Trying again…") : tx("Downloading {done}", { done: percent(d.progress) }));
