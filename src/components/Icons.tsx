// Inline stroke icons (24px grid), drawn for this app.
import type { SVGProps } from "react";

type P = SVGProps<SVGSVGElement>;
const base = (props: P) => ({
  viewBox: "0 0 24 24",
  fill: "none",
  stroke: "currentColor",
  strokeWidth: 1.8,
  strokeLinecap: "round" as const,
  strokeLinejoin: "round" as const,
  ...props,
});

export const IconWave = (p: P) => (
  <svg {...base(p)}>
    <path d="M2 12c2 0 2.5-6 5-6s3 12 5 12 3-12 5-12 2.5 6 5 6" />
  </svg>
);
export const IconLyrics = (p: P) => (
  <svg {...base(p)}>
    <path d="M4 7h11M4 12h8M4 17h6" />
    <path d="M18 18V8l3-1" />
    <circle cx="16.5" cy="18" r="1.6" />
  </svg>
);
export const IconLibrary = (p: P) => (
  <svg {...base(p)}>
    <rect x="3" y="4" width="4" height="16" rx="1" />
    <rect x="9" y="4" width="4" height="16" rx="1" />
    <path d="m15.5 5.2 3.8-1 3.2 15.6-3.8 1z" />
  </svg>
);
/** Play along: the controller's shapes coming down to the line where they're hit. */
export const IconGame = (p: P) => (
  <svg {...base(p)}>
    <path d="M3 21h18" />
    <path d="m12 2.8 3.4 5.8H8.6Z" />
    <rect x="2.9" y="11" width="5.6" height="5.6" rx=".8" />
    <circle cx="18.2" cy="13" r="2.9" />
  </svg>
);
export const IconCup = (p: P) => (
  <svg {...base(p)}>
    <path d="M4.5 9.5h11v4.5a5 5 0 0 1-5 5h-1a5 5 0 0 1-5-5Z" />
    <path d="M15.5 11h1.8a2.6 2.6 0 0 1 0 5.2h-2.1" />
    <path d="M8.5 3.5c-.7.9-.7 2 0 3M12 3.5c-.7.9-.7 2 0 3" />
  </svg>
);
export const IconPulse = (p: P) => (
  <svg {...base(p)}>
    <path d="M3 12h4l2.5-6 4 13 2.5-7H21" />
  </svg>
);
export const IconSliders = (p: P) => (
  <svg {...base(p)}>
    <path d="M4 7h10M18 7h2M4 17h4M12 17h8" />
    <circle cx="16" cy="7" r="2" />
    <circle cx="10" cy="17" r="2" />
  </svg>
);
/** Placed so that it looks centred: a little right of its box's middle. */
export const IconPlay = (p: P) => (
  <svg {...base(p)} fill="currentColor" stroke="none">
    <path d="M6.8 5.6v12.8a1 1 0 0 0 1.5.86l10.4-6.4a1 1 0 0 0 0-1.72L8.3 4.74A1 1 0 0 0 6.8 5.6Z" />
  </svg>
);
export const IconPause = (p: P) => (
  <svg {...base(p)} fill="currentColor" stroke="none">
    <rect x="6.5" y="5" width="4" height="14" rx="1.2" />
    <rect x="13.5" y="5" width="4" height="14" rx="1.2" />
  </svg>
);
export const IconNext = (p: P) => (
  <svg {...base(p)} fill="currentColor" stroke="none">
    <path d="M5 6.3v11.4a.8.8 0 0 0 1.25.66l8.2-5.7a.8.8 0 0 0 0-1.32l-8.2-5.7A.8.8 0 0 0 5 6.3Z" />
    <rect x="16.5" y="5.5" width="2.6" height="13" rx="1" />
  </svg>
);
export const IconPrev = (p: P) => (
  <svg {...base(p)} fill="currentColor" stroke="none">
    <g transform="translate(24 0) scale(-1 1)">
      <path d="M5 6.3v11.4a.8.8 0 0 0 1.25.66l8.2-5.7a.8.8 0 0 0 0-1.32l-8.2-5.7A.8.8 0 0 0 5 6.3Z" />
      <rect x="16.5" y="5.5" width="2.6" height="13" rx="1" />
    </g>
  </svg>
);
export const IconShuffle = (p: P) => (
  <svg {...base(p)}>
    <path d="M3 7h3.5c5 0 6 10 11 10H21M3 17h3.5c1.6 0 2.8-1 3.8-2.4M13.7 9.4C14.7 8 15.9 7 17.5 7H21M18.5 4.5 21 7l-2.5 2.5M18.5 14.5 21 17l-2.5 2.5" />
  </svg>
);
export const IconRepeat = ({ one, ...p }: P & { one?: boolean }) => (
  <svg {...base(p)}>
    <path d="M4 11V9.5A3.5 3.5 0 0 1 7.5 6H20M17.5 3.5 20 6l-2.5 2.5M20 13v1.5a3.5 3.5 0 0 1-3.5 3.5H4M6.5 20.5 4 18l2.5-2.5" />
    {one && <path d="m11 10.4 1.4-.9v5.2" strokeWidth={1.6} />}
  </svg>
);
export const IconChevron = (p: P) => (
  <svg {...base(p)}>
    <path d="M6 9l6 6 6-6" />
  </svg>
);
export const IconBack = (p: P) => (
  <svg {...base(p)}>
    <path d="M15 18l-6-6 6-6" />
  </svg>
);
export const IconSearch = (p: P) => (
  <svg {...base(p)}>
    <circle cx="11" cy="11" r="6.5" />
    <path d="M20 20l-4.4-4.4" />
  </svg>
);
export const IconPlus = (p: P) => (
  <svg {...base(p)}>
    <path d="M12 5v14M5 12h14" />
  </svg>
);
export const IconFolder = (p: P) => (
  <svg {...base(p)}>
    <path d="M3 7.5A2.5 2.5 0 0 1 5.5 5H9l2 2h7.5A2.5 2.5 0 0 1 21 9.5v7a2.5 2.5 0 0 1-2.5 2.5h-13A2.5 2.5 0 0 1 3 16.5z" />
  </svg>
);
export const IconNote = (p: P) => (
  <svg {...base(p)}>
    <path d="M9 18V5l11-2v13" />
    <circle cx="6.5" cy="18" r="2.5" />
    <circle cx="17.5" cy="16" r="2.5" />
  </svg>
);
export const IconCheck = (p: P) => (
  <svg {...base(p)}>
    <path d="m5 12.5 4.5 4.5L19 7.5" />
  </svg>
);
export const IconStop = (p: P) => (
  <svg {...base(p)}>
    <rect x="6.5" y="6.5" width="11" height="11" rx="1.5" fill="currentColor" />
  </svg>
);
/** Any sound on the Mac: a source with waves on both sides. */
export const IconListen = (p: P) => (
  <svg {...base(p)}>
    <circle cx="12" cy="12" r="2" fill="currentColor" />
    <path d="M8.2 8.2a5.4 5.4 0 0 0 0 7.6M15.8 8.2a5.4 5.4 0 0 1 0 7.6M5 5a9.9 9.9 0 0 0 0 14M19 5a9.9 9.9 0 0 1 0 14" />
  </svg>
);
export const IconX = (p: P) => (
  <svg {...base(p)}>
    <path d="m6 6 12 12M18 6 6 18" />
  </svg>
);
export const IconBolt = (p: P) => (
  <svg {...base(p)}>
    <path d="M13 3 5 13.5h6L10 21l8-10.5h-6z" />
  </svg>
);
export const IconUsb = (p: P) => (
  <svg {...base(p)}>
    <path d="M12 3v14M9 6l3-3 3 3M7 10v2.5a2 2 0 0 0 2 2h3M17 9v3a2 2 0 0 1-2 2h-3" />
    <circle cx="12" cy="19" r="2" />
  </svg>
);
export const IconHeart = ({ filled, ...p }: P & { filled?: boolean }) => (
  <svg {...base(p)} fill={filled ? "currentColor" : "none"}>
    <path d="M12 20S3.7 15 3.7 9.2A4.6 4.6 0 0 1 12 6.5a4.6 4.6 0 0 1 8.3 2.7C20.3 15 12 20 12 20Z" />
  </svg>
);
export const IconMore = (p: P) => (
  <svg {...base(p)}>
    <circle cx="6" cy="12" r="1" fill="currentColor" />
    <circle cx="12" cy="12" r="1" fill="currentColor" />
    <circle cx="18" cy="12" r="1" fill="currentColor" />
  </svg>
);
export const IconQueue = (p: P) => (
  <svg {...base(p)}>
    <path d="M4 4.8h15M4 10.3h15M4 15.8h7" />
    <path d="M15 14v6l5-3z" />
  </svg>
);
/** At the top of the queue. */
export const IconPlayNext = (p: P) => (
  <svg {...base(p)}>
    <path d="M4 4v6l5-3z" fill="currentColor" />
    <path d="M13 7h7M4 13.500h16M4 19h11" />
  </svg>
);
export const IconListMinus = (p: P) => (
  <svg {...base(p)}>
    <path d="M4 6h16M4 11h16M4 16h7M15 17h6" />
  </svg>
);
/** A note, and a spark for the one it brings along. */
export const IconSimilar = (p: P) => (
  <svg {...base(p)}>
    <path d="M10 17.500V5c.6 2.6 4 2.8 4 6.2" />
    <circle cx="7.3" cy="17.5" r="2.7" />
    <path d="M18.5 13.200l1 2.3 2.3 1-2.3 1-1 2.3-1-2.3-2.3-1 2.3-1Z" fill="currentColor" strokeWidth={0.8} />
  </svg>
);
export const IconPerson = (p: P) => (
  <svg {...base(p)}>
    <circle cx="12" cy="8" r="4" />
    <path d="M4.5 20c.6-4 3.5-6 7.5-6s6.9 2 7.5 6" />
  </svg>
);
export const IconMoon = (p: P) => (
  <svg {...base(p)}>
    <path d="M20 14.5A8 8 0 0 1 9.5 4a8 8 0 1 0 10.5 10.5z" />
  </svg>
);
export const IconAlbum = (p: P) => (
  <svg {...base(p)}>
    <circle cx="12" cy="12" r="8.5" />
    <circle cx="12" cy="12" r="2.5" />
  </svg>
);
export const IconPencil = (p: P) => (
  <svg {...base(p)}>
    <path d="M4 20h4L19 9l-4-4L4 16z" />
    <path d="m13.5 6.5 4 4" />
  </svg>
);
export const IconEyeOff = (p: P) => (
  <svg {...base(p)}>
    <path d="M3 12s3.5-6 9-6c1.6 0 3 .5 4.2 1.2M21 12s-3.5 6-9 6c-1.6 0-3-.5-4.2-1.2" />
    <path d="M4 4l16 16" />
  </svg>
);
export const IconSwap = (p: P) => (
  <svg {...base(p)}>
    <path d="M7 4v16M4 7l3-3 3 3M17 20V4M14 17l3 3 3-3" />
  </svg>
);
export const IconClock = (p: P) => (
  <svg {...base(p)}>
    <circle cx="12" cy="12" r="8" />
    <path d="M12 8v4l2.5 2" />
  </svg>
);
export const IconMinus = (p: P) => (
  <svg {...base(p)}>
    <path d="M6 12h12" />
  </svg>
);
export const IconBluetooth = (p: P) => (
  <svg {...base(p)}>
    <path d="m7 7 10 10-5 4V3l5 4L7 17" />
  </svg>
);
export const IconExpand = (p: P) => (
  <svg {...base(p)}>
    <path d="M14 4h6v6M20 4l-7 7M10 20H4v-6M4 20l7-7" />
  </svg>
);
export const IconBattery = (p: P & { level?: number }) => {
  const { level = 0, ...rest } = p;
  return (
    <svg {...base(rest)}>
      <rect x="2.5" y="7" width="17" height="10" rx="2.5" />
      <path d="M21.5 10.5v3" />
      <rect x="4.5" y="9" width={Math.max(0.5, 13 * Math.min(1, level / 100))} height="6" rx="1" fill="currentColor" stroke="none" />
    </svg>
  );
};
export const IconDownload = (p: P) => (
  <svg {...base(p)}>
    <path d="M12 4v10.5M7.5 10.5 12 15l4.5-4.5M5 19.5h14" />
  </svg>
);
export const IconTap = (p: P) => (
  <svg {...base(p)}>
    <path d="M9 11.5V6a1.6 1.6 0 0 1 3.2 0v5l4.3 1a2.4 2.4 0 0 1 1.8 2.8l-.6 3A3 3 0 0 1 14.800 20.300h-2.600a4 4 0 0 1-3.100-1.500L5.800 14.600a1.500 1.500 0 0 1 2.200-2Z" />
    <path d="M6.300 8.200a4.600 4.600 0 1 1 8.600 0" />
  </svg>
);
export const IconRefresh = (p: P) => (
  <svg {...base(p)}>
    <path d="M20 11a8 8 0 1 0-2.3 5.7M20 5v6h-6" />
  </svg>
);
export const IconSpeaker = (p: P) => (
  <svg {...base(p)}>
    <path d="M4 9.5h3.5L12 5.5v13l-4.5-4H4z" />
    <path d="M16 9a4 4 0 0 1 0 6M18.5 6.5a7.5 7.5 0 0 1 0 11" />
  </svg>
);
export const IconLight = (p: P) => (
  <svg {...base(p)}>
    <path d="M9 18h6M10 21h4M12 3a6 6 0 0 0-3.5 10.9c.6.5 1 1.2 1 2V16h5v-.1c0-.8.4-1.5 1-2A6 6 0 0 0 12 3Z" />
  </svg>
);
export const IconList = (p: P) => (
  <svg {...base(p)}>
    <path d="M4 6h11M4 11h11M4 16h7M17 14v6M14 17h6" />
  </svg>
);
export const IconShare = (p: P) => (
  <svg {...base(p)}>
    <path d="M12 15V4M8 7.5 12 3.5l4 4M6 11.5H5v9h14v-9h-1" />
  </svg>
);
export const IconSpark = (p: P) => (
  <svg {...base(p)}>
    <path d="M12 3v4M12 17v4M3 12h4M17 12h4M6 6l2.5 2.5M15.5 15.5 18 18M6 18l2.5-2.5M15.5 8.5 18 6" />
  </svg>
);
export const IconCrown = (p: P) => (
  <svg {...base(p)}>
    <path d="M4.5 18.5h15M4.5 15.5 3.3 7.2l4.9 3.6L12 4.5l3.8 6.3 4.9-3.6-1.2 8.3Z" />
  </svg>
);
export const IconStar = (p: P) => (
  <svg {...base(p)}>
    <path d="m12 3.6 2.6 5.3 5.8.8-4.2 4.1 1 5.8-5.2-2.7-5.2 2.7 1-5.8L3.6 9.7l5.8-.8Z" />
  </svg>
);
/** A DualSense from the front: its long grips, touchpad and two sticks. */
export const IconController = (p: P) => (
  <svg {...base(p)}>
    <path d="M7 4.2h10c1.9 0 3.1 1 3.6 2.8l1.8 7.7c.6 3-.4 5.2-2.1 5.2-1.2 0-2-.9-2.5-2.2l-1.1-2.5H7.3l-1.1 2.5c-.5 1.3-1.3 2.2-2.5 2.2-1.7 0-2.7-2.2-2.1-5.2L3.4 7C3.9 5.2 5.1 4.2 7 4.2Z" />
    <path d="m8 4.4.8 3.4h6.4l.8-3.4" strokeWidth={1.4} />
    <circle cx="8.4" cy="11.6" r="1.1" fill="currentColor" stroke="none" />
    <circle cx="15.6" cy="11.6" r="1.1" fill="currentColor" stroke="none" />
  </svg>
);
export const IconUndo = (p: P) => (
  <svg {...base(p)}>
    <path d="M8 5 4 9l4 4M4 9h10a5.5 5.5 0 0 1 0 11h-3" />
  </svg>
);
export const IconRedo = (p: P) => (
  <svg {...base(p)}>
    <path d="m16 5 4 4-4 4M20 9H10a5.5 5.5 0 0 0 0 11h3" />
  </svg>
);
export const IconCopy = (p: P) => (
  <svg {...base(p)}>
    <rect x="9" y="9" width="11" height="11" rx="2" />
    <path d="M15 5.5A1.5 1.5 0 0 0 13.5 4h-8A1.5 1.5 0 0 0 4 5.5v8A1.5 1.5 0 0 0 5.5 15" />
  </svg>
);
export const IconTrash = (p: P) => (
  <svg {...base(p)}>
    <path d="M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13M10 11v5M14 11v5" />
  </svg>
);
export const IconLayerUp = (p: P) => (
  <svg {...base(p)}>
    <path d="m12 4 8 4.5-8 4.5-8-4.5Z" fill="currentColor" />
    <path d="m4 13 8 4.5 8-4.5M4 16.5 12 21l8-4.5" opacity=".6" />
  </svg>
);
export const IconLayerDown = (p: P) => (
  <svg {...base(p)}>
    <path d="m12 11 8 4.5-8 4.5-8-4.5Z" fill="currentColor" />
    <path d="m4 11 8-4.5L20 11M4 7.5 12 3l8 4.5" opacity=".6" />
  </svg>
);
export const IconLock = ({ open, ...p }: P & { open?: boolean }) => (
  <svg {...base(p)}>
    <rect x="5" y="11" width="14" height="9" rx="2" />
    <path d={open ? "M8 11V8a4 4 0 0 1 7.6-1.7" : "M8 11V8a4 4 0 0 1 8 0v3"} />
  </svg>
);
