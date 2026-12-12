# rakuyomi

**rakuyomi** is a manga reader plugin for [KOReader](https://github.com/koreader/koreader).

> [!WARNING]
> **This is a personal, unofficial fork** of [yuuki-kagura/rakuyomi](https://github.com/yuuki-kagura/rakuyomi), maintained by [@Silvia-Ty](https://github.com/Silvia-Ty). For the official version, use the [upstream project](https://github.com/yuuki-kagura/rakuyomi).

## About this fork

Fork of [yuuki-kagura/rakuyomi](https://github.com/yuuki-kagura/rakuyomi). It is meant to be used together with the matching [Rakuyomi Bridge fork](https://github.com/Silvia-Ty/rakuyomi_bridge) on Android.

Changes:
- Storage cleaner with three modes
- Search over all sources in the background, the best sources first
- Search or browse a single source
- Searchable source catalog with a preview before installing
- Mark many sources at once to install or remove them
- Shows how reliably each source works
- More Tachiyomi/Mihon and LNReader sources work
- Cloudflare checks are passed in the Bridge
- Clearer search results and manga details
- Reorganised settings and German translations
- Automatic update check
- Many small fixes

For details, see the commits.

## Installation (Android)

1. Install the Bridge app from the [Bridge releases](https://github.com/Silvia-Ty/rakuyomi_bridge/releases): `androidApp-release-unsigned-signed.apk` (Android 5+) or `androidHeadless-release-unsigned-signed.apk` (Android 4.3+). Use this fork's Bridge; the upstream Bridge is built for the upstream plugin.
2. Open the Bridge, allow storage and notification access and start the server. For Cloudflare checks, also allow "Display over other apps" for the Bridge (it asks for it).
3. Download `rakuyomi-android.zip` from the [releases](https://github.com/Silvia-Ty/rakuyomi/releases) and unzip it into `koreader/plugins/`, so that `koreader/plugins/rakuyomi.koplugin` exists.
4. Restart KOReader. Rakuyomi is in the menu under the magnifying glass.

The plugin finds and installs its own updates (Settings → Updates). Bridge updates are installed by hand from the Bridge releases; rakuyomi tells you when one is out.

## Source lists

This fork comes **without any source lists**: after installing, rakuyomi has no sources yet. You add the lists you want yourself:

1. In the rakuyomi library, open the menu and choose **Source lists**.
2. Add the URL of a source list and pick its kind (Aidoku, LNReader, MangaYomi or Keiyoushi for Tachiyomi/Mihon).
3. Tap a list to move it: when the same source is in several lists, the higher list wins.
4. Under **Manage sources**, tap **+** and install the sources you want.

Supported kinds of source lists:

| Kind | What the URL points to |
|---|---|
| Aidoku | an `index.json` or `index.min.json` of an Aidoku source repository |
| Keiyoushi (Tachiyomi/Mihon) | an `index.min.json` or `index.pb` of an extension repository |
| MangaYomi | an `index.json` (manga) or `novel_index.json` (novels) of a Mangayomi extension repository |
| LNReader | a plugins repository on GitHub (`https://github.com/<owner>/<repo>`) |

Don't know any source lists? Repositories are published by the communities of these apps (Aidoku, Mihon, Mangayomi, LNReader). Search for them, or ask an AI assistant something like *"Which Aidoku / Mihon / Mangayomi / LNReader source repositories exist, and what is the URL of their index?"*, and check the answer before adding it. Your source lists are stored only in your own settings on your device.

## Building

This fork is built and tested for Android.

Android plugin (Linux, needs `bun` and `gettext`):

```sh
bash scripts/build-all.sh android
```

The plugin ends up in `build/rakuyomi.koplugin`. On Android the backend comes with the [Rakuyomi Bridge fork](https://github.com/Silvia-Ty/rakuyomi_bridge).

Licensed under the [AGPL-3.0](LICENSE), like upstream.
