# The app's texts in other languages

PalmSong speaks English and the languages in `src/i18n/languages.ts`. Each has one file in
`src/i18n/po`, such as `tr.po`, that any text editor or [Poedit](https://poedit.net) opens. The
English text is the key:

```po
#. On a small button: keep it short.
#: src/components/Prepare.tsx
msgid "Prepare all"
msgstr "Tümünü hazırla"
```

## Changing a translation

Change the text in quotes after `msgstr`, then run `pnpm texts:check`.

- Keep everything in `{braces}` and `<tags>` as it is. It can move to another place in the sentence.
- Texts with a number have one `msgstr[…]` for each form the language has.
- Lines with `#.` say where a text shows and how much room it has.

## Adding or changing a text in the app

1. Write the English in the code, always through one of these (`src/i18n`):
   - `tx("Save as {name}", { name })` for a text
   - `txn(n, "{n} song", "{n} songs")` for a text with a number
   - `txc("D-pad", "Left")` for a word that means different things in different places
   - `rich("Press <key>1</key>", { key: … })` for a text with something in it
   - what the Rust code says to people also goes in `src/i18n/rust.ts`
2. Run `pnpm texts`. It puts the text in every file, not translated yet.
3. Translate it in every file. A note for the translators goes in `tools/l10n/notes.mjs`.
4. Run `pnpm texts:check`.

`pnpm build` and every `git push` run the same check, and stop when a text isn't in every language.
`pnpm install` turns the check on for pushes.

## Adding a language

Add it to `src/i18n/languages.ts` and, for how it counts, to `FORMS` in `tools/l10n/po.mjs`. Run
`pnpm texts`, translate the file, and add it to `bundle.macOS.files` in `src-tauri/tauri.conf.json`.

A language that runs from right to left also goes in `RTL` in `src/i18n/languages.ts`. The page turns
over by itself, as the styles say start and end instead of left and right: keep to that in new ones.
What needs more than that is in `src/styles/rtl.css`. Time, the player's buttons and the controller's
left and right never turn over.
