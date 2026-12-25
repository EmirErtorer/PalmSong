# Contributing to PalmSong

Thanks for wanting to help. PalmSong is a one person project, so help of any
size is welcome, and you do not need to write code to help.

Please read the [Code of Conduct](CODE_OF_CONDUCT.md) first. Security problems
go through [SECURITY.md](SECURITY.md), never a public issue.

## Ways to help

- **Tell me how it feels.** If you are deaf or hard of hearing, what you feel and
  what you miss is the most useful thing you can share.
- **Report a bug** with the [bug report form](https://github.com/EmirErtorer/PalmSong/issues/new/choose).
- **Try it on your computer.** Bluetooth on Windows and Linux, computers with an
  Intel or AMD processor and most kinds of Linux have had little or no testing.
- **Share an idea** with a [feature request](https://github.com/EmirErtorer/PalmSong/issues/new/choose).
- **Read a translation.** Most languages have not been read by a native speaker
  yet. See [Translating](#translating).
- **Send a fix or a feature** as a pull request.

## Before you write code

For a small fix, go ahead and open a pull request.

For anything bigger (a new page, a change to how music feels, a new setting),
please open an issue first so we can agree on the idea. I would hate for you to
spend a weekend on something I then have to turn down. Things I am careful
about:

- **It has to work without hearing.** Nothing may depend on sound alone: show it
  or let people feel it too.
- **Timing.** What people feel has to land on the beat. Nothing slow belongs in
  the code that plays sound and vibration.
- **Flashing light** can cause seizures. It stays off until someone turns it on.
- **Privacy.** Music and the sound of other apps never leave the computer.
- **Fewer settings, better defaults.** A new setting needs a good reason to exist.

## Setting up

You need Rust, Node 20 or newer and [pnpm](https://pnpm.io). What each system
needs besides is in [docs/DEVELOPING.md](docs/DEVELOPING.md).

```bash
git clone https://github.com/EmirErtorer/PalmSong.git
```

```bash
cd PalmSong
```

```bash
pnpm install
```

```bash
pnpm tauri dev
```

The last one builds PalmSong and opens it. The first build takes a while. You
can work on most pages without a controller.

[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) says where things are and how they
fit together, and [docs/PROTOCOL.md](docs/PROTOCOL.md) how PalmSong talks to the
controller.

## Tests

Run these before you open a pull request:

```bash
cargo test
```

```bash
cargo clippy --workspace --all-targets -- -D warnings
```

```bash
pnpm typecheck
```

```bash
pnpm texts:check
```

The first run of `cargo test` makes short test songs, which needs a few tools:
see [Tests](docs/DEVELOPING.md#tests). A fix should come with a test that fails
without it, where that's possible.

## Translating

Each language is one file in `src/i18n/po`, such as `tr.po`, that any text editor
or [Poedit](https://poedit.net) opens. To fix a text, change what's in quotes
after `msgstr` and run `pnpm texts:check`. Even one better word is worth a pull
request.

How to add a language, or a new text to the app, is in
[tools/l10n/README.md](tools/l10n/README.md). A new text has to be in every
language before it can go in.

## Code style

- Match the code around you: its naming, its comments and how it is laid out.
- Comments say what something is for or why, not what the code already says.
- Text people see is plain, short and friendly.
- Only add libraries whose licence fits with the GPL. See
  [Licences](docs/DEVELOPING.md#licences).

## Pull requests

- Keep each pull request to one change. Two small ones are easier to review
  than one big one.
- Say what it changes and why, and how you tested it. If you had no controller,
  say so and I will try it with mine.
- For anything you can see, add a screenshot.
- Write commit messages as plain sentences that say what changed.

I will look at every pull request as soon as I can. I may ask for changes, and
sometimes I will make small edits myself before merging.

## Licence

PalmSong is under the [GNU General Public License](LICENSE), version 3 or later.
By sending a pull request you agree that your contribution is under it too.
