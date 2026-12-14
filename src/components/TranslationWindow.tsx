// Lyrics in your language: pick the language lyrics show in, add models for
// the languages songs are sung in, and manage what's downloaded.
import { AnimatePresence, motion } from "motion/react";
import { useEffect, useState } from "react";
import { api } from "../lib/api";
import { askConfirm, setState, toast, updateSettings, useStore } from "../lib/store";
import type { TranslationCatalog, TranslationLanguage } from "../lib/types";
import { IconCheck, IconX } from "./Icons";

const size = (bytes: number) => (bytes >= 1e9 ? `${(bytes / 1e9).toFixed(1)} GB` : `${Math.round(bytes / 1e6)} MB`);

export const openTranslation = () => setState({ translationOpen: true });

export function TranslationWindow() {
  const open = useStore((s) => s.translationOpen);
  const close = () => setState({ translationOpen: false });
  useEffect(() => {
    if (!open) return;
    // The question box catches Escape first while it's up.
    const esc = (e: KeyboardEvent) => e.key === "Escape" && close();
    window.addEventListener("keydown", esc);
    return () => window.removeEventListener("keydown", esc);
  }, [open]);
  return (
    <AnimatePresence>
      {open && (
        <motion.div
          className="sheet-backdrop"
          initial={{ opacity: 0 }}
          animate={{ opacity: 1 }}
          exit={{ opacity: 0 }}
          transition={{ duration: 0.15 }}
          onMouseDown={(e) => e.target === e.currentTarget && close()}
        >
          <motion.div
            className="sheet tw"
            role="dialog"
            aria-modal="true"
            aria-labelledby="tw-title"
            initial={{ opacity: 0, y: 16, scale: 0.98 }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            exit={{ opacity: 0, y: 10, scale: 0.98 }}
            transition={{ type: "spring", stiffness: 520, damping: 38 }}
          >
            <Body close={close} />
          </motion.div>
        </motion.div>
      )}
    </AnimatePresence>
  );
}

function Body({ close }: { close: () => void }) {
  const to = useStore((s) => s.settings?.translateTo ?? null);
  const dl = useStore((s) => s.translationDl);
  const [cat, setCat] = useState<TranslationCatalog | null>(null);
  const refresh = () => api.translationCatalog().then(setCat);
  useEffect(() => {
    refresh();
  }, [dl?.downloading, dl?.installed]);

  const busy = (l: TranslationLanguage) => !!dl?.downloading && dl.kind === l.kind && dl.lang === l.code;
  const failed = (l: TranslationLanguage) => (!dl?.downloading && dl?.kind === l.kind && dl.lang === l.code ? dl.error : null);

  const download = (l: TranslationLanguage) => {
    if (dl?.downloading) {
      toast("One download at a time: this one starts when you pick it again after the other finishes");
      return;
    }
    api.translationDownload(l.kind, l.code);
    setState({ translationDl: { kind: l.kind, lang: l.code, downloading: true, progress: 0, error: null, installed: false } });
  };
  const choose = (code: string | null) => {
    updateSettings((x) => ({ ...x, translateTo: code }));
    const l = cat?.to.find((x) => x.code === code);
    if (l && !l.installed && !busy(l)) download(l);
  };
  const remove = async (l: TranslationLanguage) => {
    const selected = l.kind === "to" && l.code === to;
    const ok = await askConfirm({
      title: `Delete ${l.ownName}?`,
      text:
        l.kind === "to"
          ? `This frees ${size(l.fullSize)}.${selected ? " Lyrics show as they're sung until you pick a language again." : ""} You can download it again any time.`
          : `This frees ${size(l.fullSize)}. Songs sung in ${l.name} go through the general model again, which loses more. You can download it again any time.`,
      yes: "Delete",
      danger: true,
    });
    if (!ok) return;
    try {
      await api.translationRemove(l.kind, l.code);
      if (selected) updateSettings((x) => ({ ...x, translateTo: null }));
      refresh();
    } catch (e) {
      toast(String(e), "error");
    }
  };
  const removeAll = async () => {
    if (!cat) return;
    const ok = await askConfirm({
      title: "Delete all translation models?",
      text: `This frees ${size(cat.onDisk)}. Lyrics show as they're sung until you pick a language again. You can download them again any time.`,
      yes: "Delete all",
      danger: true,
    });
    if (!ok) return;
    try {
      await api.translationRemove();
      updateSettings((x) => ({ ...x, translateTo: null }));
      refresh();
    } catch (e) {
      toast(String(e), "error");
    }
  };

  const target = cat?.to.find((l) => l.code === to);
  return (
    <>
      <header className="tw-head">
        <div>
          <div className="eyebrow">Lyrics</div>
          <h2 id="tw-title">Lyrics in your language</h2>
        </div>
        <button className="icon-btn" onClick={close} aria-label="Close">
          <IconX />
        </button>
      </header>
      <p className="tw-lede">
        PalmSong translates the lyrics line by line, on this computer, with translation models you download once. No words are sent anywhere.
      </p>
      <div className="tw-warn" role="note">
        <span className="tw-warn-mark" aria-hidden>
          !
        </span>
        <span>
          <b>Translations are literal.</b> Wordplay, idioms and slang can come out odd or lose their meaning. Fix any line with Edit on the lyrics.
        </span>
      </div>

      <div className="tw-scroll">
        <section className="tw-section">
          <div className="tw-step">
            <span className="tw-num">1</span>
            <div>
              <h3>Show lyrics in</h3>
              <div className="tw-sub">The translation shows large, with the sung words under it.</div>
            </div>
          </div>
          <div className="tw-grid">
            <Tile
              title="Off"
              sub="As they're sung"
              meta="No download"
              selected={!to}
              onClick={() => choose(null)}
            />
            {cat?.to.map((l) => (
              <Tile
                key={l.code}
                title={l.ownName}
                sub={l.ownName === l.name ? "" : l.name}
                meta={l.installed ? "Downloaded" : size(l.size)}
                ready={l.installed}
                selected={to === l.code}
                progress={busy(l) ? (dl?.progress ?? 0) : null}
                error={failed(l)}
                onClick={() => (to === l.code && !l.installed && !busy(l) ? download(l) : choose(l.code))}
                onDelete={l.installed ? () => remove(l) : undefined}
              />
            ))}
          </div>
        </section>

        <section className={`tw-section${to ? "" : " dim"}`}>
          <div className="tw-step">
            <span className="tw-num">2</span>
            <div>
              <h3>
                Songs sung in <span className="tw-optional">optional</span>
              </h3>
              <div className="tw-sub">
                Songs in English{target && target.code !== "en" ? ` or ${target.ownName}` : ""} need nothing here. Songs in other languages go through English with a general model, which
                loses more. Add the languages you listen to for better lines.
              </div>
            </div>
          </div>
          <div className="tw-grid">
            {cat?.from
              .filter((l) => l.code !== to)
              .map((l) => (
                <Tile
                  key={l.code}
                  title={l.ownName}
                  sub={l.ownName === l.name ? "" : l.name}
                  meta={l.installed ? "Downloaded" : `${size(l.size)}${l.fullSize > 3e8 ? " · larger, better" : ""}`}
                  ready={l.installed}
                  progress={busy(l) ? (dl?.progress ?? 0) : null}
                  error={failed(l)}
                  onClick={() => !l.installed && !busy(l) && download(l)}
                  onDelete={l.installed ? () => remove(l) : undefined}
                  add
                />
              ))}
          </div>
        </section>
      </div>

      <footer className="tw-foot">
        <div className="tw-disk">
          {cat && cat.onDisk > 0 ? (
            <>
              <span className="tabular">{size(cat.onDisk)}</span> on this computer
              <button className="link-btn danger" onClick={removeAll}>
                Delete all
              </button>
            </>
          ) : (
            "Nothing downloaded yet"
          )}
          <div className="tw-credit">Opus-MT models, University of Helsinki, CC BY 4.0. Kept when PalmSong updates.</div>
        </div>
        <button className="btn primary" onClick={close}>
          Done
        </button>
      </footer>
    </>
  );
}

function Tile(props: {
  title: string;
  sub: string;
  meta: string;
  selected?: boolean;
  ready?: boolean;
  /** 0..1 while downloading. */
  progress?: number | null;
  error?: string | null;
  /** A model to add (section 2), not a choice. */
  add?: boolean;
  onClick: () => void;
  onDelete?: () => void;
}) {
  const downloading = props.progress != null;
  const cls = ["tw-tile", props.selected && "selected", props.ready && "ready", downloading && "busy", props.error && "failed", props.add && "add"]
    .filter(Boolean)
    .join(" ");
  return (
    <div
      className={cls}
      role="button"
      tabIndex={0}
      aria-pressed={props.add ? props.ready : props.selected}
      onClick={props.onClick}
      onKeyDown={(e) => (e.key === "Enter" || e.key === " ") && (e.preventDefault(), props.onClick())}
    >
      <span className="tw-own">{props.title}</span>
      {props.sub && <span className="tw-name">{props.sub}</span>}
      <span className="tw-meta">
        {downloading ? (
          <span className="tabular">Downloading {Math.round((props.progress ?? 0) * 100)}%</span>
        ) : props.error ? (
          "Didn't work. Try again"
        ) : props.ready ? (
          <>
            <IconCheck /> {props.meta}
          </>
        ) : (
          props.meta
        )}
      </span>
      {props.selected && (
        <span className="tw-pick" aria-hidden>
          <IconCheck />
        </span>
      )}
      {props.add && !props.ready && !downloading && (
        <span className="tw-plus" aria-hidden>
          +
        </span>
      )}
      {props.onDelete && (
        <button
          className="tw-del"
          aria-label={`Delete ${props.title}`}
          title="Delete"
          onClick={(e) => {
            e.stopPropagation();
            props.onDelete!();
          }}
        >
          <IconX />
        </button>
      )}
      {downloading && (
        <span className="tw-bar">
          <span style={{ width: `${Math.round((props.progress ?? 0) * 100)}%` }} />
        </span>
      )}
    </div>
  );
}
