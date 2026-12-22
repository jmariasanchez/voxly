# Privacy in Voxly

Voxly turns text into speech on your computer. It does not upload your documents, selections, clipboard contents or audio. There is no telemetry, account or microphone requirement.

## When Voxly connects

- **Default voice:** The first reading downloads about 65 MB from Hugging Face. Missing or damaged files may download again. With the voice cached, reading works offline. You supply optional English and multilingual models locally. Both are for noncommercial use only.
- **Updates:** A manual check asks GitHub for public Voxly releases. Automatic background checks are **off by default**. You can turn them on or off in Settings. The checker reads release information, never runs remote code and leaves downloads and installation to you.

These services can see ordinary connection details such as your IP address and the requested file or release listing. Opening a link in your browser is separate from reading an article. Voxly does not follow links or run scripts in imported HTML.

## Permissions

On macOS, Accessibility lets Voxly read selected text in other apps when you use the shortcut. It skips fields marked secure. You can revoke access in **System Settings → Privacy & Security → Accessibility** and still use the reader or **Read clipboard**.

Linux uses the primary selection, which can differ from the clipboard and may come from a previously focused window. Wayland may ask for shortcut access. Voxly does not simulate Copy. Desktop commands use a local socket to send actions, not your text.

## Local files

Closing the window keeps Voxly running. Quit to clear unsaved drafts, the queue and in-memory playback. Voxly keeps no automatic reading history.

**Save draft** and **Bookmark** save the full text locally, unencrypted. Saved books can also retain your reading position. **Forget** removes the library copy, not the original file, queued copies or exported WAV files. Exports stay where you save them.

| Contents | macOS | Linux defaults |
| --- | --- | --- |
| Downloaded voice | `~/Library/Caches/voxly/` | `~/.cache/voxly/` |
| Settings and pronunciation rules | `~/Library/Application Support/voxly/` | `~/.config/voxly/` |
| Saved books and bookmarks | `~/Library/Application Support/voxly/shelf.json` | `~/.local/share/voxly/shelf.json` |

`preferences.json` includes your voice, optional model folder and reader settings. `pronunciations.json` is an optional dictionary. Linux respects `XDG_CACHE_HOME`, `XDG_CONFIG_HOME` and `XDG_DATA_HOME`. Voxly can fall back to older `vox` folders, so check those too when backing up or removing local files.

For sensitive CLI input, use stdin instead of arguments that may appear in shell history or process lists. Remove private text, paths and screenshots before posting a [public support request](https://github.com/jmariasanchez/voxly/issues).
