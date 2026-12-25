// Made-up songs, and what's known of them.
import type { Track } from "../../lib/types";
import { params } from "./params";

const track = (i: number, title: string, artist: string, album: string, dur: number, codec = "flac", bits: number | null = 16): Track => ({
  id: `t${i}`,
  path: `/music/${title}.${codec}`,
  title,
  artist,
  album,
  track_number: i,
  start: 0,
  end: null,
  duration: dur,
  sample_rate: 44100,
  bits,
  channels: 2,
  codec,
  cover: null,
  error: null,
  year: album === "Ashes" ? 2011 : album === "Dirty Wings" ? 2008 : 2014,
  genre: ["Indie", "Pop", "Musical, Soundtrack", "Rock", "Folk"][i % 5],
  album_artist: null,
  disc_number: 1,
});

// ?empty shows the app with no songs.
export const library: Track[] = params.has("empty") ? [] : [
  track(1, "Bags of Water", "Josh Woodward", "The Beautiful Machine", 235),
  track(2, "Follow the Road", "Josh Woodward", "The Beautiful Machine", 269, "mp3", null),
  track(3, "Evolution", "Josh Woodward", "The Beautiful Machine", 233, "mp3", null),
  track(4, "Tick Tock", "Josh Woodward", "Ashes", 469, "flac", 24),
  track(6, "Swansong", "Josh Woodward", "Ashes", 212),
  track(7, "Lafayette", "Josh Woodward", "Ashes", 248, "mp3", null),
  track(8, "Afterglow", "Josh Woodward", "Dirty Wings", 201),
  track(9, "Insomnia", "Josh Woodward", "Dirty Wings", 266),
  track(10, "Morning Light", "Lena Hart", "Paper Boats", 194),
  track(11, "Harbour Lights", "Lena Hart", "Paper Boats", 227),
  track(12, "Low Tide", "Lena Hart", "Paper Boats", 251, "mp3", null),
  { ...track(5, "broken file", "", "", 0), artist: null, album: null, error: "file is damaged: file ends before the audio starts" },
];

// ?covers=1: album art for each album, as pictures the page can show.
export const art = (hue: number) =>
  "data:image/svg+xml," +
  encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><rect width="10" height="10" fill="hsl(${hue} 60% 35%)"/><circle cx="5" cy="5" r="3" fill="hsl(${hue + 40} 70% 60%)"/></svg>`);
if (params.has("covers")) {
  const hues: Record<string, number> = { "The Beautiful Machine": 340, Ashes: 20, "Dirty Wings": 200, "Paper Boats": 140 };
  for (const t of library) if (t.album && hues[t.album] != null) t.cover = art(hues[t.album]);
}

// ?copies=1: some songs a second time, one of them on another album.
if (params.has("copies"))
  library.push(
    ...library.slice(0, 4).map((t, i) => ({ ...t, id: `${t.id}-copy`, path: `/music/Liked Songs/${i} - ${t.title}.mp3`, codec: "mp3", bits: null, album: i === 3 ? "Best of 2011" : t.album })),
  );

// ?big=3000: that many songs on top, to feel how a large library does.
for (let i = 0; i < Number(params.get("big") ?? 0); i++)
  library.push(track(1000 + i, `Song number ${i}`, `Artist ${i % 400}`, `Album ${i % 600}`, 180 + (i % 120), i % 2 ? "flac" : "mp3"));
