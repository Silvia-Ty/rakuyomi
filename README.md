# rakuyomi

**rakuyomi** is a manga reader plugin for [KOReader](https://github.com/koreader/koreader).

> [!WARNING]
> **This is a personal, unofficial fork** of [yuuki-kagura/rakuyomi](https://github.com/yuuki-kagura/rakuyomi), maintained by [@Silvia-Ty](https://github.com/Silvia-Ty). It is **not** the official version. For the official version, use the [upstream project](https://github.com/yuuki-kagura/rakuyomi).

## About this fork

Fork of [yuuki-kagura/rakuyomi](https://github.com/yuuki-kagura/rakuyomi). It is meant to be used together with the matching [Rakuyomi Bridge fork](https://github.com/Silvia-Ty/rakuyomi_bridge) on Android.

Changes:
- Storage cleaner redesigned with three modes: **Normal**, **Library** and **All**
- Android: per-request timeouts are honoured, crash when reopening rakuyomi fixed
- German translations for the new texts
- Search or explore a single source, searchable catalog of available sources
- Info button on search results
- Manga details view fits the screen and shows the source
- Pages that fail to load are retried; chapters with missing pages are marked
- Refresh buttons instead of swipe gestures
- Settings reorganised and easier to read
- Automatic update check, with a hint when the Bridge is outdated
- Option to open rakuyomi when KOReader starts (replaces startrakuyomi)
- Search over all sources runs in the background; sources are ordered by a score of how well they work, failing ones are skipped and can be searched anyway
- Cloudflare checks are passed in a browser window of the Bridge: only for actions in a single source, one window at a time, closed again when the action is cancelled or KOReader is closed. A search over many sources shows "Cloudflare check needed" instead
- Clearer source errors; more Tachiyomi/Mihon (Keiyoushi) extensions work
- Chapter lists stay in order; installed sources can be sorted by name, points or language
- `rakuyomi.log` records how long every request and source call took (capped at 5 MB)
- Small fixes

## Installation (Android)

1. Install the Bridge app from the [Bridge releases](https://github.com/Silvia-Ty/rakuyomi_bridge/releases): `androidApp-release-unsigned-signed.apk` (Android 5+) or `androidHeadless-release-unsigned-signed.apk` (Android 4.3+). Use this fork's Bridge; the upstream Bridge is built for the upstream plugin.
2. Open the Bridge, allow storage and notification access and start the server. For Cloudflare checks, also allow "Display over other apps" for the Bridge (it asks for it).
3. Download `rakuyomi-android.zip` from the [releases](https://github.com/Silvia-Ty/rakuyomi/releases) and unzip it into `koreader/plugins/`, so that `koreader/plugins/rakuyomi.koplugin` exists.
4. Restart KOReader. Rakuyomi is in the menu under the magnifying glass.

The plugin finds and installs its own updates (Settings → Updates). Bridge updates are installed by hand from the Bridge releases; rakuyomi tells you when one is out.

## Building

I only build and test the Android version. Other platforms are untested in this fork; the upstream build scripts are still there (`scripts/build-all.sh`).

Android plugin (Linux, needs `bun` and `gettext`):

```sh
bash scripts/build-all.sh android
```

The plugin ends up in `build/rakuyomi.koplugin`. On Android the backend is not part of the plugin, it comes with the [Rakuyomi Bridge fork](https://github.com/Silvia-Ty/rakuyomi_bridge).

Licensed under the [AGPL-3.0](LICENSE), like upstream.

---

# Upstream README

*Everything below is the README of [yuuki-kagura/rakuyomi](https://github.com/yuuki-kagura/rakuyomi), unchanged. "This fork" there means the upstream project, not this one.*

> [!NOTE]
>
> Note from the upstream project: the original author of the [@hanatsumi](https://github.com/hanatsumi) project no longer uses the e-link reader, so I am authorized to maintain this branch as the official branch.
>
> Thank [@hanatsumi](https://github.com/hanatsumi) for the great work!!
> 
> `rakuyomi` currently supports all [Aidoku](https://github.com/Aidoku) sources including sources written with legacy SDK or next SDK ([Aidoku Community Sources](https://github.com/Aidoku-Community/sources), [Tachibana Shin Sources](https://github.com/tachibana-shin/aidoku-community-sources)...)
>
> It also supports extensions from **LNReader**, **Mangayomi** (JavaScript and Dart), and **Tachiyomi/Mihon (Keiyoushi)**.

## Android Support

rakuyomi runs on Android via the **Rakuyomi Bridge** companion app ([Rakuyomi Bridge](https://github.com/yuuki-kagura/rakuyomi_bridge/)), which loads the Rust server via JNI and runs it as a foreground service.

| Variant | Android Support |
|---|---|
| Rakuyomi Bridge (Compose) | Android 5.0+ (API 21+) |
| Rakuyomi Bridge (Headless) | Android 4.3+ (API 18+) |

Both are available on the [Releases](https://github.com/yuuki-kagura/rakuyomi_bridge/releases) page.

> [!TIP]
> If you want to run Rakuyomi as soon as you open Koreader, use this plugin: https://github.com/mgrimace/startrakuyomi.koplugin

This fork:
- Added last read time for manga, chapter
- Improved UI now you can see exactly which source manga belongs to
- Added cancel download methods to avoid freezing
- Fixed back button not working properly
- Added processing menu in chapter list
- Added "continue read"
- Correct write processing to save RAM to avoid freezing KoReader
- Added cleaner to free up memory
- Improved SQLite query method to speed up all operations by `200 times` including: library access, search, chapter list (`x300 times`)
- Details manga
- Aidoku source new SDK (0.7) support

<table>
  <tr>
    <td><img width="464" height="702" alt="image" src="https://github.com/user-attachments/assets/93edb17e-d690-40e5-843f-64dacc2d5deb" /></td>
    <td><img width="464" height="702" alt="image" src="https://github.com/user-attachments/assets/98436b56-f703-40b1-b662-69a13106c185" /></td>
    <td><img width="464" height="702" alt="image" src="https://github.com/user-attachments/assets/db0ad47b-6e19-4ce5-ba1a-f7a147777687" /></td>
  </tr>
  <tr>
    <td><img width="200" alt="image" src="https://github.com/user-attachments/assets/cccf4076-79d3-4eb2-af80-62266b0e7ede" /></td>
    <td><img src="https://github.com/user-attachments/assets/4edec936-8034-4467-bdce-5b060d799967" width="200" /></td>
    <td><img src="https://github.com/user-attachments/assets/1c5d29fe-5a2f-4bf9-8437-bd1afe1b4e8b" width="200" /></td>
  </tr>
<tr>
  <td><img src="https://github.com/user-attachments/assets/89397e28-65ae-46dc-b36f-dfc1d5e5b78c" width="200" /></td>
  <td><img src="https://github.com/user-attachments/assets/e71a161f-ffa0-4109-b602-3c36d3fddc2f" width="200" /></td>
  <td><img src="https://github.com/user-attachments/assets/36957374-89fb-490c-bea9-f52f750ca1d9" width="200" /></td>
</tr>
</table>
<em>Open source for Every One</em>

<p align="center">
    <img src="docs/src/images/demo.gif" width="60%" />
    <br/>
    <em><small><a href="https://seotch.wordpress.com/ubunchu/">"Ubunchu!"</a> by Hiroshi Seo is licensed under <a href="https://creativecommons.org/licenses/by-nc/3.0/">CC BY-NC 3.0</a>.</small></em>
</p>

> [!TIP]
>
> This fork currently supports my Light Novel sources please check source this [vi.hakovn](https://github.com/tachibana-shin/aidoku-sources-next/tree/main/sources/vi.hakovn)
>
> Now support plugin image DRM

## Installation & Usage

For detailed installation and usage instructions, please check out the [Installation](https://yuuki-kagura.github.io/rakuyomi/user-guide/installation/README.html) and [Quickstart](https://yuuki-kagura.github.io/rakuyomi/user-guide/quickstart) sections on our user guide!

## Cookie Sync Bot

Rakuyomi includes a Telegram bot for syncing Cloudflare cookies from your Android browser to your e-reader.

### Setup

1. Open Telegram and start the bot: [t.me/rakuyomi_bot](https://t.me/rakuyomi_bot) (or your self-hosted instance)
2. In KOReader, go to **Rakuyomi → Settings → Cookie Sync**
3. Tap **Pair Device** → enter the bot URL → send `/link CODE NAME` to the bot
4. Install [Get cookies.txt LOCALLY](https://chromewebstore.google.com/detail/get-cookiestxt-locally/cclelndahbckbenkjhflpdbgdldlbecc) in Kiwi Browser
5. When a source returns 403, export cookies via the extension and paste the JSON array into the bot chat

The Rust backend automatically syncs cookies on 403 and retries. If the retry also fails, the bot sends a notification so you know to refresh cookies.

### Self-hosting

See [telegram-cookie-bot/README.md](telegram-cookie-bot/README.md) for deployment instructions.

## Contributing

For information on how to contribute to rakuyomi, please check out the [Setting up the Environment](https://yuuki-kagura.github.io/rakuyomi/contributing/setting-up-the-environment.html) section on our guide!

