# FL.music for the desktop

A simple music player for the family's [Navidrome](https://www.navidrome.org) server, written in
Rust. It is the desktop sister of the Android app, with the same pages, DJ and rules.

The program is one file of about 20 MB. It uses no processor at rest, and about 1 % of a core while it plays in the tray.

## Build

Needs [Rust](https://rustup.rs) 1.99 or later and a C compiler, for the LAME MP3 encoder in `lame/`.
On Linux, also `libasound2-dev` and `pkg-config`.

    ./build.sh test      # builds quickly and opens the app
    ./build.sh package   # checks everything; leaves a .deb and a portable .tar.gz in dist/

The packages need glibc 2.38 or later: Ubuntu 24.04, Linux Mint 22, Debian 13 or newer.

### Updates

The app offers new versions from the GitHub Releases of `flmsc-desktop` when it is built with a
token in `.env.local`:

    FLMUSIC_UPDATE_TOKEN=github_pat_...

Anybody who has the program can take the token out of it, so it must be read-only and only for that
repository. Without a token the button to look for updates is disabled. The release needs a file
named `fl-music-vX.Y.Z-amd64.deb`.

### Publishing a version

1. Raise `version` in `Cargo.toml` and write what is new in `NOTAS.md`.
2. `./build.sh package`, with the token in `.env.local`.
3. Commit, tag it as `vX.Y.Z` and push both.
4. Create the Release of that tag, with its notes and the `.deb` as a file. The app finds it within a day.

### Windows and macOS

The code has what those systems need (passwords, tray icon, media keys), but it has never been built
nor tried there. Updates only work on Linux.

## Signing in

The first time the app asks for the address of the server, the user and the password. If there is a
[Feishin](https://github.com/jeffvli/feishin) on the computer, also from Flatpak, its Navidrome
servers can be imported instead. The password is only needed if the session of Feishin has expired.

The big player shows the name of the server: the one of its first library, which its administrator can
change in the web page of Navidrome. While it's still "Music Library", it shows "Navidrome".

## Downloads

Songs, albums and playlists can be downloaded, to listen without the server, and compressed to MP3
at 320 kbps to save space. Restoring the quality downloads the original again. The files have the same
names and folders as on Android, inside `FL.music` in the user's music folder, which can be changed in
the settings. Other files in that folder are never replaced.

Formats that the app can't decode, like Opus or WMA, are saved as MP3 converted by the server.

## Equalizer

Five bands under the queue, in the place of the visualizer: its button appears with the pointer over the
visualizer, and it's also in the menu of the queue. It has some settings ready to use and one that keeps
what the user does by hand. With «Plano» the sound isn't touched. The meters show the sound after it.

## Where things are

| Folder | What it has |
| --- | --- |
| `src/api` | Requests to the server |
| `src/player` | Queue, decoding and sound |
| `src/downloads` | Downloaded songs: queue, files, tags and compression |
| `src/rules` | Rules shared with Android: DJ, hidden albums, daily picks |
| `src/system` | Media keys, tray icon, passwords, users of Feishin, single instance |
| `src/ui` | Everything on screen; `theme.rs` has the colours |
| `src/updater.rs` | New versions |
| `lame` | LAME, the MP3 encoder, the same copy as on Android |
| `vendor/ksni` | The library of the tray icon, with one change marked «FL.MUSIC PATCH»: no busy cursor in GNOME after using its menu |

Settings and the lists of downloads are kept in `~/.config/flmusic` and covers in `~/.cache/flmusic`.

To try things without touching them:

    FLMUSIC_HOME=/tmp/flmusic FLMUSIC_NO_SCROBBLE=1 cargo run

`FLMUSIC_HOME` changes the folder of settings, covers and downloads; `FLMUSIC_NO_SCROBBLE` avoids counting
plays.

## Licence

GPL-3.0, like [Feishin](https://github.com/jeffvli/feishin), whose look and behaviour it follows. The
[Inter](https://github.com/rsms/inter) font has the SIL Open Font License 1.1, and
[LAME](https://lame.sourceforge.io) the LGPL.
