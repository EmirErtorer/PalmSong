// The playing song's picture: its notes, drums, beats and captions.
import { useEffect, useState } from "react";
import { api } from "../../lib/api";
import { useStore } from "../../lib/store";
import type { Picture } from "../../lib/types";

// One fetch per song for every view that draws it (the stage, the mini
// Score, the captions), kept for the last few songs.
const pictures = new Map<string, Promise<Picture | null>>();
function fetchPicture(id: string, ready: boolean, fresh: boolean) {
  const key = `${id}:${ready}`;
  let p = fresh ? undefined : pictures.get(key);
  if (!p) {
    p = api.picture(id).catch(() => null);
    pictures.delete(key);
    pictures.set(key, p);
    while (pictures.size > 4) pictures.delete(pictures.keys().next().value!);
  }
  return p;
}

/** What's known of the playing song, to draw it. */
export function usePicture(): Picture | null {
  const id = useStore((s) => (s.player?.listening ? null : (s.player?.track?.id ?? null)));
  const path = useStore((s) => s.player?.track?.path ?? "");
  const ready = useStore((s) => !!s.prepared[path]);
  const [pic, setPic] = useState<Picture | null>(null);
  useEffect(() => {
    setPic(null);
    if (!id) return;
    let live = true;
    let timer = 0;
    // The beat analysis may still be running when a song starts.
    const get = (tries: number, fresh: boolean) =>
      fetchPicture(id, ready, fresh).then((p) => {
        if (!live) return;
        setPic(p);
        if ((!p || !p.beats.length) && tries > 0) timer = window.setTimeout(() => get(tries - 1, true), 2000);
      });
    get(15, false);
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [id, ready]);
  return pic;
}
