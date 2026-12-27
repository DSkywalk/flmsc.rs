# FL.music for the desktop

A simple music player for my custom [Navidrome](https://www.navidrome.org) server, written in
Rust. It is the desktop sister of the Android app, with the same pages, DJ and rules.

The program is one file of about 20 MB. It uses no processor at rest, and about 1 % of a core while it plays in the tray.

## Build

Needs [Rust](https://rustup.rs) 1.99 or later and a C compiler, for the LAME MP3 encoder in `lame/`.
On Linux, also `libasound2-dev` and `pkg-config`.

    ./build.sh test      # builds quickly and opens the app
    ./build.sh package   # checks everything; leaves a .deb and a portable .tar.gz in dist/

The packages built by GitHub work on Ubuntu 20.04, Linux Mint 20, Debian 11 or newer. The ones built
at home need a system as new as the one that builds them.

## Signing in

The first time the app asks for the address of the server, the user and the password. If there is a
[Feishin](https://github.com/jeffvli/feishin) on the computer, also from Flatpak, its Navidrome
servers can be imported instead. The password is only needed if the session of Feishin has expired.

## Downloads

Songs, albums and playlists can be downloaded, to listen without the server, and compressed to MP3
at 320 kbps to save space. The files  are inside `FL.music` in the user's music folder, which can be changed in the settings.

## Licence

GPL-3.0, like [Feishin](https://github.com/jeffvli/feishin), whose look and behaviour it follows. The [Inter](https://github.com/rsms/inter) font has the SIL Open Font License 1.1, and
[LAME](https://lame.sourceforge.io) the LGPL.
