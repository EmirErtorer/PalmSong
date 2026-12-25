// Lyrics in your language: pick the language lyrics show in, add models for
// the languages songs are sung in, and manage what's downloaded.
import { size } from "../lib/size";
import { langName } from "../lib/facts";
import { motion } from "motion/react";
import { useEffect, useState } from "react";
import { api } from "../lib/api";
import { askConfirm, setState, toast, updateSettings, useStore } from "../lib/store";
import type { TranslationCatalog, TranslationLanguage } from "../lib/types";
import { IconCheck, IconX } from "./Icons";
import { Overlay, rise } from "./Sheet";
import { fromRust, percent, tx } from "../i18n";
import { rich } from "../i18n/rich";

export const openTranslation = () => setState({ translationOpen: true });

export function TranslationWindow() {
  const open = useStore((s) => s.translationOpen);
  const close = () => setState({ translationOpen: false });
  return (
    <Overlay open={open} onClose={close}>
      <motion.div className="sheet tw" role="dialog" aria-modal="true" aria-labelledby="tw-title" {...rise}>
        <Body close={close} />
      </motion.div>
    </Overlay>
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
      toast(tx("Another download is running. Pick this again afterwards."));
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
      title: tx("Delete {ownName}?", { ownName: l.ownName }),
      text:
        l.kind === "to"
          ? selected
            ? tx("This frees {size}. Lyrics show as they're sung until you pick a language again. You can download it again any time.", { size: size(l.fullSize) })
            : tx("This frees {size}. You can download it again any time.", { size: size(l.fullSize) })
          : tx("This frees {size}. Translations from {language} will be less accurate. You can download it again.", { size: size(l.fullSize), language: langName(l.code) }),
      yes: tx("Delete"),
      danger: true,
    });
    if (!ok) return;
    try {
      await api.translationRemove(l.kind, l.code);
      if (selected) updateSettings((x) => ({ ...x, translateTo: null }));
      refresh();
    } catch (e) {
      toast(fromRust(e), "error");
    }
  };
  const removeAll = async () => {
    if (!cat) return;
    const ok = await askConfirm({
      title: tx("Delete all translation models?"),
      text: tx("This frees {size}. Lyrics show as they're sung until you pick a language again. You can download them again any time.", { size: size(cat.onDisk) }),
      yes: tx("Delete all"),
      danger: true,
    });
    if (!ok) return;
    try {
      await api.translationRemove();
      updateSettings((x) => ({ ...x, translateTo: null }));
      refresh();
    } catch (e) {
      toast(fromRust(e), "error");
    }
  };

  return (
    <>
      <header className="tw-head">
        <div>
          <div className="eyebrow">{tx("Lyrics")}</div>
          <h2 id="tw-title">{tx("Lyrics in your language")}</h2>
        </div>
        <button className="icon-btn" onClick={close} aria-label={tx("Close")}>
          <IconX />
        </button>
      </header>
      <p className="tw-lede">{tx("Translated on this computer. Nothing is sent anywhere.")}</p>
      <div className="tw-warn" role="note">
        <span className="tw-warn-mark" aria-hidden>
          !
        </span>
        <span>
          {rich("<b>Translations are literal.</b> Slang and wordplay may be wrong. Use Edit to fix them.", { b: (s) => <b>{s}</b> })}</span>
      </div>

      <div className="tw-scroll">
        <section className="tw-section">
          <div className="tw-step">
            <span className="tw-num">1</span>
            <div>
              <h3>{tx("Show lyrics in")}</h3>
              <div className="tw-sub">{tx("The translation shows large, with the sung words under it.")}</div>
            </div>
          </div>
          <div className="tw-grid">
            <Tile
              title={tx("Off")}
              sub={tx("As they're sung")}
              meta={tx("No download")}
              selected={!to}
              onClick={() => choose(null)}
            />
            {cat?.to.map((l) => (
              <Tile
                key={l.code}
                title={l.ownName}
                sub={l.ownName.toLowerCase() === langName(l.code).toLowerCase() ? "" : langName(l.code)}
                meta={l.installed ? tx("Downloaded") : size(l.size)}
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
              <h3>{tx("Songs sung in")}{" "}<span className="tw-optional">{tx("optional")}</span>
              </h3>
              <div className="tw-sub">{tx("Add the languages you listen to for better translations.")}</div>
            </div>
          </div>
          <div className="tw-grid">
            {cat?.from
              .filter((l) => l.code !== to)
              .map((l) => (
                <Tile
                  key={l.code}
                  title={l.ownName}
                  sub={l.ownName.toLowerCase() === langName(l.code).toLowerCase() ? "" : langName(l.code)}
                  meta={l.installed ? tx("Downloaded") : `${size(l.size)}${l.fullSize > 3e8 ? " · " + tx("larger, better") : ""}`}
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
              {rich("<size>{size}</size> on this computer", { size: (s) => <span className="tabular">{s}</span> }, { size: size(cat.onDisk) })}{" "}
              <button className="link-btn danger" onClick={removeAll}>{tx("Delete all")}</button>
            </>
          ) : (
            tx("Nothing downloaded yet")
          )}
          <div className="tw-credit">{tx("Opus-MT models, University of Helsinki, CC BY 4.0. Kept when PalmSong updates.")}</div>
        </div>
        <button className="btn primary" onClick={close}>{tx("Done")}</button>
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
          <span className="tabular">{tx("Downloading {done}", { done: percent(props.progress ?? 0) })}</span>
        ) : props.error ? (
          tx("Didn't work. Try again")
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
          aria-label={tx("Delete {title}", { title: props.title })}
          title={tx("Delete")}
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
