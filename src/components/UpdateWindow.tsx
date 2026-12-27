// The newer PalmSong: what's in it, downloading it, and starting it.
import { useState } from "react";
import { api } from "../lib/api";
import { setState, useStore } from "../lib/store";
import { getUpdate, installUpdate } from "../lib/updates";
import { Sheet } from "./Sheet";
import { fromRust, num, tx } from "../i18n";

const mb = (bytes: number) => (bytes < 10e6 ? num(bytes / 1e6, 1) : num(Math.round(bytes / 1e6)));

/** Notes as they're written for a release: headings, "- " points and plain
 *  lines. Links and emphasis show as their words. */
function Notes({ text }: { text: string }) {
  const plain = (s: string) => s.replace(/\[([^\]]+)\]\([^)]+\)/g, "$1").replace(/(\*\*|__|`)/g, "");
  return (
    <div className="update-notes">
      {text.split(/\r?\n/).map((line, k) => {
        const l = line.trim();
        if (!l) return null;
        if (l.startsWith("#")) return <h4 key={k}>{plain(l.replace(/^#+\s*/, ""))}</h4>;
        if (/^[-*•]\s/.test(l)) return <div key={k} className="update-point">{plain(l.slice(2))}</div>;
        return <p key={k}>{plain(l)}</p>;
      })}
    </div>
  );
}

export function UpdateWindow() {
  const open = useStore((s) => s.updateOpen);
  const u = useStore((s) => s.update);
  const prepared = useStore((s) => Object.keys(s.prepared).length > 0);
  const preparing = useStore((s) => !!s.prepare?.active);
  const [why, setWhy] = useState<string | null>(null);
  if (!open || !u?.newer) return null;
  const { newer, step } = u;
  const close = () => setState({ updateOpen: false });
  const page = (primary: boolean) => (
    <button className={primary ? "btn primary" : "btn"} onClick={() => api.openUpdate()} title={tx("Opens your browser")}>{tx("Download page")}</button>
  );
  const later = (
    <button className="btn" onClick={close}>{tx("Later")}</button>
  );
  const problem = step.at === "failed" ? step.why : why;
  const restart = async () => {
    setWhy(null);
    setWhy(await installUpdate());
  };
  return (
    <Sheet title={tx("PalmSong {version}", { version: newer.version })} className="ask update" onClose={close}>
      <div className="muted">{[newer.early && tx("This is a test version."), tx("You have {version}.", { version: u.version }), newer.size > 0 && tx("The download is {size} MB.", { size: mb(newer.size) })].filter(Boolean).join(" ")}</div>
      {newer.notes.trim() && <Notes text={newer.notes} />}
      {newer.downloads && <div className="update-note">{newer.downloads}</div>}
      {newer.songsAgain && prepared && (
        <div className="update-note">{tx("Songs have to be prepared again in this version: each when it's played, or all at once from the Library.")}</div>
      )}
      <div className="muted">{newer.songsAgain
          ? tx("Your library, playlists, settings and downloaded models stay. A backup is made first.")
          : tx("Your library, playlists, settings, prepared songs and downloaded models stay. A backup is made first.")}</div>
      {u.way === "move" && (
        <div className="update-note">{tx("To update from here, PalmSong has to be in your Applications folder. Close it, drag it there in Finder, and open it again.")}</div>
      )}
      {step.at === "getting" && (
        <>
          <div className="progress">
            <div className="progress-fill" style={{ width: `${step.total ? Math.min(100, (step.got / step.total) * 100) : 0}%` }} />
          </div>
          <div className="muted tabular">{step.lost ? tx("Connection lost. Trying again…") : tx("Downloading {got} of {total} MB. You can close this window and keep listening.", { got: mb(step.got), total: mb(step.total) })}</div>
        </>
      )}
      {step.at === "ready" && !problem && (
        <div className="muted">{[tx("Ready. PalmSong will restart where you left off."), preparing && tx("Preparing will stop. Finished songs are kept.")].filter(Boolean).join(" ")}</div>
      )}
      {step.at === "installing" && <div className="muted">{tx("Putting it in place…")}</div>}
      {problem && (
        <div className="update-note bad" role="alert">
          {fromRust(problem)}
        </div>
      )}
      <div className="row" style={{ justifyContent: "flex-end" }}>
        {u.way !== "here" ? (
          <>
            {later}
            {page(u.way === "page")}
          </>
        ) : step.at === "getting" ? (
          <button className="btn" onClick={() => api.updateCancel()}>{tx("Cancel")}</button>
        ) : step.at === "installing" ? null : (
          <>
            {problem && page(false)}
            {later}
            {step.at === "ready" ? (
              <button className="btn primary" onClick={restart}>{tx("Restart PalmSong")}</button>
            ) : (
              <button className="btn primary" onClick={() => getUpdate()}>
                {step.at === "failed" ? tx("Try again") : tx("Update")}
              </button>
            )}
          </>
        )}
      </div>
    </Sheet>
  );
}
