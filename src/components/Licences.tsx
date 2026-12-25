// PalmSong's licence and those of the libraries in it (written by tools/licences.mjs).
import { useEffect, useState } from "react";
import { Row } from "./Controls";
import { Sheet } from "./Sheet";
import { tx, txc } from "../i18n";

export function Licences() {
  const [open, setOpen] = useState(false);
  return (
    <>
      <Row title={tx("Licences")} sub={tx("PalmSong is free software under the GNU GPL, version 3 or later.")}>
        <button className="btn" onClick={() => setOpen(true)}>{txc("licences", "Show")}</button>
      </Row>
      {open && <LicencesWindow onClose={() => setOpen(false)} />}
    </>
  );
}

function LicencesWindow({ onClose }: { onClose: () => void }) {
  const [text, setText] = useState("");
  useEffect(() => {
    fetch("/licences.txt").then((r) => r.text()).then(setText);
  }, []);
  return (
    <Sheet title={tx("Licences")} className="licences" onClose={onClose}>
      <pre tabIndex={0} lang="en">{text}</pre>
    </Sheet>
  );
}
