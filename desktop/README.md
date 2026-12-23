# tinyasr-dictate — desktop dictation app

A small always-running tray/background-style dictation program built on the `tinyasr` Rust library.
It is a native executable (no browser, no webview, no Electron) for **Windows** and **Linux (X11)**.

- Ships only **Persian (`fa`), Arabic (`ar`), Russian (`ru`) and English (`en`)**.
- Press one global hotkey to start recording, press it again to stop; the recognized text is inserted
  into whatever window has keyboard focus (chat apps, editors, browsers, terminals, ...).
- **Auto language detection** uses `tinylid`, restricted to `fa, ar, ru, en`:
  `tinylid.detect(pcm, ["fa", "ar", "ru", "en"])` can only return one of these four. Ukrainian (present in
  the `en-ru-uk.tzf` file) is never chosen, and Arabic dialects all use `ar.tzf`.
- Default insertion method is **clipboard + Ctrl+V**, which handles Persian/Arabic RTL text and long
  sentences reliably. The previous clipboard text is restored after pasting. `output = "type"` uses
  simulated Unicode key presses instead.

## Files it needs

The app expects the slim model set (in `models/` next to the folder or configured with `models_dir`):

| file | purpose |
| --- | --- |
| `fa.tzf.gz` | Persian recognizer |
| `ar.tzf.gz` | Arabic (standard + 11 dialects) |
| `en-ru-uk.tzf.gz` | English and Russian (Ukrainian weights inside the file are unused) |
| `tinylid.bin.gz` | language ID (only `fa/ar/ru/en` enabled by the app) |
| `silero_vad.onnx.gz` | voice activity detection |
| `tinypar.tpar.gz` | optional tinypar formatting |

The `.gz` files are unpacked once into the OS cache directory
(`~/.cache/tinyasr-dictate/models` on Linux, `%LOCALAPPDATA%\tinyasr-dictate\cache\models` on Windows).

## Build

Requirements: Rust stable (1.85+).

**Linux (Debian/Ubuntu):**

```sh
sudo apt-get install build-essential pkg-config libasound2-dev
cargo build --release --manifest-path desktop/Cargo.toml
```

**Windows:** install Rust (MSVC toolchain) and Visual Studio Build Tools, then:

```powershell
cargo build --release --manifest-path desktop\Cargo.toml
```

The binary is `desktop/target/release/tinyasr-dictate` (`.exe` on Windows).
A `Build desktop app` GitHub Actions workflow also produces ready-to-download zip/tar.gz bundles
(executable + `models/` + docs) for both platforms from the `slim` branch.

## Run (double-click launchers)

Release bundles include ready-made launchers so no command line is needed:

**Linux (`tinyasr-dictate-linux-x64.tar.gz`):**

1. Extract the bundle anywhere.
2. Double-click `start-tinyasr-dictate.sh` (choose **Run** if the file manager asks) — the app starts
   in the background and is ready for `Ctrl+Alt+Space`.
   Or run `bash install-linux.sh` once: it copies the app to `~/.local/share/tinyasr-dictate`, adds a
   menu entry, an autostart entry and a desktop shortcut, and starts the app now.

**Windows (`tinyasr-dictate-windows-x64.zip`):**

1. Extract the whole folder (keep `tinyasr-dictate.exe`, `models/` and the `.bat` together).
2. Double-click `start-tinyasr-dictate.bat` — the app starts minimized and is ready for
   `Ctrl+Alt+Space`. Run it again later to launch; if it is already running, it just says so.

From a repository checkout:

```sh
cargo build --release --manifest-path desktop/Cargo.toml

# Linux launcher from the checkout (finds desktop/target/release + repo models/)
bash desktop/packaging/start-tinyasr-dictate.sh

# or directly
./desktop/target/release/tinyasr-dictate --models-dir models
./desktop/target/release/tinyasr-dictate --check     # validates config, models, hotkey + microphone
```

On first run a default config is created at:

- Linux: `~/.config/tinyasr-dictate/config.toml`
- Windows: `%APPDATA%\tinyasr-dictate\config.toml`

Logs (recording, detected language, transcription, errors) go to `dictate.log` in the same folder and
to stderr. Set `TINYASR_LOG=debug` for more detail.

### Testing without a microphone

```sh
tinyasr-dictate --transcribe recording.wav --language fa
```

Accepts 8/16/24/32-bit PCM or 32-bit float WAV files, any sample rate/channel count, and prints
`[lang] text`.

## Configuration (`config.toml`)

See [`config.example.toml`](config.example.toml). Main options:

| option | default | meaning |
| --- | --- | --- |
| `language` | `"auto"` | `auto`, `fa`, `ar`, `ru`, `en` |
| `hotkey` | `"Ctrl+Alt+Space"` | global toggle hotkey (`F9`, `Ctrl+Shift+D`, ...) |
| `output` | `"paste"` | `paste` (clipboard + Ctrl+V) or `type` |
| `models_dir` | auto-detected | folder with the `.gz` model files |
| `cache_dir` | OS cache dir | where `.gz` models are unpacked |
| `preload` | `true` | load all recognizers at startup (no delay on first dictation) |
| `beam` | `4` | recognition beam width |
| `threads` | `4` | tinyasr worker threads |
| `restore_clipboard` | `true` | put old clipboard text back after pasting |
| `hotwords` | `[]` | phrases to bias recognition toward |

Command-line flags override the config file for one run: `--config`, `--models-dir`, `--language`,
`--hotkey`, `--output`, plus `--check`, `--list-devices`, `--transcribe FILE.wav`, `--init-config`,
`--help`.

## Start automatically at login

**Linux (X11):** run `bash install-linux.sh` from the extracted bundle. It installs the app to
`~/.local/share/tinyasr-dictate`, adds the menu entry and `~/.config/autostart/tinyasr-dictate.desktop`
(so it starts at login), optionally puts a shortcut on the Desktop, and starts it immediately.

**Windows:** double-click `start-tinyasr-dictate.bat` to launch. For autostart, copy that `.bat` file
(or a shortcut to it) into `shell:startup` (Win+R → `shell:startup`), or add it to Task Scheduler
"At log on". The launcher starts `tinyasr-dictate.exe` minimized and passes the bundled `models/`
folder automatically.

## Packaging notes

- **Windows installer:** the built exe + `models/` folder is self-contained; wrap with Inno Setup /
  WiX / NSIS if you want an `.msi`/`.exe` installer. No runtime DLLs beyond the MSVC runtime that
  Windows 10/11 already ships.
- **Linux:** the release tarball is portable across distributions with glibc ≥ 2.35 (built on Ubuntu
  22.04) and needs only `libasound2` (ALSA) at runtime. It can be wrapped as a `.deb` (depends:
  `libasound2`) or an AppImage; `install-linux.sh` installs the menu and autostart entries and can be
  used from a `.deb` post-install script too.
- **Wayland caveat:** global hotkeys and synthetic key presses use X11. On a Wayland session the
  hotkey may not register and Ctrl+V may not reach native Wayland windows (XWayland apps usually
  work). Log in with an X11 session for full functionality; clipboard access on Wayland also depends
  on XWayland. `--transcribe` works everywhere.
- **Autostart under systemd** is also possible with a user service (`ExecStart=` the binary with
  `--models-dir`), but it needs access to the X11 display (`DISPLAY=:0`).
