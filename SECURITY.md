# Security

## Supported versions

Only the latest release gets fixes. If you are on an older one, update first
(**Settings > General > Updates**) and check that the problem is still there.

| Version | Supported |
| --- | --- |
| Latest release | Yes |
| Latest early version, while it is newer than the latest release | Yes |
| Anything older | No |

## Reporting a problem

Please do not open a public issue for a security problem. Report it privately
instead: open the **Security** tab of this repository and click **Report a
vulnerability**. If you don't see that button, write to emir1.ertorer@gmail.com.

Tell me what it is, the steps to make it happen, your PalmSong version and your
system. A file that shows it (a song, an .lrc file or a playlist) helps a lot.

I will answer as soon as I can. Once it is fixed I will put out a release, say what
was fixed in its notes and credit you, unless you would rather not be named.

## What counts

These matter most:

- **The updater.** It only looks at this repository's releases, and only
  installs a file signed with PalmSong's own key. A way around that is a
  security problem.
- **Downloads.** The models for Song mode, lyrics and translation come from fixed
  addresses and are checked against a known SHA-256. A way to
  make PalmSong use another file is a security problem.
- **Files it opens.** Songs, covers, .lrc files, playlists, backups and your own
  sticker pictures. A file that makes PalmSong run code, or write or delete
  something it shouldn't, is a security problem.
- **Privacy.** Your music, your library and the sound of other apps never leave
  your computer. Anything that sends them somewhere is a security problem.
- **Flashing light.** Flash on beats is off until someone turns it on, because
  flashing can cause seizures. If the light flashes while it's off, please
  report it. A public issue is fine for this one.

A crash or a slowdown from a file you made yourself is a normal bug; please
report that as an issue.
