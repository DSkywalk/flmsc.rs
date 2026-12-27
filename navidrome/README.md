# Patches for the server

What my custom server has on top of the official [Navidrome](https://github.com/navidrome/navidrome) 0.63.2. All the patches together make our version `v0.63.2-fl3`.

| Patches | What they are |
| --- | --- |
| 0001 to 0038 | Security fixes from later official versions |
| 0039 to 0046 | Other fixes from later official versions: covers, artists, conversion and tags |
| 0047 | Public links stay off unless the configuration asks for them |
| 0048 | Libraries updated to versions without known vulnerabilities |
| 0049 | The right order in «Recently Added» when an album changes its id |
| 0050 and 0051 | The FL.music numbers: plays by everyone and tops, which both apps show |

The base is 0.63.2 because 0.64 changes the ids of the songs, and both apps find the downloads by id.
None of the patches changes ids or the database of Navidrome: the FL.music numbers are kept in their
own file, `flmusic.db`.

The apps also work with an official Navidrome, without the tops and the plays by everyone.

## Build

    git clone --branch v0.63.2 https://github.com/navidrome/navidrome.git
    cd navidrome
    git am --whitespace=nowarn /path/to/flmsc.rs/navidrome/patches/*.patch
    git tag v0.63.2-fl3
    make docker-build PLATFORMS=linux/amd64 GIT_TAG=v0.63.2-fl3

It needs Docker and leaves the program in `binaries/`.

## Adding a patch

Commit it on top of the others, tag the new version and write all of them again:

    rm /path/to/flmsc.rs/navidrome/patches/*.patch
    git format-patch --binary --zero-commit --no-signature \
        -o /path/to/flmsc.rs/navidrome/patches v0.63.2..v0.63.2-flN

## Licence

GPL-3.0. Each patch keeps the name of its author.
