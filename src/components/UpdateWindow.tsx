// The newer PalmSong: what's in it, downloading it, and starting it.
import { useState } from "react";
import { api } from "../lib/api";
import { setState, useStore } from "../lib/store";
import { getUpdate, installUpdate } from "../lib/updates";
import { Sheet } from "./Sheet";

const mb = (bytes: number) => (bytes < 10e6 ? (bytes / 1e6).toFixed(1) : String(Math.round(bytes / 1e6)));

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
    <button className={primary ? "btn primary" : "btn"} onClick={() => api.openUpdate()} title="Opens your browser">
      Download page
    </button>
  );
  const later = (
    <button className="btn" onClick={close}>
      Later
    </button>
  );
  const problem = step.at === "failed" ? step.why : why;
  const restart = async () => {
    setWhy(null);
    setWhy(await installUpdate());
  };
  return (
    <Sheet title={`PalmSong ${newer.version}`} className="ask update" onClose={close}>
      <div className="muted">
        {newer.early && "An early version, still being tried out. "}
        You have {u.version}.{newer.size > 0 && ` The download is ${mb(newer.size)} MB.`}
      </div>
      {newer.notes.trim() && <Notes text={newer.notes} />}
      {newer.downloads && <div className="update-note">{newer.downloads}</div>}
      {newer.songsAgain && prepared && (
        <div className="update-note">Songs have to be prepared again in this version: each when it's played, or all at once from the Library.</div>
      )}
      <div className="muted">Your library, playlists, settings{newer.songsAgain ? "" : ", prepared songs"} and downloaded models stay. A backup is made first.</div>
      {u.way === "move" && (
        <div className="update-note">
          To update from here, PalmSong has to be in your Applications folder. Close it, drag it there in Finder, and open it again.
        </div>
      )}
      {step.at === "getting" && (
        <>
          <div className="progress">
            <div className="progress-fill" style={{ width: `${step.total ? Math.min(100, (step.got / step.total) * 100) : 0}%` }} />
          </div>
          <div className="muted tabular">
            Downloading {mb(step.got)} of {mb(step.total)} MB. You can close this window and keep listening.
          </div>
        </>
      )}
      {step.at === "ready" && !problem && (
        <div className="muted">
          It's downloaded. PalmSong closes and opens again at the same song and place.
          {preparing && " The songs still waiting to be prepared stop; the ones that are done stay done."}
        </div>
      )}
      {step.at === "installing" && <div className="muted">Putting it in place…</div>}
      {problem && (
        <div className="update-note bad" role="alert">
          {problem}
        </div>
      )}
      <div className="row" style={{ justifyContent: "flex-end" }}>
        {u.way !== "here" ? (
          <>
            {later}
            {page(u.way === "page")}
          </>
        ) : step.at === "getting" ? (
          <button className="btn" onClick={() => api.updateCancel()}>
            Cancel
          </button>
        ) : step.at === "installing" ? null : (
          <>
            {problem && page(false)}
            {later}
            {step.at === "ready" ? (
              <button className="btn primary" onClick={restart}>
                Restart PalmSong
              </button>
            ) : (
              <button className="btn primary" onClick={() => getUpdate()}>
                {step.at === "failed" ? "Try again" : "Update"}
              </button>
            )}
          </>
        )}
      </div>
    </Sheet>
  );
}
